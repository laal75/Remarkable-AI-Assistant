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

    /// Sets the pen to draw with: fineliner (the second pen in the palette, thin),
    /// ballpoint (the first pen, medium), or marker (the second pen as a thin marker: bold
    /// writing; marker-medium and marker-thick are bolder still) (default: fineliner)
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

    /// The open notebook's mode: give it one (both, answers, corrections, dnd), or "show" it; then exit
    #[arg(long)]
    #[serde(skip)]
    notebook_mode: Option<String>,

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

    // For the AI panel (gwctl mode): the open notebook's own mode, set or shown
    if let Some(mode) = &args.notebook_mode {
        let open = ghostwriter::memory::open_notebook_id(std::path::Path::new(ghostwriter::memory::XOCHITL_DIR));
        if mode != "show" {
            ghostwriter::notebook_mode::set(&config.memory_dir, open.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?, mode)?;
        }
        let shown = open.map(|notebook| ghostwriter::notebook_mode::of(&config.memory_dir, &notebook)).unwrap_or_else(|_| ghostwriter::notebook_mode::DEFAULT_MODE.to_string());
        println!("{shown}");
        return Ok(());
    }

    // The page is laid out for the tablet it was built for: the Paper Pro Move's is smaller
    let device = DeviceModel::detect();
    let built_for_move = cfg!(feature = "move");
    if device != DeviceModel::Unknown && (device == DeviceModel::RemarkablePaperProMove) != built_for_move {
        anyhow::bail!(
            "This ghostwriter was built for {}, but this tablet is a {}: use the build for this tablet ({})",
            if built_for_move { "the Paper Pro Move" } else { "the Paper Pro" },
            device.name(),
            if device == DeviceModel::RemarkablePaperProMove { "cargo build --release --features move" } else { "cargo build --release" }
        );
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
    /// The pen's line drawn this many times wider on the screen (the page zoomed in): planned for
    lines_wider: f32,
}

impl SvgDrawing {
    /// The same, with the pen for drawing `svg` (see `DrawingPen::to_fit`)
    fn to_fit(&self, svg: &str) -> SvgDrawing {
        let pen = self.pen.to_fit(svg);
        if pen != self.pen {
            info!("Writing with the {:?}", pen);
        }
        SvgDrawing { pen, ..self.clone() }
    }

    /// The pen, as it draws on the screen now
    fn model(&self) -> ghostwriter::stroke_plan::PenModel {
        let model = self.pen.model();
        if self.lines_wider > 1.0 {
            ghostwriter::stroke_plan::PenModel { rows: ((model.rows as f32) * self.lines_wider).round() as usize, ..model }
        } else {
            model
        }
    }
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
    // The marker as thick as this writing can take
    let how = &how.to_fit(svg_data);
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
        return lock!(pen).draw_svg(svg_data, how.model());
    }
    let device_model = lock!(pen).device_model();

    // Taking the selected pen to be the right one is quickest, if its first stroke bears that out
    let mut drawing = None;
    if !how.select_pen {
        let planned = Drawing::plan(svg_data, device_model, how.model())?;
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
            None => Drawing::plan(svg_data, device_model, how.model()),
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
    ghostwriter::util::set_writing_font(&config.font);
    ghostwriter::stroke_plan::set_letters(&config.letters);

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
    // In a game, the notebooks in a folder are one campaign, sharing one memory
    if ghostwriter::notebook_mode::per_notebook(&config) {
        info!("Each notebook keeps its own mode; answering and correcting where none was given. In D&D, notebooks in a folder share it as a campaign");
    } else if config.prompt.contains("notebook_dm") {
        info!("Game master: notebooks in a folder share it as a campaign (memory, characters, sheet, maps, portraits)");
    }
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
                // In the mode of the notebook open now
                let config = ghostwriter::notebook_mode::config_for_open_notebook(&config);
                // From the AI panel, and no model needed: done here. A page kept as the
                // character sheet is then looked at, to be filled in if it is the empty official sheet.
                if matches!(&trigger_event, coordinator::TriggerEvent::Roll(_) | coordinator::TriggerEvent::SaveSheet) || matches!(&trigger_event, coordinator::TriggerEvent::Ask(what) if what == "progression" || what == "svg") {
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
                // On the character sheet's page, with the character changed since: it is
                // brought up to date first
                panel_writer.catch_up_sheet();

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

    // Only the tools the prompt names are offered to the model: with a mode for each notebook,
    // those any mode's prompt names (each task is offered only its own)
    let mut offered: Vec<String> = Vec::new();
    for prompt in ghostwriter::notebook_mode::all_prompts(config) {
        let mut tools = ghostwriter::embedded_assets::prompt_tools(&load_config(&prompt)?)?;
        // And those of the illustrator, who looks at the page again after the reply
        if let Some(illustrator) = ghostwriter::embedded_assets::illustrator_prompt(&prompt) {
            tools.extend(ghostwriter::embedded_assets::prompt_tools(&load_config(&illustrator)?)?);
        }
        for tool in tools {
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

    if ["write_note", "write_table", "out_of_character", "mark_work", "roll_dice", "make_creature", "fight", "use_feature", "make_character", "fill_character_sheet", "draw_character_sheet", "update_character", "level_up", "update_sheet", "show_shop", "update_shop", "pass_time", "update_standing", "persuade", "crime", "bank", "house_rules", "travel", "look_up", "draw_progression", "draw_map", "draw_portrait"]
        .iter()
        .any(|tool| offers(tool))
    {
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
        if offers("draw_character_sheet") {
            register_draw_character_sheet(engine, writer.clone())?;
        }
        if offers("update_character") {
            register_update_character(engine, writer.clone())?;
        }
        if offers("level_up") {
            register_level_up(engine, writer.clone())?;
        }
        if offers("house_rules") {
            register_house_rules(engine, writer.clone())?;
        }
        if offers("travel") {
            register_travel(engine, writer.clone())?;
        }
        if offers("look_up") {
            register_look_up(engine)?;
        }
        if offers("draw_progression") {
            register_draw_progression(engine, writer.clone())?;
        }
        if offers("update_sheet") {
            register_update_sheet(engine, writer.clone())?;
        }
        if offers("out_of_character") {
            engine.register_tool(
                "out_of_character",
                serde_json::from_str::<serde_json::Value>(&load_config("tool_out_of_character.json")?)?,
                Box::new(move |arguments: serde_json::Value| {
                    let text = |field: &str| arguments[field].as_str().unwrap_or("").trim().to_string();
                    let asked = coordinator::OutOfCharacter { question: text("question"), story: text("story"), row: arguments["row"].as_u64().map(|row| row as u32), near_y: arguments["near_y"].as_u64().map(|y| y as u32) };
                    info!("Out of character: {:?}; the story: {:?}", asked.question, asked.story);
                    coordinator::out_of_character_asked(asked);
                }),
            );
        }
        if offers("make_creature") {
            register_make_creature(engine, writer.clone())?;
        }
        if offers("fight") {
            register_fight(engine, writer.clone())?;
        }
        if offers("use_feature") {
            register_use_feature(engine, writer.clone())?;
        }
        if offers("show_shop") {
            register_show_shop(engine, writer.clone())?;
        }
        if offers("update_shop") {
            register_update_shop(engine, writer.clone())?;
        }
        if offers("pass_time") {
            register_pass_time(engine, writer.clone())?;
        }
        if offers("update_standing") {
            register_update_standing(engine, writer.clone())?;
        }
        if offers("persuade") {
            register_persuade(engine, writer.clone())?;
        }
        if offers("crime") {
            register_crime(engine, writer.clone())?;
        }
        if offers("bank") {
            register_bank(engine, writer.clone())?;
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

/// How big the sharp picture of a character sheet is, on its longer side, in pixels
const SHARP_SHEET_SIZE: u32 = 1600;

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
const CHARACTER_SHEET_BUTTON: &str = "\n\nCHARACTER SHEET BUTTON - the writer has just pressed the button that keeps this page as their character sheet (from now on you are shown it from the other pages). If the page is empty, or has only a few words on it and no sheet: call draw_character_sheet WITHOUT a name, to draw an empty sheet for them to fill in themselves - unless the words on the page say which character to put on it (then make_character with \"draw_sheet\": true, using what they wrote; or draw_character_sheet with the name, only for a character of that name in CHARACTERS). If the page is a character sheet (the official D&D one, or one drawn on the page) that the player has started filling in, with boxes still empty: fill in the rest with make_character, giving it exactly what they wrote in the boxes (only the empty boxes are written in). If the sheet is all empty, or filled in already, or the page is something else, call stay_quiet.";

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
        // A drawing made on the PC, drawn as ghostwriter draws (for redoing part of one): the
        // SVG of the screen in /tmp/ghostwriter-draw.svg, and the places to rub out first, one
        // "left top right bottom" a line, in /tmp/ghostwriter-draw.erase
        coordinator::TriggerEvent::Ask(what) if what == "svg" => {
            let Ok(svg) = std::fs::read_to_string("/tmp/ghostwriter-draw.svg") else {
                log::error!("Asked to draw an SVG, but there is none in /tmp/ghostwriter-draw.svg");
                return false;
            };
            let erase: Vec<(f32, f32, f32, f32)> = std::fs::read_to_string("/tmp/ghostwriter-draw.erase")
                .unwrap_or_default()
                .lines()
                .filter_map(|line| {
                    let numbers: Vec<f32> = line.split_whitespace().filter_map(|number| number.parse().ok()).collect();
                    (numbers.len() == 4).then(|| (numbers[0], numbers[1], numbers[2], numbers[3]))
                })
                .collect();
            let _ = std::fs::remove_file("/tmp/ghostwriter-draw.svg");
            let _ = std::fs::remove_file("/tmp/ghostwriter-draw.erase");
            info!("Drawing an SVG from the PC, rubbing out {} places first", erase.len());
            let written = Written { kind: "answer", about: "a drawing", wrote: "(a drawing)".to_string() };
            tokio::task::block_in_place(|| writer.write_over(written, |_, _| (svg.clone(), 0, erase.clone())))
        }
        coordinator::TriggerEvent::Ask(what) if what == "progression" => {
            let character = writer.kept_character(None);
            let class = character.as_ref().and_then(|character| character.class_table());
            let Some(class) = class else {
                info!("No character with a class of the rules here, to draw the level path of");
                return false;
            };
            info!("Drawing {}'s {} level path", character.as_ref().map(|character| character.request.name.as_str()).unwrap_or(""), class.name);
            match tokio::task::block_in_place(|| writer.draw_progression(character.as_ref(), class)) {
                Ok(()) => true,
                Err(why) => {
                    log::error!("Could not draw the level path: {}", why);
                    true
                }
            }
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

/// When a refresh was last asked for
static REFRESH_ASKED_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// How long a refresh asked for takes to be done and gone: the toolbar patch looks every half
/// second, waits 0.7 s, and puts a black box over the place for a moment, which the e-ink
/// screen then draws and takes away again
const REFRESH_SETTLES: Duration = Duration::from_millis(2600);

/// Wait, if need be, until the last refresh asked for has been done and the screen shows the
/// page again: a picture taken while it flashes black looks like another page
fn wait_for_refresh_to_settle() {
    let asked = *REFRESH_ASKED_AT.lock().unwrap();
    if let Some(left) = asked.and_then(|at| REFRESH_SETTLES.checked_sub(at.elapsed())) {
        std::thread::sleep(left);
    }
}

/// The page as it is now, once the screen is steady: after any refresh asked for, and the same
/// in two pictures in a row (a flash or the screen being drawn is not)
fn steady_page() -> Result<(PageWriting, Option<ghostwriter::page_check::Snapshot>)> {
    wait_for_refresh_to_settle();
    let mut seen = page_lines(None, false)?;
    for _ in 0..3 {
        let Some(before) = seen.1.clone() else {
            return Ok(seen);
        };
        std::thread::sleep(Duration::from_millis(400));
        let again = page_lines(None, false)?;
        let Some(after) = &again.1 else {
            return Ok(again);
        };
        if before.changed_share(after) <= 0.005 {
            return Ok(again);
        }
        info!("The screen is still changing: looking again");
        seen = again;
    }
    Ok(seen)
}

fn request_refresh_quietly(area: Option<(u32, u32, u32, u32)>) {
    *REFRESH_ASKED_AT.lock().unwrap() = Some(std::time::Instant::now());
    let mut refresh = REFRESH.lock().unwrap();
    // Numbered from the time the first time, not from 1: the toolbar patch does each number
    // once, and goes on running when ghostwriter is restarted, so numbering from 1 again would
    // look to it like the refreshes it has done already
    let next = if refresh.0 == 0 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| (time.as_secs() % 1_000_000_000) as u32).unwrap_or(1).max(1)
    } else {
        refresh.0.wrapping_add(1).max(1)
    };
    *refresh = (next, area);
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
                lines_wider: 1.0,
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
        self.write_over(written, |page, scrolled_by| {
            let (svg, short_by) = layout(page, scrolled_by);
            (svg, short_by, Vec::new())
        })
    }

    /// The same, rubbing out the places (left, top, right, bottom) `layout` also gives first:
    /// for writing over what was there
    fn write_over(&self, written: Written, layout: impl Fn(&PageWriting, Option<i32>) -> (String, u32, Vec<(f32, f32, f32, f32)>)) -> bool {
        self.write_with(written, false, layout)
    }

    /// Writing on a character sheet: its small writing drawn with the page zoomed in, to come out
    /// sharp (see sheet_zoom); otherwise as `write`
    fn write_sheet(&self, written: Written, layout: impl Fn(&PageWriting, Option<i32>) -> (String, u32)) -> bool {
        self.write_with(written, true, |page, scrolled_by| {
            let (svg, short_by) = layout(page, scrolled_by);
            (svg, short_by, Vec::new())
        })
    }

    /// Writing over boxes of a character sheet, its small writing zoomed in
    fn write_sheet_over(&self, written: Written, layout: impl Fn(&PageWriting, Option<i32>) -> (String, u32, Vec<(f32, f32, f32, f32)>)) -> bool {
        self.write_with(written, true, layout)
    }

    fn write_with(&self, written: Written, sheet: bool, layout: impl Fn(&PageWriting, Option<i32>) -> (String, u32, Vec<(f32, f32, f32, f32)>)) -> bool {
        // The writer started writing again while the answer was worked out: it waits for them
        // to stop (their pen lifted and away for a few seconds), then goes under their writing
        let writer_wrote = self.pen_activity.interrupted();
        if writer_wrote {
            info!("The writer is writing again: waiting for them to stop before writing the answer");
            let pen = self.pen.clone();
            let stopped = self.pen_activity.wait_for_writer(Duration::from_secs(4), Duration::from_secs(120), move || lock!(pen).writers_pen_is_near());
            if !stopped {
                info!("Not writing: the writer was still writing two minutes later");
                return false;
            }
            info!("The writer has stopped: writing the answer under their writing");
        }

        // Any progress note goes first, so it is not taken for writing
        if let Err(e) = lock!(self.keyboard).progress_end() {
            log::error!("Failed to clear the progress note: {}", e);
        }

        // Where the writing is, from the page as it is now (once the screen is done refreshing
        // what was written before)
        let on_the_tablet = self.input_png.is_none() && !self.how.test_mode;
        if on_the_tablet {
            wait_for_refresh_to_settle();
        }
        let look = || match page_lines(self.input_png.as_deref(), self.how.test_mode) {
            Ok(found) => found,
            Err(e) => {
                log::error!("Could not look at the page to place the answer: {}", e);
                (PageWriting::default(), None)
            }
        };
        let (mut page, mut now) = look();
        // The notebook closed or the page turned while the answer was worked out: writing
        // now would put it on the wrong page, or on whatever screen is showing
        let mut scrolled_by = 0;
        if let Some(seen) = &now {
            let mut check = ghostwriter::page_check::still_the_page(seen);
            // A refresh flashing over part of the screen, or the screen still being drawn, looks
            // like another page for a moment: looked at once more before giving up
            if !check.same_page && on_the_tablet {
                info!("The screen looks different ({:.1}%): looking again in a moment", check.changed * 100.0);
                std::thread::sleep(Duration::from_millis(1500));
                wait_for_refresh_to_settle();
                (page, now) = look();
                if let Some(seen) = &now {
                    check = ghostwriter::page_check::still_the_page(seen);
                }
            }
            // The writer's own new writing on the same page is no reason not to answer
            if !check.same_page && (writer_wrote || check.changed <= 0.3) && now.as_ref().is_some_and(ghostwriter::page_check::same_page_written_on) {
                info!("The page has new writing on it ({:.1}% changed): the same page, written on", check.changed * 100.0);
                check.same_page = true;
                check.scrolled_by = 0;
            }
            // Zoomed in or out, or scrolled further than can be lined up: the same page of the
            // same notebook all the same, so the answer goes under the writing as it is now
            if !check.same_page && on_the_tablet && ghostwriter::page_check::same_document_page_open() {
                info!("The view has changed ({:.1}% different: zoomed or scrolled), but the same page of the same notebook is open: writing under the writing as it shows now", check.changed * 100.0);
                check.same_page = true;
                check.scrolled_by = 0;
            }
            if !check.same_page {
                info!("Not writing: the screen has changed since it was asked ({:.1}% different); the page was turned or the notebook closed", check.changed * 100.0);
                return false;
            }
            if check.scrolled_by != 0 {
                info!("The page was scrolled since it was asked: its writing moved {} px; placing the answer to match", check.scrolled_by);
            }
            scrolled_by = check.scrolled_by;
        }
        let (mut svg, short_by, mut erase) = layout(&page, Some(scrolled_by));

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
                                (svg, _, erase) = layout(&after_page, Some(scrolled_by + by));
                                moved = true;
                            } else if before.changed_share(&after) > most_change {
                                info!("The page scrolled further than could be measured: writing the answer under what is on the screen now");
                                (svg, _, erase) = layout(&after_page, None);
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
                            (svg, _, erase) = layout(&after_page, None);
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
        if !erase.is_empty() && !self.how.no_draw && !self.how.test_mode && self.input_png.is_none() {
            info!("Rubbing out {} places before writing over them", erase.len());
            if let Err(e) = lock!(self.pen).erase_rects(&erase) {
                log::error!("Could not rub out what was there: {}", e);
            }
            // Writing the eraser missed (a pass the tablet did not take): rubbed out once more
            std::thread::sleep(Duration::from_millis(400));
            let left = ink_left_in(&erase);
            if !left.is_empty() {
                info!("{} of the places still had writing in them: rubbing them out again", left.len());
                if let Err(e) = lock!(self.pen).erase_rects(&left) {
                    log::error!("Could not rub out what was there: {}", e);
                }
            }
        }
        let drawn = if sheet && !self.how.no_draw && !self.how.test_mode && self.input_png.is_none() {
            self.draw_sheet_zoomed(&svg)
        } else {
            self.draw_now(&svg, &self.how)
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

    /// Where a character sheet is on the screen, if one is there (the official sheet, or the
    /// sheet drawn on a notebook page), and which of its boxes have been written in already
    fn find_sheet(&self) -> Option<(ghostwriter::official_sheet::SheetFit, std::collections::HashSet<String>)> {
        use ghostwriter::marking::is_ink;
        use ghostwriter::official_sheet::{find_any_sheet, written_fields};
        if self.how.test_mode {
            return None;
        }
        let found = |inked: &dyn Fn(u32, u32) -> bool| {
            let fit = find_any_sheet(inked)?;
            let written = written_fields(&fit, inked);
            if !written.is_empty() {
                let mut boxes: Vec<&String> = written.iter().collect();
                boxes.sort();
                info!("Boxes of the sheet written in already, to be left as they are: {:?}", boxes);
            }
            Some((fit, written))
        };
        if let Some(input_png) = &self.input_png {
            let image = image::open(input_png).ok()?.to_rgb8();
            return found(&|x, y| image.get_pixel_checked(x, y).is_some_and(|p| is_ink((p[0], p[1], p[2]))));
        }
        let mut screenshot = Screenshot::new().ok()?;
        screenshot.take_screenshot().ok()?;
        found(&|x, y| screenshot.get_pixel(x, y).is_some_and(is_ink))
    }

    /// Whether the page on the screen has next to nothing written on it: a few lines, high up
    fn page_is_nearly_empty(&self) -> bool {
        match page_lines(self.input_png.as_deref(), self.how.test_mode) {
            Ok((page, _)) => page.lines.len() <= 4 && page.lines.iter().all(|line| line.bottom < VIRTUAL_HEIGHT * 2 / 5),
            Err(_) => false,
        }
    }

    /// Write a character: into the character sheet (the official one, or one drawn on the
    /// page), if one is on the screen; or else as `otherwise` lays it out (given the page and where the request was). Remembered in full,
    /// as new if `new`; and the page, written, kept as the notebook's character sheet.
    fn write_character(
        &self,
        character: &ghostwriter::tabletop::Character,
        near_y: Option<u32>,
        new: bool,
        draws_sheet: bool,
        otherwise: impl Fn(&PageWriting, Option<u32>) -> (String, u32),
    ) {
        let name = character.request.name.clone();
        if new {
            if let (Some(memory), Some(place)) = (&self.memory, ghostwriter::memory::current_place()) {
                match serde_json::to_value(character) {
                    Ok(json) => {
                        if let Err(e) = memory.save_character(&place.owner, &name, json) {
                            log::error!("Could not keep the character: {}", e);
                        }
                    }
                    Err(e) => log::error!("Could not keep the character: {}", e),
                }
            }
        }
        let sheet = self.find_sheet();
        let written = Written { kind: ghostwriter::memory::CHARACTER, about: &name, wrote: character.summary() };
        let wrote = match &sheet {
            Some((fit, filled_in)) => {
                info!("The {} character sheet is on the screen: filling in its empty boxes", if fit.drawn { "drawn" } else { "official" });
                self.write_sheet(written, |_, scrolled_by| match scrolled_by {
                    Some(by) => (ghostwriter::official_sheet::fill_except(character, &fit.moved(by), filled_in), 0),
                    None => (format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}"></svg>"#), 0),
                })
            }
            // A sheet drawn on the page is a sheet too; tables are not
            None if draws_sheet => self.write_sheet(written, |page, scrolled_by| otherwise(page, scrolled(near_y, scrolled_by))),
            None => self.write(written, |page, scrolled_by| otherwise(page, scrolled(near_y, scrolled_by))),
        };
        if wrote && (sheet.is_some() || draws_sheet) {
            // The sheet has the character as they are now
            if let Some(place) = ghostwriter::memory::current_place() {
                self.set_sheet_info(&place.owner, None, Some(&name));
            }
            let mut written_up = character.clone();
            if !written_up.state.sheet_out_of_date.is_empty() {
                written_up.state.sheet_out_of_date.clear();
                self.keep_character(&written_up);
            }
        }
        if wrote && (sheet.is_some() || new || draws_sheet) {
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
        let path = memory.sheet_path(&place.owner);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Just the sheet, sharp enough for its small numbers to be read; or else the page
        match ghostwriter::official_sheet::sharp_sheet(&screenshot, SHARP_SHEET_SIZE) {
            Some(png) => {
                std::fs::write(&path, png)?;
                info!("Kept a sharp picture of the character sheet");
            }
            None => screenshot.save_image(&path.to_string_lossy())?,
        }
        self.set_sheet_info(&place.owner, Some(&place.page_id), None);
        info!("Kept page {} of \"{}\" as its character sheet", place.page_number, place.notebook_name);
        Ok(())
    }

    /// Draw an SVG of the screen now, with the pen as the settings say
    fn draw_now(&self, svg: &str, how: &SvgDrawing) -> Result<()> {
        if self.keep_pen && !how.no_draw && !how.test_mode {
            write_with_selected_pen(svg, &self.pen, how)
        } else {
            draw_svg(svg, &self.keyboard, &self.pen, how)
        }
    }

    /// Draw a character sheet's SVG: all but its small writing as it is, then the small writing
    /// with the page zoomed in, a part at a time; the whole screen refreshed after
    fn draw_sheet_zoomed(&self, svg: &str) -> Result<()> {
        use ghostwriter::sheet_zoom::{plain_svg, split};
        let (rest, small) = split(svg);
        self.draw_now(&rest, &self.how)?;
        if small.is_empty() {
            return Ok(());
        }
        let (left, lost, (dx, dy)) = self.write_small_zoomed(&small);
        if !left.is_empty() && !lost {
            info!("Drawing {} pieces of small writing without zooming, {:.0} px across and {:.0} down where the page is now", left.len(), dx, dy);
            let svg = plain_svg(&small, &left).replacen("<text", &format!("<g transform=\"translate({dx} {dy})\"><text"), 1).replace("</svg>", "</g></svg>");
            self.draw_now(&svg, &self.how)?;
        } else if lost {
            log::error!("The sheet was not where it should be after zooming out: {} pieces of small writing not drawn", left.len());
        }
        // The page was zoomed in and out: all of it refreshed
        WRITTEN_AREA.lock().unwrap().whole = true;
        request_refresh(None);
        Ok(())
    }

    /// Draw the small writing of a sheet with the page zoomed in, a window at a time, watching
    /// the screen after every move and correcting from what it shows:
    /// - zoomed with a pinch about a fixed point (the page scales about it; a pinch that also
    ///   slides is taken by the tablet for a drag, and does not zoom);
    /// - the sheet found on the zoomed screen, and the page dragged with two fingers (across and
    ///   down separately: a drag keeps to one direction) until the window is on the screen;
    /// - the writing drawn where the sheet is (planned for the pen's line as much wider as the
    ///   page is zoomed);
    /// - zoomed out about the point that brings the page back, and dragged until it is exactly
    ///   where it was.
    /// Every finger keeps clear of the toolbar and the screen's edges; the tool selected is put
    /// back if it changed. The pieces not drawn, and whether the sheet was lost.
    fn write_small_zoomed(&self, small: &[ghostwriter::sheet_zoom::SmallText]) -> (Vec<usize>, bool, (f32, f32)) {
        use ghostwriter::official_sheet::{find_sheet_near, SheetFit};
        use ghostwriter::sheet_zoom::{expected_zoomed, windows, window_on_screen, zoomed_svg, ZOOM};
        let everything: Vec<usize> = (0..small.len()).collect();
        // The ink just drawn settles, then the sheet is found where the drawing put it
        std::thread::sleep(Duration::from_millis(1500));
        let Some((laid_out, _)) = self.find_sheet() else {
            info!("Not zooming in: the sheet is not found on the screen");
            return (everything, false, (0.0, 0.0));
        };
        let tool_before = ghostwriter::touch::selected_palette_tool();
        let look = |expected: &SheetFit, slack: (i32, i32)| -> Option<SheetFit> {
            let mut screenshot = Screenshot::new().ok()?;
            screenshot.take_screenshot().ok()?;
            let inked = |x: u32, y: u32| screenshot.get_pixel(x, y).is_some_and(ghostwriter::marking::is_ink);
            // Right where it was expected, less of it need match (a view of mostly empty boxes has
            // few edges); further off, it must match well
            if expected.drawn {
                if let Some(found) = ghostwriter::drawn_sheet::locate_surely(expected, inked, (30, 30), 0.65) {
                    return Some(found);
                }
            }
            find_sheet_near(expected, inked, slack)
        };
        // Where fingers may go: clear of the toolbar at the left, the buttons at the top and the edges
        let (safe_left, safe_right, safe_top, safe_bottom) = (80, VIRTUAL_WIDTH as i32 - 30, 90, VIRTUAL_HEIGHT as i32 - 50);
        const SPREAD: i32 = 100;
        let zoomed_spread = (SPREAD as f32 * ZOOM) as i32;
        // A pinch's middle, so that both fingers stay where they may, at both spreads
        let safe_middle = |(x, y): (f32, f32)| -> (i32, i32) {
            let half = zoomed_spread / 2;
            ((x.round() as i32).clamp(safe_left + half, safe_right - half), (y.round() as i32).clamp(safe_top, safe_bottom))
        };
        // Drag the page with two fingers, by so much across or down (one at a time)
        let drag_once = |dx: i32, dy: i32| -> Result<()> {
            let (x, y) = (VIRTUAL_WIDTH as i32 / 2, VIRTUAL_HEIGHT as i32 / 2);
            let dx = dx.clamp(-(x - safe_left - SPREAD / 2 - 10), safe_right - x - SPREAD / 2 - 10);
            let dy = dy.clamp(-(y - safe_top - 10), safe_bottom - y - 10);
            let start = (x - dx / 2, y - dy / 2);
            pinch(start, (start.0 + dx, start.1 + dy), SPREAD, SPREAD)?;
            std::thread::sleep(Duration::from_millis(800));
            Ok(())
        };
        let drag = drag_once;
        // Bring the page to where it should be: dragged and looked at again, a few times at most.
        // A short drag is not to be trusted (the tablet takes some and not others), so the page is
        // left within that of where it should be: what is drawn after goes by where it is.
        const LEAST_DRAG: i32 = 60;
        let settle = |mut now: SheetFit, want: (f32, f32)| -> Option<SheetFit> {
            for _ in 0..4 {
                let (dx, dy) = ((want.0 - now.left).round() as i32, (want.1 - now.top).round() as i32);
                if dx.abs() < LEAST_DRAG && dy.abs() < LEAST_DRAG {
                    return Some(now);
                }
                let (dx, dy) = (if dx.abs() < LEAST_DRAG { 0 } else { dx }, if dy.abs() < LEAST_DRAG { 0 } else { dy });
                info!("The page is {} px across and {} px down from where it should be: dragging it", -dx, -dy);
                if dx != 0 {
                    drag(dx, 0).ok()?;
                    now = look(&SheetFit { left: now.left + dx as f32, ..now }, (80, 80))?;
                }
                if dy != 0 {
                    drag(0, dy).ok()?;
                    now = look(&SheetFit { top: now.top + dy as f32, ..now }, (80, 80))?;
                }
            }
            Some(now)
        };

        let mut drawn: Vec<usize> = Vec::new();
        let mut lost = false;
        let mut now = laid_out;
        // A second pass for what the first could not get onto the screen
        let mut queue: std::collections::VecDeque<((f32, f32), Vec<usize>)> = windows(small).into();
        let mut passes = 1;
        while let Some((middle, pieces)) = queue.pop_front() {
            if self.pen_activity.interrupted() {
                info!("Writing started again: no more zooming");
                break;
            }
            // Zoomed about a fixed point, chosen so that the window comes out in the middle of the
            // screen (or as near as the fingers may go); the window where the page is now
            let screen_middle = ghostwriter::sheet_zoom::clear_middle();
            let middle = (middle.0 + now.left - laid_out.left, middle.1 + now.top - laid_out.top);
            let centre = safe_middle(((ZOOM * middle.0 - screen_middle.0) / (ZOOM - 1.0), (ZOOM * middle.1 - screen_middle.1) / (ZOOM - 1.0)));
            if let Err(e) = pinch(centre, centre, SPREAD, zoomed_spread) {
                log::error!("Could not zoom in: {}", e);
                break;
            }
            std::thread::sleep(Duration::from_millis(1500));
            let expected = expected_zoomed(&now, (centre.0 as f32, centre.1 as f32), (centre.0 as f32, centre.1 as f32));
            let Some(mut zoomed) = look(&expected, (80, 80)).or_else(|| look(&expected, (400, 800))) else {
                info!("Zoomed in, but the sheet is not found on the zoomed screen: no more zooming");
                // Perhaps it did not zoom: back to where it was, if it can be found
                let mut found = look(&laid_out, (120, 700));
                if found.is_none() {
                    let _ = pinch(centre, centre, zoomed_spread, SPREAD);
                    std::thread::sleep(Duration::from_millis(1500));
                    found = look(&laid_out, (120, 700));
                }
                match found.and_then(|found| settle(found, (laid_out.left, laid_out.top))) {
                    Some(found) => now = found,
                    None => lost = true,
                }
                break;
            };
            // The window on the screen, clear of its edges: dragged there if it is not
            if let Some(want) = window_on_screen(small, &pieces, &laid_out, &zoomed) {
                match settle(zoomed, want) {
                    Some(there) => zoomed = there,
                    None => info!("Could not bring that part of the sheet onto the screen"),
                }
            }
            let (svg, these) = zoomed_svg(small, &pieces, &laid_out, &zoomed);
            // What is not on the screen this time goes in another pass
            let missed: Vec<usize> = pieces.iter().copied().filter(|index| !these.contains(index)).collect();
            if !these.is_empty() {
                let how = SvgDrawing { lines_wider: zoomed.scale / laid_out.scale, ..self.how.clone() };
                info!("Zoomed in {:.2}x on part of the sheet: drawing {} pieces of small writing", zoomed.scale / laid_out.scale, these.len());
                // Slowly: zoomed in, the tablet draws more slowly, and drops strokes sent faster
                let device_model = lock!(self.pen).device_model();
                match Drawing::plan(&svg, device_model, how.to_fit(&svg).model()).and_then(|planned| lock!(self.pen).draw_slowly(&planned)) {
                    Ok(()) => drawn.extend(these),
                    Err(e) => log::error!("Could not draw zoomed in: {}", e),
                }
                // The tablet takes no finger for a while after many pen strokes
                std::thread::sleep(Duration::from_millis(3000));
            }
            // Zoomed out about the point that puts the page back where it was (zooming out to the
            // whole page puts it back across by itself), then dragged to exactly there
            let out_centre = safe_middle((VIRTUAL_WIDTH as f32 / 2.0, (ZOOM * laid_out.top - zoomed.top) / (ZOOM - 1.0)));
            if let Err(e) = pinch(out_centre, out_centre, zoomed_spread, SPREAD) {
                log::error!("Could not zoom out: {}", e);
            }
            std::thread::sleep(Duration::from_millis(1500));
            // Still zoomed in (the pinch not taken): once more, after a while
            let mut unzoomed = look(&laid_out, (120, 800));
            if unzoomed.is_none() && look(&zoomed, (120, 120)).is_some() {
                info!("Still zoomed in: zooming out again");
                std::thread::sleep(Duration::from_millis(2000));
                let _ = pinch(out_centre, out_centre, zoomed_spread, SPREAD);
                std::thread::sleep(Duration::from_millis(1500));
                unzoomed = look(&laid_out, (120, 800));
            }
            match unzoomed.and_then(|found| settle(found, (laid_out.left, laid_out.top))) {
                Some(found) => now = found,
                None => {
                    lost = true;
                    break;
                }
            }
            if !missed.is_empty() && passes < 2 {
                let subset: Vec<ghostwriter::sheet_zoom::SmallText> = missed.iter().map(|&index| small[index].clone()).collect();
                for (middle, pieces) in windows(&subset) {
                    queue.push_back((middle, pieces.into_iter().map(|index| missed[index]).collect()));
                }
                passes += 1;
            }
        }
        // The palette and tool as they were (zooming in closes the palette): only with the page back
        // as it was, where the palette can be read
        if !lost && tool_before.is_some() && ghostwriter::touch::selected_palette_tool().is_none() {
            info!("Zooming closed the tool palette: opening it again");
            let _ = tap_screen((35, 35));
            std::thread::sleep(Duration::from_millis(1200));
        }
        let tool_after = ghostwriter::touch::selected_palette_tool();
        if let (Some(before), Some(after), false) = (tool_before, tool_after, lost) {
            if before == after {
                // as it was
            } else {
            info!("The tool selected changed from {} to {} while zooming: selecting {} again", before, after, before);
            let tool = match before {
                0 => ghostwriter::touch::PenTool::Ballpoint,
                1 => ghostwriter::touch::PenTool::Fineliner,
                other => ghostwriter::touch::PenTool::Other(other),
            };
            if let Err(e) = switch_tool(tool) {
                log::error!("Could not select the tool again: {}", e);
            }
            }
        }
        let left: Vec<usize> = everything.into_iter().filter(|index| !drawn.contains(index)).collect();
        (left, lost, (now.left - laid_out.left, now.top - laid_out.top))
    }

    /// Whether this is a test run (nothing drawn, or a picture of a page given): then nothing is
    /// sent anywhere either
    fn is_testing(&self) -> bool {
        self.how.no_draw || self.how.test_mode || self.input_png.is_some()
    }

    /// Which page of the notebook is its character sheet, and whose it is, as far as is known
    fn sheet_info(&self, owner: &str) -> (Option<String>, Option<String>) {
        let Some(memory) = &self.memory else {
            return (None, None);
        };
        let info: serde_json::Value = std::fs::read_to_string(memory.sheet_info_path(owner)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        (info["page_id"].as_str().map(str::to_string), info["character"].as_str().map(str::to_string))
    }

    /// Keep which page is the notebook's character sheet and whose, each if given
    fn set_sheet_info(&self, owner: &str, page_id: Option<&str>, character: Option<&str>) {
        let Some(memory) = &self.memory else {
            return;
        };
        let (old_page, old_character) = self.sheet_info(owner);
        let info = serde_json::json!({
            "page_id": page_id.map(str::to_string).or(old_page),
            "character": character.map(str::to_string).or(old_character),
        });
        let path = memory.sheet_info_path(owner);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&path, info.to_string()) {
            log::error!("Could not keep which page is the character sheet: {}", e);
        }
    }

    /// The open notebook's character of this name, or with no name its last made
    fn kept_character(&self, name: Option<&str>) -> Option<ghostwriter::tabletop::Character> {
        let (memory, place) = self.memory.as_ref().zip(ghostwriter::memory::current_place())?;
        let mut character: ghostwriter::tabletop::Character = serde_json::from_value(memory.character(&place.owner, name)?).ok()?;
        // Gear left for repair, back if its day has come
        let back = character.take_back_gear(memory.clock(&place.owner).day);
        if !back.is_empty() {
            info!("{}: {}", character.request.name, back.join("; "));
            if !character.state.sheet_out_of_date.iter().any(|field| field == "Equipment") {
                character.state.sheet_out_of_date.push("Equipment".to_string());
            }
            self.keep_character(&character);
        }
        Some(character)
    }

    /// A dead character back at the well they last drank from (the campaign's towns), with
    /// full health: what happened, or none if they are not dead or have no town to come back to
    fn bring_back_if_dead(&self, character: &mut ghostwriter::tabletop::Character) -> Option<String> {
        if !character.state.dead {
            return None;
        }
        let (memory, place) = self.memory.as_ref().zip(ghostwriter::memory::current_place())?;
        let mut travel = memory.travel(&place.owner);
        let back = travel.bring_back(character)?;
        if let Err(e) = memory.save_travel(&place.owner, &travel) {
            log::error!("Could not keep the towns: {}", e);
        }
        info!("{}", back);
        Some(back)
    }

    /// A class's level path (a skill tree to tick off), drawn under the writing on the page at
    /// full size: a screenful at a time, the page scrolled on between them, each scroll measured
    /// so the rest lines up. Whether all of it was drawn, or why not.
    fn draw_progression(&self, character: Option<&ghostwriter::tabletop::Character>, class: &ghostwriter::srd::ClassTable) -> Result<(), String> {
        use ghostwriter::progression::{pieces, svg_of, Piece};
        let laid_out: std::cell::RefCell<Option<Vec<Piece>>> = std::cell::RefCell::new(None);
        let drawn: std::cell::RefCell<Vec<bool>> = std::cell::RefCell::new(Vec::new());
        // How far the page has moved up since the path was laid out
        let mut moved = 0.0f32;
        let summary = format!("{}{} level path (a tree from level 1 at the bottom to 20 at the top, to tick off)", character.map(|character| format!("{}'s ", character.request.name)).unwrap_or_default(), class.name);
        for band in 0..6 {
            let this_band: std::cell::Cell<f32> = std::cell::Cell::new(moved);
            let wrote = self.write(Written { kind: "answer", about: "level path", wrote: summary.clone() }, |page, scrolled_by| {
                let Some(scrolled_by) = scrolled_by else {
                    return (svg_of(&[], 0.0), 0);
                };
                let mut laid = laid_out.borrow_mut();
                if laid.is_none() {
                    // Under the writing already on the page
                    let top = page.lines.iter().map(|line| line.bottom).max().map(|bottom| bottom as f32 + 30.0).unwrap_or(40.0).max(40.0);
                    let all = pieces(class, character, top);
                    *drawn.borrow_mut() = vec![false; all.len()];
                    *laid = Some(all);
                }
                let all = laid.as_ref().unwrap();
                let now = moved - scrolled_by as f32;
                this_band.set(now);
                let mut done = drawn.borrow_mut();
                let fits: Vec<usize> = (0..all.len()).filter(|&index| !done[index] && all[index].top - now >= 8.0 && all[index].bottom - now <= VIRTUAL_HEIGHT as f32 - 12.0).collect();
                for &index in &fits {
                    done[index] = true;
                }
                let shown: Vec<&Piece> = fits.iter().map(|&index| &all[index]).collect();
                (svg_of(&shown, now), 0)
            });
            moved = this_band.get();
            if !wrote && band == 0 {
                return Err("could not write on the page".to_string());
            }
            let next = {
                let laid = laid_out.borrow();
                let done = drawn.borrow();
                laid.as_ref().and_then(|all| (0..all.len()).find(|&index| !done[index]).map(|index| all[index].top))
            };
            let Some(next_top) = next else {
                return Ok(());
            };
            // The next undrawn level brought up near the top of the screen. The tablet takes no
            // finger while a pen is near it: the writer's Marker away first, and a moment more
            let Some(before) = self.look_again() else {
                return Err("could not look at the page before scrolling it".to_string());
            };
            let by = (next_top - moved - 60.0).max(80.0) as u32;
            info!("The level path goes on below the screen: scrolling the page up {} px", by.min(MOST_AUTO_SCROLL));
            let mut scrolled = false;
            for attempt in 0..3 {
                let started = std::time::Instant::now();
                while lock!(self.pen).writers_pen_is_near() && started.elapsed() < Duration::from_secs(30) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                std::thread::sleep(Duration::from_millis(1500));
                if let Err(e) = tokio::task::block_in_place(|| scroll_page_up(by)) {
                    return Err(format!("could not scroll the page: {e}"));
                }
                // The scroll flings the page on, often to its end: how far it went is measured,
                // and what is on the screen now is what the next band is placed against
                let after = match page_lines(None, false) {
                    Ok((_, Some(after))) => after,
                    Ok(_) => return Err("could not look at the page after scrolling it".to_string()),
                    Err(e) => return Err(format!("could not look at the page after scrolling it: {e}")),
                };
                if let Some((shift, _)) = before.scrolled_up_to(&after) {
                    info!("The page scrolled {} px; drawing the rest of the level path", -shift);
                    moved -= shift as f32;
                    ghostwriter::page_check::set_asked_about(Some(after));
                    scrolled = true;
                    break;
                }
                // It moved, but too far (or too oddly) to line up with what was drawn: scrolling
                // again would only move it further from where the rest belongs
                if before.changed_share(&after) > ghostwriter::page_check::MOST_CHANGE_FOR_SAME_PAGE {
                    let _ = before.save_pgm("/tmp/ghostwriter-before-scroll.pgm");
                    let _ = after.save_pgm("/tmp/ghostwriter-after-scroll.pgm");
                    return Err("the page moved too far to line up the rest of the level path".to_string());
                }
                info!("The page did not scroll (attempt {}): trying again", attempt + 1);
            }
            if !scrolled {
                return Err("the page would not scroll: is a pen resting near the screen?".to_string());
            }
        }
        Err("the page would not scroll far enough for the rest".to_string())
    }

    /// The character under the campaign's house rules (its hit point multiplier)
    fn under_house_rules(&self, character: &mut ghostwriter::tabletop::Character) {
        if let Some((memory, place)) = self.memory.as_ref().zip(ghostwriter::memory::current_place()) {
            let rules = memory.house_rules(&place.owner);
            if character.with_hit_point_multiplier(rules.hit_point_multiplier) {
                info!("{}: {} hit points, by the house rule of {}x", character.request.name, character.hit_points, rules.hit_point_multiplier);
            }
        }
    }

    /// Keep the character as they are now: in full, and as a note for the model
    /// A fight won (its enemies down): kept among the fights won, and the experience for the
    /// enemies beaten shared among the living characters. What was given, or None if it was
    /// given already (or there is no one beaten).
    fn reward_fight(&self, fight: &mut ghostwriter::fight::Fight) -> Option<String> {
        let (xp, foes) = fight.experience(false, |name| ghostwriter::rolls::monster(name).map(|monster| monster.xp))?;
        let (memory, place) = self.memory.as_ref().zip(ghostwriter::memory::current_place())?;
        let clock = memory.clock(&place.owner);
        let names: Vec<String> = memory
            .all_characters(&place.owner)
            .into_iter()
            .filter_map(|character| serde_json::from_value::<ghostwriter::tabletop::Character>(character).ok())
            .filter(|character| !character.state.dead)
            .map(|character| character.request.name)
            .collect();
        let share = if names.is_empty() { 0 } else { xp / names.len() as u32 };
        let mut given = Vec::new();
        let mut said = Vec::new();
        for name in &names {
            let Some(mut character) = self.kept_character(Some(name)) else {
                continue;
            };
            let before = character.clone();
            let done = character.apply(&ghostwriter::play::Change { experience: share, ..Default::default() });
            for field in ghostwriter::official_sheet::changed_fields(&before, &character) {
                if !character.state.sheet_out_of_date.contains(&field) {
                    character.state.sheet_out_of_date.push(field);
                }
            }
            self.keep_character(&character);
            said.push(format!("{}: {} (now {} XP)", character.request.name, done.join("; "), character.state.experience));
            given.push(character.request.name.clone());
        }
        let won = ghostwriter::fight::Won { day: clock.day, hour: clock.hour, foes, xp, given_to: given };
        info!("Fight won: {}", won.line());
        fight.record_win(won);
        Some(format!(
            "THE FIGHT IS WON - {xp} XP for it, given for you (do not give it again): {}",
            if said.is_empty() { "no character to give it to".to_string() } else { said.join("; ") }
        ))
    }

    fn keep_character(&self, character: &ghostwriter::tabletop::Character) {
        let Some((memory, place)) = self.memory.as_ref().zip(ghostwriter::memory::current_place()) else {
            return;
        };
        let name = &character.request.name;
        match serde_json::to_value(character) {
            Ok(json) => {
                if let Err(e) = memory.save_character(&place.owner, name, json) {
                    log::error!("Could not keep the character: {}", e);
                }
            }
            Err(e) => log::error!("Could not keep the character: {}", e),
        }
        if let Err(e) = memory.remember(&place, ghostwriter::memory::CHARACTER, name, &character.summary()) {
            log::error!("Could not remember the character: {}", e);
        }
    }

    /// Rewrite the boxes of the character's sheet that are out of date, if their sheet is on
    /// the screen: each rubbed out, and written again. Whether it was done.
    fn bring_sheet_up_to_date(&self, character: &mut ghostwriter::tabletop::Character) -> bool {
        use ghostwriter::official_sheet::{erase_rects, fill_only};
        let fields = character.state.sheet_out_of_date.clone();
        if fields.is_empty() {
            return false;
        }
        let Some((fit, _)) = self.find_sheet() else {
            info!("{}'s sheet is not on the screen: {} boxes to bring up to date when it is", character.request.name, fields.len());
            return false;
        };
        // Not another character's sheet, drawn in this notebook
        if let (true, Some(place)) = (fit.drawn, ghostwriter::memory::current_place()) {
            if let (_, Some(whose)) = self.sheet_info(&place.owner) {
                if !whose.eq_ignore_ascii_case(&character.request.name) {
                    info!("The character sheet here is {}'s, not {}'s: not writing on it", whose, character.request.name);
                    return false;
                }
            }
        }
        info!("Bringing {}'s character sheet up to date: {:?}", character.request.name, fields);
        let now = character.clone();
        let written = Written { kind: ghostwriter::memory::CHARACTER, about: &character.request.name, wrote: character.summary() };
        let wrote = self.write_sheet_over(written, |_, scrolled_by| match scrolled_by {
            Some(by) => {
                let fit = fit.moved(by);
                let erase = erase_rects(&fit, &fields);
                let mut svg = fill_only(&now, &fit, &fields);
                // The drawn sheet's own lines that the eraser goes near, drawn again
                if fit.drawn {
                    let lines = ghostwriter::drawn_sheet::lines_near(&fit, &erase);
                    if let Some(end) = svg.rfind("</svg>") {
                        svg.insert_str(end, &lines);
                    }
                }
                (svg, 0, erase)
            }
            None => (format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}"></svg>"#), 0, Vec::new()),
        });
        if wrote {
            character.state.sheet_out_of_date.clear();
            self.keep_character(character);
            self.look_again();
            if let Err(e) = self.save_sheet() {
                log::error!("Could not keep the page as the character sheet: {}", e);
            }
        }
        wrote
    }

    /// If the page open is the notebook's character sheet, and its character has changed since
    /// it was written, bring it up to date
    fn catch_up_sheet(&self) {
        if self.memory.is_none() || self.how.test_mode || self.input_png.is_some() || self.how.no_draw {
            return;
        }
        let Ok(place) = ghostwriter::memory::open_place(std::path::Path::new(ghostwriter::memory::XOCHITL_DIR)) else {
            return;
        };
        let (Some(sheet_page), whose) = self.sheet_info(&place.owner) else {
            return;
        };
        if sheet_page != place.page_id {
            return;
        }
        ghostwriter::memory::set_current_place(Some(place));
        let Some(mut character) = self.kept_character(whose.as_deref()) else {
            return;
        };
        if character.state.sheet_out_of_date.is_empty() {
            return;
        }
        // The page as it is now is the one to write on
        if let Ok((_, Some(now))) = page_lines(None, false) {
            ghostwriter::page_check::set_asked_about(Some(now));
        }
        info!("The character sheet is open, and {} has changed since it was written: bringing it up to date", character.request.name);
        self.bring_sheet_up_to_date(&mut character);
    }

    /// Something happened to a character (`what` does it, and says what was done): kept, their
    /// sheet brought up to date if it is on the screen, and if it is not, `text` and what was
    /// done written on the page as a note
    fn change_character(&self, name: Option<&str>, about: &str, text: &str, near_y: Option<u32>, what: impl FnOnce(&mut ghostwriter::tabletop::Character) -> Result<String, String>) {
        let Some(mut character) = self.kept_character(name) else {
            // A character the player keeps themselves: only the story is written
            info!("No character {:?} kept in this notebook to change: writing only what happens", name);
            if text.trim().is_empty() {
                coordinator::stayed_quiet();
            } else {
                write_answer(self, "answer", about, text.trim(), None, near_y);
            }
            return;
        };
        let before = character.clone();
        let done = match what(&mut character) {
            Ok(done) => done,
            Err(why) => {
                info!("Could not change {}: {}", character.request.name, why);
                let reply = format!("{}{}({})", text.trim(), if text.trim().is_empty() { "" } else { "\n" }, why);
                write_answer(self, "answer", about, &reply, None, near_y);
                return;
            }
        };
        // Dead: back at their well, as this game's house rules have it
        let done = match self.bring_back_if_dead(&mut character) {
            Some(back) => format!("{done}; {back}"),
            None => done,
        };
        info!("{}: {}", character.request.name, done);
        for field in ghostwriter::official_sheet::changed_fields(&before, &character) {
            if !character.state.sheet_out_of_date.contains(&field) {
                character.state.sheet_out_of_date.push(field);
            }
        }
        self.keep_character(&character);
        if self.bring_sheet_up_to_date(&mut character) {
            return;
        }
        let pending = if character.state.sheet_out_of_date.is_empty() { "" } else { " Your character sheet will be brought up to date when you next open it." };
        let reply = format!("{}{}({}.{})", text.trim(), if text.trim().is_empty() { "" } else { "\n" }, done, pending);
        write_answer(self, "answer", about, &reply, None, near_y);
    }

    /// Remember something put somewhere else for this page (in the companion PDF)
    fn remember(&self, written: Written) {
        if let (Some(memory), Some(place)) = (&self.memory, ghostwriter::memory::current_place()) {
            if let Err(e) = memory.remember(&place, written.kind, written.about, &written.wrote) {
                log::error!("Failed to remember it: {}", e);
            }
        }
    }

    /// Scroll the page up, if need be, so that there is room under the lowest writing on the
    /// screen for the writer to write more (their next answers, after marking)
    fn leave_room(&self) {
        use ghostwriter::note_layout::{scroll_for_room, ROOM_TO_WRITE};
        if self.how.no_draw || self.how.test_mode || self.input_png.is_some() || self.pen_activity.interrupted() {
            return;
        }
        // The tablet takes no finger on the page while a pen is near it, nor for a moment after
        // pen strokes (so that a hand resting as it writes does not move the page): wait for the
        // writer's Marker to move away, and for the strokes just drawn to be a moment past
        let started = std::time::Instant::now();
        while lock!(self.pen).writers_pen_is_near() {
            if started.elapsed() > Duration::from_secs(10) || self.pen_activity.interrupted() {
                info!("Not leaving room to write: the pen is still at the page");
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(1500));
        if self.pen_activity.interrupted() {
            return;
        }
        let (page, before) = match page_lines(None, false) {
            Ok((page, Some(before))) => (page, before),
            Ok(_) => return,
            Err(e) => {
                log::error!("Could not look at the page to leave room: {}", e);
                return;
            }
        };
        let by = scroll_for_room(&page.lines, ROOM_TO_WRITE);
        // A little short is room enough; a small scroll only moves the page about
        if by < 60 {
            return;
        }
        info!("Leaving room to write under the writing: scrolling the page up {} px", by);
        let most_change = ghostwriter::page_check::MOST_CHANGE_FOR_SAME_PAGE;
        for attempt in 1..=3 {
            if let Err(e) = scroll_page_up(by) {
                log::error!("Could not scroll the page: {}", e);
                return;
            }
            let after = match page_lines(None, false) {
                Ok((_, Some(after))) => after,
                Ok(_) => return,
                Err(e) => {
                    log::error!("Could not look at the page after scrolling: {}", e);
                    return;
                }
            };
            if let Some((moved, _)) = before.scrolled_up_to(&after).filter(|&(moved, _)| moved < 0) {
                info!("The page scrolled {} px: there is room to write under the writing", -moved);
            } else if before.changed_share(&after) > most_change {
                info!("The page moved further than could be measured: taking it that there is room to write");
            } else {
                info!("The page did not scroll (try {} of 3)", attempt);
                if attempt < 3 && !self.pen_activity.interrupted() {
                    std::thread::sleep(Duration::from_millis(1500));
                    continue;
                }
                return;
            }
            WRITTEN_AREA.lock().unwrap().whole = true;
            ghostwriter::page_check::set_asked_about(Some(after));
            return;
        }
    }

    /// Take the screen as it is now, with what was just written on it, to be the page that
    /// the next thing written is checked against
    fn look_again(&self) -> Option<ghostwriter::page_check::Snapshot> {
        // New ink shows grey at first and turns black a moment later: wait for it, so that
        // it looks the same here as it will next time
        std::thread::sleep(Duration::from_millis(1200));
        match steady_page() {
            Ok((_, Some(now))) => {
                ghostwriter::page_check::set_asked_about(Some(now.clone()));
                Some(now)
            }
            Ok(_) => None,
            Err(e) => {
                log::error!("Could not look at the page again: {}", e);
                None
            }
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

/// The places (left, top, right, bottom on the screen) that still have writing in them, a
/// little in from their edges (clear of a sheet's lines)
fn ink_left_in(places: &[(f32, f32, f32, f32)]) -> Vec<(f32, f32, f32, f32)> {
    const IN: f32 = 3.0;
    const MOST_DOTS: usize = 12;
    let Ok(mut screenshot) = Screenshot::new() else { return Vec::new() };
    if screenshot.take_screenshot().is_err() {
        return Vec::new();
    }
    places
        .iter()
        .copied()
        .filter(|&(left, top, right, bottom)| {
            let (x0, y0, x1, y1) = ((left + IN).max(0.0) as u32, (top + IN).max(0.0) as u32, (right - IN).max(0.0) as u32, (bottom - IN).max(0.0) as u32);
            let mut dots = 0;
            for y in y0..y1.max(y0) {
                for x in x0..x1.max(x0) {
                    if screenshot.get_pixel(x, y).is_some_and(ghostwriter::marking::is_ink) {
                        dots += 1;
                    }
                }
            }
            dots > MOST_DOTS
        })
        .collect()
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
const MOST_AUTO_SCROLL: u32 = VIRTUAL_HEIGHT * 43 / 100;

/// Scroll the page up by about `by` pixels, as a finger would: a slow drag up the page,
/// held still at the end so that it does not fling on. Done to the right of the toolbar
/// and of the AI panel, on the page.
/// A tap with a finger on the screen
fn tap_screen(at: (i32, i32)) -> Result<()> {
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async {
            let mut touch = Touch::new(false, TriggerCorner::UpperRight)?;
            touch.touch_start(at).await?;
            sleep(Duration::from_millis(80)).await;
            touch.touch_stop().await
        })
    })
}

/// A two-finger pinch on the screen: from `from_spread` pixels apart about `from` to
/// `to_spread` apart about `to` (spreading zooms in, closing zooms out)
fn pinch(from: (i32, i32), to: (i32, i32), from_spread: i32, to_spread: i32) -> Result<()> {
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async {
            let mut touch = Touch::new(false, TriggerCorner::UpperRight)?;
            touch.pinch(from, to, from_spread, to_spread).await
        })
    })
}

fn scroll_page_up(by: u32) -> Result<()> {
    let by = by.min(MOST_AUTO_SCROLL) as i32;
    // Low on the page, and right of the AI panel: on the Paper Pro Move it reaches to 300
    let x = (VIRTUAL_WIDTH as i32 / 2 + 80).min(VIRTUAL_WIDTH as i32 - 60);
    let start_y = VIRTUAL_HEIGHT as i32 * 9 / 10;
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async {
            let mut touch = Touch::new(false, TriggerCorner::UpperRight)?;
            touch.touch_start((x, start_y)).await?;
            let steps = (by / 10).max(4);
            for step in 1..=steps {
                touch.goto_xy((x, start_y - by * step / steps)).await?;
                sleep(Duration::from_millis(12)).await;
            }
            // Let go while still moving: on the Paper Pro (OS 3.29) holding still before letting
            // go cancels the scroll entirely, and letting go while moving flings the page on,
            // often to its end (822 px from the top of an unzoomed page). Callers measure the
            // shift afterwards rather than trusting `by`.
            touch.touch_stop().await?;
            // Time for the fling to settle and the page to be drawn where it is now
            sleep(Duration::from_millis(1200)).await;
            Ok(())
        })
    })
}

/// Turn to the next page (the previous one if not `forward`), as a finger would: a quick
/// swipe across the page. On the last page of a notebook, turning on adds a new page.
fn turn_page(forward: bool) -> Result<()> {
    let y = VIRTUAL_HEIGHT as i32 / 2;
    // From near the right edge to well left, or back
    let (right, left) = (VIRTUAL_WIDTH as i32 - 68, VIRTUAL_WIDTH as i32 * 180 / 768);
    let (from, to) = if forward { (right, left) } else { (left, right) };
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
            // The new-page button shows near the right edge, as far in as the swipe starts
            let right = VIRTUAL_WIDTH as i32 - 68;
            let across = right - VIRTUAL_WIDTH as i32 * 100 / 768;
            touch.touch_start((right, y)).await?;
            for step in 0..=20 {
                touch.goto_xy((right - across * step / 20, y)).await?;
                sleep(Duration::from_millis(10)).await;
            }
            touch.touch_stop().await?;
            sleep(Duration::from_millis(300)).await;
            touch.touch_start((right, y + 2)).await?;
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
    use ghostwriter::note_layout::{exercises_shortfall_at_full_size, note_shortfall_at_full_size, place_exercises, place_note, NoteKind};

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
            let room_to_answer = kind == NoteKind::Answer && arguments["room_to_answer"].as_bool().unwrap_or(false);
            if room_to_answer {
                info!("With an empty line under each for the writer's answer");
            }
            info!("Writing a {:?} about {:?} in row {:?}, near y={:?}: {}", kind, arguments["about"].as_str().unwrap_or(""), row_number, near_y, text);
            let about = arguments["about"].as_str().unwrap_or("");
            coordinator::note_written(about, text);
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
                // Exercises for the writer to do: an empty line under each for their answer
                if room_to_answer {
                    return (place_exercises(text, near_y, lines).svg(), exercises_shortfall_at_full_size(text, near_y, lines));
                }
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
            let marked = writer.write(written, |page, scrolled_by| {
                let numbers: Vec<Option<u32>> = marks.iter().map(|(_, row)| *row).collect();
                let heights: Vec<u32> = marks.iter().map(|(mark, _)| mark.near_y).collect();
                let rows = rows_for_marks(&numbers, &heights, scrolled_by, &page.rows);
                let placed: Vec<(AnswerMark, Option<ghostwriter::note_layout::WrittenLine>)> = marks.iter().map(|(mark, _)| mark.clone()).zip(rows).collect();
                // Never short of room: the marks go beside answers already on the screen, and
                // scrolling would only take those away
                (place_marks_beside(&placed, &page.lines).svg(), 0)
            });
            if !marked {
                return;
            }
            // Anything more asked for with the marking (more sentences to translate, the next
            // exercises) goes under the writing, the page scrolling up for it if need be
            let more = arguments["more"].as_str().unwrap_or("").trim();
            if !more.is_empty() {
                writer.look_again();
                write_exercises(&writer, about, more);
            }
            // And room is left under it all for the writer's next answers
            writer.leave_room();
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
            // Who has made which kind of roll in this call: a second roll of the same kind with
            // no one named is someone else's
            let mut made: Vec<(String, String)> = Vec::new();
            // The fight going on: the enemies' hit points and conditions, kept between replies
            let fight_place = writer.memory.as_ref().zip(ghostwriter::memory::current_place());
            let mut fight = fight_place.as_ref().map(|(memory, place)| memory.fight(&place.owner)).unwrap_or_default();
            let fight_before = fight.clone();
            // The last fight is over (everyone down): any rolled for now are a new one
            if !fight.is_on() {
                fight.next_fight();
            }
            for roll in arguments["rolls"].as_array().cloned().unwrap_or_default() {
                // Dice written only in what the roll is for ("Healing potion (2d4+2)"): those
                let for_text = roll["for"].as_str().unwrap_or("");
                let spec_owned = roll["dice"].as_str().map(str::trim).filter(|spec| !spec.is_empty()).map(str::to_string).or_else(|| ghostwriter::rolls::dice_in(for_text)).unwrap_or_default();
                let spec = spec_owned.as_str();
                // A class feature with no dice (Lay on Hands is a pool of hit points): not rolled,
                // but spent with use_feature
                let pool = writer.kept_character(roll["character"].as_str()).and_then(|character| {
                    let (resource, left) = character.resource_left(for_text).or_else(|| character.resource_left(about))?;
                    (resource.name == "Lay on Hands").then(|| format!("{}'s {}: no dice to roll - it heals from a pool, {left} of {} hit points left: spend it with use_feature (amount: the hit points)", character.request.name, resource.name, resource.most))
                });
                if let Some(pool) = pool.filter(|_| for_text.to_lowercase().contains("lay on hands") || for_text.to_lowercase().contains("healing hands")) {
                    info!("Not rolled: {}", pool);
                    lines.push(pool);
                    continue;
                }
                // A roll the rules say how to make: the modifier from the sheet or the monster's
                // statistics, advantage, critical hits, the number to beat from what it is against
                let text = |field: &str| roll[field].as_str().map(str::trim).filter(|value| !value.is_empty()).map(str::to_string);
                if text("kind").is_some() || text("character").is_some() || text("creature").is_some() {
                    use ghostwriter::rolls::{monster, Kind, Roll, Who};
                    let who = |name: Option<String>, as_character: bool| -> Option<Who> {
                        let name = name?;
                        if as_character {
                            if let Some(character) = writer.kept_character(Some(&name)) {
                                return Some(Who::Character(Box::new(character)));
                            }
                        }
                        Some(match monster(&name) {
                            Some(monster) => Who::Monster(monster),
                            None => match writer.kept_character(Some(&name)) {
                                Some(character) => Who::Character(Box::new(character)),
                                None => Who::Other(name),
                            },
                        })
                    };
                    // Who rolls, and against whom, if the model did not say
                    let label = text("for").unwrap_or_default();
                    let kind_name = text("kind").unwrap_or_else(|| "check".to_string());
                    let player = writer.kept_character(None);
                    let (roller, against) = ghostwriter::rolls::who_rolls(
                        &kind_name,
                        &label,
                        about,
                        who(text("character"), true).or_else(|| who(text("creature"), false)),
                        who(text("against"), true),
                        player.as_ref(),
                        &made,
                    );
                    made.push((kind_name.clone(), roller.as_ref().map(|who| who.name().to_lowercase()).unwrap_or_default()));
                    let spell = text("spell").and_then(|name| ghostwriter::srd::spell(&name));
                    let kind = if spell.is_some() && !matches!(Kind::from_name(&kind_name), Kind::Damage) { Kind::Spell } else { Kind::from_name(&kind_name) };
                    let mut slot_level = roll["slot_level"].as_u64().filter(|&level| level > 0).map(|level| level.min(9) as u32);
                    let mut extra_damage = text("extra_damage");
                    let mut notes: Vec<String> = Vec::new();
                    // A character's own: what the rules let them do, and the spell slot it spends
                    let mut caster = match &roller {
                        Some(Who::Character(character)) => Some((**character).clone()),
                        _ => None,
                    };
                    let smite = kind == Kind::Attack && (roll["smite"].as_bool().unwrap_or(false) || extra_damage.as_deref().is_some_and(|extra| extra.to_lowercase().contains("smite")) || label.to_lowercase().contains("smite"));
                    if smite {
                        // Divine Smite: 2d8 radiant with a level 1 slot, a d8 more for each level
                        // above (5d8 at most), a d8 more against undead or fiends
                        let slot = slot_level.unwrap_or(1);
                        slot_level = Some(slot);
                        let undead = matches!(&against, Some(Who::Monster(monster)) if { let kind = monster.kind.to_lowercase(); kind.contains("undead") || kind.contains("fiend") });
                        let dice = (1 + slot).min(5) + u32::from(undead);
                        extra_damage = Some(format!("{dice}d8 radiant (Divine Smite)"));
                    }
                    // A character's roll made already in this reply is not made again (the model
                    // asked once more to say what the dice mean may try): an attack as many times
                    // as their Attack action allows, any other roll once
                    if let Some(character) = caster.as_ref() {
                        let what = match (kind, spell) {
                            (Kind::Spell, Some(spell)) => format!("spell {}", spell.name),
                            (Kind::Attack, _) => "attack".to_string(),
                            (Kind::Initiative, _) => "initiative".to_string(),
                            (Kind::DeathSave, _) => "death save".to_string(),
                            (_, _) => format!("{kind_name} {}", text("skill").or_else(|| text("ability")).unwrap_or_default()),
                        };
                        let allowed = if kind == Kind::Attack { character.attacks_per_turn() } else { 1 };
                        if coordinator::character_rolls(&character.request.name, &what) >= allowed {
                            coordinator::character_roll_not_made(&character.request.name, &what);
                            info!("Not rolling {}'s {} again: rolled already in this reply", character.request.name, what);
                            continue;
                        }
                    }
                    let mut refused: Option<String> = None;
                    let mut spent = false;
                    if let Some(character) = caster.as_mut() {
                        if smite {
                            let has_smite = character.class_table().and_then(|class| class.level_of("Divine Smite")).is_some_and(|at| character.request.level >= at);
                            if !has_smite {
                                notes.push(format!("no Divine Smite: {} is a level {} {}, and paladins smite from level 2", character.request.name, character.request.level, character.request.class));
                                extra_damage = None;
                                slot_level = None;
                            } else if let Err(why) = character.spend_spell_slot(slot_level.unwrap_or(1)) {
                                notes.push(format!("no Divine Smite: {why}"));
                                extra_damage = None;
                                slot_level = None;
                            } else {
                                spent = true;
                                notes.push(format!("Divine Smite: a level {} slot spent", slot_level.unwrap_or(1)));
                            }
                        } else if let (Kind::Spell, Some(spell)) = (kind, spell) {
                            let knows = spell.classes.iter().any(|class| character.request.class.to_lowercase().contains(&class.to_lowercase()));
                            if !knows {
                                notes.push(format!("{} is not a {} spell in the rules", spell.name, character.request.class));
                            }
                            if spell.level > 0 {
                                let slot = slot_level.unwrap_or(spell.level).max(spell.level);
                                // The lowest slot they have left, if not said
                                let slot = if slot_level.is_none() { (slot..=9).find(|&level| character.spell_slots_left(level) > 0).unwrap_or(slot) } else { slot };
                                slot_level = Some(slot);
                                match character.spend_spell_slot(slot) {
                                    Ok(said) => {
                                        spent = true;
                                        notes.push(said);
                                    }
                                    Err(why) => refused = Some(format!("{} cannot cast {}: {why}", character.request.name, spell.name)),
                                }
                            }
                        }
                    }
                    if let Some(refused) = refused {
                        lines.push(refused);
                        continue;
                    }
                    // A concentration spell: the one they held before ends
                    let mut concentration_changed = false;
                    if let (Kind::Spell, Some(spell), Some(character)) = (kind, spell, caster.as_mut()) {
                        if spell.concentration {
                            if let Some(before) = character.state.concentrating.replace(spell.name.clone()).filter(|before| *before != spell.name) {
                                notes.push(format!("{before} ends: concentrating on {} now", spell.name));
                            } else {
                                notes.push(format!("concentrating on {}", spell.name));
                            }
                            concentration_changed = true;
                        }
                    }
                    // The player's character guarding, not attacking (the Dodge action): attacks
                    // against them have disadvantage until their next turn
                    let dodging = kind == Kind::Attack
                        && !matches!(&roller, Some(Who::Character(_)))
                        && matches!((&against, &player), (Some(Who::Character(target)), Some(player)) if target.request.name == player.request.name)
                        && ghostwriter::rolls::takes_the_dodge(about);
                    if dodging {
                        notes.push(format!("disadvantage: {} takes the Dodge action", against.as_ref().map(Who::name).unwrap_or_default()));
                    }
                    let roller = match (roller, &caster) {
                        (Some(Who::Character(_)), Some(character)) => Some(Who::Character(Box::new(character.clone()))),
                        (roller, _) => roller,
                    };
                    let roller_again = roller.clone();
                    // Who is who in the fight, and the conditions on them
                    let in_fight = matches!(kind, Kind::Attack | Kind::Initiative | Kind::Damage | Kind::Spell | Kind::Save);
                    let roller_text = format!("{} {label}", text("creature").unwrap_or_default());
                    let against_text = format!("{} {label} {about}", text("against").unwrap_or_default());
                    let roller_index = match &roller {
                        Some(Who::Monster(monster)) if in_fight => fight.find_or_join(&roller_text, Some(monster)),
                        _ => None,
                    };
                    let mut against_index = match &against {
                        Some(Who::Monster(monster)) if in_fight => fight.find_or_join(&against_text, Some(monster)),
                        _ => None,
                    };
                    // A character's damage or spell with no one named: the one enemy still standing
                    if against_index.is_none() && against.is_none() && matches!(kind, Kind::Damage | Kind::Spell) && matches!(&roller, Some(Who::Character(_))) {
                        let standing: Vec<usize> = (0..fight.combatants.len()).filter(|&index| !fight.combatants[index].is_down()).collect();
                        if standing.len() == 1 {
                            against_index = Some(standing[0]);
                        }
                    }
                    let conditions_of = |who: &Option<Who>, index: Option<usize>| -> (Vec<String>, u32) {
                        match (who, index) {
                            (Some(Who::Character(character)), _) => (character.state.conditions.clone(), character.state.exhaustion),
                            (_, Some(index)) => (fight.combatants[index].conditions.clone(), 0),
                            _ => (Vec::new(), 0),
                        }
                    };
                    let (roller_conditions, roller_exhaustion) = conditions_of(&roller, roller_index);
                    let (against_conditions, _) = conditions_of(&against, against_index);
                    let cover = match roll["cover"].as_str().map(|cover| cover.to_lowercase()) {
                        Some(cover) if cover.contains("three") => 5,
                        Some(cover) if cover.contains("half") => 2,
                        _ => 0,
                    };
                    let situation = ghostwriter::rolls::Situation {
                        roller_conditions,
                        roller_exhaustion,
                        against_conditions,
                        against_hit_points: against_index.map(|index| fight.combatants[index].hit_points),
                        cover,
                        long_range: roll["long_range"].as_bool().unwrap_or(false),
                    };
                    let base = Roll {
                        kind,
                        roller,
                        skill: text("skill").or_else(|| text("ability")).unwrap_or_default(),
                        weapon: text("weapon").unwrap_or_default(),
                        against,
                        advantage: roll["advantage"].as_bool().unwrap_or(false),
                        disadvantage: roll["disadvantage"].as_bool().unwrap_or(false) || dodging,
                        critical: roll["critical"].as_bool().unwrap_or(false),
                        extra_damage,
                        spell,
                        slot_level,
                        dice: Dice::parse(spec),
                        target: roll["target"].as_i64().map(|target| target as i32),
                        label,
                        situation,
                    };
                    // A monster's Multiattack: each of its attacks, one after another
                    if let (Some(Who::Monster(monster)), Kind::Attack) = (&base.roller, kind) {
                        let attacks = ghostwriter::rolls::multiattack(monster);
                        let asked = format!("{} {}", base.weapon, base.label).to_lowercase();
                        if attacks.len() > 1 && (base.weapon.trim().is_empty() || asked.contains("multi")) {
                            let mut parts = Vec::new();
                            for attack in attacks {
                                let mut situation = base.situation.clone();
                                situation.against_hit_points = against_index.map(|index| fight.combatants[index].hit_points);
                                let mut one = Roll { weapon: attack.clone(), label: format!("{} {attack}", monster.name), situation, ..base.clone() }.roll();
                                if let (Some(index), true) = (against_index, one.dealt > 0) {
                                    one.line.push_str(&format!(" - {}", fight.damage(index, one.dealt)));
                                }
                                parts.push(one.line);
                            }
                            let mut line = format!("{}'s Multiattack: {}", monster.name, parts.join("; "));
                            if !notes.is_empty() {
                                line.push_str(&format!(" ({})", notes.join("; ")));
                            }
                            lines.push(line);
                            continue;
                        }
                    }
                    // A special ability that recharges: used already, it needs its d6 first
                    let special = if kind == Kind::Special { base.special() } else { None };
                    if let (Some(special), Some(index)) = (&special, roller_index) {
                        let combatant = &mut fight.combatants[index];
                        if special.recharge > 0 && combatant.spent.iter().any(|spent| spent == &special.name) {
                            let die = ghostwriter::tabletop::roll_die(6);
                            if die < special.recharge {
                                lines.push(format!("{}'s {} has not recharged (d6: {die}, needs {}+): it cannot use it this turn", combatant.name, special.name, special.recharge));
                                continue;
                            }
                            combatant.spent.retain(|spent| spent != &special.name);
                            notes.push(format!("{} recharged (d6: {die})", special.name));
                        }
                        if special.recharge > 0 {
                            combatant.spent.push(special.name.clone());
                        }
                    }
                    let mut made = base.roll();
                    // A special ability's condition on a target who failed their save
                    if let (Some(special), Some(true)) = (&special, made.success) {
                        if let Some(condition) = ghostwriter::fight::condition_name(&special.effect) {
                            if let Some(index) = against_index {
                                fight.set_condition(index, condition, true);
                            } else if let Some(Who::Character(target)) = &base.against {
                                if let Some(mut character) = writer.kept_character(Some(&target.request.name)) {
                                    character.state.conditions.retain(|known| known != condition);
                                    character.state.conditions.push(condition.to_string());
                                    writer.keep_character(&character);
                                }
                            }
                        }
                    }
                    // Damage done to one of the enemies comes off their hit points
                    if let (Some(index), true) = (against_index, made.dealt > 0) {
                        let left = fight.damage(index, made.dealt);
                        made.line.push_str(&format!(" - {left}"));
                        if !fight.is_on() {
                            made.line.push_str(" - every enemy is down: the fight is WON");
                        }
                    }
                    if !notes.is_empty() {
                        made.line.push_str(&format!(" ({})", notes.join("; ")));
                    }
                    // A slot spent: kept on the character
                    if let (true, Some(character)) = (spent || concentration_changed, caster.as_ref()) {
                        writer.keep_character(character);
                    }
                    // A death save: what it means, worked out on the character and kept
                    if kind == Kind::DeathSave {
                        if let Some(Who::Character(character)) = &roller_again {
                            let mut character = (**character).clone();
                            let mut came_of_it = character.death_save(made.total as u32);
                            if let Some(back) = writer.bring_back_if_dead(&mut character) {
                                came_of_it = format!("{came_of_it}; {back}");
                            }
                            info!("{}: {}", character.request.name, came_of_it);
                            writer.keep_character(&character);
                            lines.push(format!("{} - {came_of_it}", made.line));
                            continue;
                        }
                    }
                    lines.push(made.line);
                    continue;
                }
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
                    line.push_str(&format!(" (needs {target}): {}", if made_it { "SUCCESS" } else { "FAILURE" }));
                }
                lines.push(line);
            }
            // Every enemy down: the fight is won, kept among the fights won, and its experience
            // given (once all the rolls are done, so that nothing kept after it overwrites it)
            if !fight.is_on() {
                if let Some(said) = writer.reward_fight(&mut fight) {
                    lines.push(said);
                }
            }
            if fight != fight_before {
                if let Some((memory, place)) = &fight_place {
                    if let Err(e) = memory.save_fight(&place.owner, &fight) {
                        log::error!("Could not keep the fight: {}", e);
                    }
                }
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
                player: text("player"),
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
                given: ghostwriter::tabletop::ABILITIES.iter().zip(scores).filter(|(_, score)| *score > 0).map(|(ability, _)| ability.to_string()).collect(),
            };
            // Someone made before, of the same name: their scores, hit points and what has
            // happened to them are kept, never rolled again
            let existing = writer.kept_character(Some(&request.name)).filter(|kept| kept.request.name.trim().eq_ignore_ascii_case(request.name.trim()));
            if let Some(existing) = existing {
                if given == 0 {
                    info!("{} was made before: keeping their scores ({:?}), not rolling new ones", existing.request.name, existing.scores);
                    let player = if request.player.trim().is_empty() { existing.request.player.clone() } else { request.player.clone() };
                    let mut kept = Character::roll(CharacterRequest {
                        player,
                        scores: Some(existing.scores),
                        given: ghostwriter::tabletop::ABILITIES.iter().map(|ability| ability.to_string()).collect(),
                        level: existing.request.level.max(request.level),
                        ..request
                    });
                    kept.hit_points = existing.hit_points;
                    kept.hit_point_multiplier = existing.hit_point_multiplier;
                    kept.rolled = existing.rolled.clone();
                    kept.state = existing.state.clone();
                    writer.under_house_rules(&mut kept);
                    let draw_sheet = arguments["draw_sheet"].as_bool().unwrap_or(false);
                    writer.write_character(&kept, arguments["near_y"].as_u64().map(|y| y as u32), true, draw_sheet, |page, near_y| {
                        if draw_sheet {
                            let (fit, short_by) = ghostwriter::drawn_sheet::place(&page.lines);
                            return (ghostwriter::drawn_sheet::svg(&fit, Some(&kept)), short_by);
                        }
                        let tables = kept.tables();
                        (place_tables(&tables, near_y, &page.lines).svg(), tables_shortfall_at_full_size(&tables, near_y, &page.lines))
                    });
                    return;
                }
            }
            let mut character = if (1..6).contains(&given) {
                // Some scores written on the sheet already: those are kept, the rest rolled
                let rolled = Character::roll(request.clone());
                let mut kept = rolled.scores;
                for (ability, &score) in scores.iter().enumerate() {
                    if score > 0 {
                        kept[ability] = score;
                    }
                }
                info!("Keeping the {} ability scores given, rolling the others: {:?}", given, kept);
                Character { rolled: rolled.rolled, ..Character::roll(CharacterRequest { scores: Some(kept), ..request }) }
            } else {
                Character::roll(request)
            };
            // Only the class features their level gives, by the rules
            if let Some(class) = character.class_table() {
                let level = character.request.level;
                let (kept, early): (Vec<String>, Vec<String>) = character.request.features.iter().cloned().partition(|feature| class.level_of(feature).is_none_or(|at| at <= level));
                if !early.is_empty() {
                    info!("Leaving out features the rules give only at a higher level: {:?}", early);
                    character.request.features = kept;
                }
            }
            // Written new, with the campaign's house rule: nothing on a sheet to bring up to date
            writer.under_house_rules(&mut character);
            character.state.sheet_out_of_date.clear();
            info!("Made a character; the ability scores rolled were {:?}: {}", character.rolled, character.summary());
            // Asked for on a sheet, on a page with next to nothing else on it: a sheet is drawn,
            // whether or not the model said so
            let about = text("about").to_lowercase();
            let draw_sheet = arguments["draw_sheet"].as_bool().unwrap_or(false) || (about.contains("sheet") && writer.page_is_nearly_empty());
            writer.write_character(&character, arguments["near_y"].as_u64().map(|y| y as u32), true, draw_sheet, |page, near_y| {
                if draw_sheet {
                    info!("Drawing a character sheet under the writing, with the character written into it");
                    let (fit, short_by) = ghostwriter::drawn_sheet::place(&page.lines);
                    return (ghostwriter::drawn_sheet::svg(&fit, Some(&character)), short_by);
                }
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
            let kept = writer.memory.as_ref().zip(ghostwriter::memory::current_place()).and_then(|(memory, place)| memory.character(&place.owner, name));
            let Some(character) = kept.and_then(|kept| serde_json::from_value::<Character>(kept).ok()) else {
                info!("No character {:?} kept in this notebook to fill the sheet with", name);
                let text = "I have no character of that name in this notebook yet: ask me to make one (with the stats you have), then to fill in the sheet.";
                writer.write(Written { kind: "answer", about: "fill in the character sheet", wrote: text.to_string() }, |page, scrolled_by| {
                    let near_y = scrolled(near_y, scrolled_by);
                    (place_note(NoteKind::Answer, text, near_y, &page.lines).svg(), note_shortfall_at_full_size(NoteKind::Answer, text, near_y, &page.lines))
                });
                return;
            };
            info!("Filling in the character sheet with {}", character.request.name);
            writer.write_character(&character, near_y, false, false, |page, near_y| {
                let text = "To fill it in, open page 1 of the D&D 5e Character Sheet so the whole page shows, and ask again.";
                (place_note(NoteKind::Answer, text, near_y, &page.lines).svg(), note_shortfall_at_full_size(NoteKind::Answer, text, near_y, &page.lines))
            });
        }),
    );
    Ok(())
}

/// The draw_character_sheet tool: a character sheet drawn on the page, under the writing (the
/// page is made longer for it if need be), empty or with a character made before written into
/// it. The page is kept as the notebook's character sheet.
fn register_draw_character_sheet(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::tabletop::Character;

    engine.register_tool(
        "draw_character_sheet",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_draw_character_sheet.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let character = name.and_then(|name| {
                let kept = writer.memory.as_ref().zip(ghostwriter::memory::current_place()).and_then(|(memory, place)| memory.character(&place.owner, Some(name)));
                kept.and_then(|kept| serde_json::from_value::<Character>(kept).ok())
            });
            if let Some(character) = character {
                info!("Drawing a character sheet with {} written into it", character.request.name);
                writer.write_character(&character, near_y, false, true, |page, _| {
                    let (fit, short_by) = ghostwriter::drawn_sheet::place(&page.lines);
                    (ghostwriter::drawn_sheet::svg(&fit, Some(&character)), short_by)
                });
                return;
            }
            if writer.find_sheet().is_some() {
                info!("Not drawing a character sheet: there is one on the screen already");
                let text = "There is a character sheet on this page already.";
                write_answer(&writer, "answer", "draw a character sheet", text, None, near_y);
                return;
            }
            if let Some(name) = name {
                info!("No character {:?} kept to write into the sheet: drawing it empty", name);
            }
            info!("Drawing an empty character sheet under the writing");
            let written = Written { kind: "answer", about: "a character sheet", wrote: "An empty character sheet, drawn on the page".to_string() };
            let wrote = writer.write_sheet(written, |page, _| {
                let (fit, short_by) = ghostwriter::drawn_sheet::place(&page.lines);
                (ghostwriter::drawn_sheet::svg(&fit, None), short_by)
            });
            if wrote {
                // The page is the notebook's character sheet from now on
                writer.look_again();
                if let Err(e) = writer.save_sheet() {
                    log::error!("Could not keep the page as the character sheet: {}", e);
                }
            }
        }),
    );
    Ok(())
}

/// The update_character tool: what happened to a character (damage, healing, rest, experience,
/// money, gear), the sums done here, kept, and the sheet rewritten where it changed
fn register_update_character(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::play::{parse_price, Change, Deal, Rest, COINS};

    engine.register_tool(
        "update_character",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_update_character.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let number = |name: &str| arguments[name].as_i64().unwrap_or(0) as i32;
            let list = |name: &str| -> Vec<String> {
                arguments[name].as_array().map(|items| items.iter().filter_map(|item| item.as_str()).map(|item| item.trim().to_string()).filter(|item| !item.is_empty()).collect()).unwrap_or_default()
            };
            let deals = |name: &str| -> Vec<Deal> {
                arguments[name]
                    .as_array()
                    .map(|deals| {
                        deals
                            .iter()
                            .filter_map(|deal| {
                                let item = deal["item"].as_str().or(deal.as_str())?.trim().to_string();
                                let price = deal["price"].as_str().and_then(parse_price).or_else(|| deal["price"].as_f64().map(|gold| (gold * 100.0).round() as u32));
                                (!item.is_empty()).then_some(Deal { item, price })
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let mut coins = [0i32; 5];
            for (index, (name, _)) in COINS.iter().enumerate() {
                coins[index] = arguments["coins"][*name].as_i64().unwrap_or(0) as i32;
            }
            let change = Change {
                damage: number("damage").max(0),
                healing: number("healing").max(0),
                temporary_hit_points: arguments["temporary_hit_points"].as_i64().map(|temporary| temporary as i32),
                experience: number("experience").max(0) as u32,
                coins,
                bought: deals("bought"),
                sold: deals("sold"),
                items_gained: list("items_gained"),
                items_lost: list("items_lost"),
                rest: match arguments["rest"].as_str().map(str::to_ascii_lowercase).as_deref() {
                    Some("short") => Some(Rest::Short),
                    Some("long") => Some(Rest::Long),
                    _ => None,
                },
                hit_dice_spent: number("hit_dice_spent").max(0) as u32,
                shop: arguments["shop"].as_str().map(str::trim).filter(|shop| !shop.is_empty()).and_then(|shop| kept_shop(&writer, shop)),
                stolen: with_world(&writer, |world| world.standing.stolen.clone()),
                today: today(&writer),
                invest: (arguments["invest_gp"].as_u64().unwrap_or(0).min(1_000_000) * 100) as u32,
                repairs: list("repairs"),
                damaged: arguments["damaged"]
                    .as_array()
                    .map(|damaged| damaged.iter().filter_map(|item| Some((item["item"].as_str()?.trim().to_string(), item["condition"].as_u64().unwrap_or(50).min(100) as u32))).collect())
                    .unwrap_or_default(),
                critical: arguments["critical"].as_bool().unwrap_or(false),
                stabilised: arguments["stabilised"].as_bool().unwrap_or(false),
                ends_concentration: arguments["ends_concentration"].as_bool().unwrap_or(false),
                spell_slot: arguments["spell_slot"].as_u64().filter(|&level| level > 0).map(|level| level.min(9) as u32),
            };
            let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
            let about = arguments["about"].as_str().unwrap_or("what happened");
            let text = arguments["text"].as_str().unwrap_or("");
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let shops_writer = writer.clone();
            writer.change_character(name, about, text, near_y, |character| {
                let (done, shop_after) = character.apply_at(&change);
                if let Some(shop_after) = shop_after {
                    with_shops(&shops_writer, |shops| {
                        if let Some(shop) = ghostwriter::play::find_shop(shops, &shop_after.name) {
                            *shop = shop_after;
                        }
                    });
                }
                // Stolen things sold or lost are no longer carried
                let gear = character.request.equipment.clone();
                with_world(&shops_writer, |world| world.standing.forget_gone_stolen(&gear));
                let hours = match change.rest {
                    Some(Rest::Short) => 1,
                    Some(Rest::Long) => 8,
                    None => 0,
                };
                let clock = if hours > 0 { pass_hours(&shops_writer, hours) } else { None };
                let mut done = done;
                if let Some(clock) = clock {
                    done.push(format!("it is {}", clock.text()));
                }
                let mut done = if done.is_empty() { "nothing changed".to_string() } else { done.join("; ") };
                done.push_str(&format!(" - HP {}/{}, {}", character.hit_points_now(), character.hit_points, character.coins_text()));
                if character.levels_due() > 0 {
                    done.push_str(&format!("; enough XP for level {}", character.request.level + 1));
                }
                Ok(done)
            });
        }),
    );
    Ok(())
}

/// The level_up tool: a character goes up a level with the player's choices
fn register_level_up(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::play::LevelUp;

    engine.register_tool(
        "level_up",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_level_up.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let choices = LevelUp {
                increases: arguments["ability_increases"]
                    .as_array()
                    .map(|increases| increases.iter().filter_map(|increase| Some((increase["ability"].as_str()?.to_string(), increase["amount"].as_u64()? as u32))).collect())
                    .unwrap_or_default(),
                feat: arguments["feat"].as_str().unwrap_or("").to_string(),
                features: arguments["features"].as_array().map(|features| features.iter().filter_map(|feature| feature.as_str()).map(str::to_string).collect()).unwrap_or_default(),
                subclass: arguments["subclass"].as_str().unwrap_or("").to_string(),
                average_hit_points: arguments["hit_points"].as_str().is_some_and(|how| how.eq_ignore_ascii_case("average")),
            };
            let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
            // The hit die is rolled after the model wrote its text: whatever it said of the roll
            // or the new hit points is a guess, left out (the real result is added after it)
            let text = arguments["text"].as_str().unwrap_or("");
            let text = if choices.average_hit_points { text.to_string() } else { ghostwriter::play::without_hit_point_guesses(text) };
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            if arguments["reroll_hit_points"].as_bool() == Some(true) {
                let text = ghostwriter::play::without_hit_point_guesses(arguments["text"].as_str().unwrap_or(""));
                writer.change_character(name, "level up", &text, near_y, |character| character.reroll_level_hit_points());
                return;
            }
            writer.change_character(name, "level up", &text, near_y, |character| character.level_up(&choices));
        }),
    );
    Ok(())
}

/// The house_rules tool: the campaign's house rules changed (the characters' hit points
/// multiplied), and every character it keeps changed with them
/// The use_feature tool: a class feature with limited uses spent (Lay on Hands, Second Wind,
/// Rage...), with what it does to the character, and refused if none is left
fn register_use_feature(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "use_feature",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_use_feature.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let name = arguments["character"].as_str().map(str::trim).filter(|name| !name.is_empty());
            let feature = arguments["feature"].as_str().unwrap_or("").trim().to_string();
            let amount = arguments["amount"].as_u64().unwrap_or(1).min(1000) as u32;
            let target = arguments["target"].as_str().map(str::trim).filter(|target| !target.is_empty()).map(str::to_string);
            let text = arguments["text"].as_str().unwrap_or("").to_string();
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let lower = feature.to_lowercase();
            // Lay on Hands for someone else: the pool spent on the user, the healing on them
            let user_name = name.map(str::to_lowercase).unwrap_or_default();
            let heals_another = target.as_ref().filter(|target| !user_name.is_empty() && !target.to_lowercase().contains(&user_name) && !target.to_lowercase().contains("self")).cloned();
            let mut healed_another: Option<u32> = None;
            writer.change_character(name, &feature, &text, near_y, |character| {
                let (said, spent) = character.use_resource(&feature, amount)?;
                let mut done = vec![said];
                if lower.contains("lay on hands") || lower.contains("healing hands") {
                    if heals_another.is_some() {
                        healed_another = Some(spent);
                    } else {
                        done.extend(character.apply(&ghostwriter::play::Change { healing: spent as i32, ..Default::default() }));
                    }
                } else if lower.contains("second wind") {
                    let rolled = ghostwriter::tabletop::roll_die(10) as i32 + character.request.level as i32;
                    done.push(format!("Second Wind: 1d10 + {} = {rolled}", character.request.level));
                    done.extend(character.apply(&ghostwriter::play::Change { healing: rolled, ..Default::default() }));
                } else if lower.contains("rage") {
                    character.state.conditions.retain(|condition| condition != "raging");
                    character.state.conditions.push("raging".to_string());
                    done.push(format!("raging: +{} damage on melee attacks, advantage on STR checks and saves, half damage from bludgeoning, piercing and slashing", character.rage_damage()));
                }
                info!("{}: {}", character.request.name, done.join("; "));
                Ok(done.join("; "))
            });
            if let (Some(target), Some(healed)) = (heals_another, healed_another) {
                writer.change_character(Some(&target), "Lay on Hands", "", near_y, |character| Ok(character.apply(&ghostwriter::play::Change { healing: healed as i32, ..Default::default() }).join("; ")));
            }
        }),
    );
    Ok(())
}

/// The fight tool: enemies join a fight, conditions are put on anyone or taken off, exhaustion,
/// an enemy's hit points changed without a roll, the fight ended. Kept with the game, so that
/// rolls are made with the conditions and damage comes off for real.
fn register_fight(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::fight::{condition_name, Fight};
    engine.register_tool(
        "fight",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_fight.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let action = arguments["action"].as_str().unwrap_or("").trim().to_lowercase();
            let who = arguments["who"].as_str().unwrap_or("").trim().to_string();
            let text = arguments["text"].as_str().unwrap_or("").trim().to_string();
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let amount = arguments["amount"].as_i64().unwrap_or(0).clamp(-1000, 1000) as i32;
            let list = |field: &str| -> Vec<String> { arguments[field].as_array().map(|items| items.iter().filter_map(|item| item.as_str().map(str::trim).filter(|item| !item.is_empty()).map(str::to_string)).collect()).unwrap_or_default() };
            let Some((memory, place)) = writer.memory.as_ref().zip(ghostwriter::memory::current_place()) else {
                return;
            };
            let mut fight = memory.fight(&place.owner);
            let mut done: Vec<String> = Vec::new();
            // A character, if `who` is one
            let character = || writer.kept_character(Some(&who)).filter(|character| !who.is_empty() && character.request.name.to_lowercase().split_whitespace().any(|word| who.to_lowercase().contains(word)));
            let enemy = |fight: &Fight| fight.find(&who, ghostwriter::rolls::monster(&who));
            match action.as_str() {
                "start" | "join" => {
                    if !fight.is_on() {
                        fight.next_fight();
                    }
                    for name in list("enemies") {
                        match ghostwriter::rolls::monster(&name) {
                            Some(monster) => {
                                let index = fight.join(&name, monster);
                                done.push(format!("{} joins the fight", fight.combatants[index].status()));
                            }
                            None => done.push(format!("{name}: no statistics (make_creature first)")),
                        }
                    }
                }
                "condition" | "conditions" => {
                    let changes: Vec<(String, bool)> = list("add").into_iter().map(|condition| (condition, true)).chain(list("remove").into_iter().map(|condition| (condition, false))).collect();
                    if let Some(mut character) = character() {
                        for (condition, on) in &changes {
                            let Some(condition) = condition_name(condition) else {
                                done.push(format!("{condition}: not a condition of the rules"));
                                continue;
                            };
                            character.state.conditions.retain(|known| known != condition);
                            if *on {
                                character.state.conditions.push(condition.to_string());
                                if matches!(condition, "incapacitated" | "paralyzed" | "petrified" | "stunned" | "unconscious") {
                                    if let Some(spell) = character.state.concentrating.take() {
                                        done.push(format!("concentration on {spell} ends: {} is {condition}", character.request.name));
                                    }
                                }
                            }
                        }
                        done.push(format!("{}: {}", character.request.name, if character.state.conditions.is_empty() { "no conditions".to_string() } else { character.state.conditions.join(", ") }));
                        writer.keep_character(&character);
                    } else if let Some(index) = enemy(&fight) {
                        let mut said = fight.combatants[index].status();
                        for (condition, on) in &changes {
                            match condition_name(condition) {
                                Some(condition) => said = fight.set_condition(index, condition, *on),
                                None => done.push(format!("{condition}: not a condition of the rules")),
                            }
                        }
                        done.push(said);
                    } else {
                        done.push(format!("{who}: not in the fight, and not a character"));
                    }
                }
                "exhaustion" => match character() {
                    Some(mut character) => {
                        character.state.exhaustion = (character.state.exhaustion as i32 + amount).clamp(0, 6) as u32;
                        let level = character.state.exhaustion;
                        done.push(format!("{}: exhaustion {level}{}", character.request.name, if level >= 6 { " - DEAD" } else { "" }));
                        if level >= 6 {
                            character.state.dead = true;
                        }
                        writer.keep_character(&character);
                    }
                    None => done.push(format!("{who}: not a character")),
                },
                "damage" | "heal" => match enemy(&fight) {
                    Some(index) => done.push(if action == "damage" { fight.damage(index, amount) } else { fight.heal(index, amount) }),
                    None => done.push(format!("{who}: not in the fight (a character's hit points change with update_character)")),
                },
                "end" => {
                    done.push("the fight is over".to_string());
                    // The enemies who went down: their experience, if not given yet
                    if let Some(said) = writer.reward_fight(&mut fight) {
                        done.push(said);
                    }
                    fight.next_fight();
                }
                _ => done.push(format!("fight: start, condition, exhaustion, damage, heal or end, not {action:?}")),
            }
            info!("Fight: {}", done.join("; "));
            if let Err(e) = memory.save_fight(&place.owner, &fight) {
                log::error!("Could not keep the fight: {}", e);
            }
            if !text.is_empty() {
                write_answer(&writer, "answer", "the fight", &text, None, near_y);
            }
        }),
    );
    Ok(())
}

/// The make_creature tool: the statistics of a creature of the story that the rules do not have
/// ("the beast"), based on the closest monster in the rules and kept with the game, so that
/// rolls for it and against it are made by the rules too
fn register_make_creature(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "make_creature",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_make_creature.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let Some(creature) = ghostwriter::rolls::creature_from(&arguments) else {
                log::error!("make_creature called without a name, or with no attack and nothing to base it on: {}", arguments);
                return;
            };
            info!("A creature made for the story: {}{}", ghostwriter::rolls::monster_line(&creature), if creature.aliases.is_empty() { String::new() } else { format!(" (also called {})", creature.aliases.join(", ")) });
            let Some((memory, place)) = writer.memory.as_ref().zip(ghostwriter::memory::current_place()) else {
                ghostwriter::rolls::set_creatures(&[creature]);
                return;
            };
            let mut creatures = memory.creatures(&place.owner);
            creatures.retain(|known| !known.name.eq_ignore_ascii_case(&creature.name));
            creatures.push(creature);
            if let Err(e) = memory.save_creatures(&place.owner, &creatures) {
                log::error!("Could not keep the creatures: {}", e);
            }
            ghostwriter::rolls::set_creatures(&creatures);
        }),
    );
    Ok(())
}

fn register_house_rules(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "house_rules",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_house_rules.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let text = arguments["text"].as_str().unwrap_or("");
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let Some((memory, place)) = writer.memory.as_ref().zip(ghostwriter::memory::current_place()) else {
                write_answer(&writer, "answer", "house rules", text.trim(), None, near_y);
                return;
            };
            let mut rules = memory.house_rules(&place.owner);
            let multiplier = arguments["hit_point_multiplier"].as_i64().unwrap_or(rules.hit_point_multiplier as i64).clamp(1, 20) as i32;
            rules.hit_point_multiplier = multiplier;
            if let Err(e) = memory.save_house_rules(&place.owner, &rules) {
                log::error!("Could not keep the house rules: {}", e);
            }
            info!("House rules: characters have {}x the rules' hit points", multiplier);
            let names: Vec<String> = memory.all_characters(&place.owner).iter().filter_map(|character| character["request"]["name"].as_str().map(str::to_string)).collect();
            if names.is_empty() {
                write_answer(&writer, "answer", "house rules", text.trim(), None, near_y);
                return;
            }
            for (index, name) in names.iter().enumerate() {
                let text = if index == 0 { text } else { "" };
                writer.change_character(Some(name), "house rules", text, near_y, |character| {
                    character.with_hit_point_multiplier(multiplier);
                    Ok(format!("{}: {} hit points ({}x)", character.request.name, character.hit_points, multiplier))
                });
            }
        }),
    );
    Ok(())
}

/// The draw_progression tool: a character's class path from level 1 to 20, as a skill tree to
/// tick off, drawn under the writing at full size (the page scrolled on as need be)
fn register_draw_progression(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "draw_progression",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_draw_progression.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
            let character = writer.kept_character(name);
            let class = arguments["class"].as_str().and_then(ghostwriter::srd::class).or_else(|| character.as_ref().and_then(|character| character.class_table()));
            let Some(class) = class else {
                write_answer(&writer, "answer", "level path", "Which class? I can draw the path of any class in the rules: barbarian, bard, cleric, druid, fighter, monk, paladin, ranger, rogue, sorcerer, warlock or wizard.", None, None);
                return;
            };
            if let Err(why) = writer.draw_progression(character.as_ref(), class) {
                log::error!("Could not draw the level path: {}", why);
            }
        }),
    );
    Ok(())
}

/// The look_up tool: a spell, monster, feature, condition, item, magic item or rules section,
/// as the rules have it, for the model to answer with (it is asked once more, with it)
fn register_look_up(engine: &mut Box<dyn LLMEngine>) -> Result<()> {
    engine.register_tool(
        "look_up",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_look_up.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let kind = arguments["kind"].as_str().unwrap_or("");
            let names: Vec<String> = match &arguments["names"] {
                serde_json::Value::Array(names) => names.iter().filter_map(|name| name.as_str().map(str::to_string)).collect(),
                _ => arguments["name"].as_str().map(|name| vec![name.to_string()]).unwrap_or_default(),
            };
            for name in names.iter().take(4) {
                let found = ghostwriter::srd::look_up(kind, name, 2500).unwrap_or_else(|| format!("{name}: nothing of that name in the rules (the System Reference Document) - it may be from another book: use what you know of it, and say it is not from the rules"));
                info!("Looked up {:?} {:?}: {}", kind, name, found.lines().next().unwrap_or(""));
                coordinator::looked_up(found);
            }
        }),
    );
    Ok(())
}

/// The travel tool: towns reached, their wells drunk from (where the dead come back, and once a
/// day a full heal), their waystones touched and travelled by
fn register_travel(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "travel",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_travel.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let text = arguments["text"].as_str().unwrap_or("");
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let mut action = arguments["action"].as_str().unwrap_or("").trim().to_ascii_lowercase();
            let town = arguments["town"].as_str().map(str::trim).filter(|town| !town.is_empty());
            let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
            let Some((memory, place)) = writer.memory.as_ref().zip(ghostwriter::memory::current_place()) else {
                write_answer(&writer, "answer", "travel", text.trim(), None, near_y);
                return;
            };
            let mut travel = memory.travel(&place.owner);
            let clock = memory.clock(&place.owner);
            let today = clock.day;
            // A journey (setting out for a town or a place, or arriving at a town from somewhere
            // else): its random encounter is rolled first, and one met stops it on the way
            let place_to = arguments["place"].as_str().map(str::trim).filter(|place| !place.is_empty());
            let asked_area = arguments["area"].as_str().and_then(ghostwriter::encounters::Area::from_name);
            let journeying = matches!(action.as_str(), "journey" | "set_out" | "leave" | "go_to");
            let journey_to = if action == "arrive" { town } else if journeying { town.or(place_to) } else { None };
            if journeying && journey_to.is_none() {
                write_answer(&writer, "answer", "travel", &format!("{}{}(journey: to which town or place?)", text.trim(), if text.trim().is_empty() { "" } else { "\n" }), None, near_y);
                return;
            }
            let mut journey_note = None;
            if let Some(to) = journey_to {
                let area = travel.journey_area(to, asked_area);
                if travel.needs_encounter_roll(to) {
                    let levels: Vec<u32> = memory
                        .all_characters(&place.owner)
                        .iter()
                        .filter(|character| character["state"]["dead"].as_bool() != Some(true))
                        .filter_map(|character| character["request"]["level"].as_u64().map(|level| level as u32))
                        .collect();
                    let multiplier = memory.house_rules(&place.owner).hit_point_multiplier;
                    let night = clock.hour >= 20 || clock.hour < 6;
                    let rolled = ghostwriter::encounters::roll(area, &levels, multiplier, night, &mut ghostwriter::tabletop::roll_die);
                    let told = rolled.for_game_master(to);
                    info!("Travel: {}", told);
                    if let Some(met) = rolled.met_shortly() {
                        travel.stopped_on_the_way(to, area, &met);
                        if let Err(e) = memory.save_travel(&place.owner, &travel) {
                            log::error!("Could not keep the towns: {}", e);
                        }
                        coordinator::dice_rolled(vec![told]);
                        write_answer(&writer, "answer", "travel", &format!("(Random encounter {}: {met}! {})", area.on(), rolled.dice()), None, near_y);
                        return;
                    }
                    journey_note = Some(format!("a quiet journey {} ({})", area.on(), rolled.dice()));
                }
                if journeying {
                    match (town, place_to) {
                        (Some(_), _) => action = "arrive".to_string(),
                        (None, Some(place_name)) => {
                            let said = travel.reach_place(place_name, area);
                            info!("Travel: {}", said);
                            if let Err(e) = memory.save_travel(&place.owner, &travel) {
                                log::error!("Could not keep the towns: {}", e);
                            }
                            let said = journey_note.map(|note| format!("{note}; {said}")).unwrap_or(said);
                            write_answer(&writer, "answer", "travel", &format!("{}{}({said})", text.trim(), if text.trim().is_empty() { "" } else { "\n" }), None, near_y);
                            return;
                        }
                        (None, None) => {}
                    }
                }
            }
            // Arriving and drinking from the well at once (asked for, or told in the text): both,
            // so that the well heals and is where they come back
            if action == "arrive" && (arguments["drink"].as_bool() == Some(true) || ghostwriter::travel::drinks_from_well(text)) {
                if let Some(town) = town {
                    info!("Travel: {}; and they drink from its well", travel.arrive(town));
                }
                action = "drink".to_string();
            }
            // What happened to the towns, and what the character has to do with it (a heal, a fee)
            let outcome: Result<String, String> = match action.as_str() {
                "arrive" => town.map(|town| travel.arrive(town)).ok_or_else(|| "arrive: which town?".to_string()),
                "touch_waystone" | "waystone_touch" | "touch" => travel.touch_waystone(town),
                "drink" | "well" => match travel.drink(town, today) {
                    Ok((said, heals)) => {
                        let kept = memory.save_travel(&place.owner, &travel);
                        if let Err(e) = kept {
                            log::error!("Could not keep the towns: {}", e);
                        }
                        if heals {
                            writer.change_character(name, "the well", text, near_y, |character| {
                                let done = character.apply(&ghostwriter::play::Change { rest: Some(ghostwriter::play::Rest::Long), ..Default::default() });
                                Ok(format!("{said}; {}", done.join("; ")))
                            });
                        } else {
                            write_answer(&writer, "answer", "the well", &format!("{}{}({said})", text.trim(), if text.trim().is_empty() { "" } else { "\n" }), None, near_y);
                        }
                        return;
                    }
                    Err(why) => Err(why),
                },
                "waystone" | "go" | "travel" => {
                    let Some(to) = town else {
                        write_answer(&writer, "answer", "the waystone", text.trim(), None, near_y);
                        return;
                    };
                    let mut said: Result<String, String> = Err(String::new());
                    let to = to.to_string();
                    let travel_cell = std::cell::RefCell::new(&mut travel);
                    writer.change_character(name, "the waystone", text, near_y, |character| {
                        said = travel_cell.borrow_mut().go_by_waystone(&to, character);
                        said.clone()
                    });
                    if let Err(e) = memory.save_travel(&place.owner, &travel) {
                        log::error!("Could not keep the towns: {}", e);
                    }
                    return;
                }
                _ => Err(format!("travel: journey, arrive, drink, touch_waystone or waystone, not {action:?}")),
            };
            match outcome {
                Ok(said) => {
                    let said = journey_note.map(|note| format!("{note}; {said}")).unwrap_or(said);
                    info!("Travel: {}", said);
                    if let Err(e) = memory.save_travel(&place.owner, &travel) {
                        log::error!("Could not keep the towns: {}", e);
                    }
                    let reply = format!("{}{}({said})", text.trim(), if text.trim().is_empty() { "" } else { "\n" });
                    write_answer(&writer, "answer", "travel", &reply, None, near_y);
                }
                Err(why) => {
                    info!("Travel: {}", why);
                    let reply = format!("{}{}({why})", text.trim(), if text.trim().is_empty() { "" } else { "\n" });
                    write_answer(&writer, "answer", "travel", &reply, None, near_y);
                }
            }
        }),
    );
    Ok(())
}

/// The update_sheet tool: the character sheet on the screen brought up to date
fn register_update_sheet(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "update_sheet",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_update_sheet.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
            let Some(mut character) = writer.kept_character(name) else {
                info!("No character {:?} kept in this notebook to bring the sheet up to date for", name);
                coordinator::stayed_quiet();
                return;
            };
            // Boxes asked for by name are written again, changed or not (a box written wrongly)
            let asked: Vec<String> = arguments["boxes"].as_array().map(|boxes| boxes.iter().filter_map(|word| word.as_str().map(str::to_string)).collect()).unwrap_or_default();
            if !asked.is_empty() {
                let drawn = writer.find_sheet().is_some_and(|(fit, _)| fit.drawn);
                for field in ghostwriter::official_sheet::boxes_named(&asked, drawn) {
                    if !character.state.sheet_out_of_date.contains(&field) {
                        character.state.sheet_out_of_date.push(field);
                    }
                }
            }
            if character.state.sheet_out_of_date.is_empty() {
                info!("{}'s sheet is up to date already", character.request.name);
                let text = arguments["text"].as_str().map(str::trim).filter(|text| !text.is_empty()).map(str::to_string).unwrap_or_else(|| format!("{}'s sheet is up to date already: nothing has changed since it was written. Ask for a box by name (AC, hit points, money...) to have it written again.", character.request.name));
                write_answer(&writer, "answer", "the character sheet", &text, None, arguments["near_y"].as_u64().map(|y| y as u32));
                return;
            }
            if !writer.bring_sheet_up_to_date(&mut character) {
                info!("{}'s sheet is not on the screen: {:?} to be written when it is", character.request.name, character.state.sheet_out_of_date);
                writer.keep_character(&character);
                let text = format!("{}'s character sheet is not on the screen here: those boxes will be written again when you next ask on the sheet's page.", character.request.name);
                write_answer(&writer, "answer", "the character sheet", &text, None, arguments["near_y"].as_u64().map(|y| y as u32));
            }
        }),
    );
    Ok(())
}

/// A shop's details, as the model gives them: its kind, quality, region, group, faction and
/// hours (a new shop is in the region the party is in, if not said)
fn set_shop_details(shop: &mut ghostwriter::play::Shop, arguments: &serde_json::Value, here: &str) {
    let text = |field: &str| arguments[field].as_str().map(str::trim).filter(|value| !value.is_empty()).map(str::to_string);
    if let Some(kind) = text("kind") {
        shop.kind = kind;
    }
    if let Some(quality) = arguments["quality"].as_u64() {
        shop.quality = quality.clamp(1, 5) as u32;
    }
    if let Some(region) = text("region") {
        shop.region = region;
    } else if shop.region.is_empty() && !here.is_empty() {
        shop.region = here.to_string();
    }
    if let Some(group) = text("group") {
        shop.group = group.to_lowercase();
    }
    if let Some(faction) = text("faction") {
        shop.faction = faction;
    }
    if let (Some(from), Some(to)) = (arguments["opens"].as_u64(), arguments["closes"].as_u64()) {
        shop.hours = Some((from.min(23) as u32, to.min(24) as u32));
    }
    if arguments["open_all_hours"].as_bool() == Some(true) {
        shop.hours = None;
    }
}

/// The shops met in the open notebook or campaign: changed by `change`, and kept again
fn with_shops<R>(writer: &NoteWriter, change: impl FnOnce(&mut Vec<ghostwriter::play::Shop>) -> R) -> R {
    let place = writer.memory.as_ref().zip(ghostwriter::memory::current_place());
    let mut shops = place.as_ref().map(|(memory, place)| memory.shops_today(&place.owner)).unwrap_or_default();
    let result = change(&mut shops);
    if let Some((memory, place)) = place {
        if let Err(e) = memory.save_shops(&place.owner, &shops) {
            log::error!("Could not keep the shops: {}", e);
        }
    }
    result
}

/// The shop of this name met before, as it is now
fn kept_shop(writer: &NoteWriter, name: &str) -> Option<ghostwriter::play::Shop> {
    let (memory, place) = writer.memory.as_ref().zip(ghostwriter::memory::current_place())?;
    let mut shops = memory.shops_today(&place.owner);
    ghostwriter::play::find_shop(&mut shops, name).cloned()
}

/// The world of the open notebook or campaign: its standing, bank and calendar
struct World {
    standing: ghostwriter::world::Standing,
    bank: ghostwriter::world::Bank,
    calendar: ghostwriter::world::Calendar,
}

/// The world, changed by `change`, and kept again
fn with_world<R>(writer: &NoteWriter, change: impl FnOnce(&mut World) -> R) -> R {
    let place = writer.memory.as_ref().zip(ghostwriter::memory::current_place());
    let mut world = match &place {
        Some((memory, place)) => World { standing: memory.standing(&place.owner), bank: memory.bank(&place.owner), calendar: memory.calendar(&place.owner) },
        None => World { standing: Default::default(), bank: Default::default(), calendar: Default::default() },
    };
    let before = (world.standing.clone(), world.bank.clone(), world.calendar.clone());
    let result = change(&mut world);
    if let Some((memory, place)) = place {
        let kept = [
            (world.standing != before.0).then(|| memory.save_standing(&place.owner, &world.standing)),
            (world.bank != before.1).then(|| memory.save_bank(&place.owner, &world.bank)),
            (world.calendar != before.2).then(|| memory.save_calendar(&place.owner, &world.calendar)),
        ];
        for result in kept.into_iter().flatten() {
            if let Err(e) = result {
                log::error!("Could not keep the world: {}", e);
            }
        }
    }
    result
}

/// The time in the game, moved on so many hours: kept, and said. Loans fall due as it passes.
fn pass_hours(writer: &NoteWriter, hours: u32) -> Option<ghostwriter::play::GameClock> {
    let (memory, place) = writer.memory.as_ref().zip(ghostwriter::memory::current_place())?;
    let mut clock = memory.clock(&place.owner);
    clock.advance(hours);
    if let Err(e) = memory.save_clock(&place.owner, &clock) {
        log::error!("Could not keep the time: {}", e);
    }
    info!("Time passes: {} hours; it is {}", hours, clock.text());
    let defaulted = with_world(writer, |world| world.bank.default_overdue(&mut world.standing, clock.day));
    for line in defaulted {
        info!("{}", line);
        if let Err(e) = memory.remember(&place, "answer", "a loan fell due", &line) {
            log::error!("Could not remember it: {}", e);
        }
    }
    Some(clock)
}

/// The today of the game, in the open notebook or campaign
fn today(writer: &NoteWriter) -> u32 {
    writer.memory.as_ref().zip(ghostwriter::memory::current_place()).map(|(memory, place)| memory.clock(&place.owner).day).unwrap_or(1)
}

/// The pass_time tool: time goes by in the game (travel, waiting, a night's sleep without a
/// rest's healing); shops whose day has come restock
fn register_pass_time(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "pass_time",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_pass_time.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let hours = arguments["hours"].as_u64().unwrap_or(0) + arguments["days"].as_u64().unwrap_or(0) * 24;
            let hours = hours.min(24 * 365) as u32;
            let text = arguments["text"].as_str().unwrap_or("").trim().to_string();
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let before: Vec<(String, u32)> = with_shops(&writer, |shops| shops.iter().map(|shop| (shop.name.clone(), shop.restocked_on)).collect());
            let clock = if hours > 0 { pass_hours(&writer, hours) } else { None };
            // Shops restock as they are looked at: which did now
            let restocked: Vec<String> = with_shops(&writer, |shops| {
                shops.iter().filter(|shop| before.iter().any(|(name, on)| *name == shop.name && *on != shop.restocked_on)).map(|shop| shop.name.clone()).collect()
            });
            let mut said = Vec::new();
            if let Some(clock) = clock {
                said.push(format!("It is now {}", clock.text()));
            }
            if !restocked.is_empty() {
                said.push(format!("new stock at {}", restocked.join(", ")));
            }
            let reply = if said.is_empty() { text } else { format!("{}{}({}.)", text, if text.is_empty() { "" } else { "\n" }, said.join("; ")) };
            if reply.is_empty() {
                coordinator::stayed_quiet();
            } else {
                write_answer(&writer, "answer", "time passes", &reply, None, near_y);
            }
        }),
    );
    Ok(())
}

/// The show_shop tool: a shop's stock as a table, at its prices for the party (the base price
/// from the rules or the shop, as the seller stands with them, less any sale); the shop, its
/// stock and standing kept, for buying and for next time
fn register_show_shop(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::note_layout::{place_tables, tables_shortfall_at_full_size, Table};
    use ghostwriter::play::{known_shop, parse_price, price_text, rules_price, Shop, StockItem, MOST_STANDING};

    engine.register_tool(
        "show_shop",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_show_shop.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let name = arguments["shop"].as_str().map(str::trim).filter(|shop| !shop.is_empty()).unwrap_or("For sale").to_string();
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let stock: Vec<StockItem> = arguments["items"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .take(16)
                .filter_map(|item| {
                    let item_name = item["name"].as_str().or(item.as_str()).map(str::trim).filter(|name| !name.is_empty())?.to_string();
                    let base = rules_price(&item_name).or_else(|| item["price"].as_str().and_then(parse_price)).or_else(|| item["price"].as_f64().map(|gold| (gold * 100.0).round() as u32))?;
                    let count = item["count"].as_u64().map(|count| count.min(999) as u32);
                    Some(StockItem { item: item_name, base, note: item["note"].as_str().unwrap_or("").trim().to_string(), sale: item["sale_percent"].as_u64().unwrap_or(0).min(90) as u32, count, full: count, service: item["service"].as_bool().unwrap_or(false) })
                })
                .collect();
            let today_now = today(&writer);
            let here = with_world(&writer, |world| world.standing.here.clone());
            let shop = with_shops(&writer, |shops| {
                let seller = arguments["seller"].as_str().map(str::trim).unwrap_or("");
                let index = match known_shop(shops, &name, seller) {
                    Some(index) => index,
                    None => {
                        // Met for the first time: how they take to the party, as the story has it
                        let standing = |field: &str| arguments[field].as_i64().unwrap_or(0).clamp(-MOST_STANDING as i64, MOST_STANDING as i64) as i32;
                        shops.push(Shop { name: name.clone(), reputation: standing("reputation"), liking: standing("liking"), ..Default::default() });
                        shops.len() - 1
                    }
                };
                let shop = &mut shops[index];
                if shop.name != name {
                    info!("\"{}\" is {}, met before", name, shop.name);
                }
                if shop.seller.is_empty() && !seller.is_empty() {
                    shop.seller = seller.to_string();
                }
                // Stocked once, the first time it is seen: the same stock after that
                if !shop.stock_first_time(&stock) && !stock.is_empty() {
                    info!("{} keeps the stock it had: the {} things given are left out", shop.name, stock.len());
                }
                if let Some(days) = arguments["restock_days"].as_u64().filter(|days| *days > 0) {
                    shop.restock_days = days.min(365) as u32;
                }
                set_shop_details(shop, &arguments, &here);
                if let Some(gold) = arguments["purse_gp"].as_u64() {
                    let copper = (gold.min(1_000_000) * 100) as u32;
                    shop.purse = Some(copper);
                    shop.purse_full = Some(copper);
                }
                shop.restock_if_due(today_now);
                shop.clone()
            });
            // As the world has it today: its terms with the party
            let shop = kept_shop(&writer, &shop.name).unwrap_or(shop);
            // Shut today, or it will not trade with them: a plain no, and nothing of its stock
            if let Some(no) = shop.turned_away() {
                info!("A shop turns the party away: {no}");
                write_answer(&writer, "shop", &shop.name, &no, None, near_y);
                return;
            }
            if shop.stock.is_empty() {
                log::error!("show_shop called with nothing for sale");
                coordinator::stayed_quiet();
                return;
            }
            let rows: Vec<Vec<String>> = shop
                .stock
                .iter()
                .map(|stocked| {
                    let mut note = stocked.note.clone();
                    match stocked.count {
                        Some(0) => note = format!("sold out{}", if note.is_empty() { String::new() } else { format!(", {note}") }),
                        Some(count) if count <= 3 => note = format!("{count} left{}", if note.is_empty() { String::new() } else { format!(", {note}") }),
                        _ => {}
                    }
                    if stocked.sale > 0 {
                        note = format!("SALE {}% off{}", stocked.sale, if note.is_empty() { String::new() } else { format!(", {note}") });
                    }
                    vec![stocked.item.clone(), price_text(shop.price_of(stocked)), note]
                })
                .collect();
            let with_notes = rows.iter().any(|row| !row[2].is_empty());
            let headers: Vec<String> = if with_notes { vec!["Item".into(), "Price".into(), "".into()] } else { vec!["Item".into(), "Price".into()] };
            let rows: Vec<Vec<String>> = if with_notes { rows } else { rows.into_iter().map(|mut row| { row.truncate(2); row }).collect() };
            // The seller by name only (the model may describe them at length), and any discount
            let seller: String = shop.seller.split([',', '(', ';']).next().unwrap_or("").trim().chars().take(24).collect();
            let who = if seller.is_empty() || shop.name.contains(&seller) { String::new() } else { format!(" - {seller}") };
            let prices = shop.price_change_text();
            let title = if prices == "usual prices" { format!("{}{who}", shop.name) } else { format!("{}{who}: {prices}", shop.name) };
            info!("A shop: {}; {} things for sale", title, rows.len());
            let tables = vec![Table::new(Some(&title), &headers, &rows)];
            let written = Written { kind: "shop", about: &shop.name, wrote: shop.for_prompt() };
            let wrote = writer.write(written, |page, scrolled_by| {
                let near_y = scrolled(near_y, scrolled_by);
                (place_tables(&tables, near_y, &page.lines).svg(), tables_shortfall_at_full_size(&tables, near_y, &page.lines))
            });
            if wrote {
                writer.look_again();
            }
        }),
    );
    Ok(())
}

/// The update_shop tool: how a shop or trader stands with the party changes (reputation,
/// liking), things go on sale or come off it, new stock comes in or sells out
fn register_update_shop(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::play::{find_shop, parse_price, rules_price, StockItem};

    engine.register_tool(
        "update_shop",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_update_shop.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let name = arguments["shop"].as_str().unwrap_or("").trim().to_string();
            let text = arguments["text"].as_str().unwrap_or("").trim().to_string();
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let reason = arguments["reason"].as_str().unwrap_or("").trim().to_string();
            let today_now = today(&writer);
            let change = |field: &str| arguments[field].as_i64().unwrap_or(0).clamp(-10, 10) as i32;
            let names = |field: &str| -> Vec<String> { arguments[field].as_array().map(|items| items.iter().filter_map(|item| item.as_str().or(item["item"].as_str()).map(str::to_string)).collect()).unwrap_or_default() };
            let done = with_shops(&writer, |shops| {
                let shop = find_shop(shops, &name)?;
                let mut done = Vec::new();
                let (reputation, liking) = (change("reputation"), change("liking"));
                if reputation != 0 || liking != 0 {
                    shop.change_standing(reputation, liking);
                    done.push(format!("{} is {} now: {}", if shop.seller.is_empty() { shop.name.clone() } else { shop.seller.clone() }, shop.mood(), shop.price_change_text()));
                }
                for sale in arguments["on_sale"].as_array().cloned().unwrap_or_default() {
                    let (Some(item), Some(percent)) = (sale["item"].as_str(), sale["percent"].as_u64()) else { continue };
                    let percent = percent.clamp(1, 90) as u32;
                    if let Some(stocked) = shop.stocked_mut(item) {
                        stocked.sale = percent;
                        done.push(format!("{} on sale, {percent}% off", stocked.item));
                    }
                }
                for item in names("sale_over") {
                    if let Some(stocked) = shop.stocked_mut(&item) {
                        stocked.sale = 0;
                        done.push(format!("{} back to its usual price", stocked.item));
                    }
                }
                for item in arguments["new_stock"].as_array().cloned().unwrap_or_default() {
                    let Some(item_name) = item["name"].as_str().or(item.as_str()).map(str::trim).filter(|name| !name.is_empty()) else { continue };
                    let Some(base) = rules_price(item_name).or_else(|| item["price"].as_str().and_then(parse_price)) else { continue };
                    shop.stock.retain(|stocked| !stocked.item.eq_ignore_ascii_case(item_name));
                    let count = item["count"].as_u64().map(|count| count.min(999) as u32);
                    shop.stock.push(StockItem { item: item_name.to_string(), base, note: item["note"].as_str().unwrap_or("").to_string(), sale: item["sale_percent"].as_u64().unwrap_or(0).min(90) as u32, count, full: count, service: item["service"].as_bool().unwrap_or(false) });
                    done.push(format!("{item_name} in stock"));
                }
                if let Some(days) = arguments["restock_days"].as_u64().filter(|days| *days > 0) {
                    shop.restock_days = days.min(365) as u32;
                    done.push(format!("restocks every {days} days"));
                }
                set_shop_details(shop, &arguments, "");
                if let Some(gold) = arguments["purse_gp"].as_u64() {
                    let copper = (gold.min(1_000_000) * 100) as u32;
                    shop.purse = Some(copper);
                    shop.purse_full = Some(copper);
                    done.push(format!("has {gold} gp to buy with"));
                }
                if arguments["restock_now"].as_bool() == Some(true) {
                    for stocked in &mut shop.stock {
                        if stocked.full.is_some() {
                            stocked.count = stocked.full;
                        }
                    }
                    shop.purse = shop.purse_full.or(shop.purse);
                    shop.restocked_on = today_now;
                    done.push("restocked".to_string());
                }
                for item in names("sold_out") {
                    let before = shop.stock.len();
                    let wanted = item.to_lowercase();
                    shop.stock.retain(|stocked| !stocked.item.to_lowercase().contains(&wanted));
                    if shop.stock.len() < before {
                        done.push(format!("no more {item}"));
                    }
                }
                Some(done)
            });
            let Some(done) = done else {
                info!("No shop {:?} met yet to change", name);
                if !text.is_empty() {
                    write_answer(&writer, "answer", &name, &text, None, near_y);
                } else {
                    coordinator::stayed_quiet();
                }
                return;
            };
            info!("Shop {}{}: {}", name, if reason.is_empty() { String::new() } else { format!(" ({reason})") }, done.join("; "));
            let mut reply = text;
            if !done.is_empty() {
                reply = format!("{}{}({}.)", reply, if reply.is_empty() { "" } else { "\n" }, done.join("; "));
            }
            if reply.is_empty() {
                coordinator::stayed_quiet();
            } else {
                write_answer(&writer, "answer", &name, &reply, None, near_y);
            }
        }),
    );
    Ok(())
}

/// A list of strings from a tool's arguments
fn strings_of(value: &serde_json::Value) -> Vec<String> {
    value.as_array().map(|items| items.iter().filter_map(|item| item.as_str()).map(|item| item.trim().to_string()).filter(|item| !item.is_empty()).collect()).unwrap_or_default()
}

/// The update_standing tool: how the world regards the party changes (groups, regions,
/// factions and ranks, fame and infamy, what is known of them), people met, where they are,
/// festivals
fn register_update_standing(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    use ghostwriter::world::{Condition, Festival};

    engine.register_tool(
        "update_standing",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_update_standing.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let text = arguments["text"].as_str().unwrap_or("").trim().to_string();
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let today = today(&writer);
            let small = |value: &serde_json::Value| value.as_i64().unwrap_or(0).clamp(-10, 10) as i32;
            let done = with_world(&writer, |world| {
                let standing = &mut world.standing;
                let mut done = Vec::new();
                if let Some(here) = arguments["here"].as_str().map(str::trim).filter(|here| !here.is_empty()) {
                    standing.here = here.to_string();
                }
                if let Some(groups) = arguments["groups"].as_object() {
                    for (group, by) in groups {
                        let by = small(by);
                        if by != 0 {
                            standing.change_group(group, by);
                            done.push(format!("{group} {by:+} (now {:+})", standing.group(group)));
                        }
                    }
                }
                for region in arguments["regions"].as_array().cloned().unwrap_or_default() {
                    let Some(name) = region["name"].as_str().map(str::trim).filter(|name| !name.is_empty()) else { continue };
                    let entry = standing.region_mut(name);
                    let by = small(&region["standing"]);
                    if by != 0 {
                        entry.standing = (entry.standing + by).clamp(-5, 5);
                        done.push(format!("{name} {by:+} (now {:+})", entry.standing));
                    }
                    if let Some(level) = region["price_level"].as_u64() {
                        entry.price_level = level.clamp(50, 300) as u32;
                    }
                }
                for faction in arguments["factions"].as_array().cloned().unwrap_or_default() {
                    let Some(name) = faction["name"].as_str().map(str::trim).filter(|name| !name.is_empty()) else { continue };
                    {
                        let entry = standing.faction_mut(name);
                        if faction["join"].as_bool() == Some(true) && !entry.member {
                            entry.member = true;
                            done.push(format!("joined {name}"));
                        }
                        if faction["leave"].as_bool() == Some(true) && entry.member {
                            entry.member = false;
                            entry.rank = 0;
                            done.push(format!("left {name}"));
                        }
                        let rank = small(&faction["rank"]);
                        if rank != 0 && entry.member {
                            entry.rank = (entry.rank as i32 + rank).clamp(0, 10) as u32;
                            done.push(format!("{} in {name}: rank {}", if rank > 0 { "promoted" } else { "demoted" }, entry.rank));
                        }
                        if let Some(title) = faction["rank_title"].as_str().filter(|title| !title.trim().is_empty()) {
                            entry.rank_title = title.trim().to_string();
                        }
                        for ally in strings_of(&faction["allies"]) {
                            if !entry.allies.contains(&ally) {
                                entry.allies.push(ally);
                            }
                        }
                        for rival in strings_of(&faction["rivals"]) {
                            if !entry.rivals.contains(&rival) {
                                entry.rivals.push(rival);
                            }
                        }
                    }
                    let by = small(&faction["standing"]);
                    if by != 0 {
                        let felt = standing.change_faction(name, by);
                        done.push(format!("{name} {by:+}{}", if felt.is_empty() { String::new() } else { format!(" ({})", felt.join(", ")) }));
                    }
                }
                let (fame, infamy) = (arguments["fame"].as_i64().unwrap_or(0), arguments["infamy"].as_i64().unwrap_or(0));
                if fame != 0 {
                    standing.fame = (standing.fame as i64 + fame).clamp(0, 100) as u32;
                    done.push(format!("fame {}", standing.fame));
                }
                if infamy != 0 {
                    standing.infamy = (standing.infamy as i64 + infamy).clamp(0, 100) as u32;
                    done.push(format!("infamy {}", standing.infamy));
                }
                for condition in arguments["conditions_add"].as_array().cloned().unwrap_or_default() {
                    let Some(name) = condition["name"].as_str().map(str::trim).filter(|name| !name.is_empty()) else { continue };
                    standing.conditions.retain(|known| !known.name.eq_ignore_ascii_case(name));
                    standing.conditions.push(Condition { name: name.to_string(), attitude: condition["attitude"].as_i64().unwrap_or(0).clamp(-50, 50) as i32, only: condition["only"].as_str().unwrap_or("").to_string() });
                    done.push(format!("now known: {name}"));
                }
                for name in strings_of(&arguments["conditions_remove"]) {
                    standing.conditions.retain(|known| !known.name.to_lowercase().contains(&name.to_lowercase()));
                }
                for person in arguments["people"].as_array().cloned().unwrap_or_default() {
                    let Some(name) = person["name"].as_str().map(str::trim).filter(|name| !name.is_empty()) else { continue };
                    let npc = standing.npc_mut(name);
                    npc.met_on = today;
                    for (field, value) in [("role", &mut npc.role), ("region", &mut npc.region), ("faction", &mut npc.faction), ("likes", &mut npc.likes), ("hates", &mut npc.hates), ("schedule", &mut npc.schedule)] {
                        if let Some(text) = person[field].as_str().map(str::trim).filter(|text| !text.is_empty()) {
                            *value = text.to_string();
                        }
                    }
                    if let Some(group) = person["group"].as_str().map(str::trim).filter(|group| !group.is_empty()) {
                        npc.group = group.to_lowercase();
                    }
                    let by = person["attitude"].as_i64().unwrap_or(0).clamp(-50, 50) as i32;
                    npc.personal = (npc.personal + by).clamp(-50, 50);
                    let npc = npc.clone();
                    if by != 0 {
                        let attitude = standing.attitude(&npc);
                        done.push(format!("{}: {} ({attitude})", npc.name, ghostwriter::world::attitude_word(attitude)));
                    }
                }
                if let Some(months) = arguments["month_names"].as_array() {
                    let months: Vec<String> = months.iter().filter_map(|month| month.as_str()).map(str::to_string).collect();
                    if months.len() == 12 {
                        world.calendar.months = months;
                    }
                }
                for festival in arguments["festivals"].as_array().cloned().unwrap_or_default() {
                    let Some(name) = festival["name"].as_str().map(str::trim).filter(|name| !name.is_empty()) else { continue };
                    world.calendar.festivals.retain(|known| !known.name.eq_ignore_ascii_case(name));
                    world.calendar.festivals.push(Festival {
                        name: name.to_string(),
                        month: festival["month"].as_u64().unwrap_or(1).clamp(1, 12) as u32,
                        day: festival["day"].as_u64().unwrap_or(1).clamp(1, 30) as u32,
                        days: festival["days"].as_u64().unwrap_or(1).clamp(1, 30) as u32,
                        sale_percent: festival["sale_percent"].as_u64().unwrap_or(0).min(90) as u32,
                        sale_kinds: strings_of(&festival["sale_kinds"]),
                        closed: festival["closed"].as_bool().unwrap_or(false),
                        about: festival["about"].as_str().unwrap_or("").to_string(),
                    });
                    done.push(format!("festival: {name}"));
                }
                done
            });
            info!("Standing: {}", if done.is_empty() { "nothing changed".to_string() } else { done.join("; ") });
            let reply = if done.is_empty() { text } else { format!("{}{}({}.)", text, if text.is_empty() { "" } else { "\n" }, done.join("; ")) };
            if reply.is_empty() {
                coordinator::stayed_quiet();
            } else {
                write_answer(&writer, "answer", "standing", &reply, None, near_y);
            }
        }),
    );
    Ok(())
}

/// The persuade tool: a character talks someone round, the way the player chose (admire, boast,
/// threaten, joke, deceive, bribe), the skill rolled for real
fn register_persuade(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "persuade",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_persuade.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let person = arguments["person"].as_str().unwrap_or("").trim().to_string();
            let approach = arguments["approach"].as_str().unwrap_or("admire").to_string();
            let bribe = arguments["bribe_gp"].as_u64().unwrap_or(0).min(100_000) as u32;
            let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
            let text = arguments["text"].as_str().unwrap_or("").to_string();
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let today = today(&writer);
            let world_writer = writer.clone();
            if writer.kept_character(name).is_none() {
                // A character the player keeps themselves: rolled with no bonus, and no gold to bribe with
                let anyone = ghostwriter::tabletop::Character::roll(ghostwriter::tabletop::CharacterRequest { name: name.unwrap_or("the player").to_string(), level: 1, scores: Some([10; 6]), ..Default::default() });
                let talked = with_world(&writer, |world| world.standing.persuade(&person, &approach, &anyone, bribe, today, |_| false));
                let reply = format!("{}{}({}.)", text.trim(), if text.trim().is_empty() { "" } else { "\n" }, talked.said);
                write_answer(&writer, "answer", &format!("talking to {person}"), &reply, None, near_y);
                // How it went is told after, from the roll
                coordinator::dice_rolled(vec![format!("talking to {person}: {}", talked.said)]);
                return;
            }
            writer.change_character(name, &format!("talking to {person}"), &text, near_y, |character| {
                let speaker = character.clone();
                let talked = with_world(&world_writer, |world| world.standing.persuade(&person, &approach, &speaker, bribe, today, |copper| character.pay(copper)));
                // A seller's liking for the party moves with it
                if talked.change.abs() >= 3 {
                    with_shops(&world_writer, |shops| {
                        if let Some(shop) = shops.iter_mut().find(|shop| !shop.seller.is_empty() && (shop.seller.to_lowercase().contains(&person.to_lowercase()) || person.to_lowercase().contains(&shop.seller.to_lowercase()))) {
                            shop.change_standing(0, talked.change.signum());
                        }
                    });
                }
                // How it went is told after, from the roll
                coordinator::dice_rolled(vec![format!("talking to {person}: {}", talked.said)]);
                Ok(talked.said)
            });
        }),
    );
    Ok(())
}

/// The crime tool: a crime committed (a bounty if seen, stolen goods marked), or a bounty dealt
/// with (a fine paid, time in jail, a trial)
fn register_crime(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "crime",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_crime.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let action = arguments["action"].as_str().unwrap_or("commit").to_lowercase();
            let crime = arguments["crime"].as_str().unwrap_or("theft").to_string();
            let value = (arguments["value_gp"].as_f64().unwrap_or(0.0).max(0.0) * 100.0) as u32;
            let witnessed = arguments["witnessed"].as_bool().unwrap_or(true);
            let stolen = strings_of(&arguments["stolen_items"]);
            let lie = arguments["lie"].as_bool().unwrap_or(false);
            let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
            let text = arguments["text"].as_str().unwrap_or("").to_string();
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let region_given = arguments["region"].as_str().map(str::trim).filter(|region| !region.is_empty()).map(str::to_string);
            let world_writer = writer.clone();
            writer.change_character(name, &crime, &text, near_y, |character| {
                let region = region_given.clone().unwrap_or_else(|| with_world(&world_writer, |world| world.standing.here.clone()));
                let region = if region.is_empty() { "here".to_string() } else { region };
                let (days, done) = with_world(&world_writer, |world| match action.as_str() {
                    "pay_fine" | "fine" | "pay" => (0, world.standing.pay_fine(&region, character)),
                    "jail" => world.standing.jail(&region, character),
                    "trial" | "court" => {
                        let (days, done) = world.standing.trial(&region, character, lie);
                        coordinator::dice_rolled(vec![format!("the trial in {region}: {done}")]);
                        (days, done)
                    }
                    _ => {
                        for item in &stolen {
                            character.request.equipment.push(item.clone());
                        }
                        (0, world.standing.crime(&region, &crime, value, witnessed, &stolen))
                    }
                });
                if days > 0 {
                    if let Some(clock) = pass_hours(&world_writer, days * 24) {
                        return Ok(format!("{done}; it is now {}", clock.text()));
                    }
                }
                Ok(done)
            });
        }),
    );
    Ok(())
}

/// The bank tool: deposits, withdrawals, letters of credit, loans, and buying and selling property
fn register_bank(engine: &mut Box<dyn LLMEngine>, writer: NoteWriter) -> Result<()> {
    engine.register_tool(
        "bank",
        serde_json::from_str::<serde_json::Value>(&load_config("tool_bank.json")?)?,
        Box::new(move |arguments: serde_json::Value| {
            let action = arguments["action"].as_str().unwrap_or("").to_lowercase();
            let copper = (arguments["gold"].as_f64().unwrap_or(0.0).max(0.0) * 100.0).round() as u32;
            let to = arguments["to_region"].as_str().unwrap_or("").trim().to_string();
            let days = arguments["days"].as_u64().unwrap_or(30).clamp(1, 3650) as u32;
            let interest = arguments["interest_percent"].as_u64().unwrap_or(10).min(100) as u32;
            let property = arguments["property"].as_str().unwrap_or("").trim().to_string();
            let kind = arguments["kind"].as_str().unwrap_or("").trim().to_string();
            let from_bank = arguments["from_bank"].as_bool().unwrap_or(false);
            let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
            let text = arguments["text"].as_str().unwrap_or("").to_string();
            let near_y = arguments["near_y"].as_u64().map(|y| y as u32);
            let region_given = arguments["region"].as_str().map(str::trim).filter(|region| !region.is_empty()).map(str::to_string);
            let today = today(&writer);
            let world_writer = writer.clone();
            writer.change_character(name, &format!("the bank: {action}"), &text, near_y, |character| {
                let region = region_given.clone().unwrap_or_else(|| with_world(&world_writer, |world| world.standing.here.clone()));
                if region.is_empty() {
                    return Err("which town's bank? Say where the party is".to_string());
                }
                Ok(with_world(&world_writer, |world| match action.as_str() {
                    "deposit" => world.bank.deposit(&region, copper, character),
                    "withdraw" => world.bank.withdraw(&region, copper, character),
                    "transfer" | "letter_of_credit" => world.bank.transfer(&region, &to, copper),
                    "borrow" | "loan" => {
                        let standing = world.standing.clone();
                        world.bank.borrow(&standing, &region, copper, days, interest, today, character)
                    }
                    "repay" => world.bank.repay(&region, copper, character),
                    "buy_property" => world.bank.buy_property(&property, &kind, &region, copper, from_bank, today, character),
                    "sell_property" => world.bank.sell_property(&property, (copper > 0).then_some(copper), character),
                    other => format!("the bank cannot {other}"),
                }))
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

/// Write exercises for the writer to do under the writing, each with an empty line under it for
/// their answer. Whether they were written.
fn write_exercises(writer: &NoteWriter, about: &str, text: &str) -> bool {
    use ghostwriter::note_layout::{exercises_shortfall_at_full_size, place_exercises};
    info!("Writing exercises about {:?}, with room to answer each: {}", about, text);
    let written = Written { kind: "answer", about, wrote: text.to_string() };
    let wrote = writer.write(written, |page, _| (place_exercises(text, None, &page.lines).svg(), exercises_shortfall_at_full_size(text, None, &page.lines)));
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
            let map_path = writer.memory.as_ref().zip(ghostwriter::memory::current_place()).map(|(memory, place)| memory.map_path(&place.owner));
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

/// Whose companion PDF a picture goes in, for the picture server: the campaign's, in a game in a
/// folder (one for the whole campaign, named after its folder the first time), or else the
/// notebook's; and the library folder it is put in, beside the notebook
fn companion_owner() -> serde_json::Value {
    let Some(place) = ghostwriter::memory::current_place() else {
        return serde_json::json!({"notebook_id": "", "notebook": "", "folder": ""});
    };
    let folder = ghostwriter::memory::folder_path(std::path::Path::new(ghostwriter::memory::XOCHITL_DIR), &place.notebook_id);
    match &place.campaign {
        Some(campaign) => serde_json::json!({"notebook_id": place.owner, "notebook": campaign.name, "folder": folder}),
        None => serde_json::json!({"notebook_id": place.notebook_id, "notebook": place.notebook_name, "folder": folder}),
    }
}

/// A map, in full colour, as a page of the companion PDF. None if it could not be sent.
fn map_to_companion(writer: &NoteWriter, request: &ghostwriter::maps::MapRequest) -> Option<CompanionPage> {
    use base64::Engine as _;
    let image_url = writer.image_url.as_deref()?;
    if writer.is_testing() {
        info!("Testing: the map is not sent to the companion PDF");
        return None;
    }
    let png = ghostwriter::util::render_svg(&request.colour_svg(), VIRTUAL_WIDTH * 2, VIRTUAL_HEIGHT * 2)
        .and_then(|pixmap| pixmap.encode_png().map_err(|e| anyhow::anyhow!("{}", e)));
    let png = match png {
        Ok(png) => png,
        Err(e) => {
            log::error!("Could not make the map into a picture: {}", e);
            return None;
        }
    };
    let mut body = companion_owner();
    body["title"] = "".into();
    body["caption"] = "".into();
    body["png"] = base64::engine::general_purpose::STANDARD.encode(png).into();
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
    let font = ghostwriter::util::writing_font();
    let weight = ghostwriter::util::writing_font_weight();
    let picture = base64::engine::general_purpose::STANDARD.encode(png);
    // The picture as wide as the page allows, up to 600; the look under it, as many lines as fit
    let picture_size = (VIRTUAL_WIDTH - 100).min(600);
    let picture_left = (76 + (VIRTUAL_WIDTH - 100 - picture_size) / 2).min(96);
    let look_top = 124 + picture_size + 46;
    let look_lines = ((VIRTUAL_HEIGHT - 24).saturating_sub(look_top) / 30 + 1).min(8) as usize;
    let mut svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}">"#);
    svg.push_str(&format!(r#"<text x="76" y="100" font-family="{font}" font-weight="{weight}" font-size="36" fill="black">{}</text>"#, escape_xml(name)));
    svg.push_str(&format!(r#"<image x="{picture_left}" y="124" width="{picture_size}" height="{picture_size}" preserveAspectRatio="xMidYMid meet" href="data:image/png;base64,{picture}"/>"#));
    for (i, line) in wrap(look, VIRTUAL_WIDTH - 128, 24).iter().take(look_lines).enumerate() {
        svg.push_str(&format!(r#"<text x="76" y="{}" font-family="{font}" font-weight="{weight}" font-size="24" fill="black">{}</text>"#, look_top as usize + i * 30, escape_xml(line)));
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
                .and_then(|(memory, place)| memory.character(&place.owner, Some(name.as_str())))
                .and_then(|kept| serde_json::from_value::<ghostwriter::tabletop::Character>(kept).ok())
                .filter(|character| character.request.name.trim().eq_ignore_ascii_case(name.trim()));
            let described = match &kept {
                Some(character) => portrait_description(&character.request, &look),
                None => look.clone(),
            };
            info!("Making a portrait of {}: {}", name, described);
            let started = std::time::Instant::now();

            // In full colour, as a page of the companion PDF; drawn in the notebook if that fails
            if writer.companion && !writer.is_testing() {
                let mut body = companion_owner();
                body["name"] = name.clone().into();
                body["look"] = described.clone().into();
                body["caption"] = look.clone().into();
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
            if let (Some(memory), Some(place)) = (&writer.memory, ghostwriter::memory::current_place()) {
                let path = memory.portrait_path(&place.owner, &name);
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
    let drawn = Drawing::plan(svg, device_model, how.to_fit(svg).model()).and_then(|planned| lock!(pen).draw(&planned, false).map(|_| ()));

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
            lines_wider: 1.0,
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

    #[test]
    fn a_portrait_page_fits_the_page() {
        let svg = portrait_page("Brenna Ashford", "A tall half-elf ranger with a green hooded cloak, a longbow over one shoulder, a scar across her left cheek, grey eyes and a braid of dark red hair down her back.", &[]);
        let numbers = |attr: &str| -> Vec<u32> {
            svg.split(&format!("{attr}=\"")).skip(1).filter_map(|rest| rest.split('"').next()?.parse().ok()).collect()
        };
        let (widths, ys) = (numbers("width"), numbers("y"));
        // The picture, as wide as the page allows and not past its edge
        let (picture_size, picture_left) = (widths[1], numbers("x")[1]);
        assert!(picture_left >= 64 && picture_left + picture_size <= VIRTUAL_WIDTH, "picture at {picture_left}, {picture_size} wide");
        assert!(ys.iter().all(|&y| y <= VIRTUAL_HEIGHT - 24), "{ys:?}");
        assert!(ys.len() >= 4, "the name, the picture and some of the look");
    }
}
