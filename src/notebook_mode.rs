//! What ghostwriter does in each notebook: answers and corrections (the default), answers only,
//! corrections only, or the D&D game master. Each notebook keeps the mode it was given, in
//! `notebook_modes.json` in the memory directory; a notebook never given one is answered and
//! corrected. The mode is looked up for the notebook open when ghostwriter is asked, so changing it
//! needs no restart.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config::Config;

/// The modes, by the name the AI panel and gwctl use, with their prompt files
pub const MODES: [(&str, &str); 4] = [
    ("both", "notebook_assistant.json"),
    ("answers", "notebook_answers.json"),
    ("corrections", "notebook_corrections.json"),
    ("dnd", "notebook_dm.json"),
];

/// Where a notebook has none: answers and corrections
pub const DEFAULT_MODE: &str = "both";

const MODES_FILE: &str = "notebook_modes.json";

fn modes_path(memory_dir: &str) -> PathBuf {
    Path::new(memory_dir).join(MODES_FILE)
}

/// The mode of each notebook given one, by notebook id
pub fn load(memory_dir: &str) -> BTreeMap<String, String> {
    std::fs::read_to_string(modes_path(memory_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// A notebook's mode: the one it was given, or answers and corrections
pub fn of(memory_dir: &str, notebook_id: &str) -> String {
    load(memory_dir).get(notebook_id).filter(|mode| is_mode(mode)).cloned().unwrap_or_else(|| DEFAULT_MODE.to_string())
}

pub fn is_mode(mode: &str) -> bool {
    MODES.iter().any(|(name, _)| *name == mode)
}

/// Give a notebook a mode. Answers and corrections, the default, is kept by forgetting it.
pub fn set(memory_dir: &str, notebook_id: &str, mode: &str) -> anyhow::Result<()> {
    anyhow::ensure!(is_mode(mode), "mode: both, answers, corrections or dnd");
    let mut modes = load(memory_dir);
    if mode == DEFAULT_MODE {
        modes.remove(notebook_id);
    } else {
        modes.insert(notebook_id.to_string(), mode.to_string());
    }
    std::fs::create_dir_all(memory_dir)?;
    let path = modes_path(memory_dir);
    let temporary = path.with_extension("json.new");
    std::fs::write(&temporary, serde_json::to_string_pretty(&modes)?)?;
    std::fs::rename(&temporary, &path)?;
    Ok(())
}

/// The mode a prompt file is for, if it is one of the notebook prompts
pub fn mode_of_prompt(prompt: &str) -> Option<&'static str> {
    let file = Path::new(prompt).file_name()?.to_str()?;
    MODES.iter().find(|(_, prompt_file)| *prompt_file == file).map(|(name, _)| *name)
}

/// The prompt file for a mode, beside the configured one (or bare, for the built-in prompts)
pub fn prompt_for(configured: &str, mode: &str) -> String {
    let file = MODES.iter().find(|(name, _)| *name == mode).map(|(_, file)| *file).unwrap_or(MODES[0].1);
    match Path::new(configured).parent().filter(|dir| !dir.as_os_str().is_empty()) {
        Some(dir) => dir.join(file).to_string_lossy().to_string(),
        None => file.to_string(),
    }
}

/// Whether modes are kept per notebook: when the configured prompt is one of the notebook
/// prompts, on the tablet. Another prompt, or a test on a picture, is left as it is.
pub fn per_notebook(config: &Config) -> bool {
    mode_of_prompt(&config.prompt).is_some() && !config.is_test_mode() && config.input_png.is_none()
}

/// The prompts of every mode, to offer the tools any of them may need
pub fn all_prompts(config: &Config) -> Vec<String> {
    if per_notebook(config) {
        MODES.iter().map(|(mode, _)| prompt_for(&config.prompt, mode)).collect()
    } else {
        vec![config.prompt.clone()]
    }
}

/// The config for the notebook open now: its prompt the one for its mode. In D&D, notebooks
/// in a folder share it as a campaign.
pub fn config_for_open_notebook(config: &Config) -> Config {
    let mut config = config.clone();
    if per_notebook(&config) {
        match crate::memory::open_notebook_id(Path::new(crate::memory::XOCHITL_DIR)) {
            Ok(notebook_id) => {
                let mode = of(&config.memory_dir, &notebook_id);
                config.prompt = prompt_for(&config.prompt, &mode);
                log::info!("This notebook's mode: {mode}");
            }
            Err(e) => {
                log::info!("Cannot tell which notebook is open ({e}): answering and correcting");
                config.prompt = prompt_for(&config.prompt, DEFAULT_MODE);
            }
        }
    }
    crate::memory::set_campaigns(config.prompt.contains("notebook_dm"));
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_dir(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("ghostwriter-modes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.to_string_lossy().to_string()
    }

    #[test]
    fn a_notebook_without_a_mode_is_answered_and_corrected() {
        let dir = memory_dir("default");
        assert_eq!(of(&dir, "nb-1"), "both");
    }

    #[test]
    fn each_notebook_keeps_its_own_mode() {
        let dir = memory_dir("own");
        set(&dir, "game", "dnd").unwrap();
        set(&dir, "homework", "corrections").unwrap();
        assert_eq!(of(&dir, "game"), "dnd");
        assert_eq!(of(&dir, "homework"), "corrections");
        assert_eq!(of(&dir, "other"), "both");
        // Back to the default: forgotten
        set(&dir, "game", "both").unwrap();
        assert_eq!(of(&dir, "game"), "both");
        assert!(!load(&dir).contains_key("game"));
        assert!(set(&dir, "game", "poetry").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prompts_are_found_beside_the_configured_one() {
        assert_eq!(prompt_for("/home/root/ghostwriter/notebook_assistant.json", "dnd"), "/home/root/ghostwriter/notebook_dm.json");
        assert_eq!(prompt_for("notebook_dm.json", "both"), "notebook_assistant.json");
        assert_eq!(mode_of_prompt("/home/root/ghostwriter/notebook_corrections.json"), Some("corrections"));
        assert_eq!(mode_of_prompt("general.json"), None);
    }
}
