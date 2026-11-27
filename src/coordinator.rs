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

fn take_dice_rolled() -> Vec<String> {
    std::mem::take(&mut *DICE_ROLLED.lock().unwrap())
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
        prompt.push_str(&crate::memory::pictures_for_prompt(&pictures));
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
    if let Some(place) = &place {
        let store = crate::memory::MemoryStore::new(&config.memory_dir);
        let memories = store.recall(place, scope, config.memory_entries as usize);
        info!(
            "On page {} of \"{}\"; reminding the model of {} earlier notes",
            place.page_number,
            place.notebook_name,
            memories.len()
        );
        prompt.push_str(&crate::memory::memories_for_prompt(place, scope, &memories));

        // Characters made in this notebook, and its character sheet page, from any page; in a
        // game (D&D mode), those of every notebook, and the last sheet kept from any
        let playing = config.prompt.contains("notebook_dm");
        let mut characters = store.characters(place);
        if playing {
            for kept in store.every_character() {
                if let Ok(character) = serde_json::from_value::<crate::tabletop::Character>(kept) {
                    if !characters.iter().any(|known| known.about.eq_ignore_ascii_case(&character.request.name)) {
                        characters.push(crate::memory::Memory {
                            at: 0,
                            page_id: String::new(),
                            page_number: 0,
                            kind: crate::memory::CHARACTER.to_string(),
                            about: character.request.name.clone(),
                            wrote: character.summary(),
                        });
                    }
                }
            }
        }
        if !characters.is_empty() {
            info!("Reminding the model of {} character(s)", characters.len());
            prompt.push_str(&crate::memory::characters_for_prompt(&characters));
        }
        let own_sheet = store.sheet_path(&place.notebook_id);
        let sheet = if own_sheet.exists() || !playing { own_sheet } else { store.latest_sheet_path() };
        if let Ok(png) = std::fs::read(&sheet) {
            info!("Showing the model this notebook's character sheet page too");
            sheet_image = Some(BASE64_STANDARD.encode(png));
            prompt.push_str("\n\nCHARACTER SHEET - the second image is the writer's character sheet, saved from a page of this notebook or another (perhaps not this page). It is not the page you are working on: never write about it or mark it; use it for their character's stats, modifiers, hit points, armour class and gear.");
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
    let mut execution_result = if drawing_note.is_some() {
        info!("Processing task: asked for a drawing; leaving it to the illustrator");
        Ok(())
    } else {
        info!("Processing task: calling LLM");
        engine_guard.execute(&cancellation, status_callback).await
    };

    // Once more, if need be: after dice were rolled, to say what they mean; or, asked for a
    // reply, if the model stayed quiet all the same
    let rolled = take_dice_rolled();
    let stayed_quiet = STAYED_QUIET.swap(false, std::sync::atomic::Ordering::SeqCst);
    let follow_up = if !rolled.is_empty() {
        info!("Processing task: dice were rolled; asking the model what happens");
        Some(format!(
            "\n\nDICE ROLLED - these were just rolled for real and are written on the page already: {}. Do not roll them again. Now, as the game master, say briefly what happens because of them (with write_note), or call stay_quiet if the writer only wanted the numbers.",
            rolled.join("; ")
        ))
    } else if summoned && stayed_quiet && button_note.is_none() {
        info!("Processing task: the model stayed quiet when asked for a reply; asking again");
        Some("\n\nYOU STAYED QUIET, but the writer asked you for a reply. You must not stay quiet this time. Whatever they last asked for, do it now, in full, even if you think you did it before: they would not ask again if it had come out right.".to_string())
    } else {
        None
    };
    let mut quiet_in_the_end = stayed_quiet;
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
        // Dice rolled again in the follow-up are only written down
        take_dice_rolled();
        quiet_in_the_end = STAYED_QUIET.swap(false, std::sync::atomic::Ordering::SeqCst);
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
