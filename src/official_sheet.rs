//! The official D&D 5th edition character sheet (Wizards of the Coast's fillable PDF), filled in
//! by hand.
//!
//! The sheet is a document in the tablet's library. Its form says where each box is on the PDF
//! page (prompts/sheet_5e.json, taken from the PDF: page size, the box of each field, and a coarse
//! map of where the page has printed lines). The page may be shown at any zoom and position, so
//! the screen is matched to that map to find where the page is; then each box is filled in, in
//! handwriting, where it is on the screen.

use crate::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};
use crate::note_layout::{escape_xml, text_width, wrap};
use crate::tabletop::{modifier, signed, Character, ABILITIES, SKILLS};
use crate::util::writing_font;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// A sheet's page: the official sheet's first page, as taken from the PDF, or the sheet drawn
/// on a notebook page (crate::drawn_sheet)
pub(crate) struct SheetData {
    /// Points
    pub(crate) width: f32,
    pub(crate) height: f32,
    /// The map of printed lines: cells of `cell` points, true where there is ink
    pub(crate) cell: f32,
    pub(crate) ink: Vec<Vec<bool>>,
    /// Each field's box, in points from the top left: left, top, right, bottom
    pub(crate) fields: HashMap<String, [f32; 4]>,
}

/// The map of printed lines a little wider, as the screen's cells are bigger than the map's
pub(crate) fn dilated(ink: &[Vec<bool>]) -> Vec<Vec<bool>> {
    (0..ink.len())
        .map(|y| {
            (0..ink[y].len())
                .map(|x| (y.saturating_sub(1)..(y + 2).min(ink.len())).any(|yy| (x.saturating_sub(1)..(x + 2).min(ink[yy].len())).any(|xx| ink[yy][xx])))
                .collect()
        })
        .collect()
}

fn sheet() -> Option<&'static SheetData> {
    static SHEET: OnceLock<Option<SheetData>> = OnceLock::new();
    SHEET
        .get_or_init(|| {
            let text = crate::embedded_assets::load_config("sheet_5e.json").ok()?;
            let json: serde_json::Value = serde_json::from_str(&text).ok()?;
            let ink: Vec<Vec<bool>> = json["ink"].as_array()?.iter().filter_map(|row| row.as_str()).map(|row| row.chars().map(|c| c == '1').collect()).collect();
            let fields = json["fields"]
                .as_object()?
                .iter()
                .filter_map(|(name, rect)| {
                    let rect: Vec<f32> = rect.as_array()?.iter().filter_map(|v| v.as_f64()).map(|v| v as f32).collect();
                    (rect.len() == 4).then(|| (name.clone(), [rect[0], rect[1], rect[2], rect[3]]))
                })
                .collect();
            Some(SheetData {
                width: json["page_size"][0].as_f64()? as f32,
                height: json["page_size"][1].as_f64()? as f32,
                cell: json["cell"].as_f64()? as f32,
                ink: dilated(&ink),
                fields,
            })
        })
        .as_ref()
}

/// Where the sheet's page is on the screen: a point (x, y) of the page, in points, is at
/// (x * scale + left, y * scale + top) on the 768 x 1024 screen
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetFit {
    pub scale: f32,
    pub left: f32,
    pub top: f32,
    /// How well the screen matched the page there: the share of inked cells, of both, in common
    pub score: f32,
    /// Whether it is the sheet drawn on a notebook page, not the official one
    pub drawn: bool,
}

impl SheetFit {
    pub(crate) fn screen(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (x * self.scale + self.left, y * self.scale + self.top)
    }

    /// The same, the page since moved `by` pixels down the screen
    pub fn moved(&self, by: i32) -> SheetFit {
        SheetFit { top: self.top + by as f32, ..*self }
    }
}

/// The sheet must match at least this well to be taken as on the screen
const LEAST_SCORE: f32 = 0.45;
/// The part of the screen looked at: clear of the toolbar, the top icons and notices at the bottom
const LOOK: (u32, u32, u32, u32) = (64, 56, crate::device::VIRTUAL_WIDTH - 24, crate::device::VIRTUAL_HEIGHT - 56);

/// Where the first page of the official sheet is on the screen, if it is there. `inked(x, y)`
/// says whether a point of the 768 x 1024 screen has ink.
pub fn find_sheet(inked: impl Fn(u32, u32) -> bool) -> Option<SheetFit> {
    let sheet = sheet()?;
    // The zooms are for the Paper Pro's page; a smaller page shows the sheet smaller
    let page = crate::device::VIRTUAL_WIDTH as f32 / 768.0;
    let search = Search {
        lefts: (-(120.0 * page) as i32, (80.0 * page) as i32),
        tops: (-(200.0 * page) as i32, (80.0 * page) as i32),
        scales: (0.95 * page, 1.5 * page),
        drawn: false,
    };
    let found = find_in(sheet, &search, inked);
    if let Some(fit) = &found {
        log::info!("The official character sheet is on the screen, at scale {:.3}, left {:.0}, top {:.0}", fit.scale, fit.left, fit.top);
    }
    found
}

/// The sheet (official or drawn, as `expected` says) where it is on the screen, looked for only
/// near where it is expected: within `slack` pixels, and a few percent of its size
pub fn find_sheet_near(expected: &SheetFit, inked: impl Fn(u32, u32) -> bool, (slack_x, slack_y): (i32, i32)) -> Option<SheetFit> {
    if expected.drawn {
        return crate::drawn_sheet::locate(expected, inked, (slack_x, slack_y));
    }
    let sheet = sheet()?;
    let search = Search {
        lefts: (expected.left as i32 - slack_x, expected.left as i32 + slack_x),
        tops: (expected.top as i32 - slack_y, expected.top as i32 + slack_y),
        // The zoom is known: what is not is where the page went
        scales: (expected.scale * 0.995, expected.scale * 1.005),
        drawn: expected.drawn,
    };
    find_in(sheet, &search, &inked)
}

/// The official sheet, or else the sheet drawn on a notebook page, where it is on the screen
pub fn find_any_sheet(inked: impl Fn(u32, u32) -> bool) -> Option<SheetFit> {
    // Both are ruled boxes, so at a small size either can pass for the other: the one that
    // matches better is the one on the screen
    match (find_sheet(&inked), crate::drawn_sheet::find(&inked)) {
        (Some(official), Some(drawn)) => Some(if drawn.score > official.score { drawn } else { official }),
        (official, drawn) => official.or(drawn),
    }
}

/// Where on the screen to look for a sheet: the ranges of its left and top, in screen
/// pixels, and of its scale
pub(crate) struct Search {
    pub(crate) lefts: (i32, i32),
    pub(crate) tops: (i32, i32),
    pub(crate) scales: (f32, f32),
    /// Whether the sheet looked for is the drawn one
    pub(crate) drawn: bool,
}

/// Where `sheet`'s page is on the screen, if it is there, looked for as `search` says
pub(crate) fn find_in(sheet: &SheetData, search: &Search, inked: impl Fn(u32, u32) -> bool) -> Option<SheetFit> {
    // The screen in cells, 8 px and 16 px square: inked where any point of them is
    let cells = |size: u32| -> Vec<(f32, f32, bool)> {
        let mut cells = Vec::new();
        for top in (LOOK.1..LOOK.3).step_by(size as usize) {
            for left in (LOOK.0..LOOK.2).step_by(size as usize) {
                let any = (top..(top + size).min(LOOK.3)).any(|y| (left..(left + size).min(LOOK.2)).any(|x| inked(x, y)));
                cells.push((left as f32 + size as f32 / 2.0, top as f32 + size as f32 / 2.0, any));
            }
        }
        cells
    };
    let score = |cells: &[(f32, f32, bool)], scale: f32, left: f32, top: f32| -> f32 {
        let (mut both, mut either) = (0u32, 0u32);
        for &(x, y, screen) in cells {
            let (u, v) = ((x - left) / scale, (y - top) / scale);
            let page = u >= 0.0 && v >= 0.0 && u < sheet.width && v < sheet.height && {
                let (row, column) = ((v / sheet.cell) as usize, (u / sheet.cell) as usize);
                sheet.ink.get(row).and_then(|row| row.get(column)).copied().unwrap_or(false)
            };
            both += (screen && page) as u32;
            either += (screen || page) as u32;
        }
        if either == 0 { 0.0 } else { both as f32 / either as f32 }
    };

    // Roughly, over the zooms a whole page or most of one can be shown at; then closely
    // The cells are smaller on a smaller page, where the sheet shows smaller
    let page_share = crate::device::VIRTUAL_WIDTH as f32 / 768.0;
    let coarse = cells(((16.0 * page_share).round() as u32).max(8));
    let drawn = search.drawn;
    let page = crate::device::VIRTUAL_WIDTH as f32 / 768.0;
    let (lefts, tops) = (search.lefts.0..=search.lefts.1, search.tops.0..=search.tops.1);
    let mut scales = Vec::new();
    let mut scale = search.scales.0;
    while scale <= search.scales.1 {
        scales.push(scale);
        scale += 0.03 * page;
    }
    // The zooms shared out among the processor's cores
    let best_at = |scales: &[f32]| {
        let mut best = SheetFit { scale: 0.0, left: 0.0, top: 0.0, score: 0.0, drawn };
        for &scale in scales {
            for left in lefts.clone().step_by(6) {
                for top in tops.clone().step_by(6) {
                    let found = score(&coarse, scale, left as f32, top as f32);
                    if found > best.score {
                        best = SheetFit { scale, left: left as f32, top: top as f32, score: found, drawn };
                    }
                }
            }
        }
        best
    };
    let cores = std::thread::available_parallelism().map(|cores| cores.get()).unwrap_or(1).clamp(1, 8);
    let share = scales.len().div_ceil(cores).max(1);
    let mut best = std::thread::scope(|scope| {
        let workers: Vec<_> = scales.chunks(share).map(|scales| scope.spawn(|| best_at(scales))).collect();
        workers.into_iter().filter_map(|worker| worker.join().ok()).fold(SheetFit { scale: 0.0, left: 0.0, top: 0.0, score: 0.0, drawn }, |best, found| if found.score > best.score { found } else { best })
    });
    let fine = cells(((8.0 * page_share).round() as u32).max(4));
    let rough = best;
    best.score = score(&fine, rough.scale, rough.left, rough.top);
    for scale_step in -6..=6 {
        let scale = rough.scale + scale_step as f32 * 0.005 * page;
        for left in -6..=6 {
            for top in -6..=6 {
                let (left, top) = (rough.left + left as f32, rough.top + top as f32);
                let found = score(&fine, scale, left, top);
                if found > best.score {
                    best = SheetFit { scale, left, top, score: found, drawn };
                }
            }
        }
    }
    log::info!(
        "{} sheet: best fit at scale {:.3}, left {:.0}, top {:.0}: {:.2} of the ink in common",
        if drawn { "Drawn" } else { "Official" },
        best.scale,
        best.left,
        best.top,
        best.score
    );
    (best.score >= LEAST_SCORE).then_some(best)
}

/// What to write in each box of the sheet for this character, and the boxes to tick
pub fn entries(character: &Character) -> (Vec<(&'static str, String)>, Vec<&'static str>) {
    let request = &character.request;
    let mut text: Vec<(&'static str, String)> = Vec::new();
    let mut put = |field: &'static str, value: String| {
        if !value.trim().is_empty() {
            text.push((field, value));
        }
    };
    put("CharacterName", request.name.clone());
    put("PlayerName", request.player.clone());
    put("ClassLevel", format!("{} {}", request.class, request.level));
    put("Background", request.background.clone());
    put("Race", request.race.clone());
    put("Alignment", request.alignment.clone());
    put("XP", character.state.experience.to_string());

    const SCORE_FIELDS: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    const MOD_FIELDS: [&str; 6] = ["STRmod", "DEXmod", "CONmod", "INTmod", "WISmod", "CHamod"];
    const SAVE_FIELDS: [&str; 6] = ["ST Strength", "ST Dexterity", "ST Constitution", "ST Intelligence", "ST Wisdom", "ST Charisma"];
    const SAVE_BOXES: [&str; 6] = ["Check Box 11", "Check Box 18", "Check Box 19", "Check Box 20", "Check Box 21", "Check Box 22"];
    const SKILL_FIELDS: [&str; 18] = [
        "Acrobatics", "Animal", "Arcana", "Athletics", "Deception", "History", "Insight", "Intimidation", "Investigation", "Medicine", "Nature", "Perception",
        "Performance", "Persuasion", "Religion", "SleightofHand", "Stealth", "Survival",
    ];
    let mut ticks = Vec::new();
    for ability in 0..ABILITIES.len() {
        put(SCORE_FIELDS[ability], character.scores[ability].to_string());
        put(MOD_FIELDS[ability], signed(modifier(character.scores[ability])));
        let (bonus, proficient) = character.save_bonus(ability);
        put(SAVE_FIELDS[ability], signed(bonus));
        if proficient {
            ticks.push(SAVE_BOXES[ability]);
        }
    }
    for skill in 0..SKILLS.len() {
        let (bonus, proficient) = character.skill_bonus(skill);
        put(SKILL_FIELDS[skill], signed(bonus));
        if proficient {
            // Check Box 23 to 40, in the order of the skills
            ticks.push(SKILL_BOXES[skill]);
        }
    }
    put("ProfBonus", signed(character.proficiency));
    put("AC", character.armor_class.to_string());
    put("Initiative", signed(modifier(character.scores[1])));
    put("Speed", request.speed.unwrap_or(30).to_string());
    put("HPMax", character.hit_points.to_string());
    put("HPCurrent", character.hit_points_now().to_string());
    if character.state.temporary_hit_points > 0 {
        put("HPTemp", character.state.temporary_hit_points.to_string());
    }
    put("HDTotal", request.level.to_string());
    put("HD", format!("{}d{}", request.level, crate::tabletop::hit_die(&request.class)));
    let perception = SKILLS.iter().position(|(name, _)| *name == "Perception").unwrap_or(11);
    put("Passive", (10 + character.skill_bonus(perception).0).to_string());

    const WEAPONS: [(&str, &str, &str); 3] = [("Wpn Name", "Wpn1 AtkBonus", "Wpn1 Damage"), ("Wpn Name 2", "Wpn2 AtkBonus", "Wpn2 Damage"), ("Wpn Name 3", "Wpn3 AtkBonus", "Wpn3 Damage")];
    for (weapon, (name, bonus, damage)) in request.weapons.iter().zip(WEAPONS) {
        let (attack, hit) = character.attack(weapon);
        put(name, weapon.name.clone());
        put(bonus, attack);
        put(damage, hit);
    }
    for (count, field) in character.coins().iter().zip(["CP", "SP", "EP", "GP", "PP"]) {
        if *count > 0 {
            put(field, count.to_string());
        }
    }
    let lines = |items: &[String]| items.iter().map(|item| item.trim()).filter(|item| !item.is_empty()).collect::<Vec<_>>().join("\n");
    put("PersonalityTraits", request.personality.clone());
    put("Ideals", request.ideals.clone());
    put("Bonds", request.bonds.clone());
    put("Flaws", request.flaws.clone());
    let mut proficiencies = request.proficiencies.clone();
    if !request.languages.is_empty() {
        proficiencies.push(format!("Languages: {}", request.languages.join(", ")));
    }
    put("ProficienciesLang", lines(&proficiencies));
    put("Equipment", lines(&request.equipment));
    put("Features and Traits", lines(&request.features));
    (text, ticks)
}

/// The proficiency boxes beside the skills, in the order of SKILLS
const SKILL_BOXES: [&str; 18] = [
    "Check Box 23", "Check Box 24", "Check Box 25", "Check Box 26", "Check Box 27", "Check Box 28", "Check Box 29", "Check Box 30", "Check Box 31",
    "Check Box 32", "Check Box 33", "Check Box 34", "Check Box 35", "Check Box 36", "Check Box 37", "Check Box 38", "Check Box 39", "Check Box 40",
];

/// Boxes holding a list, written a line per item, top-left; the others hold a word or number, centred
const LISTS: [&str; 7] = ["ProficienciesLang", "Equipment", "Features and Traits", "PersonalityTraits", "Ideals", "Bonds", "Flaws"];

/// The character written into the sheet where it is on the screen (the official sheet, or the
/// drawn one, as `fit` says), as an SVG of the screen
pub fn fill(character: &Character, fit: &SheetFit) -> String {
    fill_except(character, fit, &HashSet::new())
}

/// The same, leaving out the boxes in `written` (the writer's own, written in already)
pub fn fill_except(character: &Character, fit: &SheetFit, written: &HashSet<String>) -> String {
    let written = with_what_follows(character, written);
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}">{}</svg>"#, fill_body(character, fit, &written))
}

/// Where the whole sheet is on the screen, where `fit` says it is: left, top, right, bottom
pub fn sheet_rect(fit: &SheetFit) -> Option<(f32, f32, f32, f32)> {
    let sheet = if fit.drawn { Some(crate::drawn_sheet::data()) } else { sheet() }?;
    let (x0, y0) = fit.screen((0.0, 0.0));
    let (x1, y1) = fit.screen((sheet.width, sheet.height));
    Some((x0.max(0.0), y0.max(0.0), x1.min(VIRTUAL_WIDTH as f32), y1.min(VIRTUAL_HEIGHT as f32)))
}

/// A sharp picture of the character sheet on the screen, if one is there: just the sheet, at
/// the screen's own resolution (no more than `longest` pixels on its longer side), as a PNG
pub fn sharp_sheet(screenshot: &crate::screenshot::Screenshot, longest: u32) -> Option<Vec<u8>> {
    let fit = find_any_sheet(|x, y| screenshot.get_pixel(x, y).is_some_and(crate::marking::is_ink))?;
    screenshot.sharp_crop_png(sheet_rect(&fit)?, longest)
}

/// The boxes of the sheet whose writing differs between the character as they were and as they
/// are: changed, newly filled, or now empty; and boxes newly ticked (a tick is not taken away)
pub fn changed_fields(before: &Character, after: &Character) -> Vec<String> {
    let (before_texts, before_ticks) = entries(before);
    let (after_texts, after_ticks) = entries(after);
    let before_texts: HashMap<&str, &String> = before_texts.iter().map(|(field, value)| (*field, value)).collect();
    let after_map: HashMap<&str, &String> = after_texts.iter().map(|(field, value)| (*field, value)).collect();
    let mut changed: Vec<String> = Vec::new();
    for field in before_texts.keys().chain(after_map.keys()) {
        if before_texts.get(field) != after_map.get(field) && !changed.iter().any(|known| known == field) {
            changed.push(field.to_string());
        }
    }
    changed.extend(after_ticks.iter().filter(|tick| !before_ticks.contains(tick)).map(|tick| tick.to_string()));
    changed.sort();
    changed
}

/// Whether a box of the sheet is one to tick
fn is_tick(field: &str) -> bool {
    field.starts_with("Check Box")
}

/// Where to rub out the writing in these boxes, where `fit` says the sheet is on the screen:
/// inside each box, clear of its ruled edges. Boxes to tick are not rubbed out.
/// The sheet's boxes a player or the model means by these words ("AC", "hit points", "money",
/// "everything"), or the boxes' own names
pub fn boxes_named(words: &[String], drawn: bool) -> Vec<String> {
    let sheet = if drawn { Some(crate::drawn_sheet::data()) } else { sheet() };
    let all: Vec<String> = sheet.map(|sheet| sheet.fields.keys().filter(|field| !is_tick(field)).cloned().collect()).unwrap_or_default();
    let mut boxes: Vec<String> = Vec::new();
    for word in words {
        let word = word.trim().to_lowercase();
        let named: Vec<&str> = match word.as_str() {
            "everything" | "all" | "whole sheet" => all.iter().map(String::as_str).collect(),
            "ac" | "armour class" | "armor class" | "armour" | "armor" => vec!["AC"],
            "hp" | "hit points" | "health" => vec!["HPMax", "HPCurrent"],
            "hit point maximum" | "max hp" | "hp max" => vec!["HPMax"],
            "current hit points" | "current hp" => vec!["HPCurrent"],
            "money" | "coins" | "gold" => vec!["CP", "SP", "EP", "GP", "PP"],
            "features" | "features and traits" | "traits" => vec!["Features and Traits"],
            "gear" | "equipment" | "items" => vec!["Equipment"],
            "level" | "class" | "class and level" => vec!["ClassLevel"],
            "xp" | "experience" | "experience points" => vec!["XP"],
            "attacks" | "weapons" => vec!["Wpn Name", "Wpn1 AtkBonus", "Wpn1 Damage", "Wpn Name 2", "Wpn2 AtkBonus", "Wpn2 Damage"],
            _ => all.iter().filter(|field| field.to_lowercase() == word).map(String::as_str).collect(),
        };
        for field in named {
            if all.iter().any(|known| known == field) && !boxes.iter().any(|kept| kept == field) {
                boxes.push(field.to_string());
            }
        }
    }
    boxes
}

pub fn erase_rects(fit: &SheetFit, fields: &[String]) -> Vec<(f32, f32, f32, f32)> {
    let sheet = if fit.drawn { Some(crate::drawn_sheet::data()) } else { sheet() };
    let Some(sheet) = sheet else {
        return Vec::new();
    };
    fields
        .iter()
        .filter(|field| !is_tick(field))
        .filter_map(|field| sheet.fields.get(field))
        .map(|&[left, top, right, bottom]| {
            let (x0, y0) = fit.screen((left, top));
            let (x1, y1) = fit.screen((right, bottom));
            (x0 + 2.0, y0 + 2.0, x1 - 2.0, y1 - 2.5)
        })
        .filter(|&(x0, y0, x1, y1)| x1 > x0 && y1 > y0 && x0 >= 0.0 && y0 >= 0.0 && x1 < VIRTUAL_WIDTH as f32 && y1 < VIRTUAL_HEIGHT as f32)
        .collect()
}

/// Only these boxes of the sheet written in for the character, as an SVG of the screen
pub fn fill_only(character: &Character, fit: &SheetFit, fields: &[String]) -> String {
    let sheet = if fit.drawn { Some(crate::drawn_sheet::data()) } else { sheet() };
    let others: HashSet<String> = sheet.map(|sheet| sheet.fields.keys().filter(|field| !fields.contains(field)).cloned().collect()).unwrap_or_default();
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}">{}</svg>"#, fill_body(character, fit, &others))
}

/// The boxes of the sheet, where `fit` says it is on the screen, that have something written in
/// them already. `inked(x, y)` says whether a point of the screen has ink. A box that is not
/// on the screen is taken to be empty.
pub fn written_fields(fit: &SheetFit, inked: impl Fn(u32, u32) -> bool) -> HashSet<String> {
    let sheet = if fit.drawn { Some(crate::drawn_sheet::data()) } else { sheet() };
    let Some(sheet) = sheet else {
        return HashSet::new();
    };
    // The drawn sheet's own lines and names are not the writer's: what it is like empty, a
    // little wider, is left out
    let own = if fit.drawn { crate::drawn_sheet::own_ink(fit) } else { None };
    let inked = |x: u32, y: u32| inked(x, y) && !own.as_ref().is_some_and(|own| own(x, y));
    sheet
        .fields
        .iter()
        .filter(|(_, &[left, top, right, bottom])| {
            let (x0, y0) = fit.screen((left, top));
            let (x1, y1) = fit.screen((right, bottom));
            // Inside the box, clear of its ruled edges
            // (the drawn sheet's are left out already, as its own ink)
            let inset = if fit.drawn { 0.0 } else if x1 - x0 < 14.0 || y1 - y0 < 14.0 { 2.0 } else { 3.0 };
            let (x0, y0, x1, y1) = (x0 + inset, y0 + inset, x1 - inset, y1 - inset);
            if x0 < 0.0 || y0 < 0.0 || x1 >= VIRTUAL_WIDTH as f32 || y1 >= VIRTUAL_HEIGHT as f32 || x1 <= x0 || y1 <= y0 {
                return false;
            }
            let mut ink = 0;
            for y in y0.ceil() as u32..=y1.floor() as u32 {
                for x in x0.ceil() as u32..=x1.floor() as u32 {
                    ink += inked(x, y) as u32;
                }
            }
            ink >= LEAST_INK_WRITTEN
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// The boxes written in, and with them the boxes worked out from a score the writer wrote that
/// the character was not given (and so has another): those are left for the writer, rather
/// than filled in to disagree with their score
fn with_what_follows(character: &Character, written: &HashSet<String>) -> HashSet<String> {
    const SCORE_FIELDS: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    const MOD_FIELDS: [&str; 6] = ["STRmod", "DEXmod", "CONmod", "INTmod", "WISmod", "CHamod"];
    const SAVE_FIELDS: [&str; 6] = ["ST Strength", "ST Dexterity", "ST Constitution", "ST Intelligence", "ST Wisdom", "ST Charisma"];
    const SKILL_FIELDS: [&str; 18] = [
        "Acrobatics", "Animal", "Arcana", "Athletics", "Deception", "History", "Insight", "Intimidation", "Investigation", "Medicine", "Nature", "Perception",
        "Performance", "Persuasion", "Religion", "SleightofHand", "Stealth", "Survival",
    ];
    const WEAPONS: [(&str, &str); 3] = [("Wpn1 AtkBonus", "Wpn1 Damage"), ("Wpn2 AtkBonus", "Wpn2 Damage"), ("Wpn3 AtkBonus", "Wpn3 Damage")];
    let mut all = written.clone();
    for ability in 0..ABILITIES.len() {
        let theirs = written.contains(SCORE_FIELDS[ability]);
        let given = character.request.given.iter().any(|given| given.eq_ignore_ascii_case(ABILITIES[ability]));
        if !theirs || given {
            continue;
        }
        log::info!("The {} score written on the sheet was not given: leaving what is worked out from it", ABILITIES[ability]);
        let mut leave = vec![MOD_FIELDS[ability], SAVE_FIELDS[ability]];
        leave.extend(SKILLS.iter().zip(SKILL_FIELDS).filter(|((_, by), _)| *by == ability).map(|(_, field)| field));
        match ability {
            1 => leave.push("Initiative"),
            2 => leave.extend(["HPMax", "HPCurrent"]),
            4 => leave.push("Passive"),
            _ => {}
        }
        for (weapon, (bonus, damage)) in character.request.weapons.iter().zip(WEAPONS) {
            if crate::tabletop::ability(&weapon.ability) == Some(ability) {
                leave.extend([bonus, damage]);
            }
        }
        all.extend(leave.into_iter().map(str::to_string));
    }
    all
}

/// A box with at least this many points of ink in it has been written in
const LEAST_INK_WRITTEN: u32 = 6;

/// The SVG elements of the character written into the sheet, for an SVG of the screen, leaving
/// out the boxes in `written` (and only those)
pub(crate) fn fill_body(character: &Character, fit: &SheetFit, written: &HashSet<String>) -> String {
    let sheet = if fit.drawn { Some(crate::drawn_sheet::data()) } else { sheet() };
    let Some(sheet) = sheet else {
        return String::new();
    };
    let (mut texts, mut ticks) = entries(character);
    texts.retain(|(field, _)| !written.contains(*field));
    ticks.retain(|tick| !written.contains(*tick));
    let mut body = String::new();
    let font = writing_font();
    let weight = crate::util::writing_font_weight();
    let mut write = |x: f32, y: f32, size: u32, words: &str| {
        body.push_str(&format!(
            r#"<text x="{x:.0}" y="{y:.0}" font-family="{font}" font-weight="{weight}" font-size="{size}" fill="black">{}</text>"#,
            escape_xml(words)
        ));
    };
    for (field, value) in &texts {
        let Some(&[left, top, right, bottom]) = sheet.fields.get(*field) else {
            continue;
        };
        let (x0, y0) = fit.screen((left, top));
        let (x1, y1) = fit.screen((right, bottom));
        let (width, height) = ((x1 - x0).max(4.0), (y1 - y0).max(4.0));
        if LISTS.contains(field) {
            // As big as lets every line fit, from a correction's size down
            let mut size = 16u32;
            let lines = loop {
                let lines = wrap(value, width as u32, size);
                let line_height = size as f32 * 1.2;
                if lines.len() as f32 * line_height <= height || size <= 9 {
                    break lines;
                }
                size -= 1;
            };
            for (index, line) in lines.iter().enumerate() {
                let y = y0 + size as f32 * (1.0 + 1.2 * index as f32);
                if y <= y1 + size as f32 * 0.3 {
                    write(x0 + 2.0, y, size, line);
                }
            }
        } else {
            // One line, centred, as big as fits the box
            let mut size = ((height * 0.8) as u32).clamp(8, 30);
            while size > 8 && text_width(value, size) as f32 > width - 2.0 {
                size -= 1;
            }
            let x = x0 + (width - text_width(value, size) as f32).max(0.0) / 2.0;
            write(x, y0 + (height + size as f32 * 0.6) / 2.0, size, value);
        }
    }
    // A tick in each box ticked
    for tick in ticks {
        let Some(&[left, top, right, bottom]) = sheet.fields.get(tick) else {
            continue;
        };
        let (x0, y0) = fit.screen((left, top));
        let (x1, y1) = fit.screen((right, bottom));
        let (cx, cy, r) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, ((x1 - x0).min(y1 - y0) / 2.0).max(2.0));
        body.push_str(&format!(
            r#"<polyline points="{:.0},{:.0} {:.0},{:.0} {:.0},{:.0}" fill="none" stroke="black" stroke-width="2"/>"#,
            cx - r, cy, cx - r / 3.0, cy + r, cx + r * 1.4, cy - r * 1.2
        ));
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabletop::{CharacterRequest, Weapon};

    /// The sheet's own map drawn on a screen at this fit, as a screen's ink
    fn sheet_on_screen(fit: SheetFit) -> impl Fn(u32, u32) -> bool {
        let sheet = sheet().unwrap();
        move |x, y| {
            let (u, v) = ((x as f32 - fit.left) / fit.scale, (y as f32 - fit.top) / fit.scale);
            // Only the cells' middles, as thin printed lines are
            u >= 0.0 && v >= 0.0 && (u % sheet.cell) < 1.2 && {
                let (row, column) = ((v / sheet.cell) as usize, (u / sheet.cell) as usize);
                // Undo the widening: a cell is ink only if it and its neighbours across are
                sheet.ink.get(row).and_then(|r| r.get(column)).copied().unwrap_or(false)
                    && sheet.ink.get(row + 1).and_then(|r| r.get(column)).copied().unwrap_or(false)
                    && row > 0
                    && sheet.ink[row - 1].get(column).copied().unwrap_or(false)
            }
        }
    }

    #[test]
    fn the_sheet_is_found_where_it_is_shown() {
        // Fit to the screen's width, as a PDF page opens
        let shown = SheetFit { scale: crate::device::VIRTUAL_WIDTH as f32 / 612.0, left: 0.0, top: 15.0, score: 1.0, drawn: false };
        let found = find_sheet(sheet_on_screen(shown)).expect("found");
        assert!((found.scale - shown.scale).abs() < 0.02 && (found.left - shown.left).abs() < 6.0 && (found.top - shown.top).abs() < 6.0, "{found:?}");
    }

    #[test]
    fn a_score_the_writer_wrote_is_not_contradicted() {
        let mut request = CharacterRequest {
            name: "Pip".into(),
            race: "Halfling".into(),
            class: "Rogue".into(),
            level: 1,
            scores: Some([14, 16, 12, 10, 10, 12]),
            weapons: vec![Weapon { name: "Club".into(), ability: "STR".into(), damage: "1d4 bludgeoning".into() }, Weapon { name: "Shortbow".into(), ability: "DEX".into(), damage: "1d6 piercing".into() }],
            ..Default::default()
        };
        // Their strength is on the sheet, and the character was made without it
        let theirs: HashSet<String> = ["CharacterName".to_string(), "STR".to_string()].into_iter().collect();
        let left = with_what_follows(&Character::roll(request.clone()), &theirs);
        for field in ["STRmod", "ST Strength", "Athletics", "Wpn1 AtkBonus", "Wpn1 Damage"] {
            assert!(left.contains(field), "{field} is left for them: {left:?}");
        }
        assert!(!left.contains("DEXmod") && !left.contains("Wpn2 AtkBonus") && !left.contains("Stealth"));
        // Given, it is theirs, and what follows from it is filled in
        request.given = vec!["STR".into()];
        assert_eq!(with_what_follows(&Character::roll(request), &theirs), theirs);
    }

    #[test]
    fn only_the_boxes_that_change_are_rewritten() {
        let before = Character::roll(CharacterRequest { name: "Pip".into(), race: "Halfling".into(), class: "Rogue".into(), level: 1, scores: Some([8, 16, 12, 10, 13, 11]), gold: Some(15), ..Default::default() });
        let mut after = before.clone();
        after.apply(&crate::play::Change { damage: 3, experience: 50, bought: vec![crate::play::Deal { item: "Torch".into(), price: None }], ..Default::default() });
        assert_eq!(changed_fields(&before, &after), vec!["CP", "Equipment", "GP", "HPCurrent", "SP", "XP"]);
        let fit = SheetFit { scale: VIRTUAL_WIDTH as f32 / 612.0, left: 0.0, top: 15.0, score: 1.0, drawn: false };
        let svg = fill_only(&after, &fit, &["HPCurrent".to_string()]);
        assert!(svg.contains(&format!(">{}<", after.hit_points_now())) && !svg.contains(">Pip<"), "{svg}");
        assert_eq!(erase_rects(&fit, &["HPCurrent".to_string(), "Check Box 23".to_string()]).len(), 1);
    }

    #[test]
    fn a_page_of_writing_is_not_the_sheet() {
        let lines = |_x: u32, y: u32| (y % 60) < 3 && y > 100 && y < 900;
        assert!(find_sheet(lines).is_none());
        assert!(find_sheet(|_, _| false).is_none());
    }

    #[test]
    fn a_character_fills_the_boxes_it_has() {
        let character = Character::roll(CharacterRequest {
            name: "Thora Ironheart".into(),
            race: "Dwarf".into(),
            class: "Cleric".into(),
            level: 1,
            scores: Some([14, 10, 16, 8, 16, 12]),
            skills: vec!["Medicine".into(), "Religion".into()],
            weapons: vec![Weapon { name: "Warhammer".into(), ability: "STR".into(), damage: "1d8 bludgeoning".into() }],
            equipment: vec!["Chain mail".into(), "Shield".into()],
            armor_class: Some(18),
            ..Default::default()
        });
        let (texts, ticks) = entries(&character);
        let value = |field: &str| texts.iter().find(|(f, _)| *f == field).map(|(_, v)| v.as_str());
        assert_eq!(value("CharacterName"), Some("Thora Ironheart"));
        assert_eq!(value("WIS"), Some("16"));
        assert_eq!(value("WISmod"), Some("+3"));
        assert_eq!(value("ST Wisdom"), Some("+5"));
        assert_eq!(value("Medicine"), Some("+5"));
        assert_eq!(value("Wpn1 AtkBonus"), Some("+4"));
        assert_eq!(value("HPMax"), Some("11"));
        assert_eq!(value("Passive"), Some("13"));
        // Wisdom and Charisma saves, Medicine and Religion
        assert_eq!(ticks, vec!["Check Box 21", "Check Box 22", "Check Box 32", "Check Box 37"]);
        // Every box named is on the sheet
        let sheet = sheet().unwrap();
        assert!(texts.iter().all(|(field, _)| sheet.fields.contains_key(*field)), "{texts:?}");
        assert!(ticks.iter().all(|tick| sheet.fields.contains_key(*tick)));

        let fit = SheetFit { scale: 768.0 / 612.0, left: 0.0, top: 15.0, score: 1.0, drawn: false };
        let svg = fill(&character, &fit);
        assert!(crate::util::parse_svg(&svg).is_ok());
        assert!(svg.contains("Thora Ironheart"));
    }
}
