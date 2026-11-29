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
    /// Whose memory it is: the notebook's, or in a game, its campaign's (the folder it is in)
    pub owner: String,
    /// The campaign the notebook is part of, in a game, if it is in a folder
    pub campaign: Option<Campaign>,
}

/// A campaign: a folder of the library, in a game, whose notebooks share one memory (story,
/// characters, sheets, maps and portraits)
#[derive(Debug, Clone, PartialEq)]
pub struct Campaign {
    pub folder_id: String,
    /// The folder's name
    pub name: String,
    /// The folder's path in the library, "/Games/Curse of Strahd"
    pub path: String,
}

/// Whether notebooks in a folder share their folder's memory, as campaigns (in a game)
static CAMPAIGNS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_campaigns(on: bool) {
    CAMPAIGNS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The memory owner name a campaign's memory is kept under
fn campaign_owner(folder_id: &str) -> String {
    format!("campaign-{folder_id}")
}

/// The campaign a document is part of, from the folder it is in: none at the top of the
/// library or in the trash, or when campaigns are off
pub fn campaign_of(xochitl_dir: &Path, document_id: &str) -> Option<Campaign> {
    if !CAMPAIGNS.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let metadata = |id: &str| -> Option<serde_json::Value> { serde_json::from_str(&std::fs::read_to_string(xochitl_dir.join(format!("{id}.metadata"))).ok()?).ok() };
    let folder_id = metadata(document_id)?["parent"].as_str()?.to_string();
    if folder_id.is_empty() || folder_id == "trash" {
        return None;
    }
    let name = metadata(&folder_id).and_then(|folder| folder["visibleName"].as_str().map(|name| name.trim().to_string())).unwrap_or_default();
    Some(Campaign { path: folder_path(xochitl_dir, document_id), folder_id, name })
}

/// The other documents in a campaign's folder, by name (not the companion PDFs)
pub fn campaign_documents(xochitl_dir: &Path, campaign: &Campaign) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(xochitl_dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "metadata"))
        .filter_map(|entry| serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(entry.path()).ok()?).ok())
        .filter(|metadata| metadata["parent"] == campaign.folder_id.as_str() && metadata["type"] == "DocumentType" && metadata["deleted"] != true)
        .filter_map(|metadata| metadata["visibleName"].as_str().map(|name| name.trim().to_string()))
        .filter(|name| !name.ends_with(COMPANION_SUFFIX.trim()))
        .collect();
    names.sort();
    names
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
    /// The notebook it was written in (in a campaign, which has several)
    #[serde(default)]
    pub notebook: String,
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

/// The id of the notebook open on the tablet: the document opened last (not a companion PDF)
pub fn open_notebook_id(xochitl_dir: &Path) -> Result<String> {
    Ok(open_document(xochitl_dir)?.0)
}

/// The AI button's patch writes the document open in the notebook app, and its page, here as they
/// change ("<id> <page index>", or "none" in the library). The app's own record of what was opened
/// last (lastOpened in each document's metadata) is written only some time later.
pub const OPEN_DOCUMENT_FILE: &str = "/tmp/ghostwriter-open";

/// The notebook app's settings, where it keeps the document opened last (LastOpen), sooner than
/// the documents' metadata
const XOCHITL_CONF: &str = "/home/root/.config/remarkable/xochitl.conf";

/// A document's metadata, if it is a document that is not deleted
fn document_metadata(xochitl_dir: &Path, id: &str) -> Option<serde_json::Value> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    let metadata: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(xochitl_dir.join(format!("{id}.metadata"))).ok()?).ok()?;
    (metadata["type"] == "DocumentType" && metadata["deleted"] != true).then_some(metadata)
}

/// The document and page the AI button's patch says are open: (id, page index)
fn reported_open(report: &str) -> Option<(String, Option<usize>)> {
    let mut words = report.split_whitespace();
    let id = words.next()?.to_string();
    let page = words.next().and_then(|page| page.parse::<usize>().ok());
    Some((id, page))
}

/// The document opened last in the notebook app's settings
fn conf_last_open(conf: &str) -> Option<String> {
    conf.lines().find_map(|line| {
        let value = line.trim().strip_prefix("LastOpen=")?;
        let value = value.strip_prefix("@ByteArray(").and_then(|v| v.strip_suffix(')')).unwrap_or(value);
        Some(value.to_string())
    })
}

/// The document open now, with its metadata, and its page if known: as the AI button's patch
/// reports it; else as the notebook app's settings have it; else the document opened last by its
/// metadata. A companion PDF of maps and portraits is looked at, not written in: then the notebook
/// opened before it.
fn open_document(xochitl_dir: &Path) -> Result<(String, serde_json::Value, Option<usize>)> {
    let not_companion = |metadata: &serde_json::Value| !metadata["visibleName"].as_str().is_some_and(|name| name.ends_with(COMPANION_SUFFIX));
    if let Some((id, page)) = std::fs::read_to_string(OPEN_DOCUMENT_FILE).ok().as_deref().and_then(reported_open) {
        if let Some(metadata) = document_metadata(xochitl_dir, &id).filter(not_companion) {
            return Ok((id, metadata, page));
        }
    }
    if let Some(id) = std::fs::read_to_string(XOCHITL_CONF).ok().as_deref().and_then(conf_last_open) {
        if let Some(metadata) = document_metadata(xochitl_dir, &id).filter(not_companion) {
            return Ok((id, metadata, None));
        }
    }
    let (id, metadata) = last_opened_document(xochitl_dir)?;
    Ok((id, metadata, None))
}

/// The document opened last, by its metadata, with its metadata
fn last_opened_document(xochitl_dir: &Path) -> Result<(String, serde_json::Value)> {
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
    Ok((notebook_id, metadata))
}

pub fn open_place(xochitl_dir: &Path) -> Result<Place> {
    let (notebook_id, metadata, page) = open_document(xochitl_dir)?;
    let page_index = page.unwrap_or_else(|| metadata["lastOpenedPage"].as_u64().unwrap_or(0) as usize);

    // The page's id, from the notebook's list of pages, so that it stays the page's if pages move
    let content = std::fs::read_to_string(xochitl_dir.join(format!("{notebook_id}.content")))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let page_id = content
        .as_ref()
        .and_then(|content| page_ids(content).get(page_index).cloned())
        .unwrap_or_else(|| format!("page-{}", page_index + 1));

    let campaign = campaign_of(xochitl_dir, &notebook_id);
    Ok(Place {
        owner: campaign.as_ref().map(|campaign| campaign_owner(&campaign.folder_id)).unwrap_or_else(|| notebook_id.clone()),
        notebook_id,
        notebook_name: metadata["visibleName"].as_str().unwrap_or("").to_string(),
        page_id,
        page_number: page_index as u32 + 1,
        campaign,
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

    /// Where something of an owner's memory is kept. A notebook's is in files named after it, in
    /// a directory of each kind; a campaign's all in a directory of its own, campaigns/<folder id>.
    fn path(&self, owner: &str, what: Kept) -> PathBuf {
        // Ids are UUIDs; anything else is kept out of the path
        let safe = |text: &str| -> String { text.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect() };
        if let Some(folder_id) = owner.strip_prefix("campaign-") {
            let dir = self.dir.join("campaigns").join(safe(folder_id));
            return match what {
                Kept::Notes => dir.join("notes.jsonl"),
                Kept::Characters => dir.join("characters.json"),
                Kept::SheetInfo => dir.join("sheet.json"),
                Kept::Sheet => dir.join("sheet.png"),
                Kept::Map => dir.join("map.json"),
                Kept::Shops => dir.join("shops.json"),
                Kept::Clock => dir.join("clock.json"),
                Kept::Standing => dir.join("standing.json"),
                Kept::Bank => dir.join("bank.json"),
                Kept::Calendar => dir.join("calendar.json"),
                Kept::Rules => dir.join("rules.json"),
                Kept::Travel => dir.join("travel.json"),
                Kept::Creatures => dir.join("creatures.json"),
                Kept::Fight => dir.join("fight.json"),
                Kept::Portrait(name) => dir.join("portraits").join(format!("{}.png", portrait_file_name(name))),
            };
        }
        let id = safe(owner);
        match what {
            Kept::Notes => self.dir.join(format!("{id}.jsonl")),
            Kept::Characters => self.dir.join("characters").join(format!("{id}.json")),
            Kept::SheetInfo => self.dir.join("sheets").join(format!("{id}.json")),
            Kept::Sheet => self.dir.join("sheets").join(format!("{id}.png")),
            Kept::Map => self.dir.join("maps").join(format!("{id}.json")),
            Kept::Shops => self.dir.join("shops").join(format!("{id}.json")),
            Kept::Clock => self.dir.join("clocks").join(format!("{id}.json")),
            Kept::Standing => self.dir.join("standing").join(format!("{id}.json")),
            Kept::Bank => self.dir.join("banks").join(format!("{id}.json")),
            Kept::Calendar => self.dir.join("calendars").join(format!("{id}.json")),
            Kept::Rules => self.dir.join("rules").join(format!("{id}.json")),
            Kept::Travel => self.dir.join("travel").join(format!("{id}.json")),
            Kept::Creatures => self.dir.join("creatures").join(format!("{id}.json")),
            Kept::Fight => self.dir.join("fights").join(format!("{id}.json")),
            Kept::Portrait(name) => self.dir.join("portraits").join(format!("{}.png", portrait_file_name(name))),
        }
    }

    fn file(&self, owner: &str) -> PathBuf {
        self.path(owner, Kept::Notes)
    }

    /// Note, in a campaign's directory, which folder it is, for anyone looking
    fn label_campaign(&self, place: &Place) {
        if let Some(campaign) = &place.campaign {
            let path = self.path(&place.owner, Kept::Notes).with_file_name("campaign.json");
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let label = serde_json::json!({"folder": campaign.path, "folder_id": campaign.folder_id});
            if std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok()).as_ref() != Some(&label) {
                let _ = std::fs::write(&path, serde_json::to_string_pretty(&label).unwrap_or_default());
            }
        }
    }

    /// Remember something written on this page.
    pub fn remember(&self, place: &Place, kind: &str, about: &str, wrote: &str) -> Result<()> {
        let file = self.file(&place.owner);
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        self.label_campaign(place);
        let memory = Memory {
            at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_secs()).unwrap_or(0),
            page_id: place.page_id.clone(),
            page_number: place.page_number,
            kind: kind.to_string(),
            about: about.to_string(),
            wrote: wrote.to_string(),
            notebook: place.notebook_name.clone(),
        };
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
        writeln!(file, "{}", serde_json::to_string(&memory)?)?;
        Ok(())
    }

    /// The last `limit` memories of the notebook, or only of the page, oldest first.
    pub fn recall(&self, place: &Place, scope: MemoryScope, limit: usize) -> Vec<Memory> {
        if scope == MemoryScope::Off || limit == 0 {
            return Vec::new();
        }
        let Ok(text) = std::fs::read_to_string(self.file(&place.owner)) else {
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
        let Ok(text) = std::fs::read_to_string(self.file(&place.owner)) else {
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
        let Ok(text) = std::fs::read_to_string(self.file(&place.owner)) else {
            return Vec::new();
        };
        let mut pictures: Vec<Memory> = Vec::new();
        for memory in text.lines().filter_map(|line| serde_json::from_str::<Memory>(line).ok()).filter(|memory| memory.kind == "map" || memory.kind == "portrait") {
            pictures.retain(|picture| !(picture.kind == memory.kind && picture.about.eq_ignore_ascii_case(&memory.about)));
            pictures.push(memory);
        }
        pictures
    }

    /// Keep a character in full (as JSON), by its name, replacing any of the same name
    pub fn save_character(&self, owner: &str, name: &str, character: serde_json::Value) -> Result<()> {
        let path = self.path(owner, Kept::Characters);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut all: Vec<serde_json::Value> = std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        all.retain(|kept| !kept["name"].as_str().is_some_and(|kept| kept.eq_ignore_ascii_case(name)));
        all.push(serde_json::json!({"name": name, "character": character}));
        std::fs::write(&path, serde_json::to_string_pretty(&all)?)?;
        Ok(())
    }

    /// A character kept in full in this notebook: the one of this name (none, if there is none
    /// of it), or with no name the last kept
    pub fn character(&self, owner: &str, name: Option<&str>) -> Option<serde_json::Value> {
        let all: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(self.path(owner, Kept::Characters)).ok()?).ok()?;
        let named = name.and_then(|name| {
            let name = name.trim().to_ascii_lowercase();
            all.iter().rev().find(|kept| kept["name"].as_str().is_some_and(|kept| {
                let kept = kept.to_ascii_lowercase();
                !name.is_empty() && (kept == name || kept.contains(&name) || name.contains(&kept))
            }))
        });
        let named_one = name.is_some_and(|name| !name.trim().is_empty());
        if named_one { named } else { all.last() }.map(|kept| kept["character"].clone())
    }

    /// Where it is kept which page is the character sheet, and whose
    pub fn sheet_info_path(&self, owner: &str) -> PathBuf {
        self.path(owner, Kept::SheetInfo)
    }

    /// Where the picture of the character sheet page is kept
    pub fn sheet_path(&self, owner: &str) -> PathBuf {
        self.path(owner, Kept::Sheet)
    }

    /// Where the last map drawn is kept: what was asked for, and a picture of its page
    pub fn map_path(&self, owner: &str) -> PathBuf {
        self.path(owner, Kept::Map)
    }

    /// Where the portrait of a character is kept
    pub fn portrait_path(&self, owner: &str, name: &str) -> PathBuf {
        self.path(owner, Kept::Portrait(name))
    }

    /// The shops and traders met in the notebook or campaign
    pub fn shops(&self, owner: &str) -> Vec<crate::play::Shop> {
        std::fs::read_to_string(self.path(owner, Kept::Shops)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn save_shops(&self, owner: &str, shops: &[crate::play::Shop]) -> Result<()> {
        let path = self.path(owner, Kept::Shops);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, serde_json::to_string_pretty(shops)?)?;
        Ok(())
    }

    /// The time in the game, in the notebook or campaign
    pub fn clock(&self, owner: &str) -> crate::play::GameClock {
        std::fs::read_to_string(self.path(owner, Kept::Clock)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn save_clock(&self, owner: &str, clock: &crate::play::GameClock) -> Result<()> {
        let path = self.path(owner, Kept::Clock);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, serde_json::to_string(clock)?)?;
        Ok(())
    }

    fn load<T: serde::de::DeserializeOwned + Default>(&self, owner: &str, what: Kept) -> T {
        std::fs::read_to_string(self.path(owner, what)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    fn keep<T: Serialize>(&self, owner: &str, what: Kept, value: &T) -> Result<()> {
        let path = self.path(owner, what);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, serde_json::to_string_pretty(value)?)?;
        Ok(())
    }

    /// The party's standing in the world
    pub fn standing(&self, owner: &str) -> crate::world::Standing {
        self.load(owner, Kept::Standing)
    }

    pub fn save_standing(&self, owner: &str, standing: &crate::world::Standing) -> Result<()> {
        self.keep(owner, Kept::Standing, standing)
    }

    /// The party's banks, loans and property
    pub fn bank(&self, owner: &str) -> crate::world::Bank {
        self.load(owner, Kept::Bank)
    }

    pub fn save_bank(&self, owner: &str, bank: &crate::world::Bank) -> Result<()> {
        self.keep(owner, Kept::Bank, bank)
    }

    /// The calendar and its festivals (made, the first time, with festivals of its own)
    pub fn calendar(&self, owner: &str) -> crate::world::Calendar {
        if !self.path(owner, Kept::Calendar).exists() {
            let calendar = crate::world::Calendar::default();
            let _ = self.keep(owner, Kept::Calendar, &calendar);
            return calendar;
        }
        self.load(owner, Kept::Calendar)
    }

    pub fn save_calendar(&self, owner: &str, calendar: &crate::world::Calendar) -> Result<()> {
        self.keep(owner, Kept::Calendar, calendar)
    }

    /// The campaign's (or notebook's) house rules: as the rules have it unless changed
    pub fn house_rules(&self, owner: &str) -> crate::play::HouseRules {
        if !self.path(owner, Kept::Rules).exists() {
            return crate::play::HouseRules::default();
        }
        self.load(owner, Kept::Rules)
    }

    pub fn save_house_rules(&self, owner: &str, rules: &crate::play::HouseRules) -> Result<()> {
        self.keep(owner, Kept::Rules, rules)
    }

    /// The creatures made for this game's story (make_creature), with their statistics
    pub fn creatures(&self, owner: &str) -> Vec<crate::rolls::Monster> {
        self.load(owner, Kept::Creatures)
    }

    pub fn save_creatures(&self, owner: &str, creatures: &[crate::rolls::Monster]) -> Result<()> {
        self.keep(owner, Kept::Creatures, &creatures)
    }

    /// The fight going on: the enemies' hit points and conditions
    pub fn fight(&self, owner: &str) -> crate::fight::Fight {
        self.load(owner, Kept::Fight)
    }

    pub fn save_fight(&self, owner: &str, fight: &crate::fight::Fight) -> Result<()> {
        self.keep(owner, Kept::Fight, fight)
    }

    /// The towns known, their wells and waystones, and where the party is
    pub fn travel(&self, owner: &str) -> crate::travel::Travel {
        self.load(owner, Kept::Travel)
    }

    pub fn save_travel(&self, owner: &str, travel: &crate::travel::Travel) -> Result<()> {
        self.keep(owner, Kept::Travel, travel)
    }

    /// Every character kept, as kept
    pub fn all_characters(&self, owner: &str) -> Vec<serde_json::Value> {
        let all: Vec<serde_json::Value> = std::fs::read_to_string(self.path(owner, Kept::Characters)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        all.into_iter().filter_map(|kept| kept.get("character").cloned()).collect()
    }

    /// The shops, each restocked if its day has come, with today's terms for the party
    pub fn shops_today(&self, owner: &str) -> Vec<crate::play::Shop> {
        let clock = self.clock(owner);
        let (standing, calendar) = (self.standing(owner), self.calendar(owner));
        let today = clock.day;
        let mut shops = self.shops(owner);
        let mut restocked = false;
        for shop in &mut shops {
            if shop.restock_if_due(today) {
                log::info!("{} has restocked (day {})", shop.name, today);
                restocked = true;
            }
        }
        if restocked {
            if let Err(e) = self.save_shops(owner, &shops) {
                log::error!("Could not keep the shops: {}", e);
            }
        }
        for shop in &mut shops {
            crate::world::set_terms(shop, &standing, &calendar, &clock);
        }
        shops
    }

    /// Keep this picture (a PNG) as the notebook's character sheet page
    pub fn save_sheet(&self, owner: &str, png: &[u8]) -> Result<PathBuf> {
        let path = self.sheet_path(owner);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, png)?;
        Ok(path)
    }
}

/// What of a memory is kept where
#[derive(Debug, Clone, Copy)]
enum Kept<'a> {
    Notes,
    Characters,
    SheetInfo,
    Sheet,
    Map,
    Shops,
    Clock,
    Standing,
    Bank,
    Calendar,
    Rules,
    Travel,
    Creatures,
    Fight,
    Portrait(&'a str),
}

/// A character's name as a file name
fn portrait_file_name(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

/// The kind of memory a character sheet is kept as, its name as what it is about
pub const CHARACTER: &str = "character";

/// The characters, put as a part of the prompt. Empty if there are none.
pub fn characters_for_prompt(place: &Place, characters: &[Memory]) -> String {
    if characters.is_empty() {
        return String::new();
    }
    let mut text = format!(
        "\n\nCHARACTERS - the characters you made in this {}, as they are now, wherever they were made (the writer may have changed things since: what is written on the page, or on the character sheet image if you are shown one, is newer):\n",
        if place.campaign.is_some() { "campaign" } else { "notebook" }
    );
    for character in characters {
        let notebook = if place.campaign.is_some() && !character.notebook.is_empty() && character.notebook != place.notebook_name { format!("\"{}\" ", character.notebook) } else { String::new() };
        text.push_str(&format!("- ({notebook}page {}) {}\n", character.page_number, character.wrote));
    }
    text
}

/// The maps and portraits drawn for the notebook, put as a part of the illustrator's prompt: the
/// whole list, so that it never has to guess what has been drawn
pub fn pictures_for_prompt(place: &Place, pictures: &[Memory]) -> String {
    let whose = if place.campaign.is_some() { "CAMPAIGN" } else { "NOTEBOOK" };
    if pictures.is_empty() {
        return format!("\n\nPICTURES DRAWN IN THIS {whose}: none yet. No map and no portrait has been drawn so far, whatever the other notes say: if the story is in a place, a map of it would help now.\n");
    }
    let mut text = format!("\n\nPICTURES DRAWN IN THIS {whose} - the only true list of what has been drawn (anything not here has not been drawn):\n");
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
    let whose = match (scope, &place.campaign) {
        (MemoryScope::Page, _) => format!("on this page (page {})", place.page_number),
        (_, Some(campaign)) => format!("in this campaign (the folder \"{}\"; now in its notebook \"{}\", on page {})", campaign.name, place.notebook_name, place.page_number),
        _ => format!("in this notebook (\"{}\", now on page {})", place.notebook_name, place.page_number),
    };
    let mut text = format!(
        "\n\nMEMORY - what you have written before {whose}, oldest first. Use it to understand what the writer is working on, and do not repeat yourself:\n"
    );
    for memory in memories {
        let wrote: String = memory.wrote.chars().take(300).collect();
        let notebook = if place.campaign.is_some() && !memory.notebook.is_empty() && memory.notebook != place.notebook_name { format!("\"{}\" ", memory.notebook) } else { String::new() };
        text.push_str(&format!("- {notebook}page {}: {} about \"{}\": {}\n", memory.page_number, memory.kind, memory.about, wrote));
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
            owner: "40438ed8-794c-4b0d-a5bc-4fe739939316".to_string(),
            campaign: None,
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
            notebook: "Latin".to_string(),
        }];

        let text = memories_for_prompt(&place("p3", 3), MemoryScope::Notebook, &memories);

        assert!(text.contains("\"Latin\""));
        assert!(text.contains("- page 1: answer about \"What is amicus?\": friend"));
    }

    #[test]
    fn notebooks_in_a_folder_share_a_campaigns_memory() {
        let dir = temp_dir("campaign");
        std::fs::create_dir_all(&dir).unwrap();
        let document = |id: &str, name: &str, parent: &str, opened: &str| {
            std::fs::write(
                dir.join(format!("{id}.metadata")),
                format!(r#"{{"type": "DocumentType", "visibleName": "{name}", "parent": "{parent}", "lastOpened": "{opened}", "lastOpenedPage": 0}}"#),
            )
            .unwrap();
        };
        std::fs::write(dir.join("strahd.metadata"), r#"{"type": "CollectionType", "visibleName": "Curse of Strahd", "parent": ""}"#).unwrap();
        document("session1", "Session 1", "strahd", "1000");
        document("companion", "Session 1 - Maps and Portraits", "strahd", "1500");
        document("loose", "Loose notes", "", "500");
        set_campaigns(true);
        let first = open_place(&dir).unwrap();
        let campaign = first.campaign.clone().expect("in a campaign");
        assert_eq!((campaign.name.as_str(), campaign.path.as_str()), ("Curse of Strahd", "/Curse of Strahd"));
        assert_eq!(campaign_documents(&dir, &campaign), vec!["Session 1"]);

        let store = MemoryStore::new(dir.join("memory"));
        store.remember(&first, CHARACTER, "Pip", "Pip: Halfling Rogue").unwrap();
        store.save_character(&first.owner, "Pip", serde_json::json!({"name": "Pip"})).unwrap();
        // The next session, in another notebook of the folder, knows Pip
        document("session2", "Session 2", "strahd", "2000");
        let second = open_place(&dir).unwrap();
        assert_eq!(second.notebook_name, "Session 2");
        assert_eq!(second.owner, first.owner);
        assert_eq!(store.characters(&second).len(), 1);
        assert!(store.character(&second.owner, Some("pip")).is_some());
        assert!(characters_for_prompt(&second, &store.characters(&second)).contains("(\"Session 1\" page 1) Pip"));
        assert!(dir.join("memory/campaigns/strahd/notes.jsonl").exists() && dir.join("memory/campaigns/strahd/campaign.json").exists());
        // A notebook at the top of the library is its own
        assert_eq!(campaign_of(&dir, "loose"), None);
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

        assert_eq!(open, Place { notebook_id: "new".to_string(), notebook_name: "Latin".to_string(), page_id: "second".to_string(), page_number: 2, owner: "new".to_string(), campaign: None });
    }

    #[test]
    fn notebook_ids_cannot_leave_the_memory_directory() {
        let store = MemoryStore::new("/tmp/memories");
        assert_eq!(store.file("../../etc/passwd"), PathBuf::from("/tmp/memories/etcpasswd.jsonl"));
    }

    #[test]
    fn the_open_document_is_read_from_the_patch_report_and_the_app_settings() {
        assert_eq!(reported_open("35af7ffb-6c21 3\n"), Some(("35af7ffb-6c21".to_string(), Some(3))));
        assert_eq!(reported_open("none"), Some(("none".to_string(), None)));
        assert_eq!(reported_open(""), None);
        let conf = "[General]\nLastOpen=@ByteArray(35af7ffb-6c21-41cd)\nOther=1\n";
        assert_eq!(conf_last_open(conf).as_deref(), Some("35af7ffb-6c21-41cd"));
        assert_eq!(conf_last_open("[General]\n"), None);
    }
}
