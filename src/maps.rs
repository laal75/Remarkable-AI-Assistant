//! Battle maps and room maps for a tabletop game, drawn on a page of their own.
//!
//! The model is not good at drawing, so it only says what is where, in squares of the map's
//! grid: the rooms and walls, the doors, the things in the rooms, and who stands where. The
//! map is laid out from that here, neatly, in the inks the pen has: walls in black, the grid in
//! grey, water in blue, the party in blue, enemies in red and everyone else in green.

use serde::{Deserialize, Serialize};

use crate::note_layout::{escape_xml, text_width, wrap};
use crate::util::writing_font;

/// The part of a fresh page a map is drawn in: right of the toolbar, below its icons
const LEFT: f32 = 76.0;
const RIGHT: f32 = crate::device::VIRTUAL_WIDTH as f32 - 42.0;
const TOP: f32 = 64.0;
const BOTTOM: f32 = crate::device::VIRTUAL_HEIGHT as f32 - 24.0;

const TITLE_SIZE: u32 = 32;
/// The most lines of key under the map (in two columns, if need be), and the room left for it
const KEY_ROWS: usize = 5;
const KEY_HEIGHT: f32 = (KEY_ROWS + 1) as f32 * KEY_LINE + 16.0;
const LABEL_SIZE: u32 = 20;
const KEY_SIZE: u32 = 22;
const KEY_LINE: f32 = 30.0;

const MOST_SQUARES: u32 = 30;
const LEAST_SQUARES: u32 = 4;
const LARGEST_SQUARE: f32 = 56.0;

const GREY: &str = "#808080";
const BLUE: &str = "#0000ff";
const RED: &str = "#ff0000";
const GREEN: &str = "#00ff00";

/// Where a map goes on the page: its top left corner, how big its squares are, and how many
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    left: f32,
    top: f32,
    square: f32,
    width: u32,
    height: u32,
}

impl Layout {
    /// Where the key is, under the map
    fn key_area(&self) -> (f32, f32, f32, f32) {
        let bottom = self.top + self.square * self.height as f32;
        (LEFT - 4.0, bottom + 4.0, RIGHT, bottom + KEY_HEIGHT)
    }
}

/// A map, as the model asks for it. Everything is in squares, from the top left corner (0, 0).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MapRequest {
    pub title: String,
    /// "battle" draws the grid of squares; "room" (or anything else) only the walls
    pub kind: String,
    pub width: u32,
    pub height: u32,
    pub rooms: Vec<Room>,
    pub walls: Vec<Wall>,
    pub doors: Vec<Door>,
    pub features: Vec<Feature>,
    pub tokens: Vec<Token>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Room {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub label: String,
}

/// A wall from one grid corner to another
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Wall {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

/// A door on one side of a square: "n", "s", "e" or "w"
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Door {
    pub x: f32,
    pub y: f32,
    pub side: String,
    /// "door" (the default), "open" (a gap) or "secret"
    pub kind: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Feature {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// What it is: pillar, stairs, water, tree, rock, rubble, table, chest, altar, statue,
    /// fire, trap, pit, bed, barrel, crate... anything else is drawn as a box with its label
    pub kind: String,
    pub label: String,
}

/// Someone on the map, in a square
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Token {
    pub x: f32,
    pub y: f32,
    /// One or two letters drawn in the token, e.g. "W" or "G2"
    pub label: String,
    /// Who it is, for the key, e.g. "Aldric" or "Goblin archer"
    pub name: String,
    /// "party", "enemy" or "other"
    pub side: String,
}

impl Token {
    fn colour(&self) -> &'static str {
        match self.side.trim().to_ascii_lowercase().as_str() {
            "party" | "player" | "ally" | "pc" => BLUE,
            "enemy" | "foe" | "monster" | "hostile" => RED,
            _ => GREEN,
        }
    }

    fn letters(&self) -> String {
        let label: String = self.label.trim().chars().take(2).collect();
        if !label.is_empty() {
            return label;
        }
        self.name.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".to_string())
    }
}

impl MapRequest {
    pub fn is_battle(&self) -> bool {
        matches!(self.kind.trim().to_ascii_lowercase().as_str(), "battle" | "combat" | "grid" | "fight")
    }

    /// The map's size in squares: as asked, or else big enough for everything on it
    fn size(&self) -> (u32, u32) {
        let mut right: f32 = 0.0;
        let mut bottom: f32 = 0.0;
        for room in &self.rooms {
            right = right.max(room.x + room.w);
            bottom = bottom.max(room.y + room.h);
        }
        for wall in &self.walls {
            right = right.max(wall.x1.max(wall.x2));
            bottom = bottom.max(wall.y1.max(wall.y2));
        }
        for feature in &self.features {
            right = right.max(feature.x + feature.w.max(1.0));
            bottom = bottom.max(feature.y + feature.h.max(1.0));
        }
        for token in &self.tokens {
            right = right.max(token.x + 1.0);
            bottom = bottom.max(token.y + 1.0);
        }
        let width = if self.width > 0 { self.width } else { right.ceil() as u32 };
        let height = if self.height > 0 { self.height } else { bottom.ceil() as u32 };
        let fallback = |n: u32| if n == 0 { 12 } else { n.clamp(LEAST_SQUARES, MOST_SQUARES) };
        (fallback(width), fallback(height))
    }

    /// The lines of the key under the map: who each token is, and what each lettered thing is
    fn key(&self, square: f32) -> Vec<(String, &'static str)> {
        let mut key = Vec::new();
        for token in self.tokens.iter().take(16) {
            let name = token.name.trim();
            if name.is_empty() {
                continue;
            }
            let line = format!("{} = {}", token.letters(), name);
            if !key.iter().any(|(existing, _)| *existing == line) {
                key.push((line, token.colour()));
            }
        }
        for feature in self.features.iter().take(40) {
            if let Some(letter) = feature_letter(feature, square) {
                let name = if feature.label.trim().is_empty() { feature.kind.trim() } else { feature.label.trim() };
                let line = format!("{letter} = {name}");
                if !name.is_empty() && !key.iter().any(|(existing, _)| *existing == line) {
                    key.push((line, "black"));
                }
            }
        }
        key
    }

    /// The map, briefly, for remembering what was drawn and where everyone stood
    pub fn summary(&self) -> String {
        let (width, height) = self.size();
        let mut parts = vec![format!(
            "{} map \"{}\", {}x{} squares",
            if self.is_battle() { "Battle" } else { "Room" },
            self.title.trim(),
            width,
            height
        )];
        let rooms: Vec<String> = self.rooms.iter().filter(|room| !room.label.trim().is_empty()).map(|room| room.label.trim().to_string()).collect();
        if !rooms.is_empty() {
            parts.push(format!("rooms: {}", rooms.join(", ")));
        }
        let tokens: Vec<String> = self
            .tokens
            .iter()
            .map(|token| {
                let name = if token.name.trim().is_empty() { token.letters() } else { token.name.trim().to_string() };
                format!("{} at ({}, {})", name, token.x, token.y)
            })
            .collect();
        if !tokens.is_empty() {
            parts.push(format!("standing: {}", tokens.join(", ")));
        }
        parts.join("; ")
    }

    /// Where the map goes on the page. The room left for the key is the same however long it
    /// is, so that a map redrawn with people moved lines up with the one drawn before.
    fn layout(&self) -> Layout {
        let (width, height) = self.size();
        let title: String = self.title.trim().chars().take(60).collect();
        let top = if title.is_empty() { TOP + 8.0 } else { TOP + TITLE_SIZE as f32 + 24.0 };
        let room_wide = RIGHT - LEFT;
        let room_high = BOTTOM - top - KEY_HEIGHT;
        let square = (room_wide / width as f32).min(room_high / height as f32).min(LARGEST_SQUARE).floor();
        let left = LEFT + ((room_wide - square * width as f32) / 2.0).floor();
        Layout { left, top, square, width, height }
    }

    /// The map as an SVG for a whole fresh page
    pub fn svg(&self) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}">{}</svg>"#, crate::device::VIRTUAL_WIDTH, crate::device::VIRTUAL_HEIGHT, self.drawing())
    }

    /// Only the parts of the map inside `areas` (left, top, right, bottom), as an SVG for the page
    pub fn svg_within(&self, areas: &[(f32, f32, f32, f32)]) -> String {
        let mut clip = String::new();
        for &(left, top, right, bottom) in areas {
            clip.push_str(&format!(r#"<rect x="{left}" y="{top}" width="{}" height="{}"/>"#, right - left, bottom - top));
        }
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}"><clipPath id="changed">{clip}</clipPath><g clip-path="url(#changed)">{}</g></svg>"#,
            crate::device::VIRTUAL_WIDTH,
            crate::device::VIRTUAL_HEIGHT,
            self.drawing()
        )
    }

    /// What has to be rubbed out and drawn again to turn the map `before`, as drawn, into this
    /// one, in page pixels (left, top, right, bottom): the squares where people or things moved,
    /// came or went, and the key if it changed. None if it is another map altogether (another
    /// size, other rooms or walls), or so much changed that it is better drawn on a page of its own.
    pub fn changes_from(&self, before: &MapRequest) -> Option<Vec<(f32, f32, f32, f32)>> {
        let same = |a: &MapRequest, b: &MapRequest| {
            a.size() == b.size()
                && a.is_battle() == b.is_battle()
                && a.title.trim().eq_ignore_ascii_case(b.title.trim())
                && serde_json::to_string(&a.rooms).ok() == serde_json::to_string(&b.rooms).ok()
                && serde_json::to_string(&a.walls).ok() == serde_json::to_string(&b.walls).ok()
                && serde_json::to_string(&a.doors).ok() == serde_json::to_string(&b.doors).ok()
        };
        if !same(self, before) {
            return None;
        }
        let layout = self.layout();
        let mut cells: Vec<(i32, i32)> = Vec::new();
        let mut add = |x: f32, y: f32, w: f32, h: f32| {
            for i in 0..(w.max(1.0).ceil() as i32) {
                for j in 0..(h.max(1.0).ceil() as i32) {
                    let cell = (x.floor() as i32 + i, y.floor() as i32 + j);
                    if !cells.contains(&cell) {
                        cells.push(cell);
                    }
                }
            }
        };
        let token_json = |token: &Token| serde_json::to_string(token).unwrap_or_default();
        for token in &self.tokens {
            if !before.tokens.iter().any(|old| token_json(old) == token_json(token)) {
                add(token.x, token.y, 1.0, 1.0);
            }
        }
        for token in &before.tokens {
            if !self.tokens.iter().any(|new| token_json(new) == token_json(token)) {
                add(token.x, token.y, 1.0, 1.0);
            }
        }
        let feature_json = |feature: &Feature| serde_json::to_string(feature).unwrap_or_default();
        for feature in &self.features {
            if !before.features.iter().any(|old| feature_json(old) == feature_json(feature)) {
                add(feature.x, feature.y, feature.w, feature.h);
            }
        }
        for feature in &before.features {
            if !self.features.iter().any(|new| feature_json(new) == feature_json(feature)) {
                add(feature.x, feature.y, feature.w, feature.h);
            }
        }
        let (width, height) = self.size();
        if cells.len() as u32 * 3 > width * height {
            return None;
        }
        let mut areas: Vec<(f32, f32, f32, f32)> = cells
            .into_iter()
            .filter(|&(x, y)| x >= 0 && y >= 0 && (x as u32) < width && (y as u32) < height)
            .map(|(x, y)| {
                let (left, top) = (layout.left + x as f32 * layout.square, layout.top + y as f32 * layout.square);
                (left, top, left + layout.square, top + layout.square)
            })
            .collect();
        if self.key(layout.square) != before.key(layout.square) {
            areas.push(layout.key_area());
        }
        Some(areas)
    }

    /// The map's drawing, without the SVG around it
    fn drawing(&self) -> String {
        let battle = self.is_battle();
        let Layout { left, top, square, width, height } = self.layout();
        let key = self.key(square);
        let key_columns = if key.len() > KEY_ROWS { 2 } else { 1 };
        let key_rows = key.len().div_ceil(key_columns).min(KEY_ROWS);
        let title: String = self.title.trim().chars().take(60).collect();
        let room_wide = RIGHT - LEFT;
        let map_width = square * width as f32;
        let map_height = square * height as f32;
        let at = |x: f32, y: f32| (left + x.clamp(0.0, width as f32) * square, top + y.clamp(0.0, height as f32) * square);

        let mut svg = String::new();

        if !title.is_empty() {
            svg.push_str(&text_at(LEFT, TOP + TITLE_SIZE as f32, TITLE_SIZE, "black", &title, "start"));
        }

        // The floor: inside the rooms only, when there are rooms (outside them is solid rock)
        let rooms: Vec<&Room> = self.rooms.iter().take(16).collect();
        let clip = if rooms.is_empty() {
            ""
        } else {
            svg.push_str(r#"<clipPath id="floor">"#);
            for room in &rooms {
                let (x1, y1) = at(room.x, room.y);
                let (x2, y2) = at(room.x + room.w.max(1.0), room.y + room.h.max(1.0));
                svg.push_str(&format!(r#"<rect x="{x1}" y="{y1}" width="{}" height="{}"/>"#, x2 - x1, y2 - y1));
            }
            svg.push_str("</clipPath>");
            r#" clip-path="url(#floor)""#
        };

        // The grid, so that walls and doors are drawn over it
        if battle {
            svg.push_str(&format!(r#"<g stroke="{GREY}" stroke-width="1" fill="none"{clip}>"#));
            for column in 1..width {
                let x = left + column as f32 * square;
                svg.push_str(&format!(r#"<line x1="{x}" y1="{top}" x2="{x}" y2="{}"/>"#, top + map_height));
            }
            for row in 1..height {
                let y = top + row as f32 * square;
                svg.push_str(&format!(r#"<line x1="{left}" y1="{y}" x2="{}" y2="{y}"/>"#, left + map_width));
            }
            svg.push_str("</g>");
            if self.rooms.is_empty() && self.walls.is_empty() {
                svg.push_str(&format!(r#"<rect x="{left}" y="{top}" width="{map_width}" height="{map_height}" fill="none" stroke="black" stroke-width="3"/>"#));
            }
        }

        // Things in the rooms, under the walls' labels and the tokens
        for feature in self.features.iter().take(40) {
            svg.push_str(&feature_svg(feature, square, &at));
        }

        // Rooms and walls
        svg.push_str(r#"<g stroke="black" stroke-width="4" fill="none" stroke-linecap="square">"#);
        for room in self.rooms.iter().take(16) {
            let (x1, y1) = at(room.x, room.y);
            let (x2, y2) = at(room.x + room.w.max(1.0), room.y + room.h.max(1.0));
            svg.push_str(&format!(r#"<rect x="{x1}" y="{y1}" width="{}" height="{}"/>"#, x2 - x1, y2 - y1));
        }
        for wall in self.walls.iter().take(60) {
            let (x1, y1) = at(wall.x1, wall.y1);
            let (x2, y2) = at(wall.x2, wall.y2);
            svg.push_str(&format!(r#"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}"/>"#));
        }
        svg.push_str("</g>");

        for door in self.doors.iter().take(24) {
            svg.push_str(&door_svg(door, square, &at));
        }

        // Room names, in the room's top left corner, where they fit
        for room in self.rooms.iter().take(16) {
            let label = room.label.trim();
            if label.is_empty() {
                continue;
            }
            let (x1, y1) = at(room.x, room.y);
            let room_width = room.w.max(1.0) * square - 12.0;
            let size = fitting_size(label, room_width, LABEL_SIZE);
            svg.push_str(&text_at(x1 + 7.0, y1 + 6.0 + size as f32, size, "black", label, "start"));
        }

        for token in self.tokens.iter().take(16) {
            let (x, y) = at(token.x + 0.5, token.y + 0.5);
            let colour = token.colour();
            let radius = square * 0.4;
            let letters = token.letters();
            let size = ((square * if letters.chars().count() > 1 { 0.42 } else { 0.55 }) as u32).max(10);
            svg.push_str(&format!(r#"<circle cx="{x}" cy="{y}" r="{radius}" fill="white" stroke="{colour}" stroke-width="3"/>"#));
            svg.push_str(&text_at(x, y + size as f32 * 0.36, size, colour, &letters, "middle"));
        }

        // The key, under the map
        let mut y = top + map_height + 16.0 + KEY_SIZE as f32;
        let column_width = room_wide / key_columns as f32;
        for row in 0..key_rows {
            for column in 0..key_columns {
                if let Some((line, colour)) = key.get(row * key_columns + column) {
                    let line = fit_line(line, column_width - 12.0, KEY_SIZE);
                    svg.push_str(&text_at(LEFT + column as f32 * column_width, y, KEY_SIZE, colour, &line, "start"));
                }
            }
            y += KEY_LINE;
        }
        if battle {
            svg.push_str(&text_at(LEFT, y, KEY_SIZE, GREY, "1 square = 5 feet", "start"));
        }
        svg
    }
}

fn text_at(x: f32, y: f32, size: u32, colour: &str, text: &str, anchor: &str) -> String {
    let font = writing_font();
    let weight = crate::util::writing_font_weight();
    format!(
        r#"<text x="{x}" y="{y}" font-family="{font}" font-weight="{weight}" font-size="{size}" fill="{colour}" text-anchor="{anchor}">{}</text>"#,
        escape_xml(text)
    )
}

/// The biggest font size, up to `size`, that `text` fits `width` at (but no smaller than 12)
fn fitting_size(text: &str, width: f32, size: u32) -> u32 {
    let mut size = size;
    while size > 12 && text_width(text, size) as f32 > width {
        size -= 1;
    }
    size
}

/// The first line of `text` wrapped to `width`, with an ellipsis if there was more
fn fit_line(text: &str, width: f32, size: u32) -> String {
    let lines = wrap(text, width.max(10.0) as u32, size);
    match lines.as_slice() {
        [only] => only.clone(),
        [first, ..] => format!("{first}..."),
        [] => String::new(),
    }
}

/// Symbols that are drawn as a letter in a box (the rest are drawn as what they are)
const LETTERED: [(&str, &str); 14] = [
    ("table", "T"),
    ("chest", "C"),
    ("treasure", "C"),
    ("coffer", "C"),
    ("altar", "A"),
    ("bed", "B"),
    ("beds", "B"),
    ("cot", "B"),
    ("crate", "X"),
    ("crates", "X"),
    ("box", "X"),
    ("boxes", "X"),
    ("door", "D"),
    ("gate", "D"),
];

/// Kinds of things drawn as a picture of what they are
const DRAWN: [&str; 52] = [
    "pillar", "column", "pole", "stairs", "stair", "steps", "staircase", "ladder", "water", "pool", "river", "stream", "lake", "pond", "fountain", "well", "tree",
    "trees", "bush", "shrub", "forest", "woods", "reeds", "reed", "grass", "bushes", "brush", "undergrowth", "weeds", "crops", "hedge", "rock", "rocks", "boulder",
    "rubble", "debris", "stones", "fire", "campfire", "brazier", "torch", "lava", "flames", "hearth", "trap", "pit", "hole", "spikes", "statue", "idol", "barrel",
    "barrels",
];

/// The letter a thing is drawn as, if it is drawn as a letter (and so needs a line in the key)
fn feature_letter(feature: &Feature, square: f32) -> Option<String> {
    let kind = feature.kind.trim().to_ascii_lowercase();
    let word = kind.split_whitespace().last().unwrap_or("");
    let label = feature.label.trim();
    let wide = feature.w.max(1.0) * square >= square * 1.5;
    if DRAWN.contains(&word) || (wide && !label.is_empty()) {
        return None;
    }
    if let Some((_, letter)) = LETTERED.iter().find(|(name, _)| *name == word) {
        return Some(letter.to_string());
    }
    label.chars().next().or_else(|| kind.chars().next()).map(|c| c.to_uppercase().to_string())
}

fn door_svg(door: &Door, square: f32, at: &impl Fn(f32, f32) -> (f32, f32)) -> String {
    // The middle of the square's side the door is on, and whether that side runs across or down
    let (cx, cy, across) = match door.side.trim().to_ascii_lowercase().chars().next() {
        Some('n') | Some('t') => (door.x + 0.5, door.y, true),
        Some('s') | Some('b') => (door.x + 0.5, door.y + 1.0, true),
        Some('e') | Some('r') => (door.x + 1.0, door.y + 0.5, false),
        _ => (door.x, door.y + 0.5, false),
    };
    let (x, y) = at(cx, cy);
    let long = square * 0.7;
    let thick = (square * 0.22).max(6.0);
    let (w, h) = if across { (long, thick) } else { (thick, long) };
    // A gap in the wall, white over its black
    let gap = format!(r#"<rect x="{}" y="{}" width="{w}" height="{h}" fill="white" stroke="none"/>"#, x - w / 2.0, y - h / 2.0);
    match door.kind.trim().to_ascii_lowercase().as_str() {
        "open" | "opening" | "gap" | "archway" | "arch" => gap,
        "secret" | "hidden" => format!("{gap}{}", text_at(x, y + 7.0, 20, "black", "S", "middle")),
        _ => format!(
            r#"{gap}<rect x="{}" y="{}" width="{w}" height="{h}" fill="none" stroke="black" stroke-width="2"/>"#,
            x - w / 2.0,
            y - h / 2.0
        ),
    }
}

fn feature_svg(feature: &Feature, square: f32, at: &impl Fn(f32, f32) -> (f32, f32)) -> String {
    let (w, h) = (feature.w.max(1.0), feature.h.max(1.0));
    let (x1, y1) = at(feature.x, feature.y);
    let (x2, y2) = at(feature.x + w, feature.y + h);
    let (cx, cy) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
    let (bw, bh) = (x2 - x1, y2 - y1);
    let inset = square * 0.12;
    let label = feature.label.trim();
    let kind = feature.kind.trim().to_ascii_lowercase();
    let named = |colour: &str| {
        if label.is_empty() {
            String::new()
        } else {
            let size = fitting_size(label, bw - 4.0, 18);
            text_at(cx, cy + size as f32 * 0.35, size, colour, label, "middle")
        }
    };
    let boxed = |colour: &str, initial: &str| {
        let text = if label.is_empty() || bw < square * 1.5 { initial.to_string() } else { label.to_string() };
        let size = fitting_size(&text, bw - 2.0 * inset - 4.0, 18);
        format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="white" stroke="{colour}" stroke-width="2"/>{}"#,
            x1 + inset,
            y1 + inset,
            bw - 2.0 * inset,
            bh - 2.0 * inset,
            text_at(cx, cy + size as f32 * 0.35, size, colour, &text, "middle")
        )
    };
    let word = kind.split_whitespace().last().unwrap_or("");
    match word {
        "pillar" | "column" | "pole" => format!(r#"<circle cx="{cx}" cy="{cy}" r="{}" fill="black"/>"#, square * 0.28),
        "stairs" | "stair" | "steps" | "staircase" | "ladder" => {
            let mut svg = format!(r#"<rect x="{x1}" y="{y1}" width="{bw}" height="{bh}" fill="none" stroke="black" stroke-width="2"/>"#);
            let steps = ((bh.max(bw) / square) * 4.0).round().max(3.0) as u32;
            for step in 1..steps {
                if bh >= bw {
                    let y = y1 + bh * step as f32 / steps as f32;
                    svg.push_str(&format!(r#"<line x1="{x1}" y1="{y}" x2="{x2}" y2="{y}" stroke="black" stroke-width="1.5"/>"#));
                } else {
                    let x = x1 + bw * step as f32 / steps as f32;
                    svg.push_str(&format!(r#"<line x1="{x}" y1="{y1}" x2="{x}" y2="{y2}" stroke="black" stroke-width="1.5"/>"#));
                }
            }
            svg
        }
        "water" | "pool" | "river" | "stream" | "lake" | "pond" | "fountain" | "well" => {
            let mut svg = format!(r#"<rect x="{x1}" y="{y1}" width="{bw}" height="{bh}" rx="{}" fill="none" stroke="{BLUE}" stroke-width="2"/>"#, square * 0.2);
            let waves = ((bh / square) * 1.5).round().max(1.0) as u32;
            for wave in 0..waves {
                let y = y1 + bh * (wave as f32 + 0.5) / waves as f32;
                let mut path = format!("M{} {y}", x1 + inset);
                let mut x = x1 + inset;
                let step = square * 0.25;
                let mut up = true;
                while x + step <= x2 - inset {
                    path.push_str(&format!(" Q{} {} {} {y}", x + step / 2.0, if up { y - step / 2.0 } else { y + step / 2.0 }, x + step));
                    x += step;
                    up = !up;
                }
                svg.push_str(&format!(r#"<path d="{path}" fill="none" stroke="{BLUE}" stroke-width="1.5"/>"#));
            }
            svg
        }
        "tree" | "trees" | "bush" | "shrub" | "forest" | "woods" => {
            let radius = (bw.min(bh) / 2.0 - inset).max(4.0);
            format!(
                r#"<circle cx="{cx}" cy="{cy}" r="{radius}" fill="none" stroke="{GREEN}" stroke-width="2.5"/><circle cx="{cx}" cy="{cy}" r="{}" fill="{GREEN}"/>"#,
                (radius * 0.18).max(2.0)
            )
        }
        "reeds" | "reed" | "grass" | "bushes" | "brush" | "undergrowth" | "weeds" | "crops" | "hedge" => {
            let mut svg = format!(r#"<g stroke="{GREEN}" stroke-width="2" fill="none">"#);
            let across = (bw / square).round().max(1.0) as u32;
            let down = (bh / square).round().max(1.0) as u32;
            for i in 0..across {
                for j in 0..down {
                    let (tx, ty) = (x1 + (i as f32 + 0.5) * square, y1 + (j as f32 + 0.7) * square);
                    let t = square * 0.22;
                    svg.push_str(&format!(r#"<path d="M{} {} L{tx} {ty} L{} {} M{tx} {ty} L{tx} {}"/>"#, tx - t, ty - t, tx + t, ty - t, ty - t * 1.3));
                }
            }
            svg.push_str("</g>");
            svg
        }
        "rock" | "rocks" | "boulder" | "rubble" | "debris" | "stones" => {
            let radius = square * 0.16;
            let mut svg = String::new();
            for (dx, dy) in [(-0.25, -0.2), (0.22, -0.1), (-0.05, 0.22), (0.25, 0.25)] {
                svg.push_str(&format!(r#"<circle cx="{}" cy="{}" r="{radius}" fill="none" stroke="{GREY}" stroke-width="2"/>"#, cx + dx * bw, cy + dy * bh));
            }
            svg
        }
        "fire" | "campfire" | "brazier" | "torch" | "lava" | "flames" | "hearth" => {
            let r = (bw.min(bh) / 2.0 - inset).max(4.0);
            format!(
                r#"<path d="M{cx} {} L{} {} L{} {} Z" fill="none" stroke="{RED}" stroke-width="2.5"/><path d="M{cx} {} L{} {} L{} {} Z" fill="none" stroke="{RED}" stroke-width="2"/>"#,
                cy - r,
                cx + r * 0.8,
                cy + r * 0.7,
                cx - r * 0.8,
                cy + r * 0.7,
                cy - r * 0.2,
                cx + r * 0.35,
                cy + r * 0.7,
                cx - r * 0.35,
                cy + r * 0.7
            )
        }
        "trap" | "pit" | "hole" | "spikes" => format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="none" stroke="{RED}" stroke-width="2"/><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{RED}" stroke-width="2"/><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{RED}" stroke-width="2"/>"#,
            x1 + inset,
            y1 + inset,
            bw - 2.0 * inset,
            bh - 2.0 * inset,
            x1 + inset,
            y1 + inset,
            x2 - inset,
            y2 - inset,
            x2 - inset,
            y1 + inset,
            x1 + inset,
            y2 - inset
        ),
        "statue" | "idol" => format!(
            r#"<circle cx="{cx}" cy="{cy}" r="{}" fill="none" stroke="black" stroke-width="2"/>{}"#,
            (bw.min(bh) / 2.0 - inset).max(4.0),
            text_at(cx, cy + 6.0, 18, "black", "S", "middle")
        ),
        "barrel" | "barrels" => format!(r#"<circle cx="{cx}" cy="{cy}" r="{}" fill="none" stroke="black" stroke-width="2"/><circle cx="{cx}" cy="{cy}" r="{}" fill="none" stroke="black" stroke-width="1.5"/>"#, (bw.min(bh) / 2.0 - inset).max(4.0), (bw.min(bh) / 4.0).max(2.0)),
        "table" => boxed("black", "T"),
        "chest" | "treasure" | "coffer" => boxed("black", "C"),
        "altar" => boxed("black", "A"),
        "bed" | "beds" | "cot" => boxed("black", "B"),
        "crate" | "crates" | "box" | "boxes" => boxed("black", "X"),
        "door" | "gate" | "portcullis" => boxed("black", "D"),
        _ => {
            let initial = label.chars().next().or_else(|| kind.chars().next()).map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            if label.is_empty() && kind.is_empty() {
                String::new()
            } else if bw >= square * 1.5 && !label.is_empty() {
                format!(r#"<rect x="{}" y="{}" width="{}" height="{}" fill="white" stroke="black" stroke-width="1.5" stroke-dasharray="4 4"/>{}"#, x1 + inset, y1 + inset, bw - 2.0 * inset, bh - 2.0 * inset, named("black"))
            } else {
                boxed("black", &initial)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crypt() -> MapRequest {
        serde_json::from_str(
            r#"{"title": "The crypt under the chapel", "kind": "battle", "width": 12, "height": 14,
                "rooms": [{"x": 0, "y": 0, "w": 12, "h": 8, "label": "Crypt"}, {"x": 3, "y": 8, "w": 6, "h": 6, "label": "Stairs"}],
                "doors": [{"x": 5, "y": 7, "side": "s"}],
                "features": [{"x": 2, "y": 2, "kind": "pillar"}, {"x": 9, "y": 2, "kind": "pillar"}, {"x": 5, "y": 1, "w": 2, "h": 1, "kind": "altar", "label": "Altar"},
                             {"x": 4, "y": 10, "w": 2, "h": 3, "kind": "stairs"}],
                "tokens": [{"x": 5, "y": 9, "label": "W", "name": "Aldric", "side": "party"},
                           {"x": 3, "y": 3, "label": "S1", "name": "Skeleton", "side": "enemy"},
                           {"x": 8, "y": 3, "label": "S2", "name": "Skeleton", "side": "enemy"}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn map_is_an_svg_with_its_tokens_and_key() {
        let svg = crypt().svg();
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.contains(">W<"));
        assert!(svg.contains(">S2<"));
        assert!(svg.contains("W = Aldric"));
        assert!(svg.contains("1 square = 5 feet"));
        assert!(svg.contains(BLUE) && svg.contains(RED));
        resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).expect("the SVG reads");
        if let Ok(path) = std::env::var("MAP_PNG") {
            let bitmap = crate::util::svg_to_bitmap(&svg, crate::device::VIRTUAL_WIDTH, crate::device::VIRTUAL_HEIGHT).unwrap();
            crate::util::write_bitmap_to_file(&bitmap, &path).unwrap();
            std::fs::write(format!("{path}.svg"), &svg).unwrap();
        }
    }

    #[test]
    fn map_stays_on_the_page() {
        let svg = crypt().svg();
        for number in svg.split(['"', ' ']).filter_map(|part| part.parse::<f32>().ok()) {
            assert!(number <= crate::device::VIRTUAL_HEIGHT as f32, "{number} is off the page");
        }
    }

    #[test]
    fn size_is_found_when_not_given() {
        let request: MapRequest = serde_json::from_str(r#"{"tokens": [{"x": 15, "y": 3, "name": "Orc"}]}"#).unwrap();
        assert_eq!(request.size(), (16, 4));
        let empty = MapRequest::default();
        assert_eq!(empty.size(), (12, 12));
    }

    #[test]
    fn moving_a_token_changes_only_its_squares() {
        let before = crypt();
        let mut after = crypt();
        after.tokens[1].x = 4.0;
        let areas = after.changes_from(&before).expect("the same map");
        assert_eq!(areas.len(), 2);
        let layout = after.layout();
        assert!(areas.contains(&(layout.left + 3.0 * layout.square, layout.top + 3.0 * layout.square, layout.left + 4.0 * layout.square, layout.top + 4.0 * layout.square)));
        assert_eq!(after.layout(), before.layout());
        assert!(after.svg_within(&areas).contains("clip-path"));
    }

    #[test]
    fn another_map_is_not_a_change() {
        let before = crypt();
        let mut after = crypt();
        after.rooms.pop();
        assert!(after.changes_from(&before).is_none());
        let mut renamed = crypt();
        renamed.tokens[0].name = "Aldric the Brave".to_string();
        let areas = renamed.changes_from(&before).unwrap();
        assert!(areas.contains(&renamed.layout().key_area()));
    }

    #[test]
    fn summary_says_where_everyone_is() {
        let summary = crypt().summary();
        assert!(summary.contains("Battle map"));
        assert!(summary.contains("Aldric at (5, 9)"));
    }
}
