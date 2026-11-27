use anyhow::Result;
use clap::Parser;
use dotenv::dotenv;
use log::info;
use serde::Serialize;
use std::sync::{Arc, Mutex};
use tokio::sync::{Mutex as TokioMutex, RwLock as TokioRwLock};

use std::time::Duration;
use tokio::time::sleep;

use ghostwriter::{
    cancellation::GhostwriterCancellation,
    config::Config,
    coordinator::{self, CoordinatorChannels, ProgressState},
    device::{DeviceModel, FullSpeed, VIRTUAL_HEIGHT, VIRTUAL_WIDTH},
    embedded_assets::{for_colour_display, load_config},
    keyboard::Keyboard,
    llm_engine::{anthropic::Anthropic, google::Google, openai::OpenAI, LLMEngine},
    partial::{drawable_so_far, string_property_so_far},
    pen::{Drawing, DrawingPen, Pen},
    pen_pause::{pen_pause_task, PenActivity},
    screenshot::Screenshot,
    simulation::SimulationConfig,
    status::GhostwriterStatus,
    stroke_plan::{DrawingInParts, Ink},
    touch::{PenRestore, PenSetup, Touch, TriggerCorner},
    util::{setup_uinput, svg_to_bitmap, write_bitmap_to_file, OptionMap},
    web_server::start_web_server,
};

/// Command-line arguments.
///
/// These are layered on top of defaults, ~/.ghostwriter.toml, and GHOSTWRITER_*
/// environment variables (see `Config::load`). Only flags actually passed on the
/// command line should override those, so unset options and `false` switches are
/// skipped during serialization; defaults live in `Config::default()`.
#[derive(Parser, Serialize)]
#[command(author, version)]
#[command(about = "Vision-LLM Agent for the reMarkable")]
#[command(
    long_about = "Ghostwriter is an exploration of how to interact with vision-LLM through the handwritten medium of the reMarkable. It is a pluggable system; you can provide a custom prompt and custom 'tools' that the agent can use."
)]
#[command(after_help = "See https://github.com/awwaiid/ghostwriter for updates!")]
pub struct Args {
    /// Sets the engine to use (openai, anthropic, google);
    /// Sometimes we can guess the engine from the model name
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    engine: Option<String>,

    /// Sets the base URL for the engine API;
    /// Or use environment variable OPENAI_BASE_URL, ANTHROPIC_BASE_URL or GOOGLE_BASE_URL
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    engine_base_url: Option<String>,

    /// Sets the API key for the engine;
    /// Or use environment variable OPENAI_API_KEY, ANTHROPIC_API_KEY or GOOGLE_API_KEY
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    engine_api_key: Option<String>,

    /// Sets the model to use (default: claude-sonnet-4-6)
    #[arg(long, short)]
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,

    /// Sets the prompt to use (default: general.json)
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt: Option<String>,

    /// Do not actually submit to the model, for testing
    #[arg(short, long)]
    #[serde(skip_serializing_if = "is_false")]
    no_submit: bool,

    /// Skip running draw_text or draw_svg, for testing
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    no_draw: bool,

    /// Disable SVG drawing tool
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    no_svg: bool,

    /// Disable keyboard
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    no_keyboard: bool,

    /// Disable keyboard progress
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    no_draw_progress: bool,

    /// Sets the pen to draw with: fineliner (the second pen in the palette, thin)
    /// or ballpoint (the first pen, medium) (default: fineliner)
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pen: Option<String>,

    /// Draw with whichever pen is selected, without opening the palette to select
    /// and set up the one named by --pen. It should be that pen: if its first
    /// stroke does not look like it, the pen is selected after all
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    no_select_pen: bool,

    /// Write notes (write_note) with whatever pen is selected, as it is, never opening the
    /// palette to choose or set up a pen. Nothing is written while the palette shows the
    /// eraser, selection or text tool selected
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    keep_pen: bool,

    /// Do not tell the model that it can draw in colour (reMarkable Paper Pro)
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    no_color: bool,

    /// Take the model's response as it is written, and start drawing an SVG
    /// while the rest of it is still arriving (Anthropic models, reMarkable Paper Pro)
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    stream: bool,

    /// Input PNG file for testing
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    input_png: Option<String>,

    /// Output file for testing
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    output_file: Option<String>,

    /// Output file for model parameters
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    model_output_file: Option<String>,

    /// Save screenshot filename
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    save_screenshot: Option<String>,

    /// Save bitmap filename
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    save_bitmap: Option<String>,

    /// Disable looping
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    no_loop: bool,

    /// Disable waiting for trigger
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    no_trigger: bool,

    /// Apply segmentation
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    apply_segmentation: bool,

    /// Enable web search (for Anthropic models)
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    web_search: bool,

    /// Enable model thinking (for Anthropic models)
    #[arg(long)]
    #[serde(skip_serializing_if = "is_false")]
    thinking: bool,

    /// Set the thinking token budget (for Anthropic models; default: 5000)
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking_tokens: Option<u32>,

    /// For OpenAI-compatible engines, the reasoning_effort to ask for; "none" turns a
    /// model's thinking off, which makes a local model in LM Studio answer much sooner
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<String>,

    /// Set the log level (default: info). Try 'debug' or 'trace'
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    log_level: Option<String>,

    /// Sets which corner the touch trigger listens to (default: UR).
    /// Options: UR, UL, LR, LL, upper-right, upper-left, lower-right, lower-left
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    trigger_corner: Option<String>,

    /// Also trigger by itself when the pen has been lifted for this many seconds after
    /// writing, as well as on a touch in the trigger corner
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    trigger_on_pause: Option<u32>,

    /// Save current configuration to ~/.ghostwriter.toml and exit
    #[arg(long)]
    #[serde(skip)]
    save_config: bool,

    /// Start web server for configuration UI
    #[arg(long)]
    #[serde(skip)]
    web_server: bool,

    /// Port for web server (default: 8080)
    #[arg(long, default_value = "8080")]
    #[serde(skip)]
    web_port: u16,

    /// Enable test/simulation mode for specific device (rm2, rmpp, rmpure, move)
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    test_mode: Option<String>,

    /// File containing scripted touch events for simulation (JSON format)
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    test_touch_events_file: Option<String>,

    /// Directory containing test screenshots to cycle through
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    test_screenshot_dir: Option<String>,

    /// Auto-trigger delay in seconds for automated testing
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    test_auto_trigger_delay: Option<u32>,

    /// File to log simulated interactions to
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    test_interaction_log: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();

    let args = Args::parse();

    // Load config before starting the logger so log_level can come from the
    // config file or environment, not just the CLI
    let config = Config::load(&args)?;

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(config.log_level.as_str()))
        .format_timestamp_millis()
        .init();

    // Handle --save-config option (before touching any devices)
    if args.save_config {
        config.save()?;
        println!("Configuration saved to {:?}", Config::config_path()?);
        return Ok(());
    }

    setup_uinput()?;
    FullSpeed::release_any_left_held();

    ghostwriter(&args, config).await
}

macro_rules! shared {
    ($x:expr) => {
        Arc::new(Mutex::new($x))
    };
}

macro_rules! lock {
    ($x:expr) => {
        $x.lock().unwrap()
    };
}

fn draw_text(text: &str, keyboard: &mut Keyboard) -> Result<()> {
    info!("Drawing text to the screen.");
    keyboard.progress_end()?;
    keyboard.key_cmd_body()?;
    keyboard.string_to_keypresses(text)?;
    Ok(())
}

/// Text typed a piece at a time, while the model is still writing it.
struct LiveTyping {
    keyboard: Arc<Mutex<Keyboard>>,
    /// How many characters of the text have been typed
    typed: usize,
}

impl LiveTyping {
    /// More of the draw_text tool's arguments have arrived: type what is new of its text.
    fn arguments_so_far(&mut self, arguments: &str) {
        if let Some(text) = string_property_so_far(arguments, "text") {
            if let Err(e) = self.type_up_to(&text) {
                log::error!("Failed to type text: {}", e);
            }
        }
    }

    /// Type whatever of `text` has not been typed yet.
    fn type_up_to(&mut self, text: &str) -> Result<()> {
        let new: String = text.chars().skip(self.typed).collect();
        if new.is_empty() {
            return Ok(());
        }
        let mut keyboard = lock!(self.keyboard);
        if self.typed == 0 {
            info!("Typing text as it arrives.");
            keyboard.progress_end()?;
            keyboard.key_cmd_body()?;
        }
        self.typed += new.chars().count();
        keyboard.string_to_keypresses(&new)
    }

    /// All of the text has arrived: type the last of it, and be ready for the next.
    fn finish(&mut self, text: &str) -> Result<()> {
        let typed = self.type_up_to(text);
        self.typed = 0;
        typed
    }
}

/// How the draw_svg tool goes about drawing.
#[derive(Clone)]
struct SvgDrawing {
    /// Save what is drawn as a bitmap in this file
    save_bitmap: Option<String>,
    /// Draw nothing
    no_draw: bool,
    /// There is no tablet: devices are simulated
    test_mode: bool,
    /// The pen to draw with
    pen: DrawingPen,
    /// Whether to select that pen first, or trust that it is selected already
    select_pen: bool,
}

/// Select a pen in the palette. Uses a fresh Touch instance to avoid deadlock with
/// trigger_task, which holds the shared touch RwLock indefinitely while waiting for
/// the user's trigger.
fn select_pen(setup: PenSetup) -> Result<PenRestore> {
    tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(async { Touch::new(false, TriggerCorner::UpperRight)?.select_pen(setup).await }))
}

/// Change the colour of the pen that `select_pen` selected to the colour in `setup`.
fn change_pen_colour(setup: PenSetup, restore: &mut PenRestore) -> Result<()> {
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async {
            Touch::new(false, TriggerCorner::UpperRight)?
                .change_pen_colour(setup, setup.colour, restore)
                .await
        })
    })
}

fn restore_pen(setup: PenSetup, restore: PenRestore) -> Result<()> {
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async { Touch::new(false, TriggerCorner::UpperRight)?.restore_pen(setup, restore).await })
    })
}

/// Draw an SVG on the page.
fn draw_svg(svg_data: &str, keyboard: &Mutex<Keyboard>, pen: &Mutex<Pen>, how: &SvgDrawing) -> Result<()> {
    info!("Drawing SVG to the screen.");
    lock!(keyboard).progress_end()?;
    let scale = 2u32;
    if let Some(save_bitmap) = &how.save_bitmap {
        let bitmap = svg_to_bitmap(svg_data, VIRTUAL_WIDTH * scale, VIRTUAL_HEIGHT * scale)?;
        write_bitmap_to_file(&bitmap, save_bitmap)?;
    }
    if how.no_draw {
        return Ok(());
    }
    if how.test_mode {
        return lock!(pen).draw_svg(svg_data, how.pen.model());
    }
    let device_model = lock!(pen).device_model();

    // Taking the selected pen to be the right one is quickest, if its first stroke bears that out
    let mut drawing = None;
    if !how.select_pen {
        let planned = Drawing::plan(svg_data, device_model, how.pen.model())?;
        if lock!(pen).draw(&planned, true)? {
            return Ok(());
        }
        info!("The selected pen does not draw like the {:?}, so selecting that", how.pen);
        drawing = Some(planned);
    }

    // Select the pen, remembering what to put back. Meanwhile, work out how to draw the SVG.
    let (selected, drawing) = std::thread::scope(|scope| {
        let planning = scope.spawn(|| match drawing {
            Some(planned) => Ok(planned),
            None => Drawing::plan(svg_data, device_model, how.pen.model()),
        });
        // The pen starts out black; if the drawing turns out to start in another ink, that is changed below
        let selected = select_pen(how.pen.setup(Ink::Black));
        (
            selected,
            planning.join().unwrap_or_else(|_| Err(anyhow::anyhow!("Planning the drawing failed"))),
        )
    });
    let mut restore = selected.unwrap_or_else(|e| {
        log::error!("Failed to select the pen: {}", e);
        PenRestore::NOTHING
    });

    let drawn = drawing.and_then(|drawing| match &drawing {
        // One ink at a time, changing the pen's colour in between
        Drawing::Strokes { layers, pen: model } => {
            let mut colour = Ink::Black;
            for (ink, strokes) in layers {
                if *ink != colour {
                    change_pen_colour(how.pen.setup(*ink), &mut restore)?;
                    colour = *ink;
                }
                lock!(pen).draw_planned_strokes(strokes, model, false)?;
            }
            Ok(())
        }
        Drawing::Rows { .. } => lock!(pen).draw(&drawing, false).map(|_| ()),
    });

    if let Err(e) = restore_pen(how.pen.setup(Ink::Black), restore) {
        log::error!("Failed to put the pen back: {}", e);
    }
    drawn
}

/// A drawing made a part at a time, while the model is still writing its SVG.
///
/// Each time more of the SVG has arrived, whatever its complete elements add to what
/// has been drawn already is planned and drawn. The pen is selected before the first
/// part and put back after the last.
struct LiveDrawing {
    how: SvgDrawing,
    keyboard: Arc<Mutex<Keyboard>>,
    pen: Arc<Mutex<Pen>>,
    parts: DrawingInParts,
    /// Whether any part has been drawn
    begun: bool,
    /// Whether the pen has been selected, or the selected pen seen to be the right one
    pen_ready: bool,
    /// What to put back at the end, if the pen was selected through the palette
    restore: Option<PenRestore>,
    /// The ink the pen is set to, when it is this that sets it
    colour: Ink,
    /// How long the drawable part of the SVG was when it was last drawn
    drawn_up_to: usize,
    /// Set if a part could not be drawn, after which the rest waits for the whole SVG
    given_up: bool,
}

impl LiveDrawing {
    fn new(how: SvgDrawing, keyboard: Arc<Mutex<Keyboard>>, pen: Arc<Mutex<Pen>>) -> Self {
        let page_size = lock!(pen).device_model().page_size();
        Self {
            how,
            keyboard,
            pen,
            parts: DrawingInParts::new(page_size),
            begun: false,
            pen_ready: false,
            restore: None,
            colour: Ink::Black,
            drawn_up_to: 0,
            given_up: false,
        }
    }

    /// More of the draw_svg tool's arguments have arrived: draw what is newly complete in them.
    fn arguments_so_far(&mut self, arguments: &str) {
        if self.given_up {
            return;
        }
        let Some(drawable) = string_property_so_far(arguments, "svg").and_then(|svg| drawable_so_far(&svg)) else {
            return;
        };
        // Nothing new is complete, or what there is cannot be read as an SVG yet
        if drawable.len() <= self.drawn_up_to || ghostwriter::util::parse_svg(&drawable).is_err() {
            return;
        }
        self.drawn_up_to = drawable.len();
        if let Err(e) = self.draw_more(&drawable) {
            log::error!("Failed to draw part of the SVG: {}; leaving the rest until it has all arrived", e);
            self.given_up = true;
        }
    }

    /// Draw whatever `svg_data`, the SVG so far, adds to what has been drawn.
    fn draw_more(&mut self, svg_data: &str) -> Result<()> {
        let model = self.how.pen.model();
        if !self.begun {
            self.begun = true;
            lock!(self.keyboard).progress_end()?;
            if self.how.select_pen {
                self.select_pen();
            }
        }

        for (ink, strokes) in self.parts.plan_more(svg_data, &model)? {
            // Without the palette, the first stroke shows whether the selected pen is the right one
            if !self.pen_ready {
                self.pen_ready = true;
                if lock!(self.pen).draw_planned_strokes(&strokes, &model, true)? {
                    continue;
                }
                info!("The selected pen does not draw like the {:?}, so selecting that", self.how.pen);
                self.select_pen();
            }
            if let Some(restore) = self.restore.as_mut().filter(|_| ink != self.colour) {
                change_pen_colour(self.how.pen.setup(ink), restore)?;
                self.colour = ink;
            }
            lock!(self.pen).draw_planned_strokes(&strokes, &model, false)?;
        }
        Ok(())
    }

    fn select_pen(&mut self) {
        self.restore = Some(select_pen(self.how.pen.setup(Ink::Black)).unwrap_or_else(|e| {
            log::error!("Failed to select the pen: {}", e);
            PenRestore::NOTHING
        }));
        self.colour = Ink::Black;
        self.pen_ready = true;
    }

    /// The whole SVG has arrived: draw what is left of it, and put the pen back.
    fn finish(&mut self, svg_data: &str) -> Result<()> {
        if let Some(save_bitmap) = &self.how.save_bitmap {
            let bitmap = svg_to_bitmap(svg_data, VIRTUAL_WIDTH * 2, VIRTUAL_HEIGHT * 2)?;
            write_bitmap_to_file(&bitmap, save_bitmap)?;
        }
        let drawn = self.draw_more(svg_data);
        self.wind_up();
        drawn
    }

    /// Put the pen back, and be ready for the next drawing.
    fn wind_up(&mut self) {
        if let Some(restore) = self.restore.take() {
            if let Err(e) = restore_pen(self.how.pen.setup(Ink::Black), restore) {
                log::error!("Failed to put the pen back: {}", e);
            }
        }
        *self = Self::new(self.how.clone(), Arc::clone(&self.keyboard), Arc::clone(&self.pen));
    }
}

fn determine_engine_name(engine_arg: &Option<String>, model: &str) -> Result<String> {
    if let Some(engine) = engine_arg {
        return Ok(engine.clone());
    }

    if model.starts_with("gpt") {
        Ok("openai".to_string())
    } else if model.starts_with("claude") {
        Ok("anthropic".to_string())
    } else if model.starts_with("gemini") {
        Ok("google".to_string())
    } else {
        Err(anyhow::anyhow!(
            "Unable to guess engine from model name '{}'. Please specify --engine (openai, anthropic, or google)",
            model
        ))
    }
}

fn create_engine(engine_name: &str, engine_options: &OptionMap) -> Result<Box<dyn LLMEngine>> {
    match engine_name {
        "openai" => Ok(Box::new(OpenAI::new(engine_options)?)),
        "anthropic" => Ok(Box::new(Anthropic::new(engine_options)?)),
        "google" => Ok(Box::new(Google::new(engine_options)?)),
        _ => Err(anyhow::anyhow!(
            "Unknown engine '{}'. Supported engines: openai, anthropic, google",
            engine_name
        )),
    }
}

async fn ghostwriter(args: &Args, mut config: Config) -> Result<()> {
    // Parse test_mode device model if provided
    if let Some(device_str) = &config.test_mode {
        let device_model = DeviceModel::from_string(device_str)?;
        config.test_device_model = Some(device_model);
        info!("Test mode enabled for device: {}", device_model.name());
    }

    // Create shared state for live config updates
    let shared_config = Arc::new(TokioRwLock::new(config.clone()));
    let shared_status = Arc::new(TokioRwLock::new(GhostwriterStatus::default()));

    // Create Touch component for web API and main loop
    let trigger_corner = TriggerCorner::from_string(&config.trigger_corner)?;
    let shared_touch = if args.web_server || config.is_test_mode() {
        let touch = if config.is_test_mode() {
            let simulation_config = SimulationConfig::from_config(&config);
            Touch::new_simulated(simulation_config, trigger_corner)?
        } else {
            Touch::new(config.no_draw, trigger_corner)?
        };
        Some(Arc::new(TokioRwLock::new(touch)))
    } else {
        None
    };

    // Create cancellation holder to be updated on each restart
    // We use Arc<TokioRwLock> so web server can read current cancellation
    let shared_cancellation = Arc::new(TokioRwLock::new(GhostwriterCancellation::new()));

    // Create config watch channel for communication between web server and main loop
    let (config_watch_tx, config_watch_rx) = tokio::sync::watch::channel(config.clone());
    let shared_config_watch_tx = Arc::new(config_watch_tx);

    // Spawn web server in same tokio runtime if requested
    let web_handle = if args.web_server {
        let config_clone = Arc::clone(&shared_config);
        let status_clone = Arc::clone(&shared_status);
        let touch_clone = shared_touch.as_ref().map(Arc::clone);
        let cancellation_clone = Arc::clone(&shared_cancellation);
        let config_watch_tx_clone = Arc::clone(&shared_config_watch_tx);
        let port = args.web_port;

        Some(tokio::spawn(async move {
            start_web_server(
                port,
                config_clone,
                status_clone,
                touch_clone,
                Some(cancellation_clone),
                Some(config_watch_tx_clone),
            )
            .await
        }))
    } else {
        None
    };

    // Run main ghostwriter logic, restarting on config changes
    // Keep a single receiver across iterations to avoid spurious change notifications
    let mut persistent_config_watch_rx = config_watch_rx.clone();
    let result = loop {
        // Create fresh cancellation for each iteration
        let cancellation = Arc::new(GhostwriterCancellation::new());

        // Update shared cancellation for web server
        if args.web_server {
            let mut shared_cancel = shared_cancellation.write().await;
            *shared_cancel = (*cancellation).clone();
        }

        match run_ghostwriter_loop(
            Arc::clone(&shared_config),
            Arc::clone(&shared_status),
            shared_touch.as_ref().map(Arc::clone),
            cancellation,
            &mut persistent_config_watch_rx,
        )
        .await
        {
            Ok(()) => {
                info!("Ghostwriter loop exited normally, restarting to pick up config changes...");
                continue; // Restart the loop
            }
            Err(e) => {
                break Err(e); // Exit on actual errors
            }
        }
    };

    // Wait for web server task if it exists
    if let Some(handle) = web_handle {
        let _ = handle.await;
    }

    result
}

async fn run_ghostwriter_loop(
    shared_config: Arc<TokioRwLock<Config>>,
    _shared_status: Arc<TokioRwLock<GhostwriterStatus>>,
    shared_touch: Option<Arc<TokioRwLock<Touch>>>,
    cancellation: Arc<GhostwriterCancellation>,
    config_watch_rx: &mut tokio::sync::watch::Receiver<Config>,
) -> Result<()> {
    info!("Starting ghostwriter with new coordinator architecture");

    // Get initial config
    let config = shared_config.read().await.clone();

    // Create coordinator channels
    let channels = CoordinatorChannels::new();

    // Initialize devices
    let trigger_corner = TriggerCorner::from_string(&config.trigger_corner)?;
    let keyboard = shared!(Keyboard::new(
        config.is_test_mode() || config.no_draw || config.no_keyboard,
        config.no_draw_progress,
    )?);

    let pen = shared!(Pen::new(config.is_test_mode() || config.no_draw)?);

    let touch = if let Some(shared_touch) = shared_touch {
        shared_touch
    } else {
        Arc::new(TokioRwLock::new(Touch::new(config.no_draw, trigger_corner)?))
    };

    // The keyboard needs a text cursor, put at the bottom of the page by a tap; drawing in ink
    // only, nothing is typed, so nothing on the page is tapped either
    if ghostwriter::embedded_assets::prompt_types_text(&config.prompt) {
        touch.write().await.tap_middle_bottom().await?;
        lock!(keyboard).progress("Ghostwriter starting...")?;
        sleep(Duration::from_millis(1000)).await;
        lock!(keyboard).progress_end()?;
    }

    // Initialize engine
    let mut engine_options = OptionMap::new();
    engine_options.insert("model".to_string(), config.model.clone());

    let engine_name = determine_engine_name(&config.engine, &config.model)?;
    if let Some(base_url) = &config.engine_base_url {
        engine_options.insert("base_url".to_string(), base_url.clone());
    }
    if let Some(api_key) = &config.engine_api_key {
        engine_options.insert("api_key".to_string(), api_key.clone());
    } else if config.no_submit {
        // Nothing is sent to the model in no-submit mode, so don't insist on an API key
        engine_options.insert("api_key".to_string(), String::new());
    }
    if config.web_search {
        engine_options.insert("web_search".to_string(), "true".to_string());
    }
    if config.stream {
        engine_options.insert("stream".to_string(), "true".to_string());
    }
    if config.thinking {
        engine_options.insert("thinking".to_string(), "true".to_string());
        engine_options.insert("thinking_tokens".to_string(), config.thinking_tokens.to_string());
    }

    if let Some(effort) = &config.reasoning_effort {
        engine_options.insert("reasoning_effort".to_string(), effort.clone());
    }

    let mut engine = create_engine(&engine_name, &engine_options)?;

    ghostwriter::note_layout::set_text_size(&config.text_size);

    // What ghostwriter is doing, for the pen pause trigger to tell its own strokes from the writer's
    let pen_activity = Arc::new(PenActivity::default());

    // Register tools
    register_tools(&mut engine, Arc::clone(&keyboard), Arc::clone(&pen), Arc::clone(&touch), &config, Arc::clone(&pen_activity))?;
    // For what the AI panel asks to have written without the model: dice
    let panel_writer = NoteWriter::new(Arc::clone(&keyboard), Arc::clone(&pen), &config, Arc::clone(&pen_activity))?;

    let engine = Arc::new(TokioMutex::new(engine));

    // Spawn long-lived tasks
    // A touch in the trigger corner asks for a reply, unless that is turned off; in
    // no-trigger mode this task triggers by itself instead
    let trigger_handle = (config.corner_trigger || config.no_trigger).then(|| {
        let touch = Arc::clone(&touch);
        let trigger_tx = channels.trigger_tx.clone();
        let cancellation = Arc::clone(&cancellation);
        let no_trigger = config.no_trigger;
        tokio::spawn(async move { coordinator::trigger_task(touch, trigger_tx, cancellation, no_trigger).await })
    });
    if trigger_handle.is_none() {
        info!("The corner trigger is off");
    }

    // Trigger on a pause in writing too, if asked
    // Watch the pen for pauses in writing, if asked, and for two taps of the eraser, if
    // asked; either is enough. A pause of 0 seconds is no pause trigger.
    let pause = config.trigger_on_pause.filter(|&seconds| seconds > 0).map(|seconds| Duration::from_secs(seconds.into()));
    let pen_pause_handle = if (pause.is_some() || config.summon_with_eraser) && !config.is_test_mode() && !config.no_trigger {
        let device_model = lock!(pen).device_model();
        let summon_with_eraser = config.summon_with_eraser;
        let activity = Arc::clone(&pen_activity);
        let trigger_tx = channels.trigger_tx.clone();
        let cancellation = Arc::clone(&cancellation);
        Some(tokio::spawn(async move {
            let watched = pen_pause_task(device_model, pause, summon_with_eraser, activity, trigger_tx, cancellation).await;
            if let Err(e) = &watched {
                log::error!("Pen pause trigger stopped: {}", e);
            }
            watched
        }))
    } else {
        None
    };

    // Asked for a reply from the AI panel's Ask now button (gwctl summon), by a file appearing
    let summon_handle = (!config.is_test_mode() && !config.no_trigger).then(|| {
        let activity = Arc::clone(&pen_activity);
        let trigger_tx = channels.trigger_tx.clone();
        tokio::spawn(async move { summon_file_task(activity, trigger_tx).await })
    });

    // While a map or portrait drawn on a later page is waiting to be seen, the button points to it
    if !config.is_test_mode() && !config.no_trigger {
        let activity = Arc::clone(&pen_activity);
        tokio::spawn(async move { next_page_seen_task(activity).await });
    }

    let progress_handle = {
        let keyboard = Arc::clone(&keyboard);
        let progress_rx = channels.progress_rx.clone();
        let cancellation = Arc::clone(&cancellation);
        tokio::spawn(async move { coordinator::progress_task(keyboard, progress_rx, cancellation).await })
    };

    // While waiting for the first trigger, find the screen, so that the first screenshot is as quick as the rest
    if !config.is_test_mode() && config.input_png.is_none() {
        tokio::task::spawn_blocking(Screenshot::find_screen_ahead);
    }

    // Main loop
    let mut trigger_rx = channels.trigger_rx;
    let progress_tx = channels.progress_tx.clone();

    info!("Main: entering main loop");
    let shows_state = !config.is_test_mode() && !config.no_draw;
    // Each thing written refreshed where it is as soon as it is written, if refreshing is on
    let whole_page = config.refresh_style.trim().eq_ignore_ascii_case("page");
    REFRESH_EACH_WRITE.store(shows_state && config.refresh_after_reply && !whole_page, std::sync::atomic::Ordering::Relaxed);
    REFRESH_WHOLE_PAGE.store(whole_page, std::sync::atomic::Ordering::Relaxed);
    if shows_state {
        show_state(false, false);
    }

    loop {
        // Update progress to waiting for trigger
        let _ = progress_tx.send(ProgressState::WaitingForTrigger);
        info!("Main: waiting for next trigger...");

        tokio::select! {
            Some(trigger_event) = trigger_rx.recv() => {
                info!("Main: trigger received ({:?}), starting processing", trigger_event);
                // From the AI panel, and no model needed: done here. A page kept as the
                // character sheet is then looked at, to be filled in if it is the empty official sheet.
                if matches!(trigger_event, coordinator::TriggerEvent::Roll(_) | coordinator::TriggerEvent::SaveSheet) {
                    pen_activity.begin();
                    if shows_state {
                        show_state(true, false);
                    }
                    let wrote = panel_request(&panel_writer, &config, &trigger_event);
                    pen_activity.end();
                    if shows_state {
                        show_state(false, wrote && config.refresh_after_reply);
                    }
                    if !matches!(trigger_event, coordinator::TriggerEvent::SaveSheet) {
                        continue;
                    }
                    coordinator::request_note(CHARACTER_SHEET_BUTTON);
                }
                if let coordinator::TriggerEvent::Ask(what) = &trigger_event {
                    coordinator::request_drawing(if what == "portrait" { PORTRAIT_BUTTON } else { MAP_BUTTON });
                }
                let summoned = matches!(trigger_event, coordinator::TriggerEvent::Summon | coordinator::TriggerEvent::SaveSheet | coordinator::TriggerEvent::Ask(_)) || config.no_trigger;

                // Create a new execution cycle for this processing run
                cancellation.new_execution_cycle();
                pen_activity.begin();
                WROTE_SOMETHING.store(false, std::sync::atomic::Ordering::SeqCst);
                *WRITTEN_AREA.lock().unwrap() = WrittenArea::default();
                if shows_state {
                    show_state(true, false);
                }

                // TODO: also spawn coordinator::cancel_monitor_task here, so a touch can
                // interrupt processing (and stop it again once processing finishes)

                // Spawn processing task
                let processing_handle = {
                    let config_clone = config.clone();
                    let engine_clone = Arc::clone(&engine);
                    let progress_tx_clone = progress_tx.clone();
                    let cancellation_clone = Arc::clone(&cancellation);
                    let touch_clone = Arc::clone(&touch);
                    tokio::spawn(async move {
                        coordinator::processing_task(
                            config_clone,
                            engine_clone,
                            progress_tx_clone,
                            cancellation_clone,
                            touch_clone,
                            summoned,
                        ).await
                    })
                };

                let processing_result = processing_handle.await;

                // End this execution cycle
                cancellation.cancel_execution();
                pen_activity.end();
                if shows_state {
                    let wrote = WROTE_SOMETHING.swap(false, std::sync::atomic::Ordering::SeqCst);
                    show_state(false, wrote && config.refresh_after_reply);
                }

                match processing_result {
                    Ok(Ok(_)) => {
                        info!("Processing completed successfully, ready for next trigger");
                    }
                    Ok(Err(e)) => {
                        info!("Processing error: {}, ready for next trigger", e);
                    }
                    Err(e) => {
                        info!("Processing task join error: {}, ready for next trigger", e);
                    }
                }

                // Check no_loop mode
                if config.no_loop {
                    info!("No-loop mode, exiting");
                    std::process::exit(0);
                }

                // Drain any triggers that arrived during processing
                while trigger_rx.try_recv().is_ok() {
                    info!("Ignoring trigger received during processing");
                }
            }

            // Wait for config changes via watch channel (priority 2)
            _ = config_watch_rx.changed() => {
                info!("Config changed via watch channel, restarting loop");
                cancellation.cancel_all(); // Cancel all tokens to ensure clean shutdown
                break; // Exit loop to clean up and restart
            }
        }
    }

    // Clean shutdown - wait for tasks to complete
    info!("Main: shutting down tasks");

    // Cancel any ongoing execution and tasks
    cancellation.cancel_execution();

    // Give tasks a moment to notice cancellation
    sleep(Duration::from_millis(100)).await;

    // Wait for tasks with timeout to prevent hanging
    let shutdown_timeout = Duration::from_secs(2);

    if let Some(trigger_handle) = trigger_handle {
        match tokio::time::timeout(shutdown_timeout, trigger_handle).await {
            Ok(Ok(Ok(_))) => info!("Trigger task completed successfully"),
            Ok(Ok(Err(e))) => info!("Trigger task error: {}", e),
            Ok(Err(e)) => info!("Trigger task join error: {}", e),
            Err(_) => {
                info!("Trigger task shutdown timed out - this is expected in no-trigger mode");
            }
        }
    }

    if let Some(handle) = pen_pause_handle {
        handle.abort();
    }
    if let Some(handle) = summon_handle {
        handle.abort();
    }

    match tokio::time::timeout(shutdown_timeout, progress_handle).await {
        Ok(Ok(Ok(_))) => info!("Progress task completed successfully"),
        Ok(Ok(Err(e))) => info!("Progress task error: {}", e),
        Ok(Err(e)) => info!("Progress task join error: {}", e),
        Err(_) => info!("Progress task shutdown timed out"),
    }

    info!("Main: clean shutdown complete");
    Ok(())
}

// Helper function to register tools with the engine
fn register_tools(
    engine: &mut Box<dyn LLMEngine>,
    keyboard: Arc<Mutex<Keyboard>>,
    pen: Arc<Mutex<Pen>>,
    _touch: Arc<TokioRwLock<Touch>>,
    config: &Config,
    pen_activity: Arc<PenActivity>,
) -> Result<()> {
    use serde_json::Value as json;

    // Only the tools the prompt names are offered to the model
    let mut offered = ghostwriter::embedded_assets::prompt_tools(&load_config(&config.prompt)?)?;
    // And those of the illustrator, who looks at the page again after the reply
    if let Some(illustrator) = ghostwriter::embedded_assets::illustrator_prompt(&config.prompt) {
        for tool in ghostwriter::embedded_assets::prompt_tools(&load_config(&illustrator)?)? {
            if !offered.contains(&tool) {
                offered.push(tool);
            }
        }
    }
    info!("Offering the model these tools: {}", offered.join(", "));
    let offers = |name: &str| offered.iter().any(|tool| tool == name);

    if offers("stay_quiet") {
        engine.register_tool(
            "stay_quiet",
            serde_json::from_str::<serde_json::Value>(&load_config("tool_stay_quiet.json")?)?,
            Box::new(|arguments: json| {
                info!("Staying quiet: {}", arguments["reason"].as_str().unwrap_or("no reason given"));
                coordinator::stayed_quiet();
            }),
        );
    }

    if offers("draw_text") {
        register_draw_text(engine, keyboard.clone(), config)?;
    }

    if ["write_note", "write_table", "mark_work", "roll_dice", "make_character", "fill_character_sheet", "draw_map", "draw_portrait"].iter().any(|tool| offers(tool)) {
        let writer = NoteWriter::new(keyboard.clone(), pen.clone(), config, Arc::clone(&pen_activity))?;
        if offers("write_note") {
            register_write_note(engine, writer.clone())?;
        }
        if offers("write_table") {
            register_write_table(engine, writer.clone())?;
        }
        if offers("mark_work") {
            register_mark_work(engine, writer.clone())?;
        }
        if offers("roll_dice") {
            register_roll_dice(engine, writer.clone())?;
        }
        if offers("make_character") {
            register_make_character(engine, writer.clone())?;
        }
        if offers("fill_character_sheet") {
            register_fill_character_sheet(engine, writer.clone())?;
        }
        if offers("draw_map") {
            register_draw_map(engine, writer.clone())?;
        }
        if offers("draw_portrait") {
            register_draw_portrait(engine, writer)?;
        }
    }

    // Register draw_svg tool
    if !config.no_svg && offers("draw_svg") {
        register_draw_svg(engine, keyboard, pen, config, pen_activity)?;
    }

    Ok(())
}

/// Where the AI panel's Ask now button (gwctl summon) asks for a reply
const SUMMON_FILE: &str = "/tmp/ghostwriter-summon";
/// Where the AI panel's dice buttons (gwctl roll d20) ask for a die to be rolled: the file holds the die
const ROLL_FILE: &str = "/tmp/ghostwriter-roll";
/// Where the AI panel asks for the page to be kept as the character sheet (gwctl sheet)
const SHEET_FILE: &str = "/tmp/ghostwriter-sheet";
/// Where the AI panel asks for something to be drawn (gwctl ask map): the file says what
const ASK_FILE: &str = "/tmp/ghostwriter-ask";

/// Watch for the AI panel's requests, files appearing, and pass them on as triggers: a reply,
/// a die to roll, or the page to keep as the character sheet. The panel closes as a button
/// is pressed: a moment is left for it to be gone from the screen before the screen is looked at.
async fn summon_file_task(activity: Arc<PenActivity>, trigger_tx: tokio::sync::mpsc::Sender<coordinator::TriggerEvent>) {
    for file in [SUMMON_FILE, ROLL_FILE, SHEET_FILE, ASK_FILE] {
        let _ = std::fs::remove_file(file);
    }
    loop {
        sleep(Duration::from_millis(300)).await;
        let event = if std::fs::remove_file(SUMMON_FILE).is_ok() {
            coordinator::TriggerEvent::Summon
        } else if let Ok(dice) = std::fs::read_to_string(ROLL_FILE) {
            let _ = std::fs::remove_file(ROLL_FILE);
            coordinator::TriggerEvent::Roll(dice.trim().to_string())
        } else if std::fs::remove_file(SHEET_FILE).is_ok() {
            coordinator::TriggerEvent::SaveSheet
        } else if let Ok(what) = std::fs::read_to_string(ASK_FILE) {
            let _ = std::fs::remove_file(ASK_FILE);
            coordinator::TriggerEvent::Ask(what.trim().to_string())
        } else {
            continue;
        };
        if activity.is_busy() {
            info!("Asked for {:?} from the panel while busy; ignoring it", event);
            continue;
        }
        info!("Asked for {:?} from the panel", event);
        sleep(Duration::from_millis(1200)).await;
        if trigger_tx.send(event).await.is_err() {
            return;
        }
    }
}

/// What the model is told when the writer has pressed the panel's character sheet button
const CHARACTER_SHEET_BUTTON: &str = "\n\nCHARACTER SHEET BUTTON - the writer has just pressed the button that keeps this page as their character sheet (from now on you are shown it from the other pages). If this page is the official D&D character sheet and its boxes are empty: fill it in, with fill_character_sheet if there is a character in CHARACTERS, or else with make_character, using any name, race and class written on the page (if there are none, ask them with write_note, in one short sentence, which character they would like). If the sheet is filled in already, or it is not the official sheet, call stay_quiet.";

/// What the model is told when the writer has pressed the panel's map button
const MAP_BUTTON: &str = "\n\nMAP BUTTON - the player has just pressed the button asking for a map of where the story is now: call draw_map (a battle map with everyone on it if there is a fight, or else a room map of where they are and who is there), even if MEMORY has one.";

/// What the model is told when the writer has pressed the panel's portrait button
const PORTRAIT_BUTTON: &str = "\n\nPORTRAIT BUTTON - the player has just pressed the button asking for a portrait: call draw_portrait, of whoever the newest writing is about, or else of the player's character (from CHARACTERS), even if MEMORY has one.";

/// Do what the AI panel asked that needs no model: roll a die and write it under the writing,
/// or keep the page on the screen as the notebook's character sheet. Whether something was written.
fn panel_request(writer: &NoteWriter, config: &Config, event: &coordinator::TriggerEvent) -> bool {
    use ghostwriter::memory::{open_place, set_current_place, MemoryScope, XOCHITL_DIR};
    use ghostwriter::note_layout::{note_shortfall_at_full_size, place_note, NoteKind};

    // Remembered against the page it is on, like what the model writes
    let place = (MemoryScope::from_name(&config.memory) != MemoryScope::Off).then(|| open_place(std::path::Path::new(XOCHITL_DIR)).ok()).flatten();
    set_current_place(place);
    ghostwriter::page_check::set_asked_about(None);

    match event {
        coordinator::TriggerEvent::Roll(dice) => {
            let Some(dice) = ghostwriter::tabletop::Dice::parse(dice) else {
                log::error!("The panel asked for dice that are not dice: {:?}", dice);
                return false;
            };
            let text = dice.roll().describe();
            info!("Rolled from the panel: {}", text);
            let written = Written { kind: "dice", about: "rolled from the AI panel", wrote: text.clone() };
            tokio::task::block_in_place(|| {
                writer.write(written, |page, _| (place_note(NoteKind::Answer, &text, None, &page.lines).svg(), note_shortfall_at_full_size(NoteKind::Answer, &text, None, &page.lines)))
            })
        }
        coordinator::TriggerEvent::SaveSheet => {
            if let Err(e) = tokio::task::block_in_place(|| writer.save_sheet()) {
                log::error!("Could not keep the page as the character sheet: {}", e);
            }
            false
        }
        _ => false,
    }
}

/// Where ghostwriter says whether it is busy answering, for the toolbar button
/// (xovi/ghostwriter-button.qmd) to show it
const STATE_FILE: &str = "/tmp/ghostwriter-state";

/// Say whether ghostwriter is busy answering: from being asked to having written its answer.
/// Done, `refresh` asks the toolbar patch to refresh the screen, for the new ink to settle.
fn show_state(busy: bool, refresh: bool) {
    // Done, and something written that is not refreshed yet: refreshed now, there or all over
    if !busy && refresh {
        let written = std::mem::take(&mut *WRITTEN_AREA.lock().unwrap());
        if written.whole || REFRESH_WHOLE_PAGE.load(std::sync::atomic::Ordering::Relaxed) {
            request_refresh_quietly(None);
        } else if let Some(area) = written.refresh_area() {
            request_refresh_quietly(Some(area));
        }
    }
    let mut state = if busy { "busy".to_string() } else { "idle".to_string() };
    // The latest refresh asked for: the toolbar patch does each new one once, "refresh 7 at x y
    // width height" (where on the 768 x 1024 page) or "refresh 7" (the whole screen)
    let (number, area) = *REFRESH.lock().unwrap();
    if number > 0 {
        state.push_str(&format!(" refresh {number}"));
        if let Some((x, y, width, height)) = area {
            state.push_str(&format!(" at {x} {y} {width} {height}"));
        }
    }
    // Something new waits on a later page: the button points to it
    let next = if NEXT_PAGE_WAITING.lock().unwrap().is_some() { " next" } else { "" };
    let state = format!("{state}{next}\n");
    *LAST_BUSY.lock().unwrap() = busy;
    if let Err(e) = std::fs::write(STATE_FILE, state) {
        log::error!("Failed to write {}: {}", STATE_FILE, e);
    }
}

/// Refresh the screen where something was just written (x, y, width, height on the page), or
/// all of it (None), as soon as the toolbar patch sees it, while ghostwriter goes on
fn request_refresh(area: Option<(u32, u32, u32, u32)>) {
    request_refresh_quietly(area);
    let busy = *LAST_BUSY.lock().unwrap();
    show_state(busy, false);
}

fn request_refresh_quietly(area: Option<(u32, u32, u32, u32)>) {
    let mut refresh = REFRESH.lock().unwrap();
    *refresh = (refresh.0 + 1, area);
}

/// The latest refresh asked for: its number, which goes up by one each time, and where
static REFRESH: std::sync::Mutex<(u32, Option<(u32, u32, u32, u32)>)> = std::sync::Mutex::new((0, None));
/// Whether ghostwriter last said it was busy
static LAST_BUSY: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
/// The whole screen is refreshed once a reply is done, not only where it was written
static REFRESH_WHOLE_PAGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Each thing written is refreshed as soon as it is written (the refresh_after_reply setting)
static REFRESH_EACH_WRITE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// An area of the page with a margin round it, kept on the page: x, y, width, height
fn with_margin((left, top, right, bottom): (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
    const MARGIN: u32 = 12;
    let (left, top) = (left.saturating_sub(MARGIN), top.saturating_sub(MARGIN));
    let (right, bottom) = ((right + MARGIN).min(VIRTUAL_WIDTH), (bottom + MARGIN).min(VIRTUAL_HEIGHT));
    (left, top, right.saturating_sub(left), bottom.saturating_sub(top))
}

/// Where on the screen ghostwriter has written since it was asked, in page pixels
#[derive(Default)]
struct WrittenArea {
    /// Left, top, right, bottom of all it wrote
    bounds: Option<(u32, u32, u32, u32)>,
    /// Something was written after a scroll or a page turn: the whole screen changed
    whole: bool,
}

impl WrittenArea {
    fn add(&mut self, area: Option<(u32, u32, u32, u32)>) {
        let Some((left, top, right, bottom)) = area else { return };
        self.bounds = Some(match self.bounds {
            Some((l, t, r, b)) => (l.min(left), t.min(top), r.max(right), b.max(bottom)),
            None => (left, top, right, bottom),
        });
    }

    /// The part of the screen to refresh, with a margin: x, y, width, height. None if nothing
    /// was written there.
    fn refresh_area(&self) -> Option<(u32, u32, u32, u32)> {
        self.bounds.map(with_margin)
    }
}

static WRITTEN_AREA: std::sync::Mutex<WrittenArea> = std::sync::Mutex::new(WrittenArea { bounds: None, whole: false });

/// Where an SVG made for the page has ink: left, top, right, bottom, in page pixels
fn ink_area(svg: &str) -> Option<(u32, u32, u32, u32)> {
    let bitmap = ghostwriter::util::svg_to_bitmap(svg, VIRTUAL_WIDTH, VIRTUAL_HEIGHT).ok()?;
    let rows: Vec<usize> = bitmap.iter().enumerate().filter(|(_, row)| row.iter().any(|&ink| ink)).map(|(y, _)| y).collect();
    let (top, bottom) = (*rows.first()?, *rows.last()?);
    let left = bitmap.iter().filter_map(|row| row.iter().position(|&ink| ink)).min()?;
    let right = bitmap.iter().filter_map(|row| row.iter().rposition(|&ink| ink)).max()?;
    Some((left as u32, top as u32, right as u32 + 1, bottom as u32 + 1))
}

/// Whether a note or table was written since this was last asked
static WROTE_SOMETHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Writes notes and tables in handwriting, placed by the writing already on the page.
#[derive(Clone)]
struct NoteWriter {
    keyboard: Arc<Mutex<Keyboard>>,
    pen: Arc<Mutex<Pen>>,
    how: SvgDrawing,
    output_file: Option<String>,
    input_png: Option<String>,
    keep_pen: bool,
    pen_activity: Arc<PenActivity>,
    /// Where what is written is remembered, unless memory is off
    memory: Option<Arc<ghostwriter::memory::MemoryStore>>,
    /// What to do when there is not enough room below the writing
    when_full: WhenFull,
    /// Where portraits are made, the portrait server on the PC
    image_url: Option<String>,
    /// Whether portraits and room maps go to the companion PDF
    companion: bool,
}

/// What to do when there is not enough room below the writing for what is to be written
#[derive(Clone, Copy, Debug, PartialEq)]
enum WhenFull {
    /// Write it smaller, to fit
    Shrink,
    /// Scroll the page up, and write it in the room made
    Scroll,
    /// Turn to the next page (a new one, after the last), and write it there
    NextPage,
}

impl WhenFull {
    fn from_name(name: &str) -> WhenFull {
        match name.trim().to_ascii_lowercase().replace(['-', ' '], "_").as_str() {
            "scroll" => WhenFull::Scroll,
            "next_page" | "page" => WhenFull::NextPage,
            _ => WhenFull::Shrink,
        }
    }
}

/// What a note or table was, for remembering it
struct Written<'a> {
    kind: &'a str,
    about: &'a str,
    wrote: String,
}

impl NoteWriter {
    fn new(keyboard: Arc<Mutex<Keyboard>>, pen: Arc<Mutex<Pen>>, config: &Config, pen_activity: Arc<PenActivity>) -> Result<Self> {
        Ok(Self {
            keyboard,
            pen,
            how: SvgDrawing {
                save_bitmap: config.save_bitmap.clone(),
                no_draw: config.no_draw,
                test_mode: config.is_test_mode(),
                pen: DrawingPen::from_name(&config.pen)?,
                select_pen: !config.no_select_pen,
            },
            output_file: config.output_file.clone(),
            input_png: config.input_png.clone(),
            keep_pen: config.keep_pen,
            pen_activity,
            memory: (ghostwriter::memory::MemoryScope::from_name(&config.memory) != ghostwriter::memory::MemoryScope::Off)
                .then(|| Arc::new(ghostwriter::memory::MemoryStore::new(&config.memory_dir))),
            when_full: WhenFull::from_name(&config.when_full),
            image_url: image_url(config),
            companion: config.companion,
        })
    }

    /// Look at where the writing on the page is, lay out what to write with `layout`, write
    /// it, and remember it against the page it is on.
    /// `layout` is given the writing on the page, and how far the page was scrolled since the
    /// model saw it (its content moved that many pixels down; up if negative), or None if the
    /// writing it is about is no longer on the screen. It gives the SVG to draw, made smaller
    /// if it has to be to fit, and how many pixels more than the screen has it needs at its
    /// full size. If it needs more, what `when_full` says is done.
    /// Whether it was written.
    fn write(&self, written: Written, layout: impl Fn(&PageWriting, Option<i32>) -> (String, u32)) -> bool {
        if self.pen_activity.interrupted() {
            info!("Not writing: writing started again while the answer was being worked out");
            return false;
        }

        // Any progress note goes first, so it is not taken for writing
        if let Err(e) = lock!(self.keyboard).progress_end() {
            log::error!("Failed to clear the progress note: {}", e);
        }

        // Where the writing is, from the page as it is now
        let (page, now) = match page_lines(self.input_png.as_deref(), self.how.test_mode) {
            Ok(found) => found,
            Err(e) => {
                log::error!("Could not look at the page to place the answer: {}", e);
                (PageWriting::default(), None)
            }
        };
        // The notebook closed or the page turned while the answer was worked out: writing
        // now would put it on the wrong page, or on whatever screen is showing
        let mut scrolled_by = 0;
        if let Some(now) = &now {
            let check = ghostwriter::page_check::still_the_page(now);
            if !check.same_page {
                info!("Not writing: the screen has changed since it was asked ({:.1}% different); the page was turned or the notebook closed", check.changed * 100.0);
                return false;
            }
            if check.scrolled_by != 0 {
                info!("The page was scrolled since it was asked: its writing moved {} px; placing the answer to match", check.scrolled_by);
            }
            scrolled_by = check.scrolled_by;
        }
        let (mut svg, short_by) = layout(&page, Some(scrolled_by));

        // Not enough room below the writing: make some, as the settings say, and place it again
        let mut moved = false;
        let can_move = !self.how.no_draw && !self.how.test_mode && self.input_png.is_none();
        if let (Some(before), true, true) = (&now, short_by > 0, can_move) {
            let most_change = ghostwriter::page_check::MOST_CHANGE_FOR_SAME_PAGE;
            match self.when_full {
                WhenFull::Shrink => info!("The answer needs {} px more than the screen has below the writing: writing it smaller", short_by),
                WhenFull::Scroll => {
                    info!("The answer needs {} px more than the screen has below the writing: scrolling the page up", short_by);
                    match scroll_page_up(short_by + 40).and_then(|()| page_lines(None, false)) {
                        Ok((after_page, Some(after))) => {
                            if let Some((by, _)) = before.scrolled_up_to(&after).filter(|&(by, _)| by < 0) {
                                info!("The page scrolled {} px; placing the answer again", -by);
                                svg = layout(&after_page, Some(scrolled_by + by)).0;
                                moved = true;
                            } else if before.changed_share(&after) > most_change {
                                info!("The page scrolled further than could be measured: writing the answer under what is on the screen now");
                                svg = layout(&after_page, None).0;
                                moved = true;
                            } else {
                                info!("The page did not scroll; writing the answer smaller instead");
                            }
                        }
                        Ok((_, None)) => {}
                        Err(e) => log::error!("Could not scroll the page: {}", e),
                    }
                }
                WhenFull::NextPage => {
                    info!("The answer needs {} px more than the screen has below the writing: turning to the next page", short_by);
                    match turn_page(true).and_then(|()| page_lines(None, false)) {
                        Ok((after_page, Some(after))) if before.changed_share(&after) > most_change => {
                            info!("On the next page: writing the answer there, under any writing on it");
                            svg = layout(&after_page, None).0;
                            moved = true;
                        }
                        Ok(_) => info!("The page did not turn; writing the answer smaller instead"),
                        Err(e) => log::error!("Could not turn the page: {}", e),
                    }
                }
            }
        }

        if let Some(output_file) = &self.output_file {
            if let Err(e) = std::fs::write(output_file, &svg) {
                log::error!("Failed to write output file: {}", e);
            }
        }

        self.pen_activity.start_drawing();
        let drawn = if self.keep_pen && !self.how.no_draw && !self.how.test_mode {
            write_with_selected_pen(&svg, &self.pen, &self.how)
        } else {
            draw_svg(&svg, &self.keyboard, &self.pen, &self.how)
        };
        self.pen_activity.stop_drawing();
        if let Err(e) = drawn {
            log::error!("Failed to write: {}", e);
            return false;
        }
        WROTE_SOMETHING.store(true, std::sync::atomic::Ordering::SeqCst);
        // The screen refreshed where it went, at once, so that it settles while anything else is
        // worked out. After a scroll or a page turn, the whole screen is, once all is done.
        if moved {
            WRITTEN_AREA.lock().unwrap().whole = true;
        } else if REFRESH_EACH_WRITE.load(std::sync::atomic::Ordering::Relaxed) {
            if let Some(area) = ink_area(&svg) {
                request_refresh(Some(with_margin(area)));
            }
        } else {
            WRITTEN_AREA.lock().unwrap().add(ink_area(&svg));
        }
        // The screen shows another part of the page, or another page, from here on
        if moved {
            self.look_again();
        }

        if let (Some(memory), Some(place)) = (&self.memory, ghostwriter::memory::current_place()) {
            if let Err(e) = memory.remember(&place, written.kind, written.about, &written.wrote) {
                log::error!("Failed to remember what was written: {}", e);
            }
        }
        true
    }

    /// Where the official character sheet is on the screen, if it is there
    fn find_official_sheet(&self) -> Option<ghostwriter::official_sheet::SheetFit> {
        use ghostwriter::marking::is_ink;
        use ghostwriter::official_sheet::find_sheet;
        if self.how.test_mode {
            return None;
        }
        if let Some(input_png) = &self.input_png {
            let image = image::open(input_png).ok()?.to_rgb8();
            return find_sheet(|x, y| image.get_pixel_checked(x, y).is_some_and(|p| is_ink((p[0], p[1], p[2]))));
        }
        let mut screenshot = Screenshot::new().ok()?;
        screenshot.take_screenshot().ok()?;
        find_sheet(|x, y| screenshot.get_pixel(x, y).is_some_and(is_ink))
    }

    /// Write a character: into the official sheet, if it is on the screen; or else as
    /// `otherwise` lays it out (given the page and where the request was). Remembered in full,
    /// as new if `new`; and the page, written, kept as the notebook's character sheet.
    fn write_character(
        &self,
        character: &ghostwriter::tabletop::Character,
        near_y: Option<u32>,
        new: bool,
        otherwise: impl Fn(&PageWriting, Option<u32>) -> (String, u32),
    ) {
        let name = character.request.name.clone();
        if new {
            if let (Some(memory), Some(place)) = (&self.memory, ghostwriter::memory::current_place()) {
                match serde_json::to_value(character) {
                    Ok(json) => {
                        if let Err(e) = memory.save_character(&place.notebook_id, &name, json) {
                            log::error!("Could not keep the character: {}", e);
                        }
                    }
                    Err(e) => log::error!("Could not keep the character: {}", e),
                }
            }
        }
        let sheet = self.find_official_sheet();
        let written = Written { kind: ghostwriter::memory::CHARACTER, about: &name, wrote: character.summary() };
        let wrote = match sheet {
            Some(fit) => {
                info!("The official character sheet is on the screen: filling it in");
                self.write(written, |_, scrolled_by| match scrolled_by {
                    Some(by) => (ghostwriter::official_sheet::fill(character, &fit.moved(by)), 0),
                    None => (String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="768" height="1024"></svg>"#), 0),
                })
            }
            None => self.write(written, |page, scrolled_by| otherwise(page, scrolled(near_y, scrolled_by))),
        };
        if wrote && (sheet.is_some() || new) {
            // The sheet, as written, is the one to show from other pages
            self.look_again();
            if let Err(e) = self.save_sheet() {
                log::error!("Could not keep the page as the character sheet: {}", e);
            }
        }
    }

    /// Keep the screen as it is now as the open notebook's character sheet, for the model to
    /// be shown from any page of it
    fn save_sheet(&self) -> Result<()> {
        let Some(memory) = &self.memory else {
            info!("Not keeping a character sheet: memory is off");
            return Ok(());
        };
        let place = ghostwriter::memory::open_place(std::path::Path::new(ghostwriter::memory::XOCHITL_DIR))?;
        let mut screenshot = Screenshot::new()?;
        screenshot.take_screenshot()?;
        let path = memory.sheet_path(&place.notebook_id);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        screenshot.save_image(&path.to_string_lossy())?;
        // The latest from any notebook too, for a game played across documents
        std::fs::copy(&path, memory.latest_sheet_path())?;
        info!("Kept page {} of \"{}\" as its character sheet", place.page_number, place.notebook_name);
        Ok(())
    }

    /// Remember something put somewhere else for this page (in the companion PDF)
    fn remember(&self, written: Written) {
        if let (Some(memory), Some(place)) = (&self.memory, ghostwriter::memory::current_place()) {
            if let Err(e) = memory.remember(&place, written.kind, written.about, &written.wrote) {
                log::error!("Failed to remember it: {}", e);
            }
        }
    }

    /// Take the screen as it is now, with what was just written on it, to be the page that
    /// the next thing written is checked against
    fn look_again(&self) {
        // New ink shows grey at first and turns black a moment later: wait for it, so that
        // it looks the same here as it will next time
        std::thread::sleep(Duration::from_millis(1200));
        match page_lines(None, false) {
            Ok((_, Some(now))) => ghostwriter::page_check::set_asked_about(Some(now)),
            Ok(_) => {}
            Err(e) => log::error!("Could not look at the page again: {}", e),
        }
    }

    /// Work on the pages after the one being written on: turn on, page by page (to a new one,
    /// after the last), until `choose` says what to do with the one showing, given its writing
    /// and a picture of it; do that; and turn back. What was done is remembered against the
    /// page being written on. A picture of the page worked on, as it was left, if it was.
    fn work_on_next_page(&self, written: Written, choose: impl Fn(&PageWriting, &ghostwriter::page_check::Snapshot) -> Option<PageWork>) -> Option<ghostwriter::page_check::Snapshot> {
        use ghostwriter::page_check::Snapshot;
        if self.pen_activity.interrupted() {
            info!("Not drawing: writing started again while the answer was being worked out");
            return None;
        }
        if let Err(e) = lock!(self.keyboard).progress_end() {
            log::error!("Failed to clear the progress note: {}", e);
        }

        let done = if self.how.no_draw || self.how.test_mode || self.input_png.is_some() {
            // Testing: nothing is turned; the work is as it would be on an empty page
            let blank = Snapshot::with_panel(|_, _| None, false);
            let work = choose(&PageWriting::default(), &blank)?;
            if let Some(output_file) = &self.output_file {
                if let Err(e) = std::fs::write(output_file, work.svg()) {
                    log::error!("Failed to write output file: {}", e);
                }
            }
            draw_svg(work.svg(), &self.keyboard, &self.pen, &self.how).ok().map(|()| blank)
        } else {
            let before = match page_lines(None, false) {
                Ok((_, Some(before))) => before,
                Ok(_) => return None,
                Err(e) => {
                    log::error!("Could not look at the page: {}", e);
                    return None;
                }
            };
            if !ghostwriter::page_check::still_the_page(&before).same_page {
                info!("Not drawing: the screen has changed since it was asked; the page was turned or the notebook closed");
                return None;
            }

            // On to the page to work on
            let most_change = ghostwriter::page_check::MOST_CHANGE_FOR_SAME_PAGE;
            let mut turned = 0;
            let mut previous = before;
            let work = loop {
                if turned >= MOST_PAGES_ON {
                    info!("No page to draw on in the next {} pages", MOST_PAGES_ON);
                    break None;
                }
                match turn_page(true).and_then(|()| page_lines(None, false)) {
                    Ok((page, Some(now))) if previous.changed_share(&now) > most_change => {
                        turned += 1;
                        if let Some(work) = choose(&page, &now) {
                            info!("Drawing on page {} on", turned);
                            break Some(work);
                        }
                        previous = now;
                    }
                    Ok(_) => {
                        // The last page: a new one is added after it, empty, to draw on
                        info!("The page did not turn: this is the last page; adding a new one");
                        match add_page_at_end().and_then(|()| page_lines(None, false)) {
                            Ok((page, Some(now))) if previous.changed_share(&now) > most_change && page.lines.is_empty() => {
                                turned += 1;
                                match choose(&page, &now) {
                                    Some(work) => {
                                        info!("Drawing on the new page, {} on", turned);
                                        break Some(work);
                                    }
                                    None => break None,
                                }
                            }
                            Ok(_) => {
                                info!("No new page was added; not drawing");
                                break None;
                            }
                            Err(e) => {
                                log::error!("Could not add a page: {}", e);
                                break None;
                            }
                        }
                    }
                    Err(e) => {
                        log::error!("Could not turn the page: {}", e);
                        break None;
                    }
                }
            };

            let mut done = None;
            if let Some(work) = work {
                self.pen_activity.start_drawing();
                let erased = match &work {
                    PageWork::Update { erase, .. } if !erase.is_empty() => {
                        info!("Rubbing out {} places on the page", erase.len());
                        lock!(self.pen).erase_rects(erase)
                    }
                    _ => Ok(()),
                };
                let result = erased.and_then(|()| draw_svg(work.svg(), &self.keyboard, &self.pen, &self.how));
                self.pen_activity.stop_drawing();
                match result {
                    Ok(()) => {
                        // The new ink settles before the page is looked at, and turned
                        std::thread::sleep(Duration::from_millis(1200));
                        done = page_lines(None, false).ok().and_then(|(_, now)| now);
                    }
                    Err(e) => log::error!("Failed to draw: {}", e),
                }
            }

            // Back to the page being written on
            for _ in 0..turned {
                if let Err(e) = turn_page(false) {
                    log::error!("Could not turn back: {}", e);
                    break;
                }
            }
            match page_lines(None, false) {
                Ok((_, Some(now))) if !ghostwriter::page_check::still_the_page(&now).same_page => {
                    log::error!("Did not get back to the page being written on")
                }
                Err(e) => log::error!("Could not look at the page: {}", e),
                _ => {}
            }
            done
        };
        let done = done?;
        WROTE_SOMETHING.store(true, std::sync::atomic::Ordering::SeqCst);
        if !self.how.no_draw && !self.how.test_mode && self.input_png.is_none() {
            next_page_waiting(Some(done.clone()));
        }

        if let (Some(memory), Some(place)) = (&self.memory, ghostwriter::memory::current_place()) {
            if let Err(e) = memory.remember(&place, written.kind, written.about, &written.wrote) {
                log::error!("Failed to remember what was drawn: {}", e);
            }
        }
        Some(done)
    }
}

/// What to do on a page after the one being written on
enum PageWork {
    /// Draw this SVG on it
    Draw(String),
    /// Rub out these places (left, top, right, bottom), then draw this SVG
    Update { erase: Vec<(f32, f32, f32, f32)>, svg: String },
}

impl PageWork {
    fn svg(&self) -> &str {
        match self {
            PageWork::Draw(svg) | PageWork::Update { svg, .. } => svg,
        }
    }
}

/// A picture of the page with something new drawn on it, after the one being written on, until
/// the writer has looked at it: while there is one, the toolbar button shows an arrow
static NEXT_PAGE_WAITING: std::sync::Mutex<Option<(ghostwriter::page_check::Snapshot, std::time::Instant)>> = std::sync::Mutex::new(None);

/// Something new is drawn on a later page (or, given None, it has been seen)
fn next_page_waiting(page: Option<ghostwriter::page_check::Snapshot>) {
    *NEXT_PAGE_WAITING.lock().unwrap() = page.map(|page| (page, std::time::Instant::now()));
}

/// How long the arrow shows, at most, if the page it points to is never seen
const NEXT_PAGE_WAITS: Duration = Duration::from_secs(2 * 60 * 60);

/// While something new waits on a later page: look at the screen every few seconds, and once
/// it shows that page, stop pointing to it
async fn next_page_seen_task(activity: Arc<PenActivity>) {
    loop {
        sleep(Duration::from_secs(3)).await;
        let waiting = NEXT_PAGE_WAITING.lock().unwrap().clone();
        let Some((page, since)) = waiting else { continue };
        if activity.is_busy() {
            continue;
        }
        let seen = since.elapsed() > NEXT_PAGE_WAITS
            || tokio::task::spawn_blocking(move || {
                let mut screenshot = Screenshot::new().ok()?;
                screenshot.take_screenshot().ok()?;
                let now = ghostwriter::page_check::Snapshot::of(|x, y| screenshot.get_pixel(x, y));
                Some(now.changed_share(&page) < MAP_PAGE_MATCH)
            })
            .await
            .ok()
            .flatten()
            .unwrap_or(false);
        if seen {
            info!("The page drawn on has been seen");
            next_page_waiting(None);
            if !activity.is_busy() {
                show_state(false, false);
            }
        }
    }
}

/// A page differing from a picture of it by less than this is taken to be that page, though
/// the writer may have written a little on it since
const MAP_PAGE_MATCH: f32 = 0.05;

/// How many pages on an empty one is looked for, to draw a map or a picture on
const MOST_PAGES_ON: u32 = 6;

/// Where portraits are made: as set, or else the model's server on the portrait server's port
fn image_url(config: &Config) -> Option<String> {
    if let Some(url) = config.image_url.as_deref().map(str::trim).filter(|url| !url.is_empty()) {
        return Some(url.trim_end_matches('/').to_string());
    }
    let base = config.engine_base_url.as_deref()?;
    let scheme_end = base.find("://")? + 3;
    let host_end = base[scheme_end..].find(['/', ':']).map_or(base.len(), |end| scheme_end + end);
    Some(format!("{}:{}", &base[..host_end], PORTRAIT_PORT))
}

/// The port the portrait server (tools/portrait_server.py) listens on
const PORTRAIT_PORT: u16 = 7861;

/// The most the page is scrolled to make room for an answer, in page pixels: within what the
/// page check can match (half a screen), so that how far it really scrolled can be measured
const MOST_AUTO_SCROLL: u32 = 440;

/// Scroll the page up by about `by` pixels, as a finger would: a slow drag up the page,
/// held still at the end so that it does not fling on. Done to the right of the toolbar
/// and of the AI panel, on the page.
fn scroll_page_up(by: u32) -> Result<()> {
    let by = by.min(MOST_AUTO_SCROLL) as i32;
    let (x, start_y) = (VIRTUAL_WIDTH as i32 / 2 + 80, 920);
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async {
            let mut touch = Touch::new(false, TriggerCorner::UpperRight)?;
            touch.touch_start((x, start_y)).await?;
            let steps = (by / 10).max(4);
            for step in 1..=steps {
                touch.goto_xy((x, start_y - by * step / steps)).await?;
                sleep(Duration::from_millis(12)).await;
            }
            // Held still before letting go, so it stops where it is
            sleep(Duration::from_millis(400)).await;
            touch.touch_stop().await?;
            // Time for the page to be drawn where it is now
            sleep(Duration::from_millis(500)).await;
            Ok(())
        })
    })
}

/// Turn to the next page (the previous one if not `forward`), as a finger would: a quick
/// swipe across the page. On the last page of a notebook, turning on adds a new page.
fn turn_page(forward: bool) -> Result<()> {
    let y = VIRTUAL_HEIGHT as i32 / 2;
    let (from, to) = if forward { (700, 180) } else { (180, 700) };
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async {
            let mut touch = Touch::new(false, TriggerCorner::UpperRight)?;
            touch.touch_start((from, y)).await?;
            sleep(Duration::from_millis(30)).await;
            for step in 1..=10 {
                touch.goto_xy((from + (to - from) * step / 10, y)).await?;
                sleep(Duration::from_millis(10)).await;
            }
            touch.touch_stop().await?;
            // Time for the page to be drawn: a new one takes a moment to be made
            sleep(Duration::from_millis(1500)).await;
            Ok(())
        })
    })
}

/// Add a new page after the last one, and go to it, as a finger would: a swipe across the last
/// page brings up the new-page button at the right edge, which is then tapped
fn add_page_at_end() -> Result<()> {
    let y = VIRTUAL_HEIGHT as i32 / 2;
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async {
            let mut touch = Touch::new(false, TriggerCorner::UpperRight)?;
            touch.touch_start((700, y)).await?;
            for step in 0..=20 {
                touch.goto_xy((700 - 600 * step / 20, y)).await?;
                sleep(Duration::from_millis(10)).await;
            }
            touch.touch_stop().await?;
            sleep(Duration::from_millis(300)).await;
            touch.touch_start((700, y + 2)).await?;
            sleep(Duration::from_millis(100)).await;
            touch.touch_stop().await?;
            // Time for the new page to be made and shown
            sleep(Duration::from_millis(1800)).await;
            Ok(())
        })
    })
}

/// Where something the model saw at `near_y` is, after the page scrolled `scrolled_by` pixels;
/// nowhere if it is no longer on the screen
fn scrolled(near_y: Option<u32>, scrolled_by: Option<i32>) -> Option<u32> {
    let y = near_y? as i32 + scrolled_by?;
    (0..VIRTUAL_HEIGHT as i32).contains(&y).then_some(y as u32)
}

/// The write_note tool: the model gives the words, and they are placed and written in handwriting.
fn register_write_note(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::note_layout::{note_shortfall_at_full_size, place_note, NoteKind};

    engine.register_tool(
        "write_note",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_write_note.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let Some(text) = arguments["text"].as_str().filter(|text| !text.trim().is_empty()) else {
                log::error!("write_note tool called without any text");
                return;
            };
            // Models asked for a list with line breaks sometimes write them out as \n
            let text = &ghostwriter::note_layout::with_line_breaks(text);
            let kind = NoteKind::from_name(arguments["kind"].as_str().unwrap_or("answer"));
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let row_number = arguments["row"].as_u64().map(|row| row as u32);
            info!("Writing a {:?} about {:?} in row {:?}, near y={:?}: {}", kind, arguments["about"].as_str().unwrap_or(""), row_number, near_y, text);
            let about = arguments["about"].as_str().unwrap_or("");
            let written = Written {
                kind: if kind == NoteKind::Correction { "correction" } else { "answer" },
                about,
                wrote: text.to_string(),
            };
            writer.write(written, |page, scrolled_by| {
                let row = row_number.and_then(|number| ghostwriter::marking::row_now(number, scrolled_by, &page.rows));
                // A correction goes beside its own row, where lines are too close to tell apart
                if let (NoteKind::Correction, Some(row)) = (kind, row) {
                    let fix = ghostwriter::marking::AnswerMark { item: String::new(), near_y: row.middle(), right: false, fix: text.to_string() };
                    return (ghostwriter::marking::place_marks_beside(&[(fix, Some(row))], &page.lines).svg(), 0);
                }
                let near_y = row.map(|row| row.middle()).or_else(|| scrolled(near_y, scrolled_by));
                let lines = &page.lines;
                (place_note(kind, text, near_y, lines).svg(), note_shortfall_at_full_size(kind, text, near_y, lines))
            });
        }),
    );
    Ok(())
}

/// The write_table tool: the model gives the headings and rows, and the table is ruled and written in handwriting.
/// The most tables written for one request
const MOST_TABLES_AT_ONCE: usize = 4;

fn register_write_table(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::note_layout::{place_tables, tables_shortfall_at_full_size, Table};

    let strings = |value: &serde_json::Value| -> Vec<String> {
        value
            .as_array()
            .map(|cells| cells.iter().map(|cell| cell.as_str().map_or_else(|| cell.to_string(), str::to_string)).collect())
            .unwrap_or_default()
    };

    engine.register_tool(
        "write_table",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_write_table.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            // A list of tables; or, as the tool used to be, one table's parts on their own
            let one = || std::iter::once(&arguments);
            let tables: Vec<&serde_json::Value> = match arguments["tables"].as_array() {
                Some(tables) if !tables.is_empty() => tables.iter().take(MOST_TABLES_AT_ONCE).collect(),
                _ => one().collect(),
            };
            let about = arguments["about"].as_str().unwrap_or("");
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);

            let tables: Vec<Table> = tables
                .iter()
                .filter_map(|table| {
                    let headers = strings(&table["headers"]);
                    let rows: Vec<Vec<String>> = table["rows"].as_array().map(|rows| rows.iter().map(strings).collect()).unwrap_or_default();
                    if rows.is_empty() {
                        log::error!("write_table tool called with a table without any rows");
                        return None;
                    }
                    Some(Table::new(table["title"].as_str(), &headers, &rows))
                })
                .collect();
            if tables.is_empty() {
                return;
            }
            for (index, table) in tables.iter().enumerate() {
                info!(
                    "Writing table {} of {} about {:?} near y={:?}: {:?}, {} columns, {} rows",
                    index + 1,
                    tables.len(),
                    about,
                    near_y,
                    table.title,
                    table.headers.len(),
                    table.rows.len()
                );
            }
            // Remembered as their titles and rows, each as its cells
            let wrote = tables
                .iter()
                .map(|table| {
                    let cells = std::iter::once(table.headers.join(" | ")).chain(table.rows.iter().map(|row| row.join(" | "))).collect::<Vec<_>>().join("; ");
                    format!("{}{}", table.title.as_ref().map(|title| format!("{title}: ")).unwrap_or_default(), cells)
                })
                .collect::<Vec<_>>()
                .join(" / ");
            let written = Written { kind: "table", about, wrote };
            // All together, side by side where they fit, in one go
            writer.write(written, |page, scrolled_by| {
                let near_y = scrolled(near_y, scrolled_by);
                let lines = &page.lines;
                (place_tables(&tables, near_y, lines).svg(), tables_shortfall_at_full_size(&tables, near_y, lines))
            });
        }),
    );
    Ok(())
}

/// The mark_work tool: the model marks the writer's answers, right or wrong, and the marks are
/// written beside them: a tick, or a short fix.
fn register_mark_work(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::marking::{place_marks_beside, rows_for_marks, AnswerMark};

    engine.register_tool(
        "mark_work",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_mark_work.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let about = arguments["about"].as_str().unwrap_or("");
            // Each mark, with the row it is for, if the model said
            let marks: Vec<(AnswerMark, Option<u32>)> = arguments["marks"]
                .as_array()
                .map(|marks| {
                    marks
                        .iter()
                        .map(|mark| {
                            let item = match &mark["item"] {
                                serde_json::Value::String(item) => item.clone(),
                                serde_json::Value::Null => String::new(),
                                other => other.to_string(),
                            };
                            let answer = AnswerMark {
                                item,
                                near_y: mark["near_y"].as_u64().unwrap_or(0) as u32,
                                right: mark["right"].as_bool().unwrap_or(false),
                                fix: mark["fix"].as_str().unwrap_or("").to_string(),
                            };
                            (answer, mark["row"].as_u64().map(|row| row as u32))
                        })
                        .filter(|(mark, _)| mark.right || !mark.fix.trim().is_empty())
                        .collect()
                })
                .unwrap_or_default();
            if marks.is_empty() {
                log::error!("mark_work tool called without any marks");
                return;
            }
            let right = marks.iter().filter(|(mark, _)| mark.right).count();
            info!("Marking {} answers about {:?}: {} right, {} wrong", marks.len(), about, right, marks.len() - right);
            for (mark, row) in &marks {
                info!("  {} (row {:?}, y {}): {}", mark.item, row, mark.near_y, if mark.right { "right".to_string() } else { mark.fix.clone() });
            }
            let wrote = marks
                .iter()
                .map(|(mark, _)| format!("{}: {}", mark.item, if mark.right { "right".to_string() } else { mark.fix.clone() }))
                .collect::<Vec<_>>()
                .join("; ");
            let written = Written { kind: "marks", about, wrote };
            writer.write(written, |page, scrolled_by| {
                let numbers: Vec<Option<u32>> = marks.iter().map(|(_, row)| *row).collect();
                let heights: Vec<u32> = marks.iter().map(|(mark, _)| mark.near_y).collect();
                let rows = rows_for_marks(&numbers, &heights, scrolled_by, &page.rows);
                let placed: Vec<(AnswerMark, Option<ghostwriter::note_layout::WrittenLine>)> = marks.iter().map(|(mark, _)| mark.clone()).zip(rows).collect();
                // Never short of room: the marks go beside answers already on the screen, and
                // scrolling would only take those away
                (place_marks_beside(&placed, &page.lines).svg(), 0)
            });
        }),
    );
    Ok(())
}

/// The roll_dice tool: the model asks for dice, they are rolled for real and written under the
/// writing, and the model is asked once more, to say what they mean.
fn register_roll_dice(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::note_layout::{note_shortfall_at_full_size, place_note, NoteKind};
    use ghostwriter::tabletop::Dice;

    engine.register_tool(
        "roll_dice",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_roll_dice.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let about = arguments["about"].as_str().unwrap_or("");
            let mut lines = Vec::new();
            for roll in arguments["rolls"].as_array().cloned().unwrap_or_default() {
                let spec = roll["dice"].as_str().unwrap_or("");
                let Some(dice) = Dice::parse(spec) else {
                    log::error!("roll_dice asked for dice that are not dice: {:?}", spec);
                    continue;
                };
                let rolled = dice.roll();
                let what = roll["for"].as_str().map(str::trim).filter(|what| !what.is_empty());
                let mut line = match what {
                    Some(what) => format!("{what}: {}", rolled.describe()),
                    None => rolled.describe(),
                };
                if let Some(target) = roll["target"].as_i64() {
                    let made_it = rolled.total() as i64 >= target;
                    line.push_str(&format!(" (needs {target}: {})", if made_it { "success" } else { "fail" }));
                }
                lines.push(line);
            }
            if lines.is_empty() {
                log::error!("roll_dice tool called without any dice to roll");
                return;
            }
            let text = lines.join("\n");
            info!("Rolled for {:?}: {}", about, lines.join("; "));
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let row_number = arguments["row"].as_u64().map(|row| row as u32);
            let written = Written { kind: "dice", about, wrote: text.clone() };
            let wrote = writer.write(written, |page, scrolled_by| {
                let row = row_number.and_then(|number| ghostwriter::marking::row_now(number, scrolled_by, &page.rows));
                let near_y = row.map(|row| row.middle()).or_else(|| scrolled(near_y, scrolled_by));
                (place_note(NoteKind::Answer, &text, near_y, &page.lines).svg(), note_shortfall_at_full_size(NoteKind::Answer, &text, near_y, &page.lines))
            });
            // What follows is checked against the page with the roll on it
            if wrote {
                writer.look_again();
            }
            coordinator::dice_rolled(lines);
        }),
    );
    Ok(())
}

/// The make_character tool: the model chooses who the character is, the ability scores are
/// rolled for real (unless the character has some already), and the sheet is written: into the
/// official character sheet if it is open on the screen, or else as tables. The character is
/// remembered, and the page kept as the notebook's character sheet.
fn register_make_character(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::note_layout::{place_tables, tables_shortfall_at_full_size};
    use ghostwriter::tabletop::{ability, Character, CharacterRequest, Weapon};

    engine.register_tool(
        "make_character",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_make_character.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let text = |name: &str| arguments[name].as_str().unwrap_or("").trim().to_string();
            let list = |name: &str| -> Vec<String> {
                arguments[name].as_array().map(|items| items.iter().filter_map(|item| item.as_str()).map(|item| item.trim().to_string()).filter(|item| !item.is_empty()).collect()).unwrap_or_default()
            };
            let bonuses = arguments["bonuses"]
                .as_array()
                .map(|bonuses| bonuses.iter().filter_map(|bonus| Some((bonus["ability"].as_str()?.to_string(), bonus["amount"].as_i64()? as i32))).collect())
                .unwrap_or_default();
            let weapons = arguments["weapons"]
                .as_array()
                .map(|weapons| {
                    weapons
                        .iter()
                        .filter_map(|weapon| {
                            Some(Weapon {
                                name: weapon["name"].as_str()?.trim().to_string(),
                                ability: weapon["ability"].as_str().unwrap_or("STR").to_string(),
                                damage: weapon["damage"].as_str().unwrap_or("").to_string(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            // Scores the character has already, if all six are given
            let mut scores = [0u32; 6];
            let mut given = 0;
            for score in arguments["scores"].as_array().cloned().unwrap_or_default() {
                if let (Some(index), Some(value)) = (score["ability"].as_str().and_then(ability), score["score"].as_u64()) {
                    scores[index] = (value as u32).clamp(1, 30);
                    given += 1;
                }
            }
            let request = CharacterRequest {
                name: Some(text("name")).filter(|name| !name.is_empty()).unwrap_or_else(|| "Adventurer".to_string()),
                sex: text("sex"),
                look: text("look"),
                race: text("race"),
                class: text("class"),
                level: arguments["level"].as_u64().unwrap_or(1) as u32,
                background: text("background"),
                alignment: text("alignment"),
                ability_order: list("ability_order"),
                bonuses,
                armor_class: arguments["armor_class"].as_u64().map(|ac| ac as u32),
                speed: arguments["speed"].as_u64().map(|speed| speed as u32),
                skills: list("skills"),
                equipment: list("equipment"),
                features: list("features"),
                weapons,
                languages: list("languages"),
                proficiencies: list("proficiencies"),
                personality: text("personality"),
                ideals: text("ideals"),
                bonds: text("bonds"),
                flaws: text("flaws"),
                gold: arguments["gold"].as_u64().map(|gold| gold as u32),
                scores: (given == 6 && scores.iter().all(|&score| score > 0)).then_some(scores),
            };
            let character = Character::roll(request);
            info!("Made a character; the ability scores rolled were {:?}: {}", character.rolled, character.summary());
            writer.write_character(&character, arguments["near_y"].as_u64().map(|y| y as u32), true, |page, near_y| {
                let tables = character.tables();
                (place_tables(&tables, near_y, &page.lines).svg(), tables_shortfall_at_full_size(&tables, near_y, &page.lines))
            });
        }),
    );
    Ok(())
}

/// The fill_character_sheet tool: a character made before, written into the official character
/// sheet open on the screen.
fn register_fill_character_sheet(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::note_layout::{note_shortfall_at_full_size, place_note, NoteKind};
    use ghostwriter::tabletop::Character;

    engine.register_tool(
        "fill_character_sheet",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_fill_character_sheet.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let kept = writer.memory.as_ref().zip(ghostwriter::memory::current_place()).and_then(|(memory, place)| memory.character_anywhere(&place.notebook_id, name));
            let Some(character) = kept.and_then(|kept| serde_json::from_value::<Character>(kept).ok()) else {
                info!("No character {:?} kept in this notebook to fill the sheet with", name);
                let text = "I have no character of that name in this notebook yet: ask me to make one (with the stats you have), then to fill in the sheet.";
                writer.write(Written { kind: "answer", about: "fill in the character sheet", wrote: text.to_string() }, |page, scrolled_by| {
                    let near_y = scrolled(near_y, scrolled_by);
                    (place_note(NoteKind::Answer, text, near_y, &page.lines).svg(), note_shortfall_at_full_size(NoteKind::Answer, text, near_y, &page.lines))
                });
                return;
            };
            info!("Filling in the official sheet with {}", character.request.name);
            writer.write_character(&character, near_y, false, |page, near_y| {
                let text = "To fill it in, open page 1 of the D&D 5e Character Sheet so the whole page shows, and ask again.";
                (place_note(NoteKind::Answer, text, near_y, &page.lines).svg(), note_shortfall_at_full_size(NoteKind::Answer, text, near_y, &page.lines))
            });
        }),
    );
    Ok(())
}

/// Write an answer under the writing it is about: by its row number, or else near `near_y`.
/// Whether it was written; if it was, what follows is checked against the page with it on.
fn write_answer(writer: &NoteWriter, kind: &str, about: &str, text: &str, row_number: Option<u32>, near_y: Option<u32>) -> bool {
    use ghostwriter::note_layout::{note_shortfall_at_full_size, place_note, NoteKind};
    info!("Writing an answer about {:?}: {}", about, text);
    let written = Written { kind, about, wrote: text.to_string() };
    let wrote = writer.write(written, |page, scrolled_by| {
        let row = row_number.and_then(|number| ghostwriter::marking::row_now(number, scrolled_by, &page.rows));
        let near_y = row.map(|row| row.middle()).or_else(|| scrolled(near_y, scrolled_by));
        (place_note(NoteKind::Answer, text, near_y, &page.lines).svg(), note_shortfall_at_full_size(NoteKind::Answer, text, near_y, &page.lines))
    });
    if wrote {
        writer.look_again();
    }
    wrote
}

/// Where the writing a tool call is about is: its row number and how far down the page it is
fn asked_where(arguments: &serde_json::Value) -> (Option<u32>, Option<u32>) {
    (arguments["row"].as_u64().map(|row| row as u32), arguments["near_y"].as_u64().map(|y| y as u32))
}

/// The draw_map tool: the model says what is where on a battle map or room map, in squares, and
/// the map is drawn on the next empty page; its note (what happens) is written under the writing.
fn register_draw_map(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::maps::MapRequest;

    engine.register_tool(
        "draw_map",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_draw_map.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let mut request: MapRequest = match serde_json::from_value(arguments.clone()) {
                Ok(request) => request,
                Err(e) => {
                    log::error!("draw_map was given a map that could not be read: {}", e);
                    MapRequest { title: arguments["title"].as_str().unwrap_or("").to_string(), ..Default::default() }
                }
            };
            let about = arguments["about"].as_str().unwrap_or("");
            let (row, near_y) = asked_where(&arguments);
            let summary = request.summary();
            info!("Drawing a map: {}", summary);
            log::debug!("The map asked for: {}", arguments);

            // The last map drawn for this notebook (and, drawn in it, a picture of its page): if this
            // is the same map with people moved, only where they stand changes
            let map_path = writer.memory.as_ref().zip(ghostwriter::memory::current_place()).map(|(memory, place)| memory.map_path(&place.notebook_id));
            let last: Option<MapOnPage> = map_path.as_ref().and_then(|path| std::fs::read_to_string(path).ok()).and_then(|text| serde_json::from_str(&text).ok());
            // A map with the last one's title is that map, with people moved: everything but where
            // they stand is kept as it was drawn, however the model described it this time
            if let Some(last) = &last {
                if !request.title.trim().is_empty() && request.title.trim().eq_ignore_ascii_case(last.map.title.trim()) {
                    let tokens = std::mem::take(&mut request.tokens);
                    request = MapRequest { tokens, ..last.map.clone() };
                }
            }

            // A page of the companion PDF, in full colour: a map with people moved is a new page
            if writer.companion {
                if let Some(page) = map_to_companion(&writer, &request) {
                    let note = format!("(Map: page {} of \"{}\".)", page.page, page.document);
                    let compact = serde_json::to_string(&request).unwrap_or_default();
                    let written = Written { kind: "map", about: request.title.trim(), wrote: format!("{}, page {} of the companion PDF\nAs drawn: {compact}", request.summary(), page.page) };
                    if write_answer(&writer, "answer", about, &note, row, near_y) {
                        writer.remember(written);
                    }
                    keep_map(map_path.as_deref(), &MapOnPage { map: request.clone(), page: None });
                    return;
                }
            }

            // The story is the game master's to tell: only where the map is, is written here
            let note = "(Map on the next page.)".to_string();
            if !write_answer(&writer, "answer", about, &note, row, near_y) && !writer.how.no_draw {
                return;
            }
            let changes = last.as_ref().and_then(|last| Some((request.changes_from(&last.map)?, last.page.as_ref()?)));
            if let Some((areas, _)) = &changes {
                info!("The same map as last time: {} squares changed", areas.len());
            }
            let compact = serde_json::to_string(&request).unwrap_or_default();
            let summary = request.summary();
            let written = Written { kind: "map", about: request.title.trim(), wrote: format!("{summary}\nAs drawn: {compact}") };
            let drawn = writer.work_on_next_page(written, |page, picture| {
                if let Some((areas, last_page)) = &changes {
                    if last_page.changed_share(picture) < MAP_PAGE_MATCH {
                        info!("Found the map's page: changing it");
                        // Rubbed out inside the squares, so as to spare the walls and grid on
                        // their edges, and drawn again a little past them
                        let erase = areas.iter().map(|&(l, t, r, b)| (l + 3.0, t + 3.0, r - 3.0, b - 3.0)).collect();
                        let redraw: Vec<_> = areas.iter().map(|&(l, t, r, b)| (l - 2.0, t - 2.0, r + 2.0, b + 2.0)).collect();
                        return Some(PageWork::Update { erase, svg: request.svg_within(&redraw) });
                    }
                }
                page.lines.is_empty().then(|| PageWork::Draw(request.svg()))
            });
            match drawn {
                Some(page) => keep_map(map_path.as_deref(), &MapOnPage { map: request.clone(), page: Some(page) }),
                None => info!("The map was not drawn"),
            }
        }),
    );
    Ok(())
}

/// The last map drawn for a notebook: what was asked for, and a picture of its page as drawn
#[derive(serde::Serialize, serde::Deserialize)]
struct MapOnPage {
    map: ghostwriter::maps::MapRequest,
    /// A picture of its page, if it was drawn in the notebook (not put in the companion PDF)
    #[serde(default)]
    page: Option<ghostwriter::page_check::Snapshot>,
}

/// Keep the last map drawn for the notebook, for the next one to build on
fn keep_map(path: Option<&std::path::Path>, map: &MapOnPage) {
    let Some(path) = path else { return };
    let kept = serde_json::to_string(map).map_err(anyhow::Error::from).and_then(|json| {
        std::fs::create_dir_all(path.parent().unwrap())?;
        Ok(std::fs::write(path, json)?)
    });
    if let Err(e) = kept {
        log::error!("Could not keep the map: {}", e);
    }
}

/// A page of the companion PDF, as the portrait server made it
#[derive(serde::Deserialize)]
struct CompanionPage {
    document: String,
    page: u32,
    uploaded: bool,
    #[serde(default)]
    error: String,
}

/// Ask the portrait server to add a page to the companion PDF (`what`: "portrait" or "page") and
/// send it to the cloud. The page, if it was sent.
fn to_companion(image_url: &str, what: &str, body: &serde_json::Value) -> Result<CompanionPage> {
    let page: CompanionPage = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async {
            let response = reqwest::Client::builder()
                .timeout(Duration::from_secs(240))
                .build()?
                .post(format!("{image_url}/companion/{what}"))
                .json(body)
                .send()
                .await?
                .error_for_status()?;
            anyhow::Ok(response.json().await?)
        })
    })?;
    if !page.uploaded {
        anyhow::bail!("page {} of \"{}\" was made but not sent to the cloud: {}", page.page, page.document, page.error);
    }
    Ok(page)
}

/// A map, in full colour, as a page of the companion PDF. None if it could not be sent.
fn map_to_companion(writer: &NoteWriter, request: &ghostwriter::maps::MapRequest) -> Option<CompanionPage> {
    use base64::Engine as _;
    let image_url = writer.image_url.as_deref()?;
    let png = ghostwriter::util::render_svg(&request.svg(), VIRTUAL_WIDTH * 2, VIRTUAL_HEIGHT * 2)
        .and_then(|pixmap| pixmap.encode_png().map_err(|e| anyhow::anyhow!("{}", e)));
    let png = match png {
        Ok(png) => png,
        Err(e) => {
            log::error!("Could not make the map into a picture: {}", e);
            return None;
        }
    };
    let place = ghostwriter::memory::current_place();
    let body = serde_json::json!({
        "notebook_id": place.as_ref().map(|place| place.notebook_id.clone()).unwrap_or_default(),
        "notebook": place.as_ref().map(|place| place.notebook_name.clone()).unwrap_or_default(),
        "folder": place.as_ref().map(|place| ghostwriter::memory::folder_path(std::path::Path::new(ghostwriter::memory::XOCHITL_DIR), &place.notebook_id)).unwrap_or_default(),
        "title": "",
        "caption": "",
        "png": base64::engine::general_purpose::STANDARD.encode(png),
    });
    match to_companion(image_url, "page", &body) {
        Ok(page) => {
            info!("Map \"{}\" sent as page {} of \"{}\"", request.title, page.page, page.document);
            Some(page)
        }
        Err(e) => {
            log::error!("Could not put the map in the companion PDF, so drawing it here: {}", e);
            None
        }
    }
}

/// Ask the portrait server for a picture of someone, as black lines on nothing: a PNG
fn make_portrait(image_url: &str, name: &str, look: &str) -> Result<Vec<u8>> {
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async {
            let response = reqwest::Client::builder()
                .timeout(Duration::from_secs(180))
                .build()?
                .post(format!("{image_url}/portrait"))
                .json(&serde_json::json!({ "name": name, "look": look }))
                .send()
                .await?
                .error_for_status()?;
            Ok(response.bytes().await?.to_vec())
        })
    })
}

/// How a kept character looks, for a portrait: who they are first, then the model's description
fn portrait_description(request: &ghostwriter::tabletop::CharacterRequest, look: &str) -> String {
    let person = match request.sex.trim().to_ascii_lowercase().as_str() {
        "male" | "man" | "m" | "boy" => "man",
        "female" | "woman" | "f" | "girl" => "woman",
        _ => "",
    };
    let mut parts: Vec<String> = Vec::new();
    let who = format!("{} {} {}", request.race.trim(), request.class.trim(), person).split_whitespace().collect::<Vec<_>>().join(" ");
    if !who.is_empty() {
        parts.push(who);
    }
    if !request.look.trim().is_empty() {
        parts.push(request.look.trim().to_string());
    }
    // The model's words, without any that would make them the other sex
    let other: &[&str] = match person {
        "man" => &["woman", "female", "girl", "lady", "she", "her"],
        "woman" => &["man", "male", "boy", "he", "his", "him", "bearded", "beard"],
        _ => &[],
    };
    let rest: Vec<&str> = look
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty() && !part.split_whitespace().any(|word| other.contains(&word.trim_matches(|c: char| !c.is_alphanumeric()).to_ascii_lowercase().as_str())))
        .collect();
    if !rest.is_empty() {
        parts.push(rest.join(", "));
    }
    parts.join(", ")
}

/// A page with a portrait on it: the name at the top, the picture, and what they look like under it
fn portrait_page(name: &str, look: &str, png: &[u8]) -> String {
    use base64::Engine as _;
    use ghostwriter::note_layout::{escape_xml, wrap};
    let font = ghostwriter::util::HANDWRITING_FONT;
    let picture = base64::engine::general_purpose::STANDARD.encode(png);
    let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="768" height="1024">"#);
    svg.push_str(&format!(r#"<text x="76" y="100" font-family="{font}" font-size="36" fill="black">{}</text>"#, escape_xml(name)));
    svg.push_str(&format!(r#"<image x="96" y="124" width="600" height="600" preserveAspectRatio="xMidYMid meet" href="data:image/png;base64,{picture}"/>"#));
    for (i, line) in wrap(look, 640, 24).iter().take(8).enumerate() {
        svg.push_str(&format!(r#"<text x="76" y="{}" font-family="{font}" font-size="24" fill="black">{}</text>"#, 770 + i * 30, escape_xml(line)));
    }
    svg.push_str("</svg>");
    svg
}

/// The draw_portrait tool: a picture of a character is made on the PC's portrait server, from
/// what the model says they look like, and drawn as line art on the next empty page
fn register_draw_portrait(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "draw_portrait",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_draw_portrait.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let name = arguments["name"].as_str().unwrap_or("").trim().to_string();
            let look = arguments["look"].as_str().unwrap_or("").trim().to_string();
            let about = arguments["about"].as_str().unwrap_or("");
            let (row, near_y) = asked_where(&arguments);
            let Some(image_url) = writer.image_url.clone() else {
                write_answer(&writer, "answer", about, "I can't draw portraits: no portrait server is set (image_url).", row, near_y);
                return;
            };
            // A character kept in memory is drawn as they are: their sex, race and class first,
            // where the picture's model heeds them most
            let kept = writer
                .memory
                .as_ref()
                .zip(ghostwriter::memory::current_place())
                .and_then(|(memory, place)| memory.character_anywhere(&place.notebook_id, Some(name.as_str())))
                .and_then(|kept| serde_json::from_value::<ghostwriter::tabletop::Character>(kept).ok())
                .filter(|character| character.request.name.trim().eq_ignore_ascii_case(name.trim()));
            let described = match &kept {
                Some(character) => portrait_description(&character.request, &look),
                None => look.clone(),
            };
            info!("Making a portrait of {}: {}", name, described);
            let started = std::time::Instant::now();

            // In full colour, as a page of the companion PDF; drawn in the notebook if that fails
            if writer.companion {
                let place = ghostwriter::memory::current_place();
                let body = serde_json::json!({
                    "notebook_id": place.as_ref().map(|place| place.notebook_id.clone()).unwrap_or_default(),
                    "notebook": place.as_ref().map(|place| place.notebook_name.clone()).unwrap_or_default(),
        "folder": place.as_ref().map(|place| ghostwriter::memory::folder_path(std::path::Path::new(ghostwriter::memory::XOCHITL_DIR), &place.notebook_id)).unwrap_or_default(),
                    "name": name,
                    "look": described,
                    "caption": look,
                });
                match to_companion(&image_url, "portrait", &body) {
                    Ok(page) => {
                        info!("Portrait of {} sent as page {} of \"{}\" in {:.1}s", name, page.page, page.document, started.elapsed().as_secs_f32());
                        let note = format!("(Portrait of {name}: page {} of \"{}\".)", page.page, page.document);
                        if write_answer(&writer, "answer", about, &note, row, near_y) {
                            writer.remember(Written { kind: "portrait", about: &name, wrote: format!("Portrait of {name}, page {} of the companion PDF: {look}", page.page) });
                        }
                        return;
                    }
                    Err(e) => log::error!("Could not put the portrait in the companion PDF, so drawing it here: {}", e),
                }
            }
            let png = match make_portrait(&image_url, &name, &described) {
                Ok(png) => png,
                Err(e) => {
                    log::error!("Could not make the portrait at {}: {}", image_url, e);
                    write_answer(&writer, "answer", about, "I couldn't make the portrait: the picture server on the PC isn't answering.", row, near_y);
                    return;
                }
            };
            info!("Portrait made in {:.1}s ({} bytes)", started.elapsed().as_secs_f32(), png.len());
            if let Some(memory) = &writer.memory {
                let path = memory.portrait_path(&name);
                if let Err(e) = std::fs::create_dir_all(path.parent().unwrap()).and_then(|()| std::fs::write(&path, &png)) {
                    log::error!("Could not keep the portrait: {}", e);
                }
            }

            let note = format!("(Portrait of {name} on the next page.)");
            if !write_answer(&writer, "answer", about, &note, row, near_y) && !writer.how.no_draw {
                return;
            }
            let written = Written { kind: "portrait", about: &name, wrote: format!("Portrait of {name}: {look}") };
            let page = portrait_page(&name, &look, &png);
            if writer.work_on_next_page(written, |writing, _| writing.lines.is_empty().then(|| PageWork::Draw(page.clone()))).is_none() {
                info!("The portrait was not drawn");
            }
        }),
    );
    Ok(())
}

/// Write with the pen as it is, without setting it up through the palette. The strokes
/// are planned for the pen named in the config, which only sets how close together they are.
/// If the palette shows the text tool, the eraser or the selection tool selected, the
/// first pen is selected for the writing, with a tap, and the tool selected again after.
fn write_with_selected_pen(svg: &str, pen: &Mutex<Pen>, how: &SvgDrawing) -> Result<()> {
    let other_tool = ghostwriter::touch::selected_palette_tool().filter(|&tool| tool >= 2);
    if let Some(tool) = other_tool {
        info!("The palette shows tool {} selected, not a pen: selecting the first pen to write with", tool);
        switch_tool(ghostwriter::touch::PenTool::Ballpoint)?;
        if !ghostwriter::touch::pen_tool_selected() {
            info!("Not writing: the pen could not be selected");
            return Ok(());
        }
    }

    let device_model = lock!(pen).device_model();
    let drawn = Drawing::plan(svg, device_model, how.pen.model()).and_then(|planned| lock!(pen).draw(&planned, false).map(|_| ()));

    if let Some(tool) = other_tool {
        if let Err(e) = switch_tool(ghostwriter::touch::PenTool::Other(tool)) {
            log::error!("Failed to select tool {} again: {}", tool, e);
        }
    }
    drawn
}

/// Select a tool in the palette, with a Touch of its own (the trigger task may hold the shared one)
fn switch_tool(tool: ghostwriter::touch::PenTool) -> Result<()> {
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async { Touch::new(false, TriggerCorner::UpperRight)?.switch_to_tool(tool).await.map(|_| ()) })
    })
}

/// The lines of writing on the page, and a snapshot of the screen they were found on:
/// from `input_png` when testing with one (and no snapshot), otherwise from the screen.
/// The writing on the screen: as lines (blocks of writing, for placing things under it) and
/// as rows (each line of writing, even where lines touch, for marking them)
#[derive(Debug, Default)]
struct PageWriting {
    lines: Vec<ghostwriter::note_layout::WrittenLine>,
    rows: Vec<ghostwriter::note_layout::WrittenLine>,
}

fn page_lines(input_png: Option<&str>, test_mode: bool) -> Result<(PageWriting, Option<ghostwriter::page_check::Snapshot>)> {
    use ghostwriter::marking::{find_rows, is_ink};
    use ghostwriter::note_layout::find_lines;

    if let Some(input_png) = input_png {
        let image = image::open(input_png)?.to_rgb8();
        let inked = |x, y| image.get_pixel_checked(x, y).is_some_and(|pixel| is_ink((pixel[0], pixel[1], pixel[2])));
        return Ok((PageWriting { lines: find_lines(inked), rows: find_rows(inked) }, None));
    }
    if test_mode {
        return Ok((PageWriting::default(), None));
    }
    // Give the screen a moment to show any progress note gone
    std::thread::sleep(Duration::from_millis(400));
    let mut screenshot = Screenshot::new()?;
    screenshot.take_screenshot()?;
    let inked = |x, y| screenshot.get_pixel(x, y).is_some_and(is_ink);
    let page = PageWriting { lines: find_lines(inked), rows: find_rows(inked) };
    Ok((page, Some(ghostwriter::page_check::Snapshot::of(|x, y| screenshot.get_pixel(x, y)))))
}

fn register_draw_text(engine: &mut Box<dyn LLMEngine>, keyboard: Arc<Mutex<Keyboard>>, config: &Config) -> Result<()> {
    use serde_json::Value as json;

    // Register draw_text tool
    let output_file = config.output_file.clone();
    let no_draw = config.no_draw;
    let keyboard_clone = Arc::clone(&keyboard);

    // With a streamed response, the text is typed as the model writes it
    let live = (config.stream && !no_draw).then(|| {
        Arc::new(Mutex::new(LiveTyping {
            keyboard: Arc::clone(&keyboard),
            typed: 0,
        }))
    });
    let live_clone = live.clone();

    let tool_config_draw_text = load_config("tool_draw_text.json")?;
    engine.register_tool(
        "draw_text",
        serde_json::from_str::<serde_json::Value>(tool_config_draw_text.as_str())?,
        Box::new(move |arguments: json| {
            let text = match arguments["text"].as_str() {
                Some(t) => t,
                None => {
                    log::error!("draw_text tool called without valid 'text' argument");
                    return;
                }
            };
            if let Some(output_file) = &output_file {
                if let Err(e) = std::fs::write(output_file, text) {
                    log::error!("Failed to write output file: {}", e);
                }
            }
            if !no_draw {
                // What is left of text that was typed as it arrived, or else all of it
                let typed = match &live_clone {
                    Some(live) => lock!(live).finish(text),
                    None => draw_text(text, &mut lock!(keyboard_clone)),
                };
                if let Err(e) = typed {
                    log::error!("Failed to draw text: {}", e);
                }
            }
        }),
    );
    if let Some(live) = live {
        engine.watch_tool_arguments(
            "draw_text",
            Box::new(move |arguments: Option<&str>| match arguments {
                Some(arguments) => lock!(live).arguments_so_far(arguments),
                // The response ended early: what was typed stays, and the next text starts afresh
                None => lock!(live).typed = 0,
            }),
        );
    }

    Ok(())
}

fn register_draw_svg(
    engine: &mut Box<dyn LLMEngine>,
    keyboard: Arc<Mutex<Keyboard>>,
    pen: Arc<Mutex<Pen>>,
    config: &Config,
    pen_activity: Arc<PenActivity>,
) -> Result<()> {
    use serde_json::Value as json;

    {
        let output_file = config.output_file.clone();
        let how = SvgDrawing {
            save_bitmap: config.save_bitmap.clone(),
            no_draw: config.no_draw,
            test_mode: config.is_test_mode(),
            pen: DrawingPen::from_name(&config.pen)?,
            select_pen: !config.no_select_pen,
        };
        let keyboard_clone = Arc::clone(&keyboard);
        let pen_clone = Arc::clone(&pen);

        let mut tool_config_draw_svg = load_config("tool_draw_svg.json")?;
        if config.draws_in_colour() {
            info!("Telling the model it can draw in colour");
            tool_config_draw_svg = for_colour_display(&tool_config_draw_svg);
        }
        // With a streamed response, on a tablet that draws in strokes, the drawing is
        // begun while the model is still writing it
        let live = (config.stream && !how.no_draw && !how.test_mode && lock!(pen).device_model() == DeviceModel::RemarkablePaperPro)
            .then(|| Arc::new(Mutex::new(LiveDrawing::new(how.clone(), Arc::clone(&keyboard), Arc::clone(&pen)))));
        let live_clone = live.clone();

        engine.register_tool(
            "draw_svg",
            serde_json::from_str::<serde_json::Value>(tool_config_draw_svg.as_str())?,
            Box::new(move |arguments: json| {
                let mut live = live_clone.as_ref().map(|live| lock!(live));
                let svg_data = match arguments["svg"].as_str() {
                    Some(svg) => svg,
                    None => {
                        log::error!("draw_svg tool called without valid 'svg' argument");
                        if let Some(live) = live.as_mut() {
                            live.wind_up();
                        }
                        return;
                    }
                };
                if let Some(output_file) = &output_file {
                    if let Err(e) = std::fs::write(output_file, svg_data) {
                        log::error!("Failed to write output file: {}", e);
                    }
                }
                // Drawing now would get mixed up with the writer's own strokes; the next
                // pause in their writing brings a fresh answer instead
                let begun = live.as_ref().is_some_and(|live| live.begun);
                if !begun && pen_activity.interrupted() {
                    info!("Not drawing the answer: writing started again while it was being worked out");
                    return;
                }
                // What is left of a drawing that was begun as it arrived, or else the whole of it
                pen_activity.start_drawing();
                let drawn = match live.as_mut().filter(|live| live.begun) {
                    Some(live) => live.finish(svg_data),
                    None => draw_svg(svg_data, &keyboard_clone, &pen_clone, &how),
                };
                pen_activity.stop_drawing();
                if let Err(e) = drawn {
                    log::error!("Failed to draw SVG: {}", e);
                }
            }),
        );
        if let Some(live) = live {
            engine.watch_tool_arguments(
                "draw_svg",
                Box::new(move |arguments: Option<&str>| match arguments {
                    Some(arguments) => lock!(live).arguments_so_far(arguments),
                    // The response ended without the drawing being finished
                    None => lock!(live).wind_up(),
                }),
            );
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A config file path unique to this test, removed on drop
    struct TempConfig(PathBuf);

    impl TempConfig {
        fn new(name: &str, contents: &str) -> Self {
            let path = std::env::temp_dir().join(format!("ghostwriter-test-{}-{}.toml", std::process::id(), name));
            std::fs::write(&path, contents).unwrap();
            Self(path)
        }
    }

    impl Drop for TempConfig {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    const FILE_CONFIG: &str = r#"
        model = "model-from-file"
        prompt = "prompt-from-file.json"
        thinking_tokens = 1234
        log_level = "debug"
        trigger_corner = "LL"
        engine = "openai"
        no_draw = true
        no_svg = true
    "#;

    #[test]
    fn config_file_wins_over_unset_cli_args() {
        let file = TempConfig::new("file-wins", FILE_CONFIG);
        let args = Args::parse_from(["ghostwriter"]);
        let config = Config::load_from(&args, &file.0).unwrap();

        assert_eq!(config.model, "model-from-file");
        assert_eq!(config.prompt, "prompt-from-file.json");
        assert_eq!(config.thinking_tokens, 1234);
        assert_eq!(config.log_level, "debug");
        assert_eq!(config.trigger_corner, "LL");
        assert_eq!(config.engine.as_deref(), Some("openai"));
        assert!(config.no_draw);
        assert!(config.no_svg);
    }

    #[test]
    fn explicit_cli_args_win_over_config_file() {
        let file = TempConfig::new("cli-wins", FILE_CONFIG);
        let args = Args::parse_from([
            "ghostwriter",
            "--model",
            "model-from-cli",
            "--trigger-corner",
            "UL",
            "--thinking-tokens",
            "42",
            "--no-keyboard",
        ]);
        let config = Config::load_from(&args, &file.0).unwrap();

        assert_eq!(config.model, "model-from-cli");
        assert_eq!(config.trigger_corner, "UL");
        assert_eq!(config.thinking_tokens, 42);
        assert!(config.no_keyboard);
        // Not passed on the CLI, so still from the file
        assert_eq!(config.prompt, "prompt-from-file.json");
        assert!(config.no_draw);
    }

    #[test]
    fn defaults_apply_without_config_file() {
        let args = Args::parse_from(["ghostwriter"]);
        let missing = std::env::temp_dir().join(format!("ghostwriter-test-{}-missing.toml", std::process::id()));
        let config = Config::load_from(&args, &missing).unwrap();

        let defaults = Config::default();
        assert_eq!(config.model, defaults.model);
        assert_eq!(config.prompt, "general.json");
        assert_eq!(config.thinking_tokens, 5000);
        assert_eq!(config.trigger_corner, "UR");
        assert!(!config.no_draw);
    }
}
