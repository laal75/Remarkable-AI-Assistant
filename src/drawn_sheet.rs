//! A D&D 5th edition character sheet drawn by hand on a notebook page: ruled boxes with their
//! names, for when the writer wants a page of the notebook as their character sheet.
//!
//! The sheet is laid out here, on a page of points like the official sheet's, and its boxes
//! have the official sheet's field names, so that a character is written into it as into the
//! official one (crate::official_sheet::fill). Drawn, it is found on the screen again, as the
//! official sheet is, from a map of where its lines are.

use crate::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};
use crate::note_layout::{escape_xml, WrittenLine, PAGE_BOTTOM_MARGIN, PAGE_LEFT, PAGE_RIGHT_MARGIN, PAGE_TOP};
use crate::official_sheet::{find_in, Search, SheetData, SheetFit};
use crate::tabletop::{Character, SKILLS};
use crate::util::writing_font;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The size to write a label at, in points: `size`, or smaller if it would run out of the box
/// it starts in
fn label_size(x: f32, y: f32, size: f32, words: &str) -> f32 {
    let room = layout()
        .parts
        .iter()
        .filter_map(|part| match *part {
            Part::Rect(left, top, right, bottom) if x >= left && x < right && y > top && y <= bottom => Some(right - 3.0 - x),
            _ => None,
        })
        .fold(WIDTH - x, f32::min);
    let width = words.chars().count() as f32 * size * crate::util::writing_font_width();
    if width > room { size * room / width } else { size }
}

/// The sheet's page, in points
const WIDTH: f32 = 612.0;
const HEIGHT: f32 = 780.0;
/// The size of the cells of the map of its lines, in points
const CELL: f32 = 4.0;

/// What is drawn: in points, from the sheet's top left
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    /// A box: left, top, right, bottom
    Rect(f32, f32, f32, f32),
    /// A ruled line: from (x1, y1) to (x2, y2)
    Line(f32, f32, f32, f32),
    /// A small circle: middle and radius
    Circle(f32, f32, f32),
    /// Words, their baseline starting at (x, y), of this size
    Label(f32, f32, f32, &'static str),
}

struct Layout {
    parts: Vec<Part>,
    /// Each field's box, where what is written in it goes: left, top, right, bottom
    fields: Vec<(&'static str, [f32; 4])>,
}

impl Layout {
    /// A box with its name at the top, what is written in it under the name
    fn boxed(&mut self, field: &'static str, label: &'static str, [left, top, right, bottom]: [f32; 4], size: f32) {
        self.parts.push(Part::Rect(left, top, right, bottom));
        self.parts.push(Part::Label(left + 4.0, top + size + 2.0, size, label));
        self.fields.push((field, [left + 3.0, top + size + 5.0, right - 3.0, bottom - 3.0]));
    }

    /// A small box with what is written in it, its name beside it to the right
    fn small_box(&mut self, field: &'static str, label: &'static str, [left, top, right, bottom]: [f32; 4]) {
        self.parts.push(Part::Rect(left, top, right, bottom));
        self.parts.push(Part::Label(right + 5.0, bottom - 6.0, 9.0, label));
        self.fields.push((field, [left + 2.0, top + 2.0, right - 2.0, bottom - 2.0]));
    }

    /// A line of a list: the box to tick, the bonus written on a short rule, and the name
    fn list_row(&mut self, tick: &'static str, field: &'static str, label: &'static str, left: f32, y: f32) {
        self.parts.push(Part::Rect(left, y, left + 8.0, y + 8.0));
        self.fields.push((tick, [left, y, left + 8.0, y + 8.0]));
        self.parts.push(Part::Line(left + 11.0, y + 9.0, left + 29.0, y + 9.0));
        self.fields.push((field, [left + 11.0, y - 2.0, left + 29.0, y + 9.0]));
        self.parts.push(Part::Label(left + 32.0, y + 8.0, 9.0, label));
    }
}

/// The sheet: three columns under a heading, as character sheets are
fn layout() -> &'static Layout {
    static LAYOUT: OnceLock<Layout> = OnceLock::new();
    LAYOUT.get_or_init(|| {
        let mut sheet = Layout { parts: Vec::new(), fields: Vec::new() };

        // The heading
        sheet.boxed("CharacterName", "Character name", [0.0, 0.0, 230.0, 76.0], 9.0);
        sheet.boxed("ClassLevel", "Class & level", [236.0, 0.0, 350.0, 36.0], 9.0);
        sheet.boxed("Background", "Background", [356.0, 0.0, 476.0, 36.0], 9.0);
        sheet.boxed("PlayerName", "Player name", [482.0, 0.0, 612.0, 36.0], 9.0);
        sheet.boxed("Race", "Race", [236.0, 40.0, 350.0, 76.0], 9.0);
        sheet.boxed("Alignment", "Alignment", [356.0, 40.0, 476.0, 76.0], 9.0);
        sheet.boxed("XP", "Experience points", [482.0, 40.0, 612.0, 76.0], 9.0);

        // The first column: the abilities, and beside them the saving throws and skills
        const ABILITY_NAMES: [&str; 6] = ["STRENGTH", "DEXTERITY", "CONSTITUTION", "INTELLIGENCE", "WISDOM", "CHARISMA"];
        const SCORE_FIELDS: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
        const MOD_FIELDS: [&str; 6] = ["STRmod", "DEXmod", "CONmod", "INTmod", "WISmod", "CHamod"];
        for ability in 0..6 {
            let top = 86.0 + ability as f32 * 66.0;
            sheet.parts.push(Part::Rect(0.0, top, 60.0, top + 62.0));
            sheet.parts.push(Part::Label(4.0, top + 10.0, 7.5, ABILITY_NAMES[ability]));
            sheet.fields.push((SCORE_FIELDS[ability], [4.0, top + 13.0, 56.0, top + 40.0]));
            sheet.parts.push(Part::Rect(14.0, top + 42.0, 46.0, top + 58.0));
            sheet.fields.push((MOD_FIELDS[ability], [15.0, top + 43.0, 45.0, top + 57.0]));
        }
        sheet.small_box("ProfBonus", "Proficiency bonus", [66.0, 86.0, 96.0, 108.0]);
        sheet.small_box("Inspiration", "Inspiration", [66.0, 114.0, 96.0, 136.0]);

        sheet.parts.push(Part::Rect(66.0, 142.0, 196.0, 240.0));
        sheet.parts.push(Part::Label(70.0, 153.0, 8.0, "SAVING THROWS"));
        const SAVE_NAMES: [&str; 6] = ["Strength", "Dexterity", "Constitution", "Intelligence", "Wisdom", "Charisma"];
        const SAVE_FIELDS: [&str; 6] = ["ST Strength", "ST Dexterity", "ST Constitution", "ST Intelligence", "ST Wisdom", "ST Charisma"];
        const SAVE_BOXES: [&str; 6] = ["Check Box 11", "Check Box 18", "Check Box 19", "Check Box 20", "Check Box 21", "Check Box 22"];
        for save in 0..6 {
            sheet.list_row(SAVE_BOXES[save], SAVE_FIELDS[save], SAVE_NAMES[save], 70.0, 160.0 + save as f32 * 13.0);
        }

        sheet.parts.push(Part::Rect(66.0, 246.0, 196.0, 482.0));
        sheet.parts.push(Part::Label(70.0, 257.0, 8.0, "SKILLS"));
        const SKILL_LABELS: [&str; 18] = [
            "Acrobatics (Dex)", "Animal Handling (Wis)", "Arcana (Int)", "Athletics (Str)", "Deception (Cha)", "History (Int)", "Insight (Wis)",
            "Intimidation (Cha)", "Investigation (Int)", "Medicine (Wis)", "Nature (Int)", "Perception (Wis)", "Performance (Cha)", "Persuasion (Cha)",
            "Religion (Int)", "Sleight of Hand (Dex)", "Stealth (Dex)", "Survival (Wis)",
        ];
        const SKILL_FIELDS: [&str; 18] = [
            "Acrobatics", "Animal", "Arcana", "Athletics", "Deception", "History", "Insight", "Intimidation", "Investigation", "Medicine", "Nature",
            "Perception", "Performance", "Persuasion", "Religion", "SleightofHand", "Stealth", "Survival",
        ];
        const SKILL_BOXES: [&str; 18] = [
            "Check Box 23", "Check Box 24", "Check Box 25", "Check Box 26", "Check Box 27", "Check Box 28", "Check Box 29", "Check Box 30", "Check Box 31",
            "Check Box 32", "Check Box 33", "Check Box 34", "Check Box 35", "Check Box 36", "Check Box 37", "Check Box 38", "Check Box 39", "Check Box 40",
        ];
        debug_assert_eq!(SKILL_LABELS.len(), SKILLS.len());
        for skill in 0..18 {
            sheet.list_row(SKILL_BOXES[skill], SKILL_FIELDS[skill], SKILL_LABELS[skill], 70.0, 263.0 + skill as f32 * 12.0);
        }

        sheet.small_box("Passive", "Passive Wisdom (Perception)", [0.0, 490.0, 30.0, 512.0]);
        sheet.boxed("ProficienciesLang", "Other proficiencies & languages", [0.0, 520.0, 196.0, 780.0], 9.0);

        // The second column: armour, hit points and attacks; then gear
        sheet.boxed("AC", "Armour class", [206.0, 86.0, 262.0, 140.0], 7.5);
        sheet.boxed("Initiative", "Initiative", [268.0, 86.0, 334.0, 140.0], 7.5);
        sheet.boxed("Speed", "Speed", [340.0, 86.0, 406.0, 140.0], 7.5);

        sheet.parts.push(Part::Rect(206.0, 146.0, 406.0, 228.0));
        sheet.parts.push(Part::Label(210.0, 159.0, 9.0, "Hit point maximum"));
        sheet.parts.push(Part::Line(300.0, 161.0, 402.0, 161.0));
        sheet.fields.push(("HPMax", [300.0, 147.0, 402.0, 161.0]));
        sheet.fields.push(("HPCurrent", [210.0, 165.0, 402.0, 213.0]));
        sheet.parts.push(Part::Label(210.0, 223.0, 9.0, "Current hit points"));
        sheet.boxed("HPTemp", "Temporary hit points", [206.0, 234.0, 406.0, 282.0], 9.0);

        sheet.parts.push(Part::Rect(206.0, 288.0, 302.0, 348.0));
        sheet.parts.push(Part::Label(210.0, 300.0, 8.0, "Total"));
        sheet.parts.push(Part::Line(236.0, 302.0, 298.0, 302.0));
        sheet.fields.push(("HDTotal", [236.0, 289.0, 298.0, 302.0]));
        sheet.fields.push(("HD", [210.0, 305.0, 298.0, 334.0]));
        sheet.parts.push(Part::Label(210.0, 344.0, 9.0, "Hit dice"));

        sheet.parts.push(Part::Rect(308.0, 288.0, 406.0, 348.0));
        sheet.parts.push(Part::Label(312.0, 306.0, 8.0, "Successes"));
        sheet.parts.push(Part::Label(312.0, 324.0, 8.0, "Failures"));
        for x in [366.0, 380.0, 394.0] {
            sheet.parts.push(Part::Circle(x, 303.0, 4.5));
            sheet.parts.push(Part::Circle(x, 321.0, 4.5));
        }
        sheet.parts.push(Part::Label(312.0, 344.0, 9.0, "Death saves"));

        sheet.parts.push(Part::Rect(206.0, 354.0, 406.0, 522.0));
        sheet.parts.push(Part::Label(210.0, 366.0, 8.0, "Name"));
        sheet.parts.push(Part::Label(292.0, 366.0, 8.0, "Bonus"));
        sheet.parts.push(Part::Label(330.0, 366.0, 8.0, "Damage / type"));
        const WEAPONS: [(&str, &str, &str); 3] = [("Wpn Name", "Wpn1 AtkBonus", "Wpn1 Damage"), ("Wpn Name 2", "Wpn2 AtkBonus", "Wpn2 Damage"), ("Wpn Name 3", "Wpn3 AtkBonus", "Wpn3 Damage")];
        for (row, (name, bonus, damage)) in WEAPONS.into_iter().enumerate() {
            let top = 370.0 + row as f32 * 24.0;
            for (field, left, right) in [(name, 210.0, 288.0), (bonus, 292.0, 326.0), (damage, 330.0, 402.0)] {
                sheet.parts.push(Part::Rect(left, top, right, top + 20.0));
                sheet.fields.push((field, [left + 1.0, top + 1.0, right - 1.0, top + 19.0]));
            }
        }
        sheet.fields.push(("AttacksSpellcasting", [210.0, 444.0, 402.0, 506.0]));
        sheet.parts.push(Part::Label(210.0, 517.0, 9.0, "Attacks & spellcasting"));

        sheet.parts.push(Part::Rect(206.0, 528.0, 406.0, 780.0));
        for (index, (field, coin)) in [("CP", "CP"), ("SP", "SP"), ("EP", "EP"), ("GP", "GP"), ("PP", "PP")].into_iter().enumerate() {
            let top = 534.0 + index as f32 * 40.0;
            sheet.parts.push(Part::Rect(210.0, top, 250.0, top + 34.0));
            sheet.parts.push(Part::Label(214.0, top + 10.0, 8.0, coin));
            sheet.fields.push((field, [212.0, top + 12.0, 248.0, top + 32.0]));
        }
        sheet.parts.push(Part::Label(256.0, 544.0, 9.0, "Equipment"));
        sheet.fields.push(("Equipment", [256.0, 550.0, 402.0, 776.0]));

        // The third column: who they are, and what they can do
        sheet.boxed("PersonalityTraits", "Personality traits", [416.0, 86.0, 612.0, 162.0], 9.0);
        sheet.boxed("Ideals", "Ideals", [416.0, 168.0, 612.0, 224.0], 9.0);
        sheet.boxed("Bonds", "Bonds", [416.0, 230.0, 612.0, 286.0], 9.0);
        sheet.boxed("Flaws", "Flaws", [416.0, 292.0, 612.0, 348.0], 9.0);
        sheet.boxed("Features and Traits", "Features & traits", [416.0, 354.0, 612.0, 780.0], 9.0);
        sheet
    })
}

/// The drawn sheet as a sheet to find and fill: its boxes, and the map of where its lines and
/// names are
pub(crate) fn data() -> &'static SheetData {
    static DATA: OnceLock<SheetData> = OnceLock::new();
    DATA.get_or_init(|| {
        let layout = layout();
        let (columns, rows) = ((WIDTH / CELL).ceil() as usize, (HEIGHT / CELL).ceil() as usize);
        let mut ink = vec![vec![false; columns]; rows];
        let mut mark = |x: f32, y: f32| {
            let (column, row) = ((x / CELL).floor().max(0.0) as usize, (y / CELL).floor().max(0.0) as usize);
            if let Some(cell) = ink.get_mut(row.min(rows - 1)).and_then(|row| row.get_mut(column.min(columns - 1))) {
                *cell = true;
            }
        };
        let mut line = |(x1, y1): (f32, f32), (x2, y2): (f32, f32)| {
            let steps = ((x2 - x1).abs().max((y2 - y1).abs()) / (CELL / 2.0)).ceil().max(1.0) as usize;
            for step in 0..=steps {
                let along = step as f32 / steps as f32;
                mark(x1 + (x2 - x1) * along, y1 + (y2 - y1) * along);
            }
        };
        for part in &layout.parts {
            match *part {
                Part::Rect(left, top, right, bottom) => {
                    line((left, top), (right, top));
                    line((right, top), (right, bottom));
                    line((right, bottom), (left, bottom));
                    line((left, bottom), (left, top));
                }
                Part::Line(x1, y1, x2, y2) => line((x1, y1), (x2, y2)),
                Part::Circle(x, y, r) => {
                    line((x - r, y - r), (x + r, y - r));
                    line((x - r, y + r), (x + r, y + r));
                }
                Part::Label(x, y, size, words) => {
                    // The words' ink: a band along their baseline
                    let size = label_size(x, y, size, words);
                    let width = words.chars().count() as f32 * size * crate::util::writing_font_width();
                    let mut height = size * 0.25;
                    while height < size * 0.7 {
                        line((x, y - height), (x + width, y - height));
                        height += CELL;
                    }
                }
            }
        }
        SheetData {
            width: WIDTH,
            height: HEIGHT,
            cell: CELL,
            ink: crate::official_sheet::dilated(&ink),
            fields: layout.fields.iter().map(|&(name, rect)| (name.to_string(), rect)).collect::<HashMap<_, _>>(),
        }
    })
}

/// The scale the sheet is drawn at: as wide as the page's writing
fn full_scale() -> f32 {
    (VIRTUAL_WIDTH - PAGE_LEFT - PAGE_RIGHT_MARGIN) as f32 / WIDTH
}

/// Where to draw the sheet: under the writing on the page, as wide as the page's writing; made
/// smaller if the screen has not the room for it under the writing. And how many pixels more
/// than the screen has under the writing it needs, at its full size.
pub fn place(lines: &[WrittenLine]) -> (SheetFit, u32) {
    let top = lines.iter().map(|line| line.bottom + 28).max().unwrap_or(PAGE_TOP).max(PAGE_TOP) as f32;
    let room = (VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN) as f32 - top;
    let full = full_scale();
    let needed = HEIGHT * full;
    let short_by = (needed - room).max(0.0).ceil() as u32;
    // Not smaller than can be read, nor than it is looked for at
    let scale = (room / HEIGHT).clamp(full * SMALLEST, full);
    (SheetFit { scale, left: PAGE_LEFT as f32, top, score: 1.0, drawn: true }, short_by)
}

/// The smallest the sheet is drawn, as a share of its full size
const SMALLEST: f32 = 0.6;

/// The empty sheet drawn where `fit` says, as the SVG elements of a screen
fn empty_body(fit: &SheetFit) -> String {
    let font = writing_font();
    let weight = crate::util::writing_font_weight();
    let at = |x: f32, y: f32| fit.screen((x, y));
    let mut body = String::new();
    for part in &layout().parts {
        body.push_str(&match *part {
            Part::Rect(left, top, right, bottom) => {
                let ((x0, y0), (x1, y1)) = (at(left, top), at(right, bottom));
                format!(r#"<rect x="{x0:.1}" y="{y0:.1}" width="{:.1}" height="{:.1}" fill="none" stroke="black" stroke-width="2"/>"#, x1 - x0, y1 - y0)
            }
            Part::Line(x1, y1, x2, y2) => {
                let ((x1, y1), (x2, y2)) = (at(x1, y1), at(x2, y2));
                format!(r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" fill="none" stroke="black" stroke-width="2"/>"#)
            }
            Part::Circle(x, y, r) => {
                let (cx, cy) = at(x, y);
                format!(r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="{:.1}" fill="none" stroke="black" stroke-width="2"/>"#, r * fit.scale)
            }
            Part::Label(x, y, size, words) => {
                let size = label_size(x, y, size, words);
                let (x, y) = at(x, y);
                format!(
                    r#"<text x="{x:.1}" y="{y:.1}" font-family="{font}" font-weight="{weight}" font-size="{:.1}" fill="black">{}</text>"#,
                    (size * fit.scale).max(7.0),
                    escape_xml(words)
                )
            }
        });
    }
    body
}

/// The sheet's own lines and boxes that run through or beside these places of the screen
/// (left, top, right, bottom), drawn again where `fit` says: after rubbing out what was written
/// there, the eraser takes the lines it touched with it
pub fn lines_near(fit: &SheetFit, places: &[(f32, f32, f32, f32)]) -> String {
    const NEAR: f32 = 8.0;
    let at = |x: f32, y: f32| fit.screen((x, y));
    let touches = |(x0, y0): (f32, f32), (x1, y1): (f32, f32)| {
        let (left, right, top, bottom) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
        places.iter().any(|&(l, t, r, b)| left <= r + NEAR && right >= l - NEAR && top <= b + NEAR && bottom >= t - NEAR)
    };
    let mut body = String::new();
    for part in &layout().parts {
        match *part {
            Part::Rect(left, top, right, bottom) => {
                // Each edge on its own, only those the eraser came near
                let corners = [at(left, top), at(right, top), at(right, bottom), at(left, bottom)];
                for edge in 0..4 {
                    let (from, to) = (corners[edge], corners[(edge + 1) % 4]);
                    if touches(from, to) {
                        body.push_str(&format!(r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" fill="none" stroke="black" stroke-width="2"/>"#, from.0, from.1, to.0, to.1));
                    }
                }
            }
            Part::Line(x1, y1, x2, y2) => {
                let (from, to) = (at(x1, y1), at(x2, y2));
                if touches(from, to) {
                    body.push_str(&format!(r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" fill="none" stroke="black" stroke-width="2"/>"#, from.0, from.1, to.0, to.1));
                }
            }
            _ => {}
        }
    }
    body
}

/// The sheet drawn where `fit` says, empty or with a character written into it, as an SVG of
/// the screen
pub fn svg(fit: &SheetFit, character: Option<&Character>) -> String {
    let filled = character.map(|character| crate::official_sheet::fill_body(character, fit, &std::collections::HashSet::new())).unwrap_or_default();
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}">{}{filled}</svg>"#, empty_body(fit))
}

/// Where the empty drawn sheet has ink, where `fit` says it is on the screen, give or take a
/// couple of pixels: `own(x, y)`
pub(crate) fn own_ink(fit: &SheetFit) -> Option<impl Fn(u32, u32) -> bool> {
    let bitmap = crate::util::svg_to_bitmap(&svg(fit, None), VIRTUAL_WIDTH, VIRTUAL_HEIGHT).ok()?;
    let (width, height) = (VIRTUAL_WIDTH as usize, VIRTUAL_HEIGHT as usize);
    let mut own = vec![false; width * height];
    for (y, row) in bitmap.iter().enumerate() {
        for (x, _) in row.iter().enumerate().filter(|(_, &ink)| ink) {
            for yy in y.saturating_sub(2)..(y + 3).min(height) {
                for xx in x.saturating_sub(2)..(x + 3).min(width) {
                    own[yy * width + xx] = true;
                }
            }
        }
    }
    Some(move |x: u32, y: u32| own.get(y as usize * width + x as usize).copied().unwrap_or(false))
}

/// Where the drawn sheet is on the screen, if it is there. `inked(x, y)` says whether a point
/// of the screen has ink.
pub fn find(inked: impl Fn(u32, u32) -> bool) -> Option<SheetFit> {
    let full = full_scale();
    let page = VIRTUAL_WIDTH as f32 / 768.0;
    let search = Search {
        // Drawn at the page's left, though the notebook may since have been zoomed a little
        lefts: (PAGE_LEFT as i32 - (30.0 * page) as i32, PAGE_LEFT as i32 + (30.0 * page) as i32),
        // Anywhere down the page, or scrolled up so that only its lower part shows
        tops: (-((HEIGHT * full) as i32) + VIRTUAL_HEIGHT as i32 / 3, VIRTUAL_HEIGHT as i32 * 2 / 3),
        scales: (full * (SMALLEST - 0.05), full * 1.08),
        drawn: true,
    };
    let found = find_in(data(), &search, &inked).map(|rough| refine(rough, &inked));
    if let Some(fit) = &found {
        log::info!("The drawn character sheet is on the screen, at scale {:.3}, left {:.0}, top {:.0}", fit.scale, fit.left, fit.top);
    }
    found
}

/// The fit made exact to the pixel: the place and size near it where the most of the sheet's
/// ruled edges are on ink
/// Points along the edges of the sheet's boxes, in points, every 3 (not the corners, where a
/// box meets the next)
fn edges() -> &'static [(f32, f32)] {
    static EDGES: OnceLock<Vec<(f32, f32)>> = OnceLock::new();
    EDGES.get_or_init(|| {
        let (across, down) = sides();
        across.iter().chain(down).copied().collect()
    })
}

/// The points along the boxes' edges: those along their tops and bottoms, and those down their
/// sides. A ruled notebook page has lines across, never down, so the sides tell the sheet from
/// the page's own lines.
fn sides() -> &'static (Vec<(f32, f32)>, Vec<(f32, f32)>) {
    static SIDES: OnceLock<(Vec<(f32, f32)>, Vec<(f32, f32)>)> = OnceLock::new();
    SIDES.get_or_init(|| {
        let (mut across, mut down): (Vec<(f32, f32)>, Vec<(f32, f32)>) = (Vec::new(), Vec::new());
        let along = |(x1, y1): (f32, f32), (x2, y2): (f32, f32), into: &mut Vec<(f32, f32)>| {
            let steps = ((x2 - x1).abs().max((y2 - y1).abs()) / 3.0).ceil().max(1.0) as usize;
            // Not the corners, where a box meets the next
            for step in 1..steps {
                let share = step as f32 / steps as f32;
                into.push((x1 + (x2 - x1) * share, y1 + (y2 - y1) * share));
            }
        };
        for part in &layout().parts {
            if let Part::Rect(left, top, right, bottom) = *part {
                along((left, top), (right, top), &mut across);
                along((left, bottom), (right, bottom), &mut across);
                along((left, top), (left, bottom), &mut down);
                along((right, top), (right, bottom), &mut down);
            }
        }
        (across, down)
    })
}

/// The drawn sheet on the screen near where it is expected (within `slack` pixels across and
/// down, at about the expected size), found by its boxes' ruled edges alone: so that it is found
/// whatever is written in it, or not yet, and with only part of it on the screen
pub fn locate(expected: &SheetFit, inked: impl Fn(u32, u32) -> bool, slack: (i32, i32)) -> Option<SheetFit> {
    locate_surely(expected, inked, slack, 0.82)
}

/// The same, taken as found from `least` of its edges on ink
pub fn locate_surely(expected: &SheetFit, inked: impl Fn(u32, u32) -> bool, (slack_x, slack_y): (i32, i32), least: f32) -> Option<SheetFit> {
    let (width, height) = (VIRTUAL_WIDTH as usize, VIRTUAL_HEIGHT as usize);
    let mut seen = vec![false; width * height];
    for y in 0..height {
        for x in 0..width {
            seen[y * width + x] = inked(x as u32, y as u32);
        }
    }
    // A pixel either way: a ruled line is a pixel or two wide, and a point on it may fall beside it
    let mut ink = vec![false; width * height];
    for y in 0..height {
        for x in 0..width {
            ink[y * width + x] = (y.saturating_sub(1)..(y + 2).min(height)).any(|yy| (x.saturating_sub(1)..(x + 2).min(width)).any(|xx| seen[yy * width + xx]));
        }
    }
    let (across, down) = sides();
    // The share of the edges on the screen that are on ink: the lesser of the boxes' tops and
    // bottoms and their sides (a ruled page's lines can match the first, never the second); none,
    // if too few are on the screen
    let share_of = |edges: &[(f32, f32)], fit: &SheetFit, every: usize, least: u32| -> f32 {
        let (mut on_screen, mut on_ink) = (0u32, 0u32);
        for &point in edges.iter().step_by(every) {
            let (x, y) = fit.screen(point);
            let (x, y) = (x.round() as i64, y.round() as i64);
            if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height {
                on_screen += 1;
                on_ink += ink[y as usize * width + x as usize] as u32;
            }
        }
        if on_screen * (every as u32) < least { 0.0 } else { on_ink as f32 / on_screen as f32 }
    };
    let share = |fit: &SheetFit, every: usize| -> f32 { share_of(across, fit, every, 100).min(share_of(down, fit, every, 60)) };
    let mut best = (0.0f32, *expected);
    for dy in (-slack_y..=slack_y).step_by(4) {
        for dx in (-slack_x..=slack_x).step_by(4) {
            let fit = SheetFit { left: expected.left + dx as f32, top: expected.top + dy as f32, ..*expected };
            let found = share(&fit, 3);
            if found > best.0 {
                best = (found, fit);
            }
        }
    }
    let rough = best.1;
    for scale_step in -2..=2 {
        let scale = rough.scale * (1.0 + scale_step as f32 * 0.002);
        for dy in -4..=4 {
            for dx in -4..=4 {
                let fit = SheetFit { scale, left: rough.left + dx as f32, top: rough.top + dy as f32, ..rough };
                let found = share(&fit, 1);
                if found > best.0 {
                    best = (found, fit);
                }
            }
        }
    }
    log::info!("Drawn sheet near where expected: best at scale {:.3}, left {:.0}, top {:.0}: {:.2} of its edges on ink", best.1.scale, best.1.left, best.1.top, best.0);
    (best.0 >= least).then_some(SheetFit { score: best.0, ..best.1 })
}

fn refine(rough: SheetFit, inked: impl Fn(u32, u32) -> bool) -> SheetFit {
    let edges = edges();
    let on_ink = |fit: &SheetFit| -> usize {
        edges
            .iter()
            .filter(|&&point| {
                let (x, y) = fit.screen(point);
                x >= 0.0 && y >= 0.0 && inked(x.round() as u32, y.round() as u32)
            })
            .count()
    };
    let mut best = (on_ink(&rough), rough);
    for scale_step in -6..=6 {
        let scale = rough.scale * (1.0 + scale_step as f32 * 0.0025);
        for left in -5..=5 {
            for top in -5..=5 {
                let fit = SheetFit { scale, left: rough.left + left as f32, top: rough.top + top as f32, ..rough };
                let found = on_ink(&fit);
                if found > best.0 {
                    best = (found, fit);
                }
            }
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabletop::{CharacterRequest, Weapon};

    fn thora() -> Character {
        Character::roll(CharacterRequest {
            name: "Thora Ironheart".into(),
            race: "Dwarf".into(),
            class: "Cleric".into(),
            level: 1,
            scores: Some([14, 10, 16, 8, 16, 12]),
            skills: vec!["Medicine".into(), "Religion".into()],
            weapons: vec![Weapon { name: "Warhammer".into(), ability: "STR".into(), damage: "1d8 bludgeoning".into() }],
            equipment: vec!["Chain mail".into(), "Shield".into()],
            features: vec!["Darkvision".into(), "Spellcasting".into()],
            armor_class: Some(18),
            gold: Some(15),
            ..Default::default()
        })
    }

    /// The screen's ink, with this SVG drawn on it
    fn on_screen(svg: &str) -> impl Fn(u32, u32) -> bool {
        let bitmap = crate::util::svg_to_bitmap(svg, VIRTUAL_WIDTH, VIRTUAL_HEIGHT).unwrap();
        move |x, y| bitmap.get(y as usize).and_then(|row| row.get(x as usize)).copied().unwrap_or(false)
    }

    #[test]
    fn every_box_a_character_fills_is_on_the_drawn_sheet() {
        let (texts, ticks) = crate::official_sheet::entries(&thora());
        let fields = &data().fields;
        assert!(texts.iter().all(|(field, _)| fields.contains_key(*field)), "{:?}", texts.iter().filter(|(field, _)| !fields.contains_key(*field)).collect::<Vec<_>>());
        assert!(ticks.iter().all(|tick| fields.contains_key(*tick)));
        // And every box is on the sheet's page
        assert!(fields.values().all(|&[left, top, right, bottom]| left >= 0.0 && top >= 0.0 && right <= WIDTH && bottom <= HEIGHT && left < right && top < bottom));
    }

    #[test]
    fn on_an_empty_page_the_sheet_fits_under_the_request() {
        let request = WrittenLine { top: 60, bottom: 100, left: 80, right: 500 };
        let (fit, short_by) = place(&[request]);
        assert!(fit.top >= 100.0);
        assert!(fit.left >= PAGE_LEFT as f32 && fit.left + WIDTH * fit.scale <= (VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN) as f32 + 0.5);
        assert!(fit.top + HEIGHT * fit.scale <= (VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN) as f32 + 0.5);
        #[cfg(not(feature = "move"))]
        assert_eq!(short_by, 0, "{fit:?}");
        let _ = short_by;
    }

    #[test]
    fn under_a_lot_of_writing_it_is_drawn_smaller_and_asks_for_room() {
        let writing = WrittenLine { top: 60, bottom: 500, left: 80, right: 500 };
        let (fit, short_by) = place(&[writing]);
        assert!(short_by > 0);
        assert!(fit.scale < full_scale() && fit.scale >= full_scale() * SMALLEST - 0.001);
    }

    #[test]
    fn the_drawn_sheet_is_found_where_it_was_drawn_and_filled_in_there() {
        let (fit, _) = place(&[WrittenLine { top: 60, bottom: 100, left: 80, right: 500 }]);
        let svg = svg(&fit, None);
        assert!(crate::util::parse_svg(&svg).is_ok());
        let found = find(on_screen(&svg)).expect("found");
        assert!((found.scale - fit.scale).abs() < 0.03 && (found.left - fit.left).abs() < 5.0 && (found.top - fit.top).abs() < 5.0, "{found:?} for {fit:?}");
        assert!(found.drawn);
        assert!(crate::official_sheet::find_any_sheet(on_screen(&svg)).expect("found").drawn, "the drawn sheet is not the official one");

        // Scrolled up, and filled in: still found
        let scrolled = fit.moved(-(VIRTUAL_HEIGHT as i32 * 3 / 10));
        let filled = svg_with(&scrolled);
        let found = crate::official_sheet::find_any_sheet(on_screen(&filled)).expect("found scrolled");
        assert!(found.drawn);
        assert!((found.top - scrolled.top).abs() < 8.0 && (found.left - scrolled.left).abs() < 8.0, "{found:?} for {scrolled:?}");
        let written = crate::official_sheet::fill(&thora(), &found);
        assert!(written.contains("Thora Ironheart") && written.contains("Warhammer"));
    }

    #[test]
    fn the_second_pass_leaves_what_the_writer_wrote() {
        let (fit, _) = place(&[WrittenLine { top: 60, bottom: 100, left: 80, right: 500 }]);
        let empty = svg(&fit, None);
        // Nothing is written in the empty sheet's boxes: its labels and rules are not writing
        let written = crate::official_sheet::written_fields(&fit, on_screen(&empty));
        assert!(written.is_empty(), "{written:?}");

        // The writer writes their character's name and their strength
        let at = |field: &str| {
            let [left, top, right, bottom] = data().fields[field];
            let (x0, y0) = fit.screen((left, top));
            let (x1, y1) = fit.screen((right, bottom));
            ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
        };
        let ((nx, ny), (sx, sy)) = (at("CharacterName"), at("STR"));
        let mut by_hand = empty.trim_end_matches("</svg>").to_string();
        let size = |points: f32| points * fit.scale;
        by_hand.push_str(&format!(
            r#"<text x="{:.0}" y="{:.0}" font-size="{:.0}">Pip</text><text x="{:.0}" y="{:.0}" font-size="{:.0}">9</text></svg>"#,
            nx - size(18.0),
            ny + size(7.0),
            size(22.0),
            sx - size(5.0),
            sy + size(6.0),
            size(18.0)
        ));
        let found = crate::official_sheet::find_any_sheet(on_screen(&by_hand)).expect("found");
        let written = crate::official_sheet::written_fields(&found, on_screen(&by_hand));
        assert!(written.contains("CharacterName"), "{written:?} at {found:?}");
        // On the Move the sheet is half the size, and its score boxes too small to tell a number
        // written in them from their names
        #[cfg(not(feature = "move"))]
        assert_eq!(written, ["CharacterName".to_string(), "STR".to_string()].into_iter().collect(), "{found:?}");
        assert!(written.len() <= 2, "{written:?}");

        // The second pass writes the rest, not over theirs
        let filled = crate::official_sheet::fill_except(&thora(), &found, &written);
        assert!(!filled.contains("Thora Ironheart"), "their name is kept");
        #[cfg(not(feature = "move"))]
        assert!(!filled.contains(">14<"), "their strength is kept");
        assert!(filled.contains("Warhammer") && filled.contains("Cleric 1"));
    }

    #[test]
    fn the_sheet_is_cropped_to_where_it_is() {
        let (fit, _) = place(&[WrittenLine { top: 60, bottom: 100, left: 80, right: 500 }]);
        let (left, top, right, bottom) = crate::official_sheet::sheet_rect(&fit).unwrap();
        assert_eq!((left, top), (fit.left, fit.top));
        assert!((right - (fit.left + WIDTH * fit.scale)).abs() < 1.0 && bottom <= VIRTUAL_HEIGHT as f32);
        // Scrolled half off the top: only what is on the screen
        let (_, top, _, _) = crate::official_sheet::sheet_rect(&fit.moved(-400)).unwrap();
        assert_eq!(top, 0.0);
    }

    fn svg_with(fit: &SheetFit) -> String {
        svg(fit, Some(&thora()))
    }

    #[test]
    fn a_page_of_writing_is_not_the_drawn_sheet() {
        let lines = |_x: u32, y: u32| (y % 60) < 3 && y > 100 && y < 900;
        assert!(find(lines).is_none());
        assert!(find(|_, _| false).is_none());
        // Nor a table
        let table = crate::note_layout::place_table(Some("Inventory"), &["Item".into(), "Qty".into()], &[vec!["Rope".into(), "1".into()], vec!["Torch".into(), "5".into()]], None, &[]);
        assert!(find(on_screen(&table.svg())).is_none());
    }
}
