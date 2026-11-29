use anyhow::Result;
use base64::prelude::*;
use log::{debug, info};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, watch, Mutex as TokioMutex};
use tokio::time::{sleep, Duration};

use crate::cancellation::GhostwriterCancellation;
use crate::config::Config;
use crate::device::FullSpeed;
use crate::embedded_assets::{for_colour_display, load_config};
use crate::keyboard::Keyboard;
use crate::llm_engine::{LLMEngine, ModelExecutionStatus};
use crate::screenshot::Screenshot;
use crate::segmenter::ImageAnalyzer;
use crate::simulation::SimulationConfig;
use crate::touch::Touch;

/// Events that can trigger AI processing
#[derive(Debug, Clone)]
pub enum TriggerEvent {
    /// User touched the trigger corner
    UserTouch,
    /// The writer asked for a reply outright (two taps of the eraser): it should not stay quiet
    Summon,
    /// A die rolled from the AI panel ("d20"): written on the page, without asking the model
    Roll(String),
    /// Keep the page on the screen as the notebook's character sheet (from the AI panel)
    SaveSheet,
    /// The AI panel asked for something to be drawn ("map" or "portrait"): a summons, with a note saying what
    Ask(String),
}

/// Progress states during AI processing
/// Uses ModelExecutionStatus for LLM operations, plus additional states for the full workflow
#[derive(Debug, Clone, PartialEq)]
pub enum ProgressState {
    /// No processing happening
    Idle,
    /// Waiting for user trigger
    WaitingForTrigger,
    /// Taking screenshot
    TakingScreenshot,
    /// LLM execution state
    LlmState(ModelExecutionStatus),
    /// Processing completed successfully
    Done,
}

/// Communication channels for the coordinator
pub struct CoordinatorChannels {
    /// Send trigger events to coordinator
    pub trigger_tx: mpsc::Sender<TriggerEvent>,
    /// Receive trigger events in coordinator
    pub trigger_rx: mpsc::Receiver<TriggerEvent>,

    /// Broadcast progress state updates
    pub progress_tx: watch::Sender<ProgressState>,
    /// Receive progress state updates
    pub progress_rx: watch::Receiver<ProgressState>,
}

impl CoordinatorChannels {
    pub fn new() -> Self {
        let (trigger_tx, trigger_rx) = mpsc::channel(10);
        let (progress_tx, progress_rx) = watch::channel(ProgressState::Idle);

        Self {
            trigger_tx,
            trigger_rx,
            progress_tx,
            progress_rx,
        }
    }
}

impl Default for CoordinatorChannels {
    fn default() -> Self {
        Self::new()
    }
}

/// Task that waits for triggers and notifies the coordinator
pub async fn trigger_task(
    touch: Arc<tokio::sync::RwLock<Touch>>,
    trigger_tx: mpsc::Sender<TriggerEvent>,
    cancellation: Arc<GhostwriterCancellation>,
    no_trigger: bool,
) -> Result<()> {
    info!("Trigger task starting");

    loop {
        debug!("Trigger loop looping");

        if no_trigger {
            debug!("No-trigger mode: auto-triggering");
            if trigger_tx.send(TriggerEvent::UserTouch).await.is_err() {
                info!("Trigger receiver dropped, exiting trigger task");
                break;
            }
            // In no-trigger mode, wait a bit before next auto-trigger or check for cancellation
            tokio::select! {
                _ = sleep(Duration::from_millis(100)) => {
                    if cancellation.should_cancel_main() {
                        info!("Trigger task: cancelled in no-trigger mode");
                        break;
                    }
                }
                _ = async {
                    while !cancellation.should_cancel_main() {
                        sleep(Duration::from_millis(10)).await;
                    }
                } => {
                    info!("Trigger task: cancelled in no-trigger mode");
                    break;
                }
            }
            continue;
        }

        info!("Trigger task: waiting for touch trigger...");

        debug!("Trigger task: about to acquire touch write lock");
        let mut touch_guard = touch.write().await;
        debug!("Trigger task: acquired touch write lock, calling wait_for_trigger");

        match touch_guard.wait_for_trigger(&cancellation).await {
            Ok(()) => {
                debug!("Trigger task: wait_for_trigger returned Ok, touch detected");
                info!("Trigger task: touch detected");

                // Drop the lock before sending the event so processing_task can acquire it
                drop(touch_guard);
                debug!("Trigger task: dropped touch write lock");

                if trigger_tx.send(TriggerEvent::UserTouch).await.is_err() {
                    info!("Trigger receiver dropped, exiting trigger task");
                    break;
                }
                debug!("Trigger task: sent trigger event, continuing loop");

                // Give processing_task a moment to acquire the lock before we loop back
                sleep(Duration::from_millis(50)).await;
            }
            Err(e) => {
                debug!("Trigger task: wait_for_trigger returned Err: {}", e);
                if e.to_string().contains("cancelled") {
                    info!("Trigger task: cancelled (likely config change)");
                    return Ok(()); // Clean exit for restart
                } else {
                    info!("Trigger task: error waiting for trigger: {}", e);
                    return Err(e);
                }
            }
        }
    }

    debug!("Escaped from trigger task loop");

    Ok(())
}

/// Task that monitors for cancel touch during processing
pub async fn cancel_monitor_task(touch: Arc<tokio::sync::RwLock<Touch>>, cancellation: Arc<GhostwriterCancellation>) -> Result<()> {
    info!("Cancel monitor task: starting");

    // Wait for any touch to cancel
    match touch.write().await.wait_for_trigger(&cancellation).await {
        Ok(()) => {
            info!("Cancel monitor task: touch detected, cancelling processing");
            cancellation.cancel_execution();
            Ok(())
        }
        Err(e) => {
            if e.to_string().contains("cancelled") {
                info!("Cancel monitor task: processing completed before touch");
                Ok(())
            } else {
                info!("Cancel monitor task: error: {}", e);
                Err(e)
            }
        }
    }
}

/// Type the progress note just below the writing on the page.
///
/// Typed text goes where xochitl's text cursor is, at the end of the page's text, which on a
/// page of handwriting is usually near the top. New lines typed first move it down. To know
/// how many, the note is typed once to see where it lands, and once more after one new line
/// to see how far a line moves it.
fn place_progress_note(keyboard: &mut Keyboard, word: &str, dots: u32) -> Result<()> {
    use crate::note_layout::{below_the_writing, changed_rows, find_lines, new_lines_to_reach};

    const SETTLE: Duration = Duration::from_millis(350);
    let capture = || -> Result<Screenshot> {
        let mut screenshot = Screenshot::new()?;
        screenshot.take_screenshot()?;
        Ok(screenshot)
    };
    let inked = |screenshot: &Screenshot, x, y| screenshot.get_pixel(x, y).is_some_and(|(r, g, b)| r.min(g).min(b) < 200);
    let typed_bottom = |before: &Screenshot, after: &Screenshot| {
        changed_rows(|x, y| inked(before, x, y) != inked(after, x, y))
            .map(|(_, bottom)| bottom)
            .ok_or_else(|| anyhow::anyhow!("could not see where the note was typed"))
    };

    let before = capture()?;
    let Some(target) = below_the_writing(&find_lines(|x, y| inked(&before, x, y))) else {
        // Nothing written: the cursor's place is as good as any
        return keyboard.progress_note(0, word, dots);
    };

    keyboard.progress_note(0, word, dots)?;
    std::thread::sleep(SETTLE);
    let first = typed_bottom(&before, &capture()?)?;
    if first >= target {
        return Ok(());
    }

    keyboard.progress_note(1, word, dots)?;
    std::thread::sleep(SETTLE);
    let second = typed_bottom(&before, &capture()?)?;
    let line_height = second.saturating_sub(first);
    if line_height < 8 {
        return keyboard.progress_note(0, word, dots);
    }

    let lead = 1 + new_lines_to_reach(second, line_height, target);
    info!("Progress note: typed at {first}, a line is {line_height} px, {lead} new lines put it below the writing at {target}");
    keyboard.progress_note(lead, word, dots)
}

/// Task that displays progress updates on the keyboard
pub async fn progress_task(
    keyboard: Arc<Mutex<Keyboard>>,
    mut progress_rx: watch::Receiver<ProgressState>,
    cancellation: Arc<GhostwriterCancellation>,
) -> Result<()> {
    info!("Progress task starting");

    let mut current_state = ProgressState::Idle;
    let cancel_token = cancellation.execution_token();
    // While thinking: "thinking" and three dots that come and go: . .. ... .. . ..
    const THINKING: &str = "thinking";
    let mut dot_step = 0usize;
    let mut typed_dots = 0u32;
    const DOTS: [u32; 4] = [1, 2, 3, 2];

    loop {
        tokio::select! {
            // Check for cancellation
            _ = cancel_token.cancelled() => {
                info!("Progress task cancelled");
                // Clear any progress display
                if let Ok(mut kb) = keyboard.lock() {
                    let _ = kb.progress_end();
                }
                return Ok(());
            }

            // Watch for progress updates
            result = progress_rx.changed() => {
                if result.is_err() {
                    info!("Progress sender dropped, exiting progress task");
                    break;
                }

                let new_state = progress_rx.borrow().clone();
                if new_state != current_state {
                    current_state = new_state.clone();

                    match &current_state {
                        ProgressState::Idle => {
                            info!("Progress: Idle");
                            if let Ok(mut kb) = keyboard.lock() {
                                let _ = kb.progress_end();
                            }
                        }
                        ProgressState::WaitingForTrigger => {
                            info!("Progress: Waiting for trigger");
                        }
                        ProgressState::TakingScreenshot => {
                            info!("Progress: Taking screenshot...");
                        }
                        ProgressState::LlmState(ModelExecutionStatus::BuildingContext) => {
                            info!("Progress: Building context...");
                            dot_step = 0;
                            if let Ok(mut kb) = keyboard.lock() {
                                // Just below the writing if it can be put there, else wherever the cursor is
                                let placed = if kb.is_live() {
                                    tokio::task::block_in_place(|| place_progress_note(&mut kb, THINKING, DOTS[0]))
                                } else {
                                    Err(anyhow::anyhow!("not typing"))
                                };
                                if let Err(e) = placed {
                                    info!("Progress note typed where the cursor is: {}", e);
                                    let _ = kb.progress_dots(THINKING, DOTS[0], typed_dots);
                                }
                                typed_dots = DOTS[0];
                            }
                        }
                        ProgressState::LlmState(ModelExecutionStatus::LlmProcessing) => {
                            info!("Progress: Thinking...");
                        }
                        ProgressState::LlmState(ModelExecutionStatus::ProcessingResponse) => {
                            info!("Progress: Processing response...");
                        }
                        ProgressState::LlmState(ModelExecutionStatus::CallingTools) => {
                            info!("Progress: Executing tools...");
                            if let Ok(mut kb) = keyboard.lock() {
                                let _ = kb.progress_end();
                            }
                        }
                        ProgressState::LlmState(ModelExecutionStatus::Done) => {
                            debug!("Progress: LLM Done");
                        }
                        ProgressState::LlmState(ModelExecutionStatus::Error(msg)) => {
                            debug!("Progress: Error - {}", msg);
                        }
                        ProgressState::Done => {
                            debug!("Progress: Done");
                        }
                    }
                }
            }

            // The dots come and go while thinking
            _ = sleep(Duration::from_millis(600)) => {
                if matches!(current_state, ProgressState::LlmState(ModelExecutionStatus::LlmProcessing)) {
                    dot_step = (dot_step + 1) % DOTS.len();
                    if let Ok(mut kb) = keyboard.lock() {
                        let _ = kb.progress_dots(THINKING, DOTS[dot_step], typed_dots);
                        typed_dots = DOTS[dot_step];
                    }
                }
            }
        }
    }

    Ok(())
}

/// Task that processes a trigger: screenshot → LLM → tool execution
/// Whether the model chose to stay quiet in the reply being worked on
static STAYED_QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Something the writer asked for by a button, for the next reply to be told of
static REQUEST_NOTE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Tell the next reply what the writer asked for by a button (put in its prompt)
pub fn request_note(note: &str) {
    *REQUEST_NOTE.lock().unwrap() = Some(note.to_string());
}

/// What the writer asked to be drawn, by a button: for the illustrator alone, with no story reply
static DRAWING_NOTE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Ask for something to be drawn (a map, a portrait) by the illustrator, with no story reply first
pub fn request_drawing(note: &str) {
    *DRAWING_NOTE.lock().unwrap() = Some(note.to_string());
}

/// Dice rolled for the reply being worked on, as written down
static DICE_ROLLED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Dice have been rolled for the model (the roll_dice tool): it is asked once more, to say
/// what they mean
pub fn dice_rolled(rolls: Vec<String>) {
    DICE_ROLLED.lock().unwrap().extend(rolls);
}

/// What the model is told after dice were rolled, to say what they mean
fn dice_rolled_note(rolled: &[String]) -> String {
    format!(
        "\n\nDICE ROLLED - these were just rolled for real and are written on the page already: {}. Do not roll them again. The results decide, exactly: a MISS does no damage, a FAILURE fails; never tell of a hit, damage or an attack that was not rolled. Tell only this turn, from these results: the replies already on the page are earlier turns - never tell their hits or damage again, nor copy their words. Now, as the game master, say briefly what happens because of them, with the tool that fits: write_note; update_character if a character in CHARACTERS was hurt, healed, or won something (it keeps their hit points and sheet up to date); crime with action \"commit\" if they were committing a crime (witnessed or not, as the roll says, with what they took in stolen_items); update_standing if someone's view of them changed. If these were a persuasion or a trial, its result is done already: just say how the person or the court takes it. Never ask the player to roll, or whether you should. Keep to initiative order: whoever rolled higher acts first. Say what has happened so far with write_note (or update_character for damage taken), and if the enemies act now (their turn, or their answer to an attack), roll their attacks with roll_dice against the character in the same reply - you will be told the results once more, to say what happens. Or call stay_quiet if the writer only wanted the numbers.",
        rolled.join("; ")
    )
}

fn take_dice_rolled() -> Vec<String> {
    std::mem::take(&mut *DICE_ROLLED.lock().unwrap())
}

/// The rolls each character has made in the reply being worked on: (name, what), what being
/// the kind of roll and the skill or spell it was for
static CHARACTER_ROLLS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// A character makes a roll: how many of the same they made already in this reply (then counted)
pub fn character_rolls(name: &str, what: &str) -> usize {
    let mut rolls = CHARACTER_ROLLS.lock().unwrap();
    let key = (name.to_lowercase(), what.to_lowercase());
    let before = rolls.iter().filter(|made| **made == key).count();
    rolls.push(key);
    before
}

/// A roll counted that was not made after all
pub fn character_roll_not_made(name: &str, what: &str) {
    let mut rolls = CHARACTER_ROLLS.lock().unwrap();
    let key = (name.to_lowercase(), what.to_lowercase());
    if let Some(index) = rolls.iter().rposition(|made| *made == key) {
        rolls.remove(index);
    }
}

/// Rules looked up for the reply being worked on (the look_up tool), to answer with
static LOOKED_UP: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Rules were looked up: the model is asked once more, with them
pub fn looked_up(text: String) {
    LOOKED_UP.lock().unwrap().push(text);
}

fn take_looked_up() -> Vec<String> {
    std::mem::take(&mut *LOOKED_UP.lock().unwrap())
}

/// What the notes written for the reply being worked on were about: the writer's own words
static NOTES_ABOUT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Out of character, in brackets, as the model read it (out_of_character): the bracketed part,
/// the story outside it, and where on the page
#[derive(Debug, Clone, Default)]
pub struct OutOfCharacter {
    pub question: String,
    pub story: String,
    pub row: Option<u32>,
    pub near_y: Option<u32>,
}

static OUT_OF_CHARACTER: std::sync::Mutex<Option<OutOfCharacter>> = std::sync::Mutex::new(None);

/// The newest writing has an out-of-character part: answered on its own, then the story
pub fn out_of_character_asked(asked: OutOfCharacter) {
    *OUT_OF_CHARACTER.lock().unwrap() = Some(asked);
}

fn take_out_of_character() -> Option<OutOfCharacter> {
    OUT_OF_CHARACTER.lock().unwrap().take()
}

/// The game master's out-of-character prompt, where the prompt file has none of its own
const OUT_OF_CHARACTER_PROMPT: &str = "OUT OF CHARACTER NOW - the player is talking to you, the game master, out of character. Answer only that, not the story: the story is played next, on its own. Write one short write_note, its text beginning \"OOC:\", under their writing. If they ask for a change, make it with the tools too. Do not roll dice for the story, tell what happens in it, or call out_of_character.";

/// And what those notes said
static NOTES_TEXT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// A note was written (write_note), about this of the writer's, saying `text`
pub fn note_written(about: &str, text: &str) {
    NOTES_ABOUT.lock().unwrap().push(about.to_string());
    NOTES_TEXT.lock().unwrap().push(text.to_string());
}

fn take_notes_about() -> Vec<String> {
    std::mem::take(&mut *NOTES_ABOUT.lock().unwrap())
}

fn take_notes_text() -> Vec<String> {
    std::mem::take(&mut *NOTES_TEXT.lock().unwrap())
}

/// The model has chosen to stay quiet (the stay_quiet tool)
pub fn stayed_quiet() {
    STAYED_QUIET.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// The page as the model is shown it, as a base64 PNG: a screenshot (or the input picture), with
/// its rows of writing numbered if `numbers_rows`; and how many rows were numbered. The page is
/// kept too, as the one to check what is written against, and its rows, for tools that place
/// writing by row.
fn look_at_page(config: &Config, numbers_rows: bool) -> Result<(String, usize)> {
    crate::page_check::set_asked_about(None);
    let mut rows_numbered = 0;
    let base64_image = if let Some(input_png) = &config.input_png {
        // A page from a file: its rows numbered, as a screenshot's are
        let image = image::open(input_png)?.to_rgb8();
        let rows = crate::marking::find_rows(|x, y| image.get_pixel_checked(x, y).is_some_and(|pixel| crate::marking::is_ink((pixel[0], pixel[1], pixel[2]))));
        if rows.is_empty() {
            BASE64_STANDARD.encode(std::fs::read(input_png)?)
        } else {
            let mut numbered = image.clone();
            crate::marking::number_rows(&mut numbered, &rows);
            let mut png_data = Vec::new();
            image::ImageEncoder::write_image(image::codecs::png::PngEncoder::new(&mut png_data), numbered.as_raw(), numbered.width(), numbered.height(), image::ExtendedColorType::Rgb8)?;
            rows_numbered = rows.len();
            crate::marking::set_asked_rows(rows);
            BASE64_STANDARD.encode(png_data)
        }
    } else {
        let mut screenshot = if config.is_test_mode() {
            let simulation_config = SimulationConfig::from_config(&config);
            Screenshot::new_simulated(simulation_config)?
        } else {
            Screenshot::new()?
        };
        screenshot.take_screenshot()?;
        if let Some(save_screenshot) = &config.save_screenshot {
            info!("Saving screenshot to {}", save_screenshot);
            screenshot.save_image(save_screenshot)?;
        }
        // Kept, to make sure the screen still shows this page when the answer is written
        if !config.is_test_mode() {
            crate::page_check::set_asked_about(Some(crate::page_check::Snapshot::of(|x, y| screenshot.get_pixel(x, y))));
        }
        // The rows of writing, numbered in the image, for tools that place writing by row
        let rows = if numbers_rows && !config.is_test_mode() {
            crate::marking::find_rows(|x, y| screenshot.get_pixel(x, y).is_some_and(crate::marking::is_ink))
        } else {
            Vec::new()
        };
        rows_numbered = rows.len();
        crate::marking::set_asked_rows(rows.clone());
        if rows.is_empty() {
            screenshot.base64()?
        } else {
            // Saved beside the screenshot, if it is saved: what the model was shown
            let numbered_path = config.save_screenshot.as_ref().map(|path| format!("{path}.rows.png"));
            screenshot.numbered_base64(&rows, numbered_path.as_deref())?
        }
    };
    Ok((base64_image, rows_numbered))
}

/// Show the illustrator the page as it is now, with what it should know, and let it draw a map
/// or a portrait, or nothing, with its own tools
async fn illustrate(
    config: &Config,
    illustrator: &str,
    shared_context: &str,
    drawing_note: Option<&str>,
    engine: &mut dyn LLMEngine,
    cancellation: &GhostwriterCancellation,
    progress_tx: &watch::Sender<ProgressState>,
) -> Result<()> {
    let mut raw = load_config(illustrator)?;
    if config.draws_in_colour() {
        raw = for_colour_display(&raw);
    }
    let json = serde_json::from_str::<serde_json::Value>(&raw)?;
    let mut prompt = json["prompt"].as_str().ok_or_else(|| anyhow::anyhow!("Prompt file '{}' missing required 'prompt' field", illustrator))?.to_string();
    let tools = crate::embedded_assets::prompt_tools(&raw)?;
    info!("Processing task: the illustrator looks at the page (tools: {})", tools.join(", "));

    // The page with the reply on it
    let (image, rows) = look_at_page(config, true)?;
    prompt.push_str(shared_context);
    // What has been drawn, so that it is never guessed at
    if let Some(place) = crate::memory::current_place() {
        let pictures = crate::memory::MemoryStore::new(&config.memory_dir).pictures(&place);
        info!("Telling the illustrator of {} map(s) and portrait(s) drawn in this notebook", pictures.len());
        prompt.push_str(&crate::memory::pictures_for_prompt(&place, &pictures));
    }
    prompt.push_str(&crate::marking::rows_for_prompt(rows));
    if let Some(note) = drawing_note {
        prompt.push_str(note);
    }

    engine.clear_content();
    engine.add_image_content(&image);
    engine.add_text_content(&prompt);
    engine.offer_only(Some(tools));
    let progress_tx = progress_tx.clone();
    let status_callback = Some(Box::new(move |status: ModelExecutionStatus| {
        let _ = progress_tx.send(ProgressState::LlmState(status));
    }) as Box<dyn FnMut(ModelExecutionStatus) + Send>);
    STAYED_QUIET.store(false, std::sync::atomic::Ordering::SeqCst);
    let result = engine.execute(cancellation, status_callback).await;
    STAYED_QUIET.store(false, std::sync::atomic::Ordering::SeqCst);
    result
}

pub async fn processing_task(
    config: Config,
    engine: Arc<TokioMutex<Box<dyn LLMEngine>>>,
    progress_tx: watch::Sender<ProgressState>,
    cancellation: Arc<GhostwriterCancellation>,
    touch: Arc<tokio::sync::RwLock<Touch>>,
    summoned: bool,
) -> Result<()> {
    info!("Processing task: starting{}", if summoned { " (summoned)" } else { "" });

    // From the screenshot to the last stroke, the tablet should not be slowing itself down
    let _full_speed = FullSpeed::hold();

    // Update progress: taking screenshot
    info!("Setting ProgressState::TakingScreenshot");
    let _ = progress_tx.send(ProgressState::TakingScreenshot);
    tokio::time::sleep(Duration::from_millis(10)).await; // Give progress_task time

    // Take screenshot
    let screenshot_path = config.save_screenshot.clone();
    let numbers_rows = load_config(&config.prompt)
        .and_then(|prompt| crate::embedded_assets::prompt_tools(&prompt))
        .is_ok_and(|tools| tools.iter().any(|tool| tool == "write_note" || tool == "mark_work"));
    let (base64_image, rows_numbered) = look_at_page(&config, numbers_rows)?;

    if config.no_submit {
        info!("Skipping LLM submission (no_submit mode)");
        let _ = progress_tx.send(ProgressState::Done);
        return Ok(());
    }

    // Tap middle bottom to position cursor for text input (before showing "Thinking"):
    // for text the model types, or else for the progress note, so it is typed at the bottom
    if crate::embedded_assets::prompt_types_text(&config.prompt) {
        if let Err(e) = touch.write().await.tap_middle_bottom().await {
            info!("Failed to tap middle bottom: {}", e);
        }
    } else if !config.no_draw_progress && !config.no_draw && !config.no_keyboard && !config.is_test_mode() {
        // The trigger task may be holding the shared touch while it waits for the corner,
        // so this tap uses a touch of its own
        let tapped = match Touch::new(false, crate::touch::TriggerCorner::UpperRight) {
            Ok(mut own_touch) => own_touch.tap_middle_bottom().await,
            Err(e) => Err(e),
        };
        if let Err(e) = tapped {
            info!("Failed to tap middle bottom for the progress note: {}", e);
        }
    }

    // Update progress: building context
    let _ = progress_tx.send(ProgressState::LlmState(ModelExecutionStatus::BuildingContext));
    tokio::time::sleep(Duration::from_millis(10)).await; // Give progress_task time

    // Apply segmentation if requested
    let segmentation_description = if config.apply_segmentation {
        let image_path = config
            .input_png
            .as_ref()
            .or(screenshot_path.as_ref())
            .ok_or_else(|| anyhow::anyhow!("Segmentation requires either input_png or save_screenshot"))?;

        info!("Applying segmentation to {}", image_path);
        let analyzer = ImageAnalyzer::new(0.001, 10); // min_region_size=0.1%, max_regions=10
        match analyzer.analyze_image(image_path) {
            Ok(result) => {
                let description = analyzer.generate_description(&result);
                info!("Segmentation found {} regions", result.regions.len());
                Some(description)
            }
            Err(e) => {
                info!("Segmentation failed: {}, continuing without it", e);
                None
            }
        }
    } else {
        None
    };

    // Load prompt
    let mut prompt_general_raw = load_config(&config.prompt)?;
    if config.draws_in_colour() {
        prompt_general_raw = for_colour_display(&prompt_general_raw);
    }
    let prompt_general_json = serde_json::from_str::<serde_json::Value>(prompt_general_raw.as_str())?;
    let mut prompt = prompt_general_json["prompt"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("Prompt file '{}' missing required 'prompt' field", config.prompt))?
        .to_string();
    let prompt_base_len = prompt.len();

    // Add segmentation to prompt if available
    if let Some(seg_desc) = segmentation_description {
        prompt.push_str("\n\nImage Analysis:\n");
        prompt.push_str(&seg_desc);
    }

    // What was written before in this notebook, or on this page
    let scope = crate::memory::MemoryScope::from_name(&config.memory);
    let mut sheet_image: Option<String> = None;
    let place = if config.is_test_mode() || scope == crate::memory::MemoryScope::Off {
        None
    } else {
        match crate::memory::open_place(std::path::Path::new(crate::memory::XOCHITL_DIR)) {
            Ok(place) => Some(place),
            Err(e) => {
                info!("Not using memory: cannot tell which notebook is open: {}", e);
                None
            }
        }
    };
    // No game's creatures until the open one's are known
    crate::rolls::set_creatures(&[]);
    if let Some(place) = &place {
        let store = crate::memory::MemoryStore::new(&config.memory_dir);
        let memories = store.recall(place, scope, config.memory_entries as usize);
        info!(
            "On page {} of \"{}\"; reminding the model of {} earlier notes",
            place.page_number,
            place.notebook_name,
            memories.len()
        );
        if let Some(campaign) = &place.campaign {
            let documents = crate::memory::campaign_documents(std::path::Path::new(crate::memory::XOCHITL_DIR), campaign);
            info!("In the campaign \"{}\" ({}): {} documents", campaign.name, campaign.path, documents.len());
            prompt.push_str(&format!(
                "\n\nCAMPAIGN - this notebook, \"{}\", is part of the campaign in the folder \"{}\" ({}). Everything in that folder is one game: the story so far (MEMORY), the CHARACTERS, the character sheet, maps and portraits are shared by all its notebooks, wherever they were written. The documents in it: {}.",
                place.notebook_name,
                campaign.name,
                campaign.path,
                documents.iter().map(|name| format!("\"{name}\"")).collect::<Vec<_>>().join(", ")
            ));
        }
        prompt.push_str(&crate::memory::memories_for_prompt(place, scope, &memories));

        // Characters made in this notebook (or campaign), and its character sheet page, from any page
        let characters = store.characters(place);
        if !characters.is_empty() {
            info!("Reminding the model of {} character(s)", characters.len());
            prompt.push_str(&crate::memory::characters_for_prompt(place, &characters));
        }
        let clock = store.clock(&place.owner);
        let calendar = store.calendar(&place.owner);
        prompt.push_str(&format!(
            "\n\nGAME TIME - it is {} in the game world; {} Time moves on only when you say so (update_character's rests, or pass_time).",
            clock.text(),
            calendar.for_prompt(&clock)
        ));
        if config.prompt.contains("notebook_dm") {
            prompt.push_str(&format!("\n\nTOWNS AND TRAVEL - {}", store.travel(&place.owner).for_prompt()));
            prompt.push_str(&format!("\n\nMONSTERS - the rules' statistics for common creatures (use them; for a creature of the story that is in neither these nor CREATURES, make its statistics first with make_creature):\n{}", crate::rolls::monsters_for_prompt()));
        }
        // The game's own creatures: shown, and used for rolls by name
        let creatures = store.creatures(&place.owner);
        crate::rolls::set_creatures(&creatures);
        if !creatures.is_empty() {
            info!("Reminding the model of {} creature(s) made for this game", creatures.len());
            let fights = store.fight(&place.owner);
            let lines: Vec<String> = creatures.iter().map(|creature| {
                let also = if creature.aliases.is_empty() { String::new() } else { format!(" (also called {})", creature.aliases.join(", ")) };
                let beaten = fights.beaten(&creature.name).map(|won| format!(" - BEATEN on day {}: it is dead or defeated, not to be fought again", won.day)).unwrap_or_default();
                format!("- {}{also}{beaten}", crate::rolls::monster_line(creature))
            }).collect();
            prompt.push_str(&format!("\n\nCREATURES - made for this game's story; roll_dice uses their statistics by name, as for MONSTERS:\n{}", lines.join("\n")));
        }
        // The fight going on, and the conditions on the characters
        let fight = store.fight(&place.owner);
        if !fight.won.is_empty() {
            prompt.push_str(&format!(
                "\n\nFIGHTS WON - these fights happened and are over (their experience was given for you; the latest last):\n{}",
                fight.won_for_prompt()
            ));
        }
        if fight.is_on() {
            info!("Reminding the model of the fight: {} in it", fight.combatants.len());
            prompt.push_str(&format!("\n\nFIGHT - going on now; the enemies' hit points and conditions as they are (kept for you):\n{}", fight.for_prompt()));
        }
        let afflicted: Vec<String> = store
            .all_characters(&place.owner)
            .into_iter()
            .filter_map(|character| serde_json::from_value::<crate::tabletop::Character>(character).ok())
            .filter(|character| !character.state.conditions.is_empty() || character.state.exhaustion > 0)
            .map(|character| {
                let mut on = character.state.conditions.clone();
                if character.state.exhaustion > 0 {
                    on.push(format!("exhaustion {}", character.state.exhaustion));
                }
                format!("{}: {}", character.request.name, on.join(", "))
            })
            .collect();
        if !afflicted.is_empty() {
            prompt.push_str(&format!("\n\nCONDITIONS on the characters now (take them off with fight when they end): {}", afflicted.join("; ")));
        }
        let house_rules = store.house_rules(&place.owner).for_prompt();
        if !house_rules.is_empty() {
            prompt.push_str(&format!("\n\nHOUSE RULES - {house_rules}"));
        }
        let standing = store.standing(&place.owner);
        prompt.push_str(&format!("\n\nSTANDING - how the world regards the party, and the people they have met (attitude 0-100):\n{}", standing.for_prompt(clock.day)));
        let bank = store.bank(&place.owner).for_prompt();
        if !bank.is_empty() {
            prompt.push_str(&format!("\n\nMONEY AND PROPERTY - banks, loans and what the party owns:\n{bank}"));
        }
        let shops = store.shops_today(&place.owner);
        if !shops.is_empty() {
            info!("Reminding the model of {} shop(s)", shops.len());
            prompt.push_str("\n\nSHOPS - the shops and traders met so far, how they stand with the party, and their stock at today's prices (sales included):\n");
            for shop in &shops {
                prompt.push_str(&format!("- {}\n", shop.for_prompt()));
            }
        }
        // On the character sheet's own page: the sheet as it is now, sharp, to read its numbers
        let on_sheet_page = std::fs::read_to_string(store.sheet_info_path(&place.owner))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .is_some_and(|info| info["page_id"].as_str() == Some(place.page_id.as_str()));
        let sharp_here = (on_sheet_page && !config.is_test_mode() && config.input_png.is_none())
            .then(|| {
                let mut screenshot = Screenshot::new().ok()?;
                screenshot.take_screenshot().ok()?;
                crate::official_sheet::sharp_sheet(&screenshot, 1600)
            })
            .flatten();
        if let Some(png) = sharp_here {
            info!("On the character sheet's page: showing the model the sheet sharp");
            sheet_image = Some(BASE64_STANDARD.encode(png));
            prompt.push_str("\n\nCHARACTER SHEET - this page is the character sheet; the second image is it again, just the sheet, at the screen's full sharpness. Read the numbers and words in its boxes from that image (the first is too small to read them surely). Never write about the second image as a page.");
        } else if let Ok(png) = std::fs::read(store.sheet_path(&place.owner)) {
            info!("Showing the model this notebook's character sheet page too");
            sheet_image = Some(BASE64_STANDARD.encode(png));
            prompt.push_str("\n\nCHARACTER SHEET - the second image is the writer's character sheet, saved from a page of this notebook or campaign (perhaps not this page). It is not the page you are working on: never write about it or mark it; use it for their character's stats, modifiers, hit points, armour class and gear.");
        }
    }
    crate::memory::set_current_place(place);

    // What the illustrator is told too: memory, characters
    let shared_context = prompt[prompt_base_len..].to_string();
    prompt.push_str(&crate::marking::rows_for_prompt(rows_numbered));

    // Circles and underlines drawn since the last reply: what the writer wants looked at
    let marks = crate::marks::take_recent();
    if !marks.is_empty() {
        info!("Telling the model of {} circle(s) or underline(s) drawn since the last reply", marks.len());
        prompt.push_str(&crate::marks::for_prompt(&marks));
    }

    // Asked for by a button: what for
    let button_note = REQUEST_NOTE.lock().unwrap().take();
    if let Some(note) = &button_note {
        prompt.push_str(note);
    }

    // Asked for outright: something should be written
    if summoned && button_note.is_none() {
        prompt.push_str(
            "\n\nSUMMONED - the writer asked you for a reply now. Do not stay quiet: respond to what was just marked, if anything was, or else to the newest writing, in whatever way helps most - answer it, correct it, explain it, mark it, or write a table. If what they ask for looks done already, they are asking again because it did not come out right (parts of it may be missing, or not where they belong): do it again, in full.",
        );
    }

    // Prepare engine
    let mut engine_guard = engine.lock().await;
    engine_guard.clear_content();
    engine_guard.add_image_content(&base64_image);
    engine_guard.add_text_content(&prompt);
    if let Some(sheet) = &sheet_image {
        engine_guard.add_image_content(sheet);
    }

    // Create status callback that wraps model execution status in LlmState
    let progress_tx_clone = progress_tx.clone();
    let status_callback = Some(Box::new(move |status: ModelExecutionStatus| {
        let _ = progress_tx_clone.send(ProgressState::LlmState(status));
    }) as Box<dyn FnMut(ModelExecutionStatus) + Send>);

    // Execute LLM with proper error handling: offering the prompt's own tools, not the illustrator's
    let drawing_note = DRAWING_NOTE.lock().unwrap().take();
    engine_guard.offer_only(crate::embedded_assets::prompt_tools(&prompt_general_raw).ok());
    STAYED_QUIET.store(false, std::sync::atomic::Ordering::SeqCst);
    take_dice_rolled();
    take_notes_about();
    take_notes_text();
    take_out_of_character();
    take_looked_up();
    CHARACTER_ROLLS.lock().unwrap().clear();
    let mut execution_result = if drawing_note.is_some() {
        info!("Processing task: asked for a drawing; leaving it to the illustrator");
        Ok(())
    } else {
        info!("Processing task: calling LLM");
        engine_guard.execute(&cancellation, status_callback).await
    };

    // Out of character, in brackets: answered on its own, with the game master's
    // out-of-character prompt; then the story, from the rest, with the usual prompt
    let split = take_out_of_character();
    if let (Some(asked), true, false) = (&split, execution_result.is_ok(), cancellation.should_cancel_main()) {
        let where_it_is = match (asked.row, asked.near_y) {
            (Some(row), _) => format!(" (row {row})"),
            (None, Some(y)) => format!(" (near y={y})"),
            _ => String::new(),
        };
        let ooc_prompt = prompt_general_json["out_of_character"].as_str().unwrap_or(OUT_OF_CHARACTER_PROMPT);
        let without_split: Option<Vec<String>> = crate::embedded_assets::prompt_tools(&prompt_general_raw).ok().map(|tools| tools.into_iter().filter(|tool| tool != "out_of_character").collect());
        info!("Processing task: out of character (\"{}\"): answering it on its own", asked.question);
        take_notes_about();
        take_notes_text();
        STAYED_QUIET.store(false, std::sync::atomic::Ordering::SeqCst);
        engine_guard.offer_only(without_split.clone());
        engine_guard.clear_content();
        engine_guard.add_image_content(&base64_image);
        engine_guard.add_text_content(&format!("{prompt}\n\n{ooc_prompt}\n\nWHAT THEY ASKED, in brackets{where_it_is}: \"{}\"", asked.question));
        if let Some(sheet) = &sheet_image {
            engine_guard.add_image_content(sheet);
        }
        let progress_tx_clone = progress_tx.clone();
        let status_callback = Some(Box::new(move |status: ModelExecutionStatus| {
            let _ = progress_tx_clone.send(ProgressState::LlmState(status));
        }) as Box<dyn FnMut(ModelExecutionStatus) + Send>);
        execution_result = engine_guard.execute(&cancellation, status_callback).await;
        let answered = take_notes_text().join(" ");
        take_notes_about();
        STAYED_QUIET.store(false, std::sync::atomic::Ordering::SeqCst);
        if execution_result.is_ok() && !cancellation.should_cancel_main() {
            info!("Processing task: and now the story, with the usual prompt");
            let answer = if answered.trim().is_empty() { String::new() } else { format!(" (you wrote: \"{}\")", answered.trim()) };
            let story = if asked.story.trim().is_empty() { "nothing more".to_string() } else { format!("\"{}\"", asked.story.trim()) };
            engine_guard.clear_content();
            engine_guard.add_image_content(&base64_image);
            engine_guard.add_text_content(&format!(
                "{prompt}\n\nTHE STORY NOW - the player's newest writing{where_it_is} had a part in brackets, out of character (\"{}\"), answered already{answer}: do not answer it again. Now play the story, from what they wrote outside the brackets: {story}. Do as STORY, DICE, SHOP and the rest say, taking the out-of-character answer into account: a correction changes what their character did, a skip in time has happened. If there is no story to carry on (only a question was asked), call stay_quiet.",
                asked.question
            ));
            if let Some(sheet) = &sheet_image {
                engine_guard.add_image_content(sheet);
            }
            let progress_tx_clone = progress_tx.clone();
            let status_callback = Some(Box::new(move |status: ModelExecutionStatus| {
                let _ = progress_tx_clone.send(ProgressState::LlmState(status));
            }) as Box<dyn FnMut(ModelExecutionStatus) + Send>);
            execution_result = engine_guard.execute(&cancellation, status_callback).await;
        }
        engine_guard.offer_only(crate::embedded_assets::prompt_tools(&prompt_general_raw).ok());
    }

    // Once more, if need be: after dice were rolled, to say what they mean; or, asked for a
    // reply, if the model stayed quiet all the same
    let rolled = take_dice_rolled();
    let stayed_quiet = STAYED_QUIET.swap(false, std::sync::atomic::Ordering::SeqCst);
    // In a game: the player did something chance decides (an attack, sneaking), and the reply
    // rolled nothing for it, so what happened is still untold
    let notes_about = take_notes_about();
    let playing = config.prompt.contains("notebook_dm");
    let unrolled_action = if playing && rolled.is_empty() && !stayed_quiet {
        notes_about.iter().find(|about| crate::rolls::acts_with_chance(about)).cloned()
    } else {
        None
    };
    // An out-of-character question with the story going on, answered in one note: the story
    // part (or the question) left out
    let half_answered = if playing && split.is_none() && rolled.is_empty() && !stayed_quiet && unrolled_action.is_none() && notes_about.len() == 1 {
        notes_about.first().filter(|about| crate::rolls::asks_and_plays(about)).cloned()
    } else {
        None
    };
    // An out-of-character correction of what the player wrote before ("I meant Black Smiths"),
    // answered only with an "OOC:" note: the story, as corrected, still untold
    let only_noted = if playing && split.is_none() && rolled.is_empty() && !stayed_quiet && unrolled_action.is_none() && half_answered.is_none() && notes_about.len() == 1 {
        let written = take_notes_text();
        notes_about.first().filter(|about| crate::rolls::corrects_itself(about) && written.iter().all(|text| text.trim_start().to_lowercase().starts_with("ooc"))).cloned()
    } else {
        take_notes_text();
        None
    };
    let looked = take_looked_up();
    let looked_note = if looked.is_empty() {
        String::new()
    } else {
        format!("\n\nRULES LOOKED UP - as the rules have them (keep to them exactly):\n{}", looked.join("\n\n"))
    };
    let follow_up = if !rolled.is_empty() {
        info!("Processing task: dice were rolled; asking the model what happens");
        Some(format!("{looked_note}{}", dice_rolled_note(&rolled)))
    } else if !looked.is_empty() {
        info!("Processing task: rules were looked up; asking the model again, with them");
        Some(format!("{looked_note}\n\nNow, with these rules, do what the writer asked: roll what chance decides with roll_dice, write your answer with write_note, change characters with update_character. Do not look them up again."))
    } else if summoned && stayed_quiet && button_note.is_none() && split.is_none() {
        info!("Processing task: the model stayed quiet when asked for a reply; asking again");
        Some("\n\nYOU STAYED QUIET, but the writer asked you for a reply. You must not stay quiet this time. Whatever they last asked for, do it now, in full, even if you think you did it before: they would not ask again if it had come out right.".to_string())
    } else if let Some(writing) = half_answered {
        let (question, story) = crate::rolls::out_of_character(&writing);
        info!("Processing task: an out-of-character question and the story, answered in one note; asking for the other");
        Some(format!(
            "\n\nANSWER BOTH - the player wrote an out-of-character question (\"{question}\") and, outside it, what their character does (\"{story}\"), and your reply was one note. What you wrote is on the page already: do not write it again. If it answered the question, now carry on the story from \"{story}\" with write_note (rolling with roll_dice if chance decides it); if it told the story, now answer the question in a short write_note beginning \"OOC:\". If you truly did both already, call stay_quiet."
        ))
    } else if let Some(writing) = only_noted {
        info!("Processing task: an out-of-character correction was only noted; asking the model to carry on the story");
        Some(format!(
            "\n\nCARRY ON - the player corrected what they wrote before (\"{writing}\"), and your reply only said so: the story, as corrected, is still untold. What you wrote is on the page already: do not write it again. Carry on the story now as if they had written it that way, with write_note: what happens as their character does what they meant (they reach the right place; at a shop or trader, call show_shop too). If you truly did so already (a shop was shown), call stay_quiet."
        ))
    } else if let Some(action) = unrolled_action {
        info!("Processing task: the player acted, and nothing was rolled; asking the model to roll for it");
        Some(format!(
            "\n\nNOT ROLLED YET - the player wrote \"{action}\": in the game they did something chance decides, and your reply rolled nothing for it, so what happened is still untold. What you wrote is on the page already: do not write it again. Roll for it now with roll_dice (you roll every die, the player's too; an attack rolls its damage with it), and you will be told the results, to say what happens. If their character is at 0 hit points (UNCONSCIOUS in CHARACTERS) they cannot do it: roll their death saving throw instead (kind death_save). If it truly needs no roll, call stay_quiet."
        ))
    } else {
        None
    };
    let mut quiet_in_the_end = stayed_quiet;
    'follow: {
    if let (Some(follow_up), true, false) = (follow_up, execution_result.is_ok(), cancellation.should_cancel_main()) {
        engine_guard.clear_content();
        engine_guard.add_image_content(&base64_image);
        engine_guard.add_text_content(&format!("{prompt}{follow_up}"));
        if let Some(sheet) = &sheet_image {
            engine_guard.add_image_content(sheet);
        }
        let progress_tx_clone = progress_tx.clone();
        let status_callback = Some(Box::new(move |status: ModelExecutionStatus| {
            let _ = progress_tx_clone.send(ProgressState::LlmState(status));
        }) as Box<dyn FnMut(ModelExecutionStatus) + Send>);
        execution_result = engine_guard.execute(&cancellation, status_callback).await;
        quiet_in_the_end = STAYED_QUIET.swap(false, std::sync::atomic::Ordering::SeqCst);
        // Dice rolled in the follow-up (the enemies' turn, damage): what they mean, once or twice
        // more; after that they are only written down
        // Dice rolled in that follow-up (the enemies' answer): said once more, with no more dice
        // this turn, so that the fight goes a step at a time and is always told
        {
            let newer = take_dice_rolled();
            if newer.is_empty() || execution_result.is_err() || cancellation.should_cancel_main() {
                break 'follow;
            }
            // Every roll of this turn, the first ones too, so that all of it is told as it went
            let rolled: Vec<String> = rolled.iter().map(|line| format!("(first) {line}")).chain(newer.iter().map(|line| format!("(then) {line}"))).collect();
            info!("Processing task: more dice were rolled; asking the model what happens, with no more rolls");
            let last = "\n\nNo more rolls this turn (you cannot roll now): say what happened in this exchange - every roll above, first ones first, exactly as the results say (a MISS is a miss, whatever happened in earlier turns) - with write_note (or update_character for the damage the character took in THESE rolls only), and ask the player what they do next. Nothing that was not rolled has happened: an enemy whose attack was not rolled has not hit; say it is about to strike.";
            let tools: Option<Vec<String>> = crate::embedded_assets::prompt_tools(&prompt_general_raw).ok().map(|tools| tools.into_iter().filter(|tool| tool != "roll_dice").collect());
            engine_guard.offer_only(tools);
            engine_guard.clear_content();
            let (image, _) = look_at_page(&config, false)?;
            engine_guard.add_image_content(&image);
            engine_guard.add_text_content(&format!("{prompt}{}{last}", dice_rolled_note(&rolled)));
            if let Some(sheet) = &sheet_image {
                engine_guard.add_image_content(sheet);
            }
            let progress_tx_clone = progress_tx.clone();
            let status_callback = Some(Box::new(move |status: ModelExecutionStatus| {
                let _ = progress_tx_clone.send(ProgressState::LlmState(status));
            }) as Box<dyn FnMut(ModelExecutionStatus) + Send>);
            execution_result = engine_guard.execute(&cancellation, status_callback).await;
            quiet_in_the_end = STAYED_QUIET.swap(false, std::sync::atomic::Ordering::SeqCst);
            engine_guard.offer_only(crate::embedded_assets::prompt_tools(&prompt_general_raw).ok());
        }
        take_dice_rolled();
    }
    }

    // The illustrator's turn, in a game: a fresh look at the page, the reply on it now, to draw a
    // map or a portrait on the next page if one would help
    let illustrator = crate::embedded_assets::illustrator_prompt(&config.prompt);
    if let (Some(illustrator), true, false) = (illustrator, execution_result.is_ok(), cancellation.should_cancel_main()) {
        if drawing_note.is_none() && !config.draw_maps {
            info!("Processing task: drawing maps and portraits is turned off");
        } else if drawing_note.is_some() || !quiet_in_the_end {
            if let Err(e) = illustrate(&config, &illustrator, &shared_context, drawing_note.as_deref(), &mut **engine_guard, &cancellation, &progress_tx).await {
                info!("Processing task: the illustrator could not draw: {}", e);
            }
        } else {
            info!("Processing task: nothing was written, so nothing for the illustrator");
        }
    }
    engine_guard.offer_only(None);

    // Write model output if configured
    if let Some(model_output_file) = &config.model_output_file {
        info!("Would write model output to {}", model_output_file);
        // Note: The actual model output would need to be captured from the engine
        // This is a placeholder - the LLMEngine trait would need to expose the raw response
    }

    // Handle execution result
    match execution_result {
        Ok(_) => {
            let _ = progress_tx.send(ProgressState::Done);
            info!("Processing task: completed successfully");
            Ok(())
        }
        Err(e) => {
            let error_msg = e.to_string();
            info!("Processing task: LLM error: {}", error_msg);

            // Only send error state if not already cancelled
            if !error_msg.contains("cancelled") && !error_msg.contains("canceled") {
                let _ = progress_tx.send(ProgressState::LlmState(ModelExecutionStatus::Error(error_msg.clone())));
                // Keep error visible for a moment
                sleep(Duration::from_secs(2)).await;
            }

            // Return to idle state
            let _ = progress_tx.send(ProgressState::Idle);
            Err(e)
        }
    }
}
