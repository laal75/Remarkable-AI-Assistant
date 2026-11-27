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
use crate::util::HANDWRITING_FONT;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The sheet's first page, as taken from the PDF
struct SheetData {
    /// Points
    width: f32,
    height: f32,
    /// The map of printed lines: cells of `cell` points, true where there is ink
    cell: f32,
    ink: Vec<Vec<bool>>,
    /// Each field's box, in points from the top left: left, top, right, bottom
    fields: HashMap<String, [f32; 4]>,
}

fn sheet() -> Option<&'static SheetData> {
    static SHEET: OnceLock<Option<SheetData>> = OnceLock::new();
    SHEET
        .get_or_init(|| {
            let text = crate::embedded_assets::load_config("sheet_5e.json").ok()?;
            let json: serde_json::Value = serde_json::from_str(&text).ok()?;
            let ink: Vec<Vec<bool>> = json["ink"].as_array()?.iter().filter_map(|row| row.as_str()).map(|row| row.chars().map(|c| c == '1').collect()).collect();
            // A little wider, as the screen's cells are bigger than the map's
            let dilated: Vec<Vec<bool>> = (0..ink.len())
                .map(|y| {
                    (0..ink[y].len())
                        .map(|x| (y.saturating_sub(1)..(y + 2).min(ink.len())).any(|yy| (x.saturating_sub(1)..(x + 2).min(ink[yy].len())).any(|xx| ink[yy][xx])))
                        .collect()
                })
                .collect();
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
                ink: dilated,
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
}

impl SheetFit {
    fn screen(&self, (x, y): (f32, f32)) -> (f32, f32) {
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
const LOOK: (u32, u32, u32, u32) = (64, 56, 744, 968);

/// Where the first page of the official sheet is on the screen, if it is there. `inked(x, y)`
/// says whether a point of the 768 x 1024 screen has ink.
pub fn find_sheet(inked: impl Fn(u32, u32) -> bool) -> Option<SheetFit> {
    let sheet = sheet()?;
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
    let coarse = cells(16);
    let mut best = SheetFit { scale: 0.0, left: 0.0, top: 0.0, score: 0.0 };
    let mut scale = 0.95;
    while scale <= 1.5 {
        for left in (-120..=80).step_by(6) {
            for top in (-200..=80).step_by(6) {
                let found = score(&coarse, scale, left as f32, top as f32);
                if found > best.score {
                    best = SheetFit { scale, left: left as f32, top: top as f32, score: found };
                }
            }
        }
        scale += 0.03;
    }
    let fine = cells(8);
    let rough = best;
    best.score = score(&fine, rough.scale, rough.left, rough.top);
    for scale_step in -6..=6 {
        let scale = rough.scale + scale_step as f32 * 0.005;
        for left in -6..=6 {
            for top in -6..=6 {
                let (left, top) = (rough.left + left as f32, rough.top + top as f32);
                let found = score(&fine, scale, left, top);
                if found > best.score {
                    best = SheetFit { scale, left, top, score: found };
                }
            }
        }
    }
    log::info!("Official sheet: best fit at scale {:.3}, left {:.0}, top {:.0}: {:.2} of the ink in common", best.scale, best.left, best.top, best.score);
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
    put("ClassLevel", format!("{} {}", request.class, request.level));
    put("Background", request.background.clone());
    put("Race", request.race.clone());
    put("Alignment", request.alignment.clone());
    put("XP", "0".to_string());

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
    put("HPCurrent", character.hit_points.to_string());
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
    if let Some(gold) = request.gold {
        put("GP", gold.to_string());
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

/// The character written into the sheet where it is on the screen, as an SVG of the screen
pub fn fill(character: &Character, fit: &SheetFit) -> String {
    let Some(sheet) = sheet() else {
        return format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}"></svg>"#);
    };
    let (texts, ticks) = entries(character);
    let mut body = String::new();
    let mut write = |x: f32, y: f32, size: u32, words: &str| {
        body.push_str(&format!(
            r#"<text x="{x:.0}" y="{y:.0}" font-family="{HANDWRITING_FONT}" font-size="{size}" fill="black">{}</text>"#,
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
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}">{body}</svg>"#)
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
        let shown = SheetFit { scale: 768.0 / 612.0, left: 0.0, top: 15.0, score: 1.0 };
        let found = find_sheet(sheet_on_screen(shown)).expect("found");
        assert!((found.scale - shown.scale).abs() < 0.02 && (found.left - shown.left).abs() < 6.0 && (found.top - shown.top).abs() < 6.0, "{found:?}");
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

        let fit = SheetFit { scale: 768.0 / 612.0, left: 0.0, top: 15.0, score: 1.0 };
        let svg = fill(&character, &fit);
        assert!(crate::util::parse_svg(&svg).is_ok());
        assert!(svg.contains("Thora Ironheart"));
    }
}
