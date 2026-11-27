//! What ghostwriter has written before, kept per notebook, so that it can carry on
//! where it left off: what the writer is studying, what it has answered already.
//!
//! The notebook open on the tablet is the document xochitl opened last, as its metadata
//! records, and the page is the one it was on. Each notebook's memory is a file of JSON
//! lines in the memory directory, named after the notebook's id.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where xochitl keeps its documents
pub const XOCHITL_DIR: &str = "/home/root/.local/share/remarkable/xochitl";

/// Whose memory the model is given: none, the whole notebook's, or the page's
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MemoryScope {
    Off,
    Notebook,
    Page,
}

impl MemoryScope {
    pub fn from_name(name: &str) -> MemoryScope {
        match name.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "false" => MemoryScope::Off,
            "page" => MemoryScope::Page,
            _ => MemoryScope::Notebook,
        }
    }
}

/// A page of a notebook
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub notebook_id: String,
    pub notebook_name: String,
    /// The page's own id where the notebook lists one, else its number
    pub page_id: String,
    /// Counting from 1
    pub page_number: u32,
}

/// One thing ghostwriter wrote
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    pub at: u64,
    pub page_id: String,
    pub page_number: u32,
    /// answer, correction or table
    pub kind: String,
    /// What the writer had written, as the model read it
    pub about: String,
    /// What ghostwriter wrote
    pub wrote: String,
}

/// The page ghostwriter is working on, for the tools to remember what they write against
static CURRENT_PLACE: Mutex<Option<Place>> = Mutex::new(None);

pub fn set_current_place(place: Option<Place>) {
    *CURRENT_PLACE.lock().unwrap() = place;
}

pub fn current_place() -> Option<Place> {
    CURRENT_PLACE.lock().unwrap().clone()
}

/// The notebook and page open on the tablet: the document opened last, on the page it was last on.
/// The folder a document is in, in the library, as a path from the top ("/Games/Campaign"), or "/" if it
/// is at the top: from the folders' metadata in `xochitl_dir`
pub fn folder_path(xochitl_dir: &Path, document_id: &str) -> String {
    let parent_of = |id: &str| -> Option<(String, String)> {
        let text = std::fs::read_to_string(xochitl_dir.join(format!("{id}.metadata"))).ok()?;
        let metadata: serde_json::Value = serde_json::from_str(&text).ok()?;
        Some((metadata["parent"].as_str().unwrap_or("").to_string(), metadata["visibleName"].as_str().unwrap_or("").to_string()))
    };
    let mut names = Vec::new();
    let mut id = parent_of(document_id).map(|(parent, _)| parent).unwrap_or_default();
    // A folder in the trash, or none: the top
    while !id.is_empty() && id != "trash" && names.len() < 16 {
        let Some((parent, name)) = parent_of(&id) else { break };
        names.push(name);
        id = parent;
    }
    names.reverse();
    format!("/{}", names.join("/"))
}

/// How a notebook's companion PDF is named: the notebook's name, then this
pub const COMPANION_SUFFIX: &str = " - Maps and Portraits";

pub fn open_place(xochitl_dir: &Path) -> Result<Place> {
    let mut newest: Option<(u64, String, serde_json::Value)> = None;
    for entry in std::fs::read_dir(xochitl_dir)? {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "metadata") {
            continue;
        }
        let Ok(metadata) = std::fs::read_to_string(&path).map_err(anyhow::Error::from).and_then(|text| Ok(serde_json::from_str::<serde_json::Value>(&text)?)) else {
            continue;
        };
        if metadata["type"] != "DocumentType" || metadata["deleted"] == true {
            continue;
        }
        // A companion PDF of maps and portraits is looked at, not written in: opening it to look
        // leaves it the latest opened, while going back to the notebook may not change that
        if metadata["visibleName"].as_str().is_some_and(|name| name.ends_with(COMPANION_SUFFIX)) {
            continue;
        }
        let last_opened = metadata["lastOpened"].as_str().and_then(|ms| ms.parse::<u64>().ok()).unwrap_or(0);
        if newest.as_ref().is_none_or(|(newest_opened, _, _)| last_opened > *newest_opened) {
            let id = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
            newest = Some((last_opened, id, metadata));
        }
    }
    let (_, notebook_id, metadata) = newest.context("No document has been opened")?;
    let page_index = metadata["lastOpenedPage"].as_u64().unwrap_or(0) as usize;

    // The page's id, from the notebook's list of pages, so that it stays the page's if pages move
    let content = std::fs::read_to_string(xochitl_dir.join(format!("{notebook_id}.content")))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let page_id = content
        .as_ref()
        .and_then(|content| page_ids(content).get(page_index).cloned())
        .unwrap_or_else(|| format!("page-{}", page_index + 1));

    Ok(Place {
        notebook_id,
        notebook_name: metadata["visibleName"].as_str().unwrap_or("").to_string(),
        page_id,
        page_number: page_index as u32 + 1,
    })
}

/// The ids of a notebook's pages, in order, from its .content
fn page_ids(content: &serde_json::Value) -> Vec<String> {
    // Newer notebooks: cPages.pages, each with an id, deleted ones marked
    if let Some(pages) = content["cPages"]["pages"].as_array() {
        return pages
            .iter()
            .filter(|page| page["deleted"]["value"].as_i64().unwrap_or(0) == 0)
            .filter_map(|page| page["id"].as_str().map(str::to_string))
            .collect();
    }
    // Older ones: a list of ids
    content["pages"]
        .as_array()
        .map(|pages| pages.iter().filter_map(|page| page.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// The memories of every notebook, in a directory
pub struct MemoryStore {
    dir: PathBuf,
}

impl MemoryStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn file(&self, notebook_id: &str) -> PathBuf {
        // Notebook ids are UUIDs; anything else is kept out of the path
        let safe: String = notebook_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        self.dir.join(format!("{safe}.jsonl"))
    }

    /// Remember something written on this page.
    pub fn remember(&self, place: &Place, kind: &str, about: &str, wrote: &str) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let memory = Memory {
            at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_secs()).unwrap_or(0),
            page_id: place.page_id.clone(),
            page_number: place.page_number,
            kind: kind.to_string(),
            about: about.to_string(),
            wrote: wrote.to_string(),
        };
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(self.file(&place.notebook_id))?;
        writeln!(file, "{}", serde_json::to_string(&memory)?)?;
        Ok(())
    }

    /// The last `limit` memories of the notebook, or only of the page, oldest first.
    pub fn recall(&self, place: &Place, scope: MemoryScope, limit: usize) -> Vec<Memory> {
        if scope == MemoryScope::Off || limit == 0 {
            return Vec::new();
        }
        let Ok(text) = std::fs::read_to_string(self.file(&place.notebook_id)) else {
            return Vec::new();
        };
        let memories: Vec<Memory> = text
            .lines()
            .filter_map(|line| serde_json::from_str::<Memory>(line).ok())
            .filter(|memory| scope == MemoryScope::Notebook || memory.page_id == place.page_id)
            // Characters are told of on their own, from any page
            .filter(|memory| memory.kind != CHARACTER)
            .collect();
        memories[memories.len().saturating_sub(limit)..].to_vec()
    }

    /// The characters made in the notebook, on any page: the latest sheet of each, by name
    pub fn characters(&self, place: &Place) -> Vec<Memory> {
        let Ok(text) = std::fs::read_to_string(self.file(&place.notebook_id)) else {
            return Vec::new();
        };
        let mut characters: Vec<Memory> = Vec::new();
        for memory in text.lines().filter_map(|line| serde_json::from_str::<Memory>(line).ok()).filter(|memory| memory.kind == CHARACTER) {
            characters.retain(|character| !character.about.eq_ignore_ascii_case(&memory.about));
            characters.push(memory);
        }
        characters
    }

    /// The maps and portraits drawn for the notebook, on any page: the latest of each, by what it is of
    pub fn pictures(&self, place: &Place) -> Vec<Memory> {
        let Ok(text) = std::fs::read_to_string(self.file(&place.notebook_id)) else {
            return Vec::new();
        };
        let mut pictures: Vec<Memory> = Vec::new();
        for memory in text.lines().filter_map(|line| serde_json::from_str::<Memory>(line).ok()).filter(|memory| memory.kind == "map" || memory.kind == "portrait") {
            pictures.retain(|picture| !(picture.kind == memory.kind && picture.about.eq_ignore_ascii_case(&memory.about)));
            pictures.push(memory);
        }
        pictures
    }

    /// Where the notebook's characters are kept in full, by name, for filling in sheets
    fn characters_file(&self, notebook_id: &str) -> PathBuf {
        let safe: String = notebook_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        self.dir.join("characters").join(format!("{safe}.json"))
    }

    /// Keep a character in full (as JSON), by its name, replacing any of the same name
    pub fn save_character(&self, notebook_id: &str, name: &str, character: serde_json::Value) -> Result<()> {
        let path = self.characters_file(notebook_id);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut all: Vec<serde_json::Value> = std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        all.retain(|kept| !kept["name"].as_str().is_some_and(|kept| kept.eq_ignore_ascii_case(name)));
        all.push(serde_json::json!({"name": name, "character": character}));
        std::fs::write(&path, serde_json::to_string_pretty(&all)?)?;
        // And among every notebook's, for a game played across documents
        if notebook_id != EVERY_NOTEBOOK {
            self.save_character(EVERY_NOTEBOOK, name, all.last().map(|kept| kept["character"].clone()).unwrap_or_default())?;
        }
        Ok(())
    }

    /// Every character kept, from every notebook, oldest first (as JSON)
    pub fn every_character(&self) -> Vec<serde_json::Value> {
        let all: Vec<serde_json::Value> = std::fs::read_to_string(self.characters_file(EVERY_NOTEBOOK)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        all.into_iter().map(|kept| kept["character"].clone()).collect()
    }

    /// A character kept in full: the one of this name, or the last kept if there is none of it
    pub fn character(&self, notebook_id: &str, name: Option<&str>) -> Option<serde_json::Value> {
        let all: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(self.characters_file(notebook_id)).ok()?).ok()?;
        let named = name.and_then(|name| {
            let name = name.trim().to_ascii_lowercase();
            all.iter().rev().find(|kept| kept["name"].as_str().is_some_and(|kept| {
                let kept = kept.to_ascii_lowercase();
                !name.is_empty() && (kept == name || kept.contains(&name) || name.contains(&kept))
            }))
        });
        named.or(all.last()).map(|kept| kept["character"].clone())
    }

    /// A character kept: in this notebook, or else in any
    pub fn character_anywhere(&self, notebook_id: &str, name: Option<&str>) -> Option<serde_json::Value> {
        self.character(notebook_id, name).or_else(|| self.character(EVERY_NOTEBOOK, name))
    }

    /// The last character sheet page kept, from whichever notebook
    pub fn latest_sheet_path(&self) -> PathBuf {
        self.dir.join("sheets").join("latest.png")
    }

    /// Where the picture of the notebook's character sheet page is kept
    pub fn sheet_path(&self, notebook_id: &str) -> PathBuf {
        let safe: String = notebook_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        self.dir.join("sheets").join(format!("{safe}.png"))
    }

    /// Where the last map drawn for a notebook is kept: what was asked for, and a picture of its page
    pub fn map_path(&self, notebook_id: &str) -> PathBuf {
        let safe: String = notebook_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        self.dir.join("maps").join(format!("{safe}.json"))
    }

    /// Where the portrait of a character is kept
    pub fn portrait_path(&self, name: &str) -> PathBuf {
        let safe: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
        self.dir.join("portraits").join(format!("{safe}.png"))
    }

    /// Keep this picture (a PNG) as the notebook's character sheet page
    pub fn save_sheet(&self, notebook_id: &str, png: &[u8]) -> Result<PathBuf> {
        let path = self.sheet_path(notebook_id);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, png)?;
        Ok(path)
    }
}

/// Where characters and sheets kept from every notebook are filed
const EVERY_NOTEBOOK: &str = "every-notebook";

/// The kind of memory a character sheet is kept as, its name as what it is about
pub const CHARACTER: &str = "character";

/// The characters, put as a part of the prompt. Empty if there are none.
pub fn characters_for_prompt(characters: &[Memory]) -> String {
    if characters.is_empty() {
        return String::new();
    }
    let mut text = String::from(
        "\n\nCHARACTERS - the character sheets you made in this notebook, on whatever page they are (the writer may have changed things since: what is written on the page, or on the character sheet image if you are shown one, is newer):\n",
    );
    for character in characters {
        text.push_str(&format!("- (page {}) {}\n", character.page_number, character.wrote));
    }
    text
}

/// The maps and portraits drawn for the notebook, put as a part of the illustrator's prompt: the
/// whole list, so that it never has to guess what has been drawn
pub fn pictures_for_prompt(pictures: &[Memory]) -> String {
    if pictures.is_empty() {
        return String::from("\n\nPICTURES DRAWN IN THIS NOTEBOOK: none yet. No map and no portrait has been drawn so far, whatever the other notes say: if the story is in a place, a map of it would help now.\n");
    }
    let mut text = String::from("\n\nPICTURES DRAWN IN THIS NOTEBOOK - the only true list of what has been drawn (anything not here has not been drawn):\n");
    for picture in pictures {
        let what = picture.wrote.lines().next().unwrap_or("");
        match picture.kind.as_str() {
            "map" => text.push_str(&format!("- Map \"{}\", asked for on page {}: {}\n", picture.about, picture.page_number, what)),
            _ => text.push_str(&format!("- Portrait of {}, asked for on page {}\n", picture.about, picture.page_number)),
        }
    }
    text
}

/// The memories, put as a part of the prompt. Empty if there are none.
pub fn memories_for_prompt(place: &Place, scope: MemoryScope, memories: &[Memory]) -> String {
    if memories.is_empty() {
        return String::new();
    }
    let whose = match scope {
        MemoryScope::Page => format!("on this page (page {})", place.page_number),
        _ => format!("in this notebook (\"{}\", now on page {})", place.notebook_name, place.page_number),
    };
    let mut text = format!(
        "\n\nMEMORY - what you have written before {whose}, oldest first. Use it to understand what the writer is working on, and do not repeat yourself:\n"
    );
    for memory in memories {
        let wrote: String = memory.wrote.chars().take(300).collect();
        text.push_str(&format!("- page {}: {} about \"{}\": {}\n", memory.page_number, memory.kind, memory.about, wrote));
    }
    text
}

#[cfg(test)]
mod tests {

    #[test]
    fn folder_path_follows_the_parents() {
        let dir = std::env::temp_dir().join(format!("gw-folders-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("book.metadata"), r#"{"parent": "inner", "visibleName": "Campaign notes", "type": "DocumentType"}"#).unwrap();
        std::fs::write(dir.join("inner.metadata"), r#"{"parent": "outer", "visibleName": "Campaign", "type": "CollectionType"}"#).unwrap();
        std::fs::write(dir.join("outer.metadata"), r#"{"parent": "", "visibleName": "Games", "type": "CollectionType"}"#).unwrap();
        std::fs::write(dir.join("top.metadata"), r#"{"parent": "", "visibleName": "Loose", "type": "DocumentType"}"#).unwrap();
        assert_eq!(folder_path(&dir, "book"), "/Games/Campaign");
        assert_eq!(folder_path(&dir, "top"), "/");
        assert_eq!(folder_path(&dir, "missing"), "/");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    use super::*;

    fn place(page: &str, number: u32) -> Place {
        Place {
            notebook_id: "40438ed8-794c-4b0d-a5bc-4fe739939316".to_string(),
            notebook_name: "Latin".to_string(),
            page_id: page.to_string(),
            page_number: number,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ghostwriter-memory-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn remembers_per_notebook_and_recalls_by_page_or_notebook() {
        let store = MemoryStore::new(temp_dir("recall"));
        store.remember(&place("p1", 1), "answer", "What is amicus?", "friend").unwrap();
        store.remember(&place("p2", 2), "table", "Decline puella", "Case | Singular | Plural").unwrap();
        store.remember(&place("p2", 2), "correction", "puellarum", "-> puellis").unwrap();

        let notebook = store.recall(&place("p2", 2), MemoryScope::Notebook, 10);
        assert_eq!(notebook.len(), 3);
        assert_eq!(notebook[0].about, "What is amicus?");

        let page = store.recall(&place("p2", 2), MemoryScope::Page, 10);
        assert_eq!(page.iter().map(|memory| memory.kind.as_str()).collect::<Vec<_>>(), vec!["table", "correction"]);

        assert_eq!(store.recall(&place("p2", 2), MemoryScope::Notebook, 1)[0].kind, "correction");
        assert!(store.recall(&place("p2", 2), MemoryScope::Off, 10).is_empty());
    }

    #[test]
    fn an_unknown_notebook_has_no_memories() {
        let store = MemoryStore::new(temp_dir("unknown"));
        assert!(store.recall(&place("p1", 1), MemoryScope::Notebook, 10).is_empty());
        assert_eq!(memories_for_prompt(&place("p1", 1), MemoryScope::Notebook, &[]), "");
    }

    #[test]
    fn the_prompt_names_the_notebook_and_lists_the_memories() {
        let memories = vec![Memory {
            at: 0,
            page_id: "p1".to_string(),
            page_number: 1,
            kind: "answer".to_string(),
            about: "What is amicus?".to_string(),
            wrote: "friend".to_string(),
        }];

        let text = memories_for_prompt(&place("p3", 3), MemoryScope::Notebook, &memories);

        assert!(text.contains("\"Latin\""));
        assert!(text.contains("- page 1: answer about \"What is amicus?\": friend"));
    }

    #[test]
    fn finds_the_open_notebook_and_its_page() {
        let dir = temp_dir("open");
        std::fs::create_dir_all(&dir).unwrap();
        let metadata = |name: &str, opened: &str, page: u32| {
            format!(r#"{{"type": "DocumentType", "visibleName": "{name}", "lastOpened": "{opened}", "lastOpenedPage": {page}}}"#)
        };
        std::fs::write(dir.join("old.metadata"), metadata("Old", "1000", 0)).unwrap();
        std::fs::write(dir.join("new.metadata"), metadata("Latin", "2000", 1)).unwrap();
        std::fs::write(dir.join("folder.metadata"), r#"{"type": "CollectionType", "lastOpened": "9999"}"#).unwrap();
        std::fs::write(
            dir.join("new.content"),
            r#"{"cPages": {"pages": [{"id": "first"}, {"id": "gone", "deleted": {"value": 1}}, {"id": "second"}]}}"#,
        )
        .unwrap();

        let open = open_place(&dir).unwrap();

        assert_eq!(open, Place { notebook_id: "new".to_string(), notebook_name: "Latin".to_string(), page_id: "second".to_string(), page_number: 2 });
    }

    #[test]
    fn notebook_ids_cannot_leave_the_memory_directory() {
        let store = MemoryStore::new("/tmp/memories");
        assert_eq!(store.file("../../etc/passwd"), PathBuf::from("/tmp/memories/etcpasswd.jsonl"));
    }
}
