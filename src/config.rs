use crate::device::DeviceModel;
use crate::pen::DrawingPen;
use crate::touch::TriggerCorner;
use anyhow::Result;
use figment::{
    providers::{Env, Format, Serialized, Toml},
    Figment,
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Config {
    // Direct mapping to CLI args - no arbitrary grouping
    pub engine: Option<String>,
    pub engine_base_url: Option<String>,
    pub engine_api_key: Option<String>,
    pub model: String,
    pub prompt: String,
    pub no_submit: bool,
    pub no_draw: bool,
    pub no_svg: bool,
    pub no_keyboard: bool,
    pub no_draw_progress: bool,
    pub pen: String,
    pub no_select_pen: bool,
    /// Write notes with whatever pen is selected, never opening the palette
    pub keep_pen: bool,
    pub no_color: bool,
    pub stream: bool,
    pub input_png: Option<String>,
    pub output_file: Option<String>,
    pub model_output_file: Option<String>,
    pub save_screenshot: Option<String>,
    pub save_bitmap: Option<String>,
    pub no_loop: bool,
    pub no_trigger: bool,
    pub apply_segmentation: bool,
    pub web_search: bool,
    pub thinking: bool,
    pub thinking_tokens: u32,
    /// For OpenAI-compatible engines: sent as reasoning_effort ("none" turns thinking off)
    pub reasoning_effort: Option<String>,
    pub log_level: String,
    pub trigger_corner: String,
    /// Whether a touch in the trigger corner asks for a reply. On a Paper Pro the upper
    /// right corner is also where a notebook's close button is
    pub corner_trigger: bool,
    /// Trigger when the pen has been lifted for this many seconds after writing
    pub trigger_on_pause: Option<u32>,
    /// Two quick taps of the Marker's eraser end ask for a reply at once
    pub summon_with_eraser: bool,
    /// What ghostwriter remembers of what it wrote before: off, notebook or page
    pub memory: String,
    /// How many earlier notes it is reminded of
    pub memory_entries: u32,
    /// Where the memories are kept, a file per notebook
    pub memory_dir: String,
    /// How big notes and tables are written: small, medium, large, or a percentage
    pub text_size: String,
    /// Refresh the screen after a reply is written, so its ink settles and ghosting clears
    pub refresh_after_reply: bool,
    /// How: "area" (only where it was written, as soon as each part is written) or "page" (the
    /// whole screen, once the reply is done)
    pub refresh_style: String,
    /// The font notes, tables and marks are written in: "courier" (thick, typewriter-like) or
    /// "handwriting"
    pub font: String,
    /// How letters are written: "pen" (along the middle of each, a few strokes a letter, the
    /// way a pen writes) or "filled" (filled in exactly, many short strokes a letter: the
    /// notebook app keeps every stroke in memory, and pages of them fill it up)
    #[serde(default = "default_letters")]
    pub letters: String,
    /// When an answer does not fit below the writing: shrink (write it smaller), scroll (scroll
    /// the page up to make room) or next_page (write it on the next page, a new one after the last)
    pub when_full: String,
    /// Where pictures (character portraits) are made: the portrait server on the PC, e.g.
    /// http://192.168.1.10:7861. Unset, it is the model's server on port 7861.
    pub image_url: Option<String>,
    /// In a game (D&D mode): after each reply, the illustrator looks at the page and draws a map
    /// or a portrait on the next page when one would help. The panel's map and portrait buttons
    /// work either way.
    pub draw_maps: bool,
    /// Maps and portraits go to the notebook's companion PDF (made on the PC and sent through
    /// the reMarkable cloud), in full colour, rather than being drawn in the notebook. A battle
    /// map with people moved is a new page of it.
    pub companion: bool,
    // Simulation/test mode options
    pub test_mode: Option<String>,
    pub test_device_model: Option<DeviceModel>,
    pub test_touch_events_file: Option<String>,
    pub test_screenshot_dir: Option<String>,
    pub test_auto_trigger_delay: Option<u32>, // seconds
    pub test_interaction_log: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            engine: None,
            engine_base_url: None,
            engine_api_key: None,
            model: "claude-sonnet-4-6".to_string(),
            prompt: "general.json".to_string(),
            no_submit: false,
            no_draw: false,
            no_svg: false,
            no_keyboard: false,
            no_draw_progress: false,
            pen: "fineliner".to_string(),
            no_select_pen: false,
            keep_pen: false,
            no_color: false,
            stream: false,
            input_png: None,
            output_file: None,
            model_output_file: None,
            save_screenshot: None,
            save_bitmap: None,
            no_loop: false,
            no_trigger: false,
            apply_segmentation: false,
            web_search: false,
            thinking: false,
            thinking_tokens: 5000,
            reasoning_effort: None,
            log_level: "info".to_string(),
            trigger_corner: "UR".to_string(),
            corner_trigger: true,
            trigger_on_pause: None,
            summon_with_eraser: true,
            memory: "notebook".to_string(),
            memory_entries: 12,
            memory_dir: "/home/root/ghostwriter/memory".to_string(),
            text_size: "medium".to_string(),
            refresh_after_reply: true,
            refresh_style: "area".to_string(),
            font: "courier".to_string(),
            letters: default_letters(),
            when_full: "shrink".to_string(),
            image_url: None,
            draw_maps: true,
            companion: true,
            // Simulation/test mode defaults
            test_mode: None,
            test_device_model: None,
            test_touch_events_file: None,
            test_screenshot_dir: None,
            test_auto_trigger_delay: None,
            test_interaction_log: None,
        }
    }
}

impl Config {
    /// Load configuration using figment (file -> env -> CLI precedence)
    pub fn load<T: Serialize>(args: &T) -> Result<Self> {
        Self::load_from(args, &Self::config_path()?)
    }

    /// Like `load`, but reading the TOML config from `config_path`
    pub fn load_from<T: Serialize>(args: &T, config_path: &std::path::Path) -> Result<Self> {
        let config: Self = Figment::new()
            // Start with built-in defaults
            .merge(Serialized::defaults(Config::default()))
            // Then layer in TOML config file (if it exists)
            .merge(Toml::file(config_path))
            // Then environment variables (GHOSTWRITER_MODEL, etc.)
            .merge(Env::prefixed("GHOSTWRITER_"))
            // Finally CLI arguments (highest precedence)
            .merge(Serialized::globals(args))
            .extract()
            .map_err(|e| anyhow::anyhow!("Configuration error: {}", e))?;

        // Validate the final configuration
        config.validate()?;
        Ok(config)
    }

    /// Save current configuration to TOML file
    pub fn save(&self) -> Result<()> {
        let config_path = Self::config_path()?;

        log::info!("Saving config to {:?}", config_path);
        let content = toml::to_string_pretty(self).map_err(|e| anyhow::anyhow!("Failed to serialize config: {}", e))?;

        std::fs::write(&config_path, content).map_err(|e| anyhow::anyhow!("Failed to write config file {:?}: {}", config_path, e))?;

        Ok(())
    }

    /// Get the config file path: ~/.ghostwriter.toml
    pub fn config_path() -> Result<std::path::PathBuf> {
        let home = std::env::var("HOME").map_err(|_| anyhow::anyhow!("HOME environment variable not set"))?;
        Ok(std::path::Path::new(&home).join(".ghostwriter.toml"))
    }

    /// Validate the configuration and return any errors
    pub fn validate(&self) -> Result<()> {
        // Validate trigger corner
        TriggerCorner::from_string(&self.trigger_corner)?;

        // Validate the pen to draw with
        DrawingPen::from_name(&self.pen)?;

        // Validate thinking tokens
        if self.thinking_tokens == 0 {
            return Err(anyhow::anyhow!("thinking_tokens must be greater than 0"));
        }

        Ok(())
    }

    /// Check if test mode is enabled
    pub fn is_test_mode(&self) -> bool {
        self.test_mode.is_some()
    }

    /// Whether the model is to be told that it can draw in colour: on a Paper Pro, where
    /// ghostwriter changes the pen's colour through the palette, unless that is turned off.
    pub fn draws_in_colour(&self) -> bool {
        !self.no_color && !self.no_select_pen && !self.no_draw && !self.is_test_mode() && DeviceModel::detect() == DeviceModel::RemarkablePaperPro
    }

    /// Get the test device model, or None if not in test mode
    pub fn get_test_device_model(&self) -> Option<DeviceModel> {
        self.test_device_model
    }
}

fn default_letters() -> String {
    "pen".to_string()
}
