//! A class's path from level 1 to 20, drawn like a skill tree for the player to tick off: level 1
//! at the bottom, 20 at the top, each level a node on a trunk with its features branching off,
//! the choices left blank to write in, and the spell slots the level brings. From the rules'
//! class tables (srd.rs). It is written at full size, as long as it needs: the page scrolls.

use crate::note_layout::escape_xml;
use crate::srd::ClassTable;
use crate::tabletop::Character;

/// Clear of the toolbar on the left (a pen stroke over it would press its buttons)
const LEFT: f32 = 80.0;
/// Where the spell slots are written, at the right
const SLOTS_X: f32 = 668.0;
const TICK: f32 = 14.0;
const NODE_X: f32 = 120.0;
const NODE_R: f32 = 12.0;
const CHIPS_X: f32 = 146.0;
const CHIP_GAP: f32 = 6.0;
const LINE_GAP: f32 = 3.0;
/// Room left for writing a choice in, in characters
const BLANK: usize = 10;

/// Features that are a choice the player makes, and what to call the blank
const CHOICES: [(&str, &str); 20] = [
    ("Fighting Style", "Fighting Style"),
    ("Ability Score Improvement", "+2 ability / feat"),
    ("Sacred Oath", "Oath"),
    ("Divine Domain", "Domain"),
    ("Arcane Tradition", "Tradition"),
    ("Primal Path", "Path"),
    ("Bard College", "College"),
    ("Druid Circle", "Circle"),
    ("Martial Archetype", "Archetype"),
    ("Monastic Tradition", "Tradition"),
    ("Ranger Archetype", "Archetype"),
    ("Roguish Archetype", "Archetype"),
    ("Sorcerous Origin", "Origin"),
    ("Otherworldly Patron", "Patron"),
    ("Pact Boon", "Pact Boon"),
    ("Eldritch Invocations", "Invocations"),
    ("Expertise", "Expertise"),
    ("Metamagic", "Metamagic"),
    ("Favored Enemy", "Favored Enemy"),
    ("Natural Explorer", "Terrain"),
];

/// One box on a level's branch
struct Chip {
    text: String,
    /// A choice: a blank line after the text, unless already chosen
    blank: bool,
}

/// What the player chose for a choice already, from the character's features ("Fighting
/// Style: Defense" gives "Defense")
fn chosen(character: Option<&Character>, choice: &str) -> Option<String> {
    let character = character?;
    character.request.features.iter().find_map(|feature| {
        let (name, value) = feature.split_once(':')?;
        (name.trim().eq_ignore_ascii_case(choice)).then(|| value.trim().to_string()).filter(|value| !value.is_empty())
    })
}

/// The boxes for a level: its features (choices with a blank), the subclass's own features
fn chips(class: &ClassTable, level: u32, character: Option<&Character>) -> Vec<Chip> {
    let Some(row) = class.at(level) else { return Vec::new() };
    let subclass = class.subclasses.first();
    let mut chips = Vec::new();
    for feature in &row.features {
        let feature = feature.split(": ").next().unwrap_or(feature).trim();
        if feature == "Spellcasting" {
            chips.push(Chip { text: "Spellcasting".into(), blank: false });
            continue;
        }
        // A subclass's feature at this level: named, from the subclass in the rules
        if feature.ends_with(" feature") {
            let own = subclass.and_then(|subclass| subclass.levels.get(&level.to_string()).map(|features| (subclass, features)));
            match own {
                Some((subclass, features)) => {
                    for own in features {
                        chips.push(Chip { text: format!("{} ({})", own.split(": ").last().unwrap_or(own), subclass.name), blank: false });
                    }
                }
                None => chips.push(Chip { text: feature.to_string(), blank: false }),
            }
            continue;
        }
        if let Some((_, label)) = CHOICES.iter().find(|(name, _)| *name == feature) {
            match chosen(character, feature) {
                Some(value) => chips.push(Chip { text: format!("{label}: {value}"), blank: false }),
                None => chips.push(Chip { text: format!("{label}:"), blank: true }),
            }
            continue;
        }
        chips.push(Chip { text: feature.to_string(), blank: false });
    }
    // A level where the subclass is chosen: what the rules' own one gives at once, last
    if row.features.iter().any(|feature| CHOICES[2..14].iter().any(|(name, _)| name == feature)) {
        if let Some(subclass) = subclass {
            for own in subclass.levels.get(&level.to_string()).into_iter().flatten() {
                chips.push(Chip { text: format!("{} ({})", own.split(": ").last().unwrap_or(own), subclass.name), blank: false });
            }
        }
    }
    // A level that brings only spells: its new spell level
    if chips.is_empty() {
        let before = class.at(level - 1).map(|row| row.slots).unwrap_or([0; 9]);
        if let Some(new) = (0..9).find(|&index| row.slots[index] > 0 && before[index] == 0) {
            chips.push(Chip { text: format!("Level {} spells", new + 1), blank: false });
        } else if row.slots != before {
            chips.push(Chip { text: "More spell slots".into(), blank: false });
        }
    }
    chips
}

/// The spell slots at a level, by spell level: "4 3 2"
fn slots_text(class: &ClassTable, level: u32) -> String {
    class.at(level).map(|row| row.slots.iter().filter(|&&slots| slots > 0).map(|slots| slots.to_string()).collect::<Vec<_>>().join(" ")).unwrap_or_default()
}

/// How a level's boxes go in lines across, at this font size: each line's boxes (index, x, width)
fn lay_out(chips: &[Chip], size: f32) -> Vec<Vec<(usize, f32, f32)>> {
    let char_width = size * crate::util::writing_font_width();
    let mut lines: Vec<Vec<(usize, f32, f32)>> = vec![Vec::new()];
    let mut x = CHIPS_X;
    for (index, chip) in chips.iter().enumerate() {
        let characters = chip.text.chars().count() + if chip.blank { BLANK + 1 } else { 0 };
        let width = characters as f32 * char_width + 10.0;
        if x + width > SLOTS_X - 8.0 && !lines.last().unwrap().is_empty() {
            lines.push(Vec::new());
            x = CHIPS_X;
        }
        lines.last_mut().unwrap().push((index, x, width));
        x += width + CHIP_GAP;
    }
    lines
}

/// A part of the path to draw: a level's row (or the title), from `top` to `bottom` down the
/// page, in page pixels
pub struct Piece {
    pub top: f32,
    pub bottom: f32,
    /// SVG elements, in page pixels
    pub body: String,
}

/// The size the path is written at: no smaller, the page scrolls instead
pub const SIZE: f32 = 16.0;
/// The least height of a level's row
const LEAST_ROW: f32 = 62.0;

/// The path, from `top` down the page, level 20 first: each level's row a piece of its own, at
/// full size however long the page has to be
pub fn pieces(class: &ClassTable, character: Option<&Character>, top: f32) -> Vec<Piece> {
    let font = crate::util::writing_font();
    let weight = crate::util::writing_font_weight();
    let size = SIZE;
    let reached = character.map(|character| character.request.level).unwrap_or(0);
    let char_width = size * crate::util::writing_font_width();
    let text = |x: f32, y: f32, size: f32, words: &str| {
        format!(r#"<text x="{x:.1}" y="{y:.1}" font-family="{font}" font-weight="{weight}" font-size="{size:.1}" fill="black">{}</text>"#, escape_xml(words))
    };
    let line = |x1: f32, y1: f32, x2: f32, y2: f32| format!(r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="black" stroke-width="2" fill="none"/>"#);
    let rect = |x: f32, y: f32, width: f32, height: f32| format!(r#"<rect x="{x:.1}" y="{y:.1}" width="{width:.1}" height="{height:.1}" stroke="black" stroke-width="2" fill="none"/>"#);

    let mut pieces = Vec::new();
    let who = character.map(|character| format!("{}'s ", character.request.name)).unwrap_or_default();
    let title_bottom = top + 34.0;
    pieces.push(Piece {
        top,
        bottom: title_bottom,
        body: format!("{}{}", text(LEFT, top + 20.0, 18.0, &format!("{who}{} path - tick each level", class.name)), text(SLOTS_X - 6.0, top + 20.0, 12.0, "spell slots")),
    });
    let mut cursor = title_bottom + 6.0;
    let mut node_above: Option<f32> = None;
    for level in (1..=20u32).rev() {
        let chips = chips(class, level, character);
        let lines = lay_out(&chips, size);
        let block = lines.len() as f32 * (size + 8.0) + (lines.len() as f32 - 1.0) * LINE_GAP;
        let height = (block + 14.0).max(LEAST_ROW);
        let y = cursor + height / 2.0;
        let mut body = String::new();
        // The trunk, up to the node above
        let mut piece_top = cursor;
        if let Some(above) = node_above {
            body.push_str(&line(NODE_X, above + NODE_R, NODE_X, y - NODE_R));
            piece_top = piece_top.min(above + NODE_R);
        }
        // The node, with the level in it
        body.push_str(&format!(r#"<circle cx="{NODE_X:.1}" cy="{y:.1}" r="{NODE_R:.1}" stroke="black" stroke-width="2" fill="none"/>"#));
        let number = level.to_string();
        body.push_str(&text(NODE_X - number.len() as f32 * 0.6 * 12.0 / 2.0, y + 4.5, 12.0, &number));
        // The box to tick, ticked up to the level reached
        body.push_str(&rect(LEFT, y - TICK / 2.0, TICK, TICK));
        if level <= reached {
            body.push_str(&format!(r#"<polyline points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" stroke="black" stroke-width="2.5" fill="none"/>"#, LEFT + 3.0, y, LEFT + 6.0, y + 4.0, LEFT + 12.0, y - 5.0));
        }
        // The branch, and its boxes
        if !chips.is_empty() {
            body.push_str(&line(NODE_X + NODE_R, y, CHIPS_X - 2.0, y));
        }
        for (row, chips_in_line) in lines.iter().enumerate() {
            let chip_top = y - block / 2.0 + row as f32 * (size + 8.0 + LINE_GAP);
            for &(index, x, width) in chips_in_line {
                let chip = &chips[index];
                body.push_str(&rect(x, chip_top, width, size + 8.0));
                body.push_str(&text(x + 5.0, chip_top + size + 2.0, size, &chip.text));
                if chip.blank {
                    let from = x + 5.0 + (chip.text.chars().count() as f32 + 0.5) * char_width;
                    body.push_str(&line(from, chip_top + size + 4.0, x + width - 5.0, chip_top + size + 4.0));
                }
            }
        }
        let slots = slots_text(class, level);
        if !slots.is_empty() {
            body.push_str(&text(SLOTS_X, y + 5.0, 14.0, &slots));
        }
        pieces.push(Piece { top: piece_top, bottom: cursor + height, body });
        node_above = Some(y);
        cursor += height;
    }
    pieces
}

/// Pieces as an SVG of the screen, with the page scrolled `scrolled` pixels down from where
/// they were laid out
pub fn svg_of(pieces: &[&Piece], scrolled: f32) -> String {
    let body: String = pieces.iter().map(|piece| piece.body.as_str()).collect();
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}"><g transform="translate(0 {:.1})">{body}</g></svg>"#,
        crate::device::VIRTUAL_WIDTH,
        crate::device::VIRTUAL_HEIGHT,
        -scrolled
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paladins_path_is_full_size_with_its_choices_blank() {
        let paladin = crate::srd::class("Paladin").unwrap();
        let pieces = pieces(paladin, None, 40.0);
        assert_eq!(pieces.len(), 21, "the title and 20 levels");
        let all: String = pieces.iter().map(|piece| piece.body.as_str()).collect();
        for words in ["Fighting Style:", "+2 ability / feat:", "Oath:", "Divine Smite", "Extra Attack", "Aura of Devotion (Devotion)", "Holy Nimbus (Devotion)"] {
            assert!(all.contains(&escape_xml(words)), "{words}");
        }
        // Level 20 at the top, 1 at the bottom, in order down the page, every box inside the page's width
        assert!(pieces.windows(2).all(|pair| pair[0].bottom <= pair[1].bottom));
        assert!(pieces.last().unwrap().bottom > 1024.0, "taller than a screen: the page scrolls");
        assert!(!all.contains("font-size=\"10.0\""), "no text shrunk");
    }

    #[test]
    fn levels_reached_are_ticked_and_choices_made_are_written() {
        let paladin = crate::srd::class("Paladin").unwrap();
        let mut zextres = Character::roll(crate::tabletop::CharacterRequest { name: "Zextres".into(), class: "Paladin".into(), level: 2, scores: Some([16, 10, 11, 10, 8, 13]), ..Default::default() });
        zextres.request.features.push("Fighting Style: Defense".into());
        let all: String = pieces(paladin, Some(&zextres), 40.0).iter().map(|piece| piece.body.as_str()).collect();
        assert_eq!(all.matches("<polyline").count(), 2);
        assert!(all.contains("Fighting Style: Defense") && all.contains("Zextres"));
    }
}
