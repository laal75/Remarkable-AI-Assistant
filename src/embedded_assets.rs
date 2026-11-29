use anyhow::{Context, Result};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "prompts/"]
pub struct AssetPrompts;

#[derive(Embed)]
#[folder = "utils/"]
#[include = "rmpp/uinput-*"]
pub struct AssetUtils;

// Function to provide access to the uinput module data
pub fn get_uinput_module_data(version: &str) -> Option<Vec<u8>> {
    let target_module_filename = format!("rmpp/uinput-{}.ko", version);
    AssetUtils::get(target_module_filename.as_str()).map(|asset| asset.data.to_vec())
}

/// Load a prompt or tool definition: a local file of that name if there is one,
/// otherwise the copy bundled into the binary from `prompts/`.
pub fn load_config(filename: &str) -> Result<String> {
    log::debug!("Loading config from {}", filename);

    let text = if std::path::Path::new(filename).exists() {
        std::fs::read_to_string(filename).with_context(|| format!("Failed to read {filename}"))?
    } else {
        let asset = AssetPrompts::get(filename).with_context(|| format!("No file or bundled prompt named '{filename}'"))?;
        String::from_utf8(asset.data.into_owned())?
    };
    Ok(for_page_size(&text))
}

/// A prompt or tool definition with the page's size as it is on this tablet. They are
/// written for the Paper Pro's page, 768 x 1024; where they give its size in these words,
/// the size of the page here is put instead.
pub fn for_page_size(text: &str) -> String {
    use crate::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};
    if (VIRTUAL_WIDTH, VIRTUAL_HEIGHT) == (768, 1024) {
        return text.to_string();
    }
    text.replace("768x1024", &format!("{VIRTUAL_WIDTH}x{VIRTUAL_HEIGHT}"))
        .replace("768 x 1024", &format!("{VIRTUAL_WIDTH} x {VIRTUAL_HEIGHT}"))
        .replace("1024 px tall", &format!("{VIRTUAL_HEIGHT} px tall"))
}

/// The tools a prompt file names in its "tools" list; draw_text and draw_svg if it names none.
pub fn prompt_tools(prompt_file: &str) -> Result<Vec<String>> {
    let prompt: serde_json::Value = serde_json::from_str(prompt_file)?;
    match prompt["tools"].as_array() {
        Some(tools) => Ok(tools.iter().filter_map(|tool| tool.as_str().map(str::to_string)).collect()),
        None => Ok(vec!["draw_text".to_string(), "draw_svg".to_string()]),
    }
}

/// The prompt for the second look at the page, after the reply (the illustrator's, in a game), if
/// the prompt named `prompt_name` has one: a file of that name beside it, or else the bundled one
pub fn illustrator_prompt(prompt_name: &str) -> Option<String> {
    let prompt: serde_json::Value = serde_json::from_str(&load_config(prompt_name).ok()?).ok()?;
    let name = prompt["illustrator"].as_str()?.to_string();
    let beside = std::path::Path::new(prompt_name).parent().map(|dir| dir.join(&name)).filter(|path| path.exists());
    Some(beside.map(|path| path.to_string_lossy().to_string()).unwrap_or(name))
}

/// Whether the prompt named `prompt_name` lets the model type text, which needs a text cursor
pub fn prompt_types_text(prompt_name: &str) -> bool {
    load_config(prompt_name)
        .and_then(|prompt| prompt_tools(&prompt))
        .map(|tools| tools.iter().any(|tool| tool == "draw_text"))
        .unwrap_or(true)
}

/// A prompt or tool definition as it should read for a display that ghostwriter can
/// draw on in colour. The bundled ones are written for a black and white display; where
/// they say so in these words they are changed, and anything else is left as it is.
pub fn for_colour_display(text: &str) -> String {
    text.replace(
        "The display can only show black and white.",
        "The display shows colour. Draw in black as a rule. Where a colour helps, a shape's stroke or a text's fill can be one of these instead, by name: gray, blue, red, green, yellow, cyan, magenta. Do not use white.",
    )
    .replace("which can only display grayscale", "which displays colour")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_master_answers_out_of_character_with_a_prompt_of_its_own() {
        let raw = load_config("notebook_dm.json").unwrap();
        let tools = prompt_tools(&raw).unwrap();
        for tool in ["out_of_character", "make_creature", "write_note", "stay_quiet"] {
            assert!(tools.iter().any(|offered| offered == tool), "{tool} offered");
            assert!(load_config(&format!("tool_{tool}.json")).is_ok(), "{tool} defined");
        }
        let prompt: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let ooc = prompt["out_of_character"].as_str().unwrap();
        assert!(ooc.contains("OOC:") && ooc.contains("not the story"));
        assert!(prompt["prompt"].as_str().unwrap().contains("call out_of_character only"));
    }

    #[test]
    fn prompts_name_the_tools_they_offer() {
        assert_eq!(prompt_tools(r#"{"prompt": "p", "tools": ["draw_svg", "stay_quiet"]}"#).unwrap(), vec!["draw_svg", "stay_quiet"]);
        assert_eq!(prompt_tools(r#"{"prompt": "p"}"#).unwrap(), vec!["draw_text", "draw_svg"]);
        assert!(prompt_types_text("general.json"));
    }

    #[test]
    fn the_bundled_prompts_can_be_told_about_colour() {
        let tool = load_config("tool_draw_svg.json").unwrap();
        let coloured = for_colour_display(&tool);
        assert!(tool.contains("black and white") && !coloured.contains("black and white"));
        assert!(coloured.contains("magenta"));
        // Still the JSON it was
        assert!(serde_json::from_str::<serde_json::Value>(&coloured).is_ok());

        let prompt = load_config("general.json").unwrap();
        assert!(prompt.contains("grayscale") && !for_colour_display(&prompt).contains("grayscale"));
    }
}
