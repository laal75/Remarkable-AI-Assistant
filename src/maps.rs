//! Battle maps and room maps for a tabletop game, drawn on a page of their own.
//!
//! The model is not good at drawing, so it only says what is where, in squares of the map's
//! grid: the rooms and walls, the doors, the things in the rooms, and who stands where. The
//! map is laid out from that here, neatly, in one of two looks:
//! - for the notebook (the pen's inks): walls in black, the grid in grey, water in blue, the
//!   party in blue, enemies in red and everyone else in green, as lines;
//! - for the colour companion PDF (the Paper Pro's colour screen): solid fills in strong colours,
//!   which its e-ink shows far better than thin coloured lines: parchment floors and stone
//!   between rooms, wood for furniture, water, trees, fire, and filled tokens.
//!
//! Every symbol on the map is in the key under it, and no two things share a letter.

use serde::{Deserialize, Serialize};

use crate::note_layout::{escape_xml, text_width, wrap};
use crate::util::writing_font;

/// The part of a fresh notebook page a map is drawn in: right of the toolbar, below its icons
const LEFT: f32 = 76.0;
const RIGHT: f32 = crate::device::VIRTUAL_WIDTH as f32 - 42.0;
const TOP: f32 = 64.0;
const BOTTOM: f32 = crate::device::VIRTUAL_HEIGHT as f32 - 24.0;
/// The same for a page of the companion PDF, which has no toolbar: the whole page
const COLOUR_MARGIN: f32 = 22.0;

const TITLE_SIZE: u32 = 32;
const LEAST_TITLE_SIZE: u32 = 18;
/// The most lines of key under the map (in up to three columns), and the room left for it
const KEY_ROWS: usize = 5;
const KEY_HEIGHT: f32 = (KEY_ROWS + 1) as f32 * KEY_LINE + 16.0;
const LABEL_SIZE: u32 = 20;
const KEY_SIZE: u32 = 22;
const KEY_LINE: f32 = 30.0;
const KEY_ICON: f32 = 24.0;

const MOST_SQUARES: u32 = 30;
const LEAST_SQUARES: u32 = 4;
const LARGEST_SQUARE: f32 = 56.0;
const LARGEST_COLOUR_SQUARE: f32 = 64.0;

// The pen's inks
const GREY: &str = "#808080";
const BLUE: &str = "#0000ff";
const RED: &str = "#ff0000";
const GREEN: &str = "#00ff00";

// The colour screen's: strong, saturated colours, as solid fills
const C_PARTY: &str = "#1d4ed8";
const C_ENEMY: &str = "#c81e1e";
const C_OTHER: &str = "#1e8a3c";
const C_STONE: &str = "#7c7c7c";
const C_FLOOR: &str = "#f3e7c9";
const C_GROUND: &str = "#d8e8b0";
const C_COBBLES: &str = "#d9ccaa";
const C_GRID: &str = "#9a8a6a";
const C_GRID_GRASS: &str = "#8aa060";
const C_WALL: &str = "#1a1a1a";
const C_WOOD: &str = "#a0672f";
const C_WOOD_DARK: &str = "#5c3a17";
const C_WATER: &str = "#2f7fd0";
const C_WATER_LIGHT: &str = "#a8d4f5";
const C_TREE: &str = "#2e7d32";
const C_TREE_DARK: &str = "#174d1a";
const C_BUSH: &str = "#7cb342";
const C_ROCK: &str = "#9e9e9e";
const C_ROCK_DARK: &str = "#4a4a4a";
const C_FIRE: &str = "#ef6c00";
const C_FIRE_CORE: &str = "#ffd54f";
const C_GOLD: &str = "#d4a017";
const C_BLANKET: &str = "#b33a3a";
const C_RUG: &str = "#a83232";
const C_ROAD: &str = "#c9a66b";
const C_ROOF: &str = "#a5522d";
const C_SACK: &str = "#d9c08c";
const C_PIT: &str = "#202020";
const C_STATUE: &str = "#d0d0d0";
const C_WAYSTONE: &str = "#b8b8c8";
const C_ALTAR: &str = "#c8c8c8";
const C_CRATE: &str = "#c89c5a";
const C_RIDGE: &str = "#6e3216";

/// Which look a map is drawn in
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    /// The pen's inks, as lines, on a notebook page
    Pen,
    /// Full colour, as fills, for the companion PDF
    Colour,
}

/// Where a map goes on the page: its top left corner, how big its squares are, and how many
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    left: f32,
    top: f32,
    square: f32,
    width: u32,
    height: u32,
    /// The page's usable left and right edges, for the title and the key
    page_left: f32,
    page_right: f32,
}

impl Layout {
    /// Where the key is, under the map
    fn key_area(&self) -> (f32, f32, f32, f32) {
        let bottom = self.top + self.square * self.height as f32;
        (self.page_left - 4.0, bottom + 4.0, self.page_right, bottom + KEY_HEIGHT)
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
    /// fire, trap, pit, bed, barrel, crate... anything else is drawn as a box with its letter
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
    fn colour(&self, look: Look) -> &'static str {
        match (self.side.trim().to_ascii_lowercase().as_str(), look) {
            ("party" | "player" | "ally" | "pc", Look::Pen) => BLUE,
            ("enemy" | "foe" | "monster" | "hostile", Look::Pen) => RED,
            (_, Look::Pen) => GREEN,
            ("party" | "player" | "ally" | "pc", Look::Colour) => C_PARTY,
            ("enemy" | "foe" | "monster" | "hostile", Look::Colour) => C_ENEMY,
            (_, Look::Colour) => C_OTHER,
        }
    }

    fn letters(&self) -> String {
        let label: String = self.label.trim().chars().take(2).collect();
        if !label.is_empty() {
            return label;
        }
        self.name.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".to_string())
    }

    fn name(&self) -> String {
        if self.name.trim().is_empty() { self.letters() } else { self.name.trim().to_string() }
    }
}

impl Feature {
    /// The last word of its kind, lower case: "oak tree" is a tree. A kind that says nothing
    /// ("w", "thing") gives way to the last word of its name: "Waterwheel" is a waterwheel
    fn word(&self) -> String {
        let last = |text: &str| text.trim().to_ascii_lowercase().split_whitespace().last().unwrap_or("").to_string();
        let kind = last(&self.kind);
        if shape_of(&kind).is_none() && shape_of(&last(&self.label)).is_some() {
            return last(&self.label);
        }
        kind
    }

    /// What the key calls it
    fn name(&self) -> String {
        let label = self.label.trim();
        if label.is_empty() { self.kind.trim().to_string() } else { label.to_string() }
    }
}

/// The kinds of thing drawn as what they are: the word, and the shape it is drawn as
fn shape_of(word: &str) -> Option<&'static str> {
    Some(match word {
        "pillar" | "column" | "pole" | "post" => "pillar",
        "stairs" | "stair" | "steps" | "staircase" | "ladder" => "stairs",
        "water" | "pool" | "river" | "stream" | "lake" | "pond" | "moat" | "marsh" | "swamp" | "bog" => "water",
        "fountain" | "well" => "well",
        "tree" | "trees" | "forest" | "woods" | "oak" | "pine" | "willow" => "tree",
        "bush" | "shrub" | "bushes" | "reeds" | "reed" | "grass" | "brush" | "undergrowth" | "weeds" | "crops" | "hedge" | "garden" => "bush",
        "rock" | "rocks" | "boulder" | "boulders" | "cliff" => "rock",
        "rubble" | "debris" | "stones" | "gravel" => "rubble",
        "fire" | "campfire" | "brazier" | "torch" | "flames" | "bonfire" => "fire",
        "hearth" | "fireplace" | "forge" | "oven" | "furnace" | "kiln" => "hearth",
        "lava" | "magma" => "lava",
        "trap" | "spikes" => "trap",
        "pit" | "hole" | "chasm" | "shaft" => "pit",
        "statue" | "idol" => "statue",
        "barrel" | "barrels" | "keg" | "kegs" | "cask" => "barrel",
        "table" | "tables" | "desk" | "workbench" | "anvil" => "table",
        "chair" | "chairs" | "stool" | "stools" | "seat" | "throne" => "chair",
        "bench" | "benches" | "pew" | "pews" => "bench",
        "bar" | "counter" => "bar",
        "bed" | "beds" | "cot" | "cots" | "bunk" | "bunks" | "bedroll" => "bed",
        "chest" | "treasure" | "coffer" | "strongbox" => "chest",
        "crate" | "crates" | "box" | "boxes" => "crate",
        "sack" | "sacks" | "bag" | "bags" | "grain" | "flour" => "sack",
        "bookshelf" | "bookcase" | "shelf" | "shelves" | "books" => "shelf",
        "rug" | "carpet" | "mat" => "rug",
        "road" | "path" | "trail" | "track" | "street" | "lane" => "road",
        "bridge" | "boardwalk" | "dock" | "pier" | "jetty" => "bridge",
        "house" | "building" | "hut" | "cabin" | "mill" | "windmill" | "watermill" | "shed" | "barn" | "tower" | "shop" | "stall" | "tent" | "cottage" | "chapel" | "shack" => "building",
        "altar" | "shrine" | "plinth" => "altar",
        "door" | "gate" | "portcullis" => "door",
        "lantern" | "lamp" | "candle" | "candles" | "chandelier" | "light" => "light",
        "waystone" | "obelisk" | "monolith" | "standing" | "menhir" | "stone" => "stone",
        "wagon" | "cart" | "carriage" => "cart",
        "tomb" | "coffin" | "sarcophagus" | "grave" => "tomb",
        "wheel" | "waterwheel" | "millstone" | "millwheel" | "grindstone" => "wheel",
        _ => return None,
    })
}

/// Shapes the pen draws as what they are (the rest, as a letter in a box)
fn pen_draws(shape: &str) -> bool {
    matches!(shape, "pillar" | "stairs" | "water" | "well" | "tree" | "bush" | "rock" | "rubble" | "fire" | "hearth" | "lava" | "trap" | "pit" | "statue" | "barrel")
}

/// Flat things, drawn under the grid, the walls and everything else
fn is_flat(shape: &str) -> bool {
    matches!(shape, "water" | "lava" | "rug" | "road" | "bush" | "bridge")
}

/// A thing's own letter when it is drawn as one: what it is, as the key will say it
fn natural_letter(feature: &Feature) -> String {
    let lettered = [("table", "T"), ("chest", "C"), ("altar", "A"), ("bed", "B"), ("crate", "X"), ("door", "D")];
    let shape = shape_of(&feature.word()).unwrap_or("");
    if let Some((_, letter)) = lettered.iter().find(|(name, _)| *name == shape) {
        return letter.to_string();
    }
    feature.name().chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".to_string())
}

/// One line of the key: what to show before the words, the words, and their colour
#[derive(Debug, Clone, PartialEq)]
enum KeyIcon {
    /// A token, in its side's colour
    Token { letters: String, colour: &'static str },
    /// A thing drawn as a letter in a box
    Letter(String),
    /// A thing drawn as what it is: a small one of it
    Shape { kind: String },
}

#[derive(Debug, Clone, PartialEq)]
struct KeyLine {
    icon: KeyIcon,
    text: String,
    colour: &'static str,
}

/// The letters everyone and everything lettered is drawn with: no two different names share
/// one (the barkeep and the bar are not both "B")
#[derive(Debug, Clone, PartialEq)]
struct Letters {
    tokens: Vec<String>,
    features: Vec<Option<String>>,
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
        // As asked, but without empty squares at the right and the bottom beyond one spare:
        // a 14 by 14 map of a room 12 by 7 is drawn 14 by 9, not half empty
        let trimmed = |asked: u32, used: f32| {
            let used = used.ceil() as u32;
            if asked == 0 {
                used
            } else if used >= LEAST_SQUARES && used + 1 < asked {
                used + 1
            } else {
                asked
            }
        };
        let width = trimmed(self.width, right);
        let height = trimmed(self.height, bottom);
        let fallback = |n: u32| if n == 0 { 12 } else { n.clamp(LEAST_SQUARES, MOST_SQUARES) };
        (fallback(width), fallback(height))
    }

    /// Whether a thing is drawn as a letter in this look (and so needs a letter)
    fn lettered(&self, feature: &Feature, square: f32, look: Look) -> bool {
        let shape = shape_of(&feature.word());
        match look {
            Look::Colour => shape.is_none(),
            Look::Pen => {
                let wide = feature.w.max(1.0) * square >= square * 1.5;
                !(shape.is_some_and(pen_draws) || (wide && !feature.label.trim().is_empty()))
            }
        }
    }

    /// The letters, each standing for one name only: a second name wanting a letter taken
    /// already gets its first two letters ("Ba"), or the letter and a number ("B2")
    fn letters(&self, square: f32, look: Look) -> Letters {
        let mut taken: Vec<(String, String)> = Vec::new();
        let give = |wanted: String, name: &str, taken: &mut Vec<(String, String)>| -> String {
            let name_key = name.trim().to_lowercase();
            if let Some((letters, _)) = taken.iter().find(|(_, owner)| *owner == name_key) {
                if letters.eq_ignore_ascii_case(&wanted) || !taken.iter().any(|(other, owner)| other.eq_ignore_ascii_case(&wanted) && *owner != name_key) {
                    return letters.clone();
                }
            }
            let free = |letters: &str, taken: &Vec<(String, String)>| !taken.iter().any(|(other, owner)| other.eq_ignore_ascii_case(letters) && *owner != name_key);
            let mut chosen = wanted.clone();
            if !free(&chosen, taken) {
                let two: String = name.split('#').next().unwrap_or(name).trim().chars().filter(|c| c.is_alphanumeric()).take(2).collect();
                let two = two.chars().enumerate().map(|(i, c)| if i == 0 { c.to_uppercase().to_string() } else { c.to_lowercase().to_string() }).collect::<String>();
                chosen = if two.chars().count() == 2 && free(&two, taken) {
                    two
                } else {
                    let first: String = wanted.chars().take(1).collect();
                    (2..100).map(|n| format!("{first}{n}")).find(|candidate| free(candidate, taken)).unwrap_or(wanted)
                };
            }
            taken.push((chosen.clone(), name_key));
            chosen
        };
        // Each person is their own, though two may have the same name ("Skeleton" S1 and S2)
        let tokens: Vec<String> = self.tokens.iter().take(16).map(|token| give(token.letters(), &format!("{}#{}", token.name(), token.letters()), &mut taken)).collect();
        let features = self
            .features
            .iter()
            .take(40)
            .map(|feature| self.lettered(feature, square, look).then(|| give(natural_letter(feature), &feature.name(), &mut taken)))
            .collect();
        Letters { tokens, features }
    }

    /// The lines of the key under the map: who each token is, and what each thing drawn is
    fn key(&self, square: f32, look: Look) -> Vec<KeyLine> {
        let letters = self.letters(square, look);
        let mut key: Vec<KeyLine> = Vec::new();
        let push = |line: KeyLine, key: &mut Vec<KeyLine>| {
            if !key.iter().any(|known| known.text == line.text && known.icon == line.icon) {
                key.push(line);
            }
        };
        // People of one name ("Patron" P1, P2 and P3) on one line, with all their letters
        let mut named: Vec<(String, Vec<String>, &'static str)> = Vec::new();
        for (token, letters) in self.tokens.iter().take(16).zip(&letters.tokens) {
            let name = token.name.trim();
            if name.is_empty() {
                continue;
            }
            match named.iter_mut().find(|(known, _, _)| known.eq_ignore_ascii_case(name)) {
                Some((_, all, _)) => all.push(letters.clone()),
                None => named.push((name.to_string(), vec![letters.clone()], token.colour(look))),
            }
        }
        for (name, all, colour) in named {
            let text = if all.len() > 1 { format!("{name} ({})", all.join(", ")) } else { name };
            push(KeyLine { icon: KeyIcon::Token { letters: all[0].clone(), colour }, text, colour }, &mut key);
        }
        for (feature, letter) in self.features.iter().take(40).zip(&letters.features) {
            let name = feature.name();
            if name.is_empty() {
                continue;
            }
            let icon = match letter {
                Some(letter) => KeyIcon::Letter(letter.clone()),
                None => KeyIcon::Shape { kind: shape_of(&feature.word()).unwrap_or("").to_string() },
            };
            // A room's own label is enough for something drawn big with its name in it
            if matches!(icon, KeyIcon::Shape { ref kind } if kind.is_empty()) {
                continue;
            }
            push(KeyLine { icon, text: name, colour: "black" }, &mut key);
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
        let tokens: Vec<String> = self.tokens.iter().map(|token| format!("{} at ({}, {})", token.name(), token.x, token.y)).collect();
        if !tokens.is_empty() {
            parts.push(format!("standing: {}", tokens.join(", ")));
        }
        parts.join("; ")
    }

    /// Where the map goes on the page. The room left for the key is the same however long it
    /// is, so that a map redrawn with people moved lines up with the one drawn before.
    fn layout(&self, look: Look) -> Layout {
        let (width, height) = self.size();
        let (page_left, page_right, page_top, page_bottom, largest) = match look {
            Look::Pen => (LEFT, RIGHT, TOP, BOTTOM, LARGEST_SQUARE),
            Look::Colour => (
                COLOUR_MARGIN,
                crate::device::VIRTUAL_WIDTH as f32 - COLOUR_MARGIN,
                COLOUR_MARGIN,
                crate::device::VIRTUAL_HEIGHT as f32 - COLOUR_MARGIN,
                LARGEST_COLOUR_SQUARE,
            ),
        };
        let title: String = self.title.trim().chars().take(60).collect();
        let top = if title.is_empty() { page_top + 8.0 } else { page_top + TITLE_SIZE as f32 + 24.0 };
        let room_wide = page_right - page_left;
        let room_high = page_bottom - top - KEY_HEIGHT;
        let square = (room_wide / width as f32).min(room_high / height as f32).min(largest).floor();
        let left = page_left + ((room_wide - square * width as f32) / 2.0).floor();
        Layout { left, top, square, width, height, page_left, page_right }
    }

    /// The map as an SVG for a whole fresh notebook page, in the pen's inks
    pub fn svg(&self) -> String {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}">{}</svg>"#, crate::device::VIRTUAL_WIDTH, crate::device::VIRTUAL_HEIGHT, self.drawing(Look::Pen))
    }

    /// The map in full colour, for a page of the companion PDF
    pub fn colour_svg(&self) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}"><rect width="100%" height="100%" fill="white"/>{}</svg>"#,
            crate::device::VIRTUAL_WIDTH,
            crate::device::VIRTUAL_HEIGHT,
            self.drawing(Look::Colour)
        )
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
            self.drawing(Look::Pen)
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
        let layout = self.layout(Look::Pen);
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
        // Someone whose letters changed (to tell them from another) is drawn again too
        let (now, then) = (self.letters(layout.square, Look::Pen), before.letters(layout.square, Look::Pen));
        for (index, token) in self.tokens.iter().enumerate() {
            if now.tokens.get(index) != then.tokens.get(index) {
                add(token.x, token.y, 1.0, 1.0);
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
        if self.key(layout.square, Look::Pen) != before.key(layout.square, Look::Pen) {
            areas.push(layout.key_area());
        }
        Some(areas)
    }

    /// Walls that only go over a room's own edge: drawn already, with the room
    fn wall_on_a_room(&self, wall: &Wall) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        self.rooms.iter().any(|room| {
            let (left, top, right, bottom) = (room.x, room.y, room.x + room.w.max(1.0), room.y + room.h.max(1.0));
            let within = |from: f32, to: f32, low: f32, high: f32| from.min(to) >= low - 0.01 && from.max(to) <= high + 0.01;
            (near(wall.x1, wall.x2) && (near(wall.x1, left) || near(wall.x1, right)) && within(wall.y1, wall.y2, top, bottom))
                || (near(wall.y1, wall.y2) && (near(wall.y1, top) || near(wall.y1, bottom)) && within(wall.x1, wall.x2, left, right))
        })
    }

    /// Whether the map is out of doors: trees, water, grass, roads, wells or buildings on it, or
    /// a title that names a place outside
    fn outdoors(&self) -> bool {
        let title = self.title.to_lowercase();
        let outside_words = ["square", "street", "market", "town", "village", "city", "plaza", "alley", "yard", "courtyard", "gate", "road", "camp", "forest", "wood", "swamp", "field", "clearing", "river", "bridge", "garden", "edge", "outside", "mill", "dock", "harbour", "harbor", "beach", "hill", "mountain", "ruins"];
        title.split(|c: char| !c.is_alphanumeric()).any(|word| outside_words.contains(&word))
            || self.features.iter().any(|feature| matches!(shape_of(&feature.word()), Some("tree" | "bush" | "water" | "rock" | "road" | "building" | "well" | "stone" | "bridge" | "cart")))
    }

    /// Whether it is a place in a town (streets, a square, a market): cobbles, not grass
    fn in_town(&self) -> bool {
        let title = self.title.to_lowercase();
        let town_words = ["square", "street", "market", "town", "village", "city", "plaza", "alley", "courtyard", "gate", "dock", "harbour", "harbor"];
        title.split(|c: char| !c.is_alphanumeric()).any(|word| town_words.contains(&word))
            || self.features.iter().any(|feature| matches!(shape_of(&feature.word()), Some("well" | "stone" | "cart")))
    }

    /// The colour between and around the rooms: stone underground and indoors, cobbles in a
    /// town, grass out of doors
    fn ground(&self) -> &'static str {
        match (self.outdoors(), self.in_town(), self.rooms.is_empty()) {
            (true, true, _) => C_COBBLES,
            (true, false, _) => C_GROUND,
            (false, _, false) => C_STONE,
            (false, _, true) => C_FLOOR,
        }
    }

    /// The map's drawing, without the SVG around it
    fn drawing(&self, look: Look) -> String {
        let colour = look == Look::Colour;
        let battle = self.is_battle();
        let layout = self.layout(look);
        let Layout { left, top, square, width, height, page_left, page_right } = layout;
        let letters = self.letters(square, look);
        let key = self.key(square, look);
        let title: String = self.title.trim().chars().take(60).collect();
        let room_wide = page_right - page_left;
        let map_width = square * width as f32;
        let map_height = square * height as f32;
        let at = |x: f32, y: f32| (left + x.clamp(0.0, width as f32) * square, top + y.clamp(0.0, height as f32) * square);

        let mut svg = String::new();

        // The title, as big as fits across the page
        if !title.is_empty() {
            let size = fitting_size(&title, room_wide, TITLE_SIZE).max(LEAST_TITLE_SIZE);
            let shown = fit_line(&title, room_wide, size);
            svg.push_str(&text_at(page_left, layout.top - 24.0 - (TITLE_SIZE - size) as f32 / 2.0, size, "black", &shown, "start"));
        }

        let rooms: Vec<&Room> = self.rooms.iter().take(16).collect();
        let floor_rect = |room: &Room| {
            let (x1, y1) = at(room.x, room.y);
            let (x2, y2) = at(room.x + room.w.max(1.0), room.y + room.h.max(1.0));
            (x1, y1, x2 - x1, y2 - y1)
        };

        // The ground: in colour, stone round the rooms and parchment in them, or grass outdoors
        if colour {
            let ground = self.ground();
            svg.push_str(&format!(r#"<rect x="{left}" y="{top}" width="{map_width}" height="{map_height}" fill="{ground}"/>"#));
            for room in &rooms {
                let (x, y, w, h) = floor_rect(room);
                svg.push_str(&format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{C_FLOOR}"/>"#));
            }
        }

        // The floor: inside the rooms only, when there are rooms (outside them is solid rock)
        let clip = if rooms.is_empty() {
            ""
        } else {
            svg.push_str(r#"<clipPath id="floor">"#);
            for room in &rooms {
                let (x, y, w, h) = floor_rect(room);
                svg.push_str(&format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}"/>"#));
            }
            svg.push_str("</clipPath>");
            r#" clip-path="url(#floor)""#
        };

        let features: Vec<(&Feature, &Option<String>)> = self.features.iter().take(40).zip(letters.features.iter()).collect();
        let flat = |feature: &Feature| shape_of(&feature.word()).is_some_and(is_flat);

        // Flat things first (water, roads, rugs), under the grid
        if colour {
            for (feature, letter) in features.iter().filter(|(feature, _)| flat(feature)) {
                svg.push_str(&feature_svg(feature, square, &at, look, letter.as_deref()));
            }
        }

        // The grid: on battle maps; in colour, faintly on every map, to count squares by
        if battle || colour {
            let (grid, thickness) = match look {
                Look::Pen => (GREY, 1.0),
                Look::Colour if self.ground() == C_GROUND => (C_GRID_GRASS, if battle { 1.5 } else { 1.0 }),
                Look::Colour => (C_GRID, if battle { 1.5 } else { 1.0 }),
            };
            svg.push_str(&format!(r#"<g stroke="{grid}" stroke-width="{thickness}" fill="none"{clip}>"#));
            for column in 1..width {
                let x = left + column as f32 * square;
                svg.push_str(&format!(r#"<line x1="{x}" y1="{top}" x2="{x}" y2="{}"/>"#, top + map_height));
            }
            for row in 1..height {
                let y = top + row as f32 * square;
                svg.push_str(&format!(r#"<line x1="{left}" y1="{y}" x2="{}" y2="{y}"/>"#, left + map_width));
            }
            svg.push_str("</g>");
        }
        // The map's edge, where nothing else marks it
        if colour || (battle && self.rooms.is_empty() && self.walls.is_empty()) {
            let (edge, thickness) = if colour { (C_WALL, 2.0) } else { ("black", 3.0) };
            svg.push_str(&format!(r#"<rect x="{left}" y="{top}" width="{map_width}" height="{map_height}" fill="none" stroke="{edge}" stroke-width="{thickness}"/>"#));
        }

        // Things in the rooms, under the walls' labels and the tokens
        for (feature, letter) in &features {
            if colour && flat(feature) {
                continue;
            }
            svg.push_str(&feature_svg(feature, square, &at, look, letter.as_deref()));
        }

        // Rooms and walls
        let (wall_colour, wall_width) = if colour { (C_WALL, (square * 0.14).clamp(4.0, 8.0)) } else { ("black", 4.0) };
        svg.push_str(&format!(r#"<g stroke="{wall_colour}" stroke-width="{wall_width}" fill="none" stroke-linecap="square">"#));
        for room in &rooms {
            let (x, y, w, h) = floor_rect(room);
            svg.push_str(&format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}"/>"#));
        }
        for wall in self.walls.iter().take(60).filter(|wall| !self.wall_on_a_room(wall)) {
            let (x1, y1) = at(wall.x1, wall.y1);
            let (x2, y2) = at(wall.x2, wall.y2);
            svg.push_str(&format!(r#"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}"/>"#));
        }
        svg.push_str("</g>");

        for door in self.doors.iter().take(24) {
            svg.push_str(&door_svg(door, square, &at, look));
        }

        // Room names, in the room's top left corner, where they fit
        for room in &rooms {
            let label = room.label.trim();
            if label.is_empty() {
                continue;
            }
            let (x1, y1) = at(room.x, room.y);
            let room_width = room.w.max(1.0) * square - 12.0;
            let size = fitting_size(label, room_width, LABEL_SIZE);
            let shown = fit_line(label, room_width, size);
            if colour {
                let w = text_width(&shown, size) as f32 + 8.0;
                svg.push_str(&format!(r#"<rect x="{}" y="{}" width="{w}" height="{}" rx="4" fill="{C_FLOOR}" opacity="0.85"/>"#, x1 + 5.0, y1 + 6.0, size as f32 + 6.0));
            }
            svg.push_str(&text_at(x1 + 9.0, y1 + 6.0 + size as f32, size, "black", &shown, "start"));
        }

        for (token, letters) in self.tokens.iter().take(16).zip(&letters.tokens) {
            let (x, y) = at(token.x + 0.5, token.y + 0.5);
            svg.push_str(&token_svg(x, y, square, token.colour(look), letters, look));
        }

        // The key, under the map: in as many columns as it needs, up to three
        let columns = if key.len() <= KEY_ROWS { 1 } else if key.len() <= KEY_ROWS * 2 { 2 } else { 3 };
        let rows = key.len().div_ceil(columns).min(KEY_ROWS);
        let column_width = room_wide / columns as f32;
        let mut y = top + map_height + 16.0 + KEY_SIZE as f32;
        for row in 0..rows {
            for column in 0..columns {
                let Some(line) = key.get(row * columns + column) else {
                    continue;
                };
                let x = page_left + column as f32 * column_width;
                svg.push_str(&key_icon_svg(&line.icon, x, y - KEY_SIZE as f32 * 0.8, look));
                let text = fit_line(&line.text, column_width - KEY_ICON - 20.0, KEY_SIZE);
                svg.push_str(&text_at(x + KEY_ICON + 8.0, y, KEY_SIZE, line.colour, &text, "start"));
            }
            y += KEY_LINE;
        }
        if battle {
            svg.push_str(&text_at(page_left, y, KEY_SIZE, GREY, "1 square = 5 feet", "start"));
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

/// A token: in the pen's inks a ring with its letters; in colour a filled disc, letters in white
fn token_svg(x: f32, y: f32, square: f32, colour: &str, letters: &str, look: Look) -> String {
    let radius = square * 0.4;
    let size = ((square * if letters.chars().count() > 1 { 0.42 } else { 0.55 }) as u32).max(10);
    match look {
        Look::Pen => format!(
            r#"<circle cx="{x}" cy="{y}" r="{radius}" fill="white" stroke="{colour}" stroke-width="3"/>{}"#,
            text_at(x, y + size as f32 * 0.36, size, colour, letters, "middle")
        ),
        Look::Colour => format!(
            r#"<circle cx="{x}" cy="{y}" r="{}" fill="white"/><circle cx="{x}" cy="{y}" r="{radius}" fill="{colour}" stroke="{C_WALL}" stroke-width="2"/>{}"#,
            radius + 3.0,
            text_at(x, y + size as f32 * 0.36, size, "white", letters, "middle")
        ),
    }
}

/// What a line of the key starts with, `KEY_ICON` square, its top left at (x, y)
fn key_icon_svg(icon: &KeyIcon, x: f32, y: f32, look: Look) -> String {
    let at = |fx: f32, fy: f32| (x + fx * KEY_ICON, y + fy * KEY_ICON);
    match icon {
        KeyIcon::Token { letters, colour } => token_svg(x + KEY_ICON / 2.0, y + KEY_ICON / 2.0, KEY_ICON * 1.15, colour, letters, look),
        KeyIcon::Letter(letter) => {
            let feature = Feature { w: 1.0, h: 1.0, ..Default::default() };
            feature_svg(&feature, KEY_ICON, &at, look, Some(letter))
        }
        KeyIcon::Shape { kind } => {
            let feature = Feature { w: 1.0, h: 1.0, kind: kind.clone(), ..Default::default() };
            feature_svg(&feature, KEY_ICON, &at, look, None)
        }
    }
}

fn door_svg(door: &Door, square: f32, at: &impl Fn(f32, f32) -> (f32, f32), look: Look) -> String {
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
    let floor = if look == Look::Colour { C_FLOOR } else { "white" };
    // A gap in the wall, the floor's colour over its black
    let gap = format!(r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{floor}" stroke="none"/>"#, x - w / 2.0 - 1.0, y - h / 2.0 - 1.0, w + 2.0, h + 2.0);
    match door.kind.trim().to_ascii_lowercase().as_str() {
        "open" | "opening" | "gap" | "archway" | "arch" => gap,
        "secret" | "hidden" => format!("{gap}{}", text_at(x, y + 7.0, 20, "black", "S", "middle")),
        _ => {
            let (fill, stroke) = if look == Look::Colour { (C_WOOD, C_WOOD_DARK) } else { ("none", "black") };
            format!(r#"{gap}<rect x="{}" y="{}" width="{w}" height="{h}" fill="{fill}" stroke="{stroke}" stroke-width="2"/>"#, x - w / 2.0, y - h / 2.0)
        }
    }
}

/// A thing on the map, in its squares: as what it is, or as `letter` in a box
fn feature_svg(feature: &Feature, square: f32, at: &impl Fn(f32, f32) -> (f32, f32), look: Look, letter: Option<&str>) -> String {
    let (w, h) = (feature.w.max(1.0), feature.h.max(1.0));
    let (x1, y1) = at(feature.x, feature.y);
    let (x2, y2) = at(feature.x + w, feature.y + h);
    let (cx, cy) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
    let (bw, bh) = (x2 - x1, y2 - y1);
    if bw <= 0.0 || bh <= 0.0 {
        return String::new();
    }
    let inset = square * 0.12;
    let label = feature.label.trim();
    let shape = shape_of(&feature.word()).unwrap_or("");
    let colour = look == Look::Colour;

    // A letter in a box (what has no shape of its own, or what the pen does not draw)
    let boxed = |letter: &str| {
        let text = if !label.is_empty() && bw >= square * 1.5 { label.to_string() } else { letter.to_string() };
        let size = fitting_size(&text, bw - 2.0 * inset - 4.0, 18);
        let (fill, stroke) = if colour { ("#fff8e1", C_WOOD_DARK) } else { ("white", "black") };
        format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="{fill}" stroke="{stroke}" stroke-width="2"/>{}"#,
            x1 + inset,
            y1 + inset,
            bw - 2.0 * inset,
            bh - 2.0 * inset,
            if colour { 4.0 } else { 0.0 },
            text_at(cx, cy + size as f32 * 0.35, size, "black", &text, "middle")
        )
    };
    if let Some(letter) = letter {
        return boxed(letter);
    }
    // Something big, named: its name in it
    let named = |text_colour: &str| {
        if label.is_empty() || bw < square * 1.5 {
            String::new()
        } else {
            let size = fitting_size(label, bw - 8.0, 18);
            text_at(cx, cy + size as f32 * 0.35, size, text_colour, &fit_line(label, bw - 8.0, size), "middle")
        }
    };
    if !colour {
        return pen_feature(feature, shape, square, (x1, y1, x2, y2), &named);
    }

    let r = (bw.min(bh) / 2.0 - inset).max(3.0);
    let stroke = (square * 0.05).clamp(1.5, 3.0);
    let mut svg = String::new();
    match shape {
        "pillar" => svg.push_str(&format!(r#"<circle cx="{cx}" cy="{cy}" r="{}" fill="{C_ROCK_DARK}" stroke="{C_WALL}" stroke-width="{stroke}"/>"#, square * 0.3)),
        "stairs" => {
            svg.push_str(&format!(r#"<rect x="{x1}" y="{y1}" width="{bw}" height="{bh}" fill="{C_ROCK}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/>"#));
            let steps = ((bh.max(bw) / square) * 4.0).round().max(3.0) as u32;
            for step in 1..steps {
                if bh >= bw {
                    let y = y1 + bh * step as f32 / steps as f32;
                    svg.push_str(&format!(r#"<line x1="{x1}" y1="{y}" x2="{x2}" y2="{y}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/>"#));
                } else {
                    let x = x1 + bw * step as f32 / steps as f32;
                    svg.push_str(&format!(r#"<line x1="{x}" y1="{y1}" x2="{x}" y2="{y2}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/>"#));
                }
            }
        }
        "water" => {
            svg.push_str(&format!(r#"<rect x="{x1}" y="{y1}" width="{bw}" height="{bh}" rx="{}" fill="{C_WATER}"/>"#, square * 0.3));
            svg.push_str(&waves(x1, y1, x2, bh, square, inset, C_WATER_LIGHT, stroke));
        }
        "lava" => {
            svg.push_str(&format!(r#"<rect x="{x1}" y="{y1}" width="{bw}" height="{bh}" rx="{}" fill="{C_FIRE}"/>"#, square * 0.3));
            svg.push_str(&waves(x1, y1, x2, bh, square, inset, C_FIRE_CORE, stroke));
        }
        "well" => svg.push_str(&format!(
            r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="{C_ROCK}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/><circle cx="{cx}" cy="{cy}" r="{}" fill="{C_WATER}"/>"#,
            r * 0.6
        )),
        "tree" => {
            // A canopy in each square it covers, a little apart
            let across = (bw / square).round().max(1.0) as u32;
            let down = (bh / square).round().max(1.0) as u32;
            let canopy = (square * 0.45).min(r + inset * 0.5);
            for i in 0..across {
                for j in 0..down {
                    let (tx, ty) = (x1 + (i as f32 + 0.5) * bw / across as f32, y1 + (j as f32 + 0.5) * bh / down as f32);
                    svg.push_str(&format!(
                        r#"<circle cx="{tx}" cy="{ty}" r="{canopy}" fill="{C_TREE}" stroke="{C_TREE_DARK}" stroke-width="{stroke}"/><circle cx="{}" cy="{}" r="{}" fill="{C_BUSH}" opacity="0.7"/>"#,
                        tx - canopy * 0.25,
                        ty - canopy * 0.25,
                        canopy * 0.35
                    ));
                }
            }
        }
        "bush" => {
            svg.push_str(&format!(r#"<rect x="{x1}" y="{y1}" width="{bw}" height="{bh}" rx="{}" fill="{C_BUSH}" opacity="0.85"/>"#, square * 0.35));
            let across = (bw / square).round().max(1.0) as u32;
            let down = (bh / square).round().max(1.0) as u32;
            for i in 0..across {
                for j in 0..down {
                    let (tx, ty) = (x1 + (i as f32 + 0.5) * square, y1 + (j as f32 + 0.65) * square);
                    let t = square * 0.18;
                    svg.push_str(&format!(r#"<path d="M{} {} L{tx} {ty} L{} {} M{tx} {ty} L{tx} {}" stroke="{C_TREE_DARK}" stroke-width="{stroke}" fill="none"/>"#, tx - t, ty - t, tx + t, ty - t, ty - t * 1.4));
                }
            }
        }
        "rock" => svg.push_str(&format!(
            r#"<path d="M{} {} L{} {} L{} {} L{} {} L{} {} Z" fill="{C_ROCK}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/>"#,
            cx - r,
            cy + r * 0.3,
            cx - r * 0.5,
            cy - r * 0.8,
            cx + r * 0.6,
            cy - r * 0.6,
            cx + r,
            cy + r * 0.4,
            cx + r * 0.1,
            cy + r * 0.9
        )),
        "rubble" => {
            for (dx, dy, s) in [(-0.25, -0.2, 0.18), (0.22, -0.1, 0.14), (-0.05, 0.22, 0.16), (0.25, 0.25, 0.12), (-0.28, 0.2, 0.1)] {
                svg.push_str(&format!(r#"<circle cx="{}" cy="{}" r="{}" fill="{C_ROCK}" stroke="{C_ROCK_DARK}" stroke-width="1.5"/>"#, cx + dx * bw, cy + dy * bh, square * s));
            }
        }
        "fire" => svg.push_str(&flame(cx, cy, r)),
        "hearth" => {
            svg.push_str(&format!(r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_ROCK}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/>"#, x1 + inset * 0.5, y1 + inset * 0.5, bw - inset, bh - inset));
            svg.push_str(&flame(cx, cy, r * 0.8));
        }
        "trap" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="none" stroke="{C_ENEMY}" stroke-width="{stroke}" stroke-dasharray="4 3"/><path d="M{} {} L{} {} M{} {} L{} {}" stroke="{C_ENEMY}" stroke-width="{stroke}"/>"#,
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
        )),
        "pit" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="{C_PIT}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/>"#,
            x1 + inset,
            y1 + inset,
            bw - 2.0 * inset,
            bh - 2.0 * inset,
            square * 0.15
        )),
        "statue" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_ROCK}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/><circle cx="{cx}" cy="{cy}" r="{}" fill="{C_STATUE}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/>"#,
            x1 + inset,
            y1 + inset,
            bw - 2.0 * inset,
            bh - 2.0 * inset,
            r * 0.55
        )),
        "stone" => svg.push_str(&format!(
            r#"<path d="M{} {} L{} {} L{} {} L{} {} Z" fill="{C_WAYSTONE}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/><path d="M{cx} {} L{cx} {}" stroke="{C_PARTY}" stroke-width="{stroke}"/>"#,
            cx - r * 0.5,
            cy + r,
            cx - r * 0.35,
            cy - r,
            cx + r * 0.35,
            cy - r,
            cx + r * 0.5,
            cy + r,
            cy - r * 0.5,
            cy + r * 0.5
        )),
        "altar" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_ALTAR}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/><line x1="{}" y1="{cy}" x2="{}" y2="{cy}" stroke="{C_GOLD}" stroke-width="{}"/>"#,
            x1 + inset,
            y1 + inset,
            bw - 2.0 * inset,
            bh - 2.0 * inset,
            x1 + inset * 2.0,
            x2 - inset * 2.0,
            stroke * 1.5
        )),
        "barrel" => svg.push_str(&format!(
            r#"<circle cx="{cx}" cy="{cy}" r="{}" fill="{C_WOOD}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/><circle cx="{cx}" cy="{cy}" r="{}" fill="none" stroke="{C_WOOD_DARK}" stroke-width="1.5"/>"#,
            r.min(square * 0.38),
            r.min(square * 0.38) * 0.55
        )),
        "table" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="{C_WOOD}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/>"#,
            x1 + inset,
            y1 + inset,
            bw - 2.0 * inset,
            bh - 2.0 * inset,
            square * 0.12
        )),
        "chair" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="3" fill="{C_WOOD}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/><rect x="{}" y="{}" width="{}" height="{}" fill="{C_WOOD_DARK}"/>"#,
            cx - square * 0.22,
            cy - square * 0.22,
            square * 0.44,
            square * 0.44,
            cx - square * 0.22,
            cy - square * 0.22,
            square * 0.44,
            square * 0.1
        )),
        "bench" => {
            let (bx, by, bwid, bhei) = if bw >= bh { (x1 + inset, cy - square * 0.15, bw - 2.0 * inset, square * 0.3) } else { (cx - square * 0.15, y1 + inset, square * 0.3, bh - 2.0 * inset) };
            svg.push_str(&format!(r#"<rect x="{bx}" y="{by}" width="{bwid}" height="{bhei}" rx="3" fill="{C_WOOD}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/>"#));
        }
        "bar" => {
            svg.push_str(&format!(
                r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_WOOD_DARK}" stroke="{C_WALL}" stroke-width="{stroke}"/>"#,
                x1 + inset * 0.5,
                y1 + inset * 0.5,
                bw - inset,
                bh - inset
            ));
            svg.push_str(&format!(r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_WOOD}"/>"#, x1 + inset * 1.5, y1 + inset * 1.5, bw - 3.0 * inset, bh - 3.0 * inset));
        }
        "bed" => {
            let (px, py, pw, ph) = if bh >= bw { (x1 + inset * 1.5, y1 + inset * 1.5, bw - 3.0 * inset, square * 0.25) } else { (x1 + inset * 1.5, y1 + inset * 1.5, square * 0.25, bh - 3.0 * inset) };
            svg.push_str(&format!(
                r#"<rect x="{}" y="{}" width="{}" height="{}" rx="3" fill="{C_BLANKET}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/><rect x="{px}" y="{py}" width="{pw}" height="{ph}" rx="3" fill="white" stroke="{C_WOOD_DARK}" stroke-width="1"/>"#,
                x1 + inset,
                y1 + inset,
                bw - 2.0 * inset,
                bh - 2.0 * inset
            ));
        }
        "chest" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="3" fill="{C_WOOD}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/><rect x="{}" y="{}" width="{}" height="{}" fill="{C_GOLD}"/>"#,
            cx - r * 0.9,
            cy - r * 0.6,
            r * 1.8,
            r * 1.2,
            cx - r * 0.9,
            cy - r * 0.12,
            r * 1.8,
            r * 0.24
        )),
        "crate" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_CRATE}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/><path d="M{} {} L{} {} M{} {} L{} {}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/>"#,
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
        )),
        "sack" => svg.push_str(&format!(r#"<ellipse cx="{cx}" cy="{cy}" rx="{}" ry="{}" fill="{C_SACK}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/>"#, r * 0.8, r)),
        "shelf" => {
            svg.push_str(&format!(r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_WOOD_DARK}"/>"#, x1 + inset * 0.5, y1 + inset * 0.5, bw - inset, bh - inset));
            let books = ((bw.max(bh)) / 7.0).floor().max(3.0) as u32;
            let book_colours = [C_ENEMY, C_PARTY, C_OTHER, C_GOLD];
            for i in 0..books {
                let colour = book_colours[i as usize % book_colours.len()];
                if bw >= bh {
                    let bx = x1 + inset + (bw - 2.0 * inset) * i as f32 / books as f32;
                    svg.push_str(&format!(r#"<rect x="{bx}" y="{}" width="{}" height="{}" fill="{colour}"/>"#, y1 + inset, (bw - 2.0 * inset) / books as f32 - 1.0, bh - 2.0 * inset));
                } else {
                    let by = y1 + inset + (bh - 2.0 * inset) * i as f32 / books as f32;
                    svg.push_str(&format!(r#"<rect x="{}" y="{by}" width="{}" height="{}" fill="{colour}"/>"#, x1 + inset, bw - 2.0 * inset, (bh - 2.0 * inset) / books as f32 - 1.0));
                }
            }
        }
        "rug" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_RUG}"/><rect x="{}" y="{}" width="{}" height="{}" fill="none" stroke="{C_GOLD}" stroke-width="{stroke}"/>"#,
            x1 + inset * 0.5,
            y1 + inset * 0.5,
            bw - inset,
            bh - inset,
            x1 + inset * 1.5,
            y1 + inset * 1.5,
            bw - 3.0 * inset,
            bh - 3.0 * inset
        )),
        "road" => svg.push_str(&format!(r#"<rect x="{x1}" y="{y1}" width="{bw}" height="{bh}" fill="{C_ROAD}"/>"#)),
        "bridge" => {
            svg.push_str(&format!(r#"<rect x="{x1}" y="{y1}" width="{bw}" height="{bh}" fill="{C_WOOD}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/>"#));
            let planks = ((bw.max(bh)) / (square * 0.3)).floor().max(2.0) as u32;
            for i in 1..planks {
                if bw >= bh {
                    let x = x1 + bw * i as f32 / planks as f32;
                    svg.push_str(&format!(r#"<line x1="{x}" y1="{y1}" x2="{x}" y2="{y2}" stroke="{C_WOOD_DARK}" stroke-width="1"/>"#));
                } else {
                    let y = y1 + bh * i as f32 / planks as f32;
                    svg.push_str(&format!(r#"<line x1="{x1}" y1="{y}" x2="{x2}" y2="{y}" stroke="{C_WOOD_DARK}" stroke-width="1"/>"#));
                }
            }
        }
        "building" => {
            // A roof seen from above: its ridge along the longer side
            svg.push_str(&format!(r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_ROOF}" stroke="{C_WALL}" stroke-width="{}"/>"#, x1 + inset * 0.5, y1 + inset * 0.5, bw - inset, bh - inset, stroke * 1.3));
            let ridge = if bw >= bh {
                format!("M{} {} L{} {cy} L{} {} M{} {cy} L{} {cy} M{} {} L{} {cy} L{} {}", x1 + inset * 0.5, y1 + inset * 0.5, x1 + bh / 2.0, x1 + inset * 0.5, y2 - inset * 0.5, x1 + bh / 2.0, x2 - bh / 2.0, x2 - inset * 0.5, y1 + inset * 0.5, x2 - bh / 2.0, x2 - inset * 0.5, y2 - inset * 0.5)
            } else {
                format!("M{} {} L{cx} {} L{} {} M{cx} {} L{cx} {} M{} {} L{cx} {} L{} {}", x1 + inset * 0.5, y1 + inset * 0.5, y1 + bw / 2.0, x2 - inset * 0.5, y1 + inset * 0.5, y1 + bw / 2.0, y2 - bw / 2.0, x1 + inset * 0.5, y2 - inset * 0.5, y2 - bw / 2.0, x2 - inset * 0.5, y2 - inset * 0.5)
            };
            svg.push_str(&format!(r#"<path d="{ridge}" fill="none" stroke="{C_RIDGE}" stroke-width="{stroke}"/>"#));
            if !label.is_empty() && bw >= square * 1.5 {
                let size = fitting_size(label, bw - 12.0, 18);
                let shown = fit_line(label, bw - 12.0, size);
                let tw = text_width(&shown, size) as f32 + 8.0;
                svg.push_str(&format!(r#"<rect x="{}" y="{}" width="{tw}" height="{}" rx="4" fill="white" opacity="0.9"/>"#, cx - tw / 2.0, cy - size as f32 * 0.75, size as f32 + 4.0));
                svg.push_str(&text_at(cx, cy + size as f32 * 0.35, size, "black", &shown, "middle"));
            }
        }
        "door" => svg.push_str(&format!(r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_WOOD}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/>"#, x1 + inset, cy - square * 0.12, bw - 2.0 * inset, square * 0.24)),
        "light" => svg.push_str(&format!(
            r#"<circle cx="{cx}" cy="{cy}" r="{}" fill="{C_FIRE_CORE}" opacity="0.6"/><circle cx="{cx}" cy="{cy}" r="{}" fill="{C_FIRE}" stroke="{C_WOOD_DARK}" stroke-width="1.5"/>"#,
            square * 0.4,
            square * 0.14
        )),
        "cart" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{C_WOOD}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/><rect x="{}" y="{}" width="{}" height="{}" fill="{C_WALL}"/><rect x="{}" y="{}" width="{}" height="{}" fill="{C_WALL}"/>"#,
            x1 + inset * 1.5,
            y1 + inset,
            bw - 3.0 * inset,
            bh - 2.0 * inset,
            x1 + inset * 0.5,
            y1 + bh * 0.25,
            inset,
            bh * 0.5,
            x2 - inset * 1.5,
            y1 + bh * 0.25,
            inset,
            bh * 0.5
        )),
        "tomb" => svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="{C_ALTAR}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/><path d="M{cx} {} L{cx} {} M{} {} L{} {}" stroke="{C_ROCK_DARK}" stroke-width="{stroke}"/>"#,
            x1 + inset,
            y1 + inset,
            bw - 2.0 * inset,
            bh - 2.0 * inset,
            square * 0.2,
            cy - r * 0.6,
            cy + r * 0.6,
            cx - r * 0.35,
            cy - r * 0.2,
            cx + r * 0.35,
            cy - r * 0.2
        )),
        "wheel" => {
            let wheel = r.min(square * 0.45);
            svg.push_str(&format!(r#"<circle cx="{cx}" cy="{cy}" r="{wheel}" fill="{C_WOOD}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/>"#));
            for spoke in 0..4 {
                let angle = spoke as f32 * std::f32::consts::FRAC_PI_4;
                let (dx, dy) = (angle.cos() * wheel, angle.sin() * wheel);
                svg.push_str(&format!(r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{C_WOOD_DARK}" stroke-width="{stroke}"/>"#, cx - dx, cy - dy, cx + dx, cy + dy));
            }
            svg.push_str(&format!(r#"<circle cx="{cx}" cy="{cy}" r="{}" fill="{C_WOOD_DARK}"/>"#, wheel * 0.2));
        }
        _ => return boxed(&natural_letter(feature)),
    }
    if !matches!(shape, "building" | "tree" | "bush") {
        svg.push_str(&named("black"));
    }
    svg
}

/// Waves across a stretch of water (or lava), in rows
fn waves(x1: f32, y1: f32, x2: f32, bh: f32, square: f32, inset: f32, colour: &str, stroke: f32) -> String {
    let mut svg = String::new();
    let rows = ((bh / square) * 1.5).round().max(1.0) as u32;
    for row in 0..rows {
        let y = y1 + bh * (row as f32 + 0.5) / rows as f32;
        let mut path = format!("M{} {y}", x1 + inset);
        let mut x = x1 + inset;
        let step = square * 0.25;
        let mut up = true;
        while x + step <= x2 - inset {
            path.push_str(&format!(" Q{} {} {} {y}", x + step / 2.0, if up { y - step / 2.0 } else { y + step / 2.0 }, x + step));
            x += step;
            up = !up;
        }
        svg.push_str(&format!(r#"<path d="{path}" fill="none" stroke="{colour}" stroke-width="{stroke}"/>"#));
    }
    svg
}

/// A flame, `r` high from its middle: orange, with a yellow heart
fn flame(cx: f32, cy: f32, r: f32) -> String {
    let shape = |s: f32, fill: &str| {
        format!(
            r#"<path d="M{cx} {} C{} {} {} {} {cx} {} C{} {} {} {} {cx} {} Z" fill="{fill}"/>"#,
            cy - r * s,
            cx + r * 0.9 * s,
            cy - r * 0.1 * s,
            cx + r * 0.8 * s,
            cy + r * 0.9 * s,
            cy + r * 0.9 * s,
            cx - r * 0.8 * s,
            cy + r * 0.9 * s,
            cx - r * 0.9 * s,
            cy - r * 0.1 * s,
            cy - r * s
        )
    };
    format!("{}{}", shape(1.0, C_FIRE), shape(0.5, C_FIRE_CORE))
}

/// A thing in the pen's inks: as before, lines in black, grey, blue, red and green
fn pen_feature(feature: &Feature, shape: &str, square: f32, (x1, y1, x2, y2): (f32, f32, f32, f32), named: &impl Fn(&str) -> String) -> String {
    let (cx, cy) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
    let (bw, bh) = (x2 - x1, y2 - y1);
    let inset = square * 0.12;
    match shape {
        "pillar" => format!(r#"<circle cx="{cx}" cy="{cy}" r="{}" fill="black"/>"#, square * 0.28),
        "stairs" => {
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
        "water" | "well" => {
            let mut svg = format!(r#"<rect x="{x1}" y="{y1}" width="{bw}" height="{bh}" rx="{}" fill="none" stroke="{BLUE}" stroke-width="2"/>"#, square * 0.2);
            svg.push_str(&waves(x1, y1, x2, bh, square, inset, BLUE, 1.5));
            svg
        }
        "tree" => {
            let radius = (bw.min(bh) / 2.0 - inset).max(4.0);
            format!(
                r#"<circle cx="{cx}" cy="{cy}" r="{radius}" fill="none" stroke="{GREEN}" stroke-width="2.5"/><circle cx="{cx}" cy="{cy}" r="{}" fill="{GREEN}"/>"#,
                (radius * 0.18).max(2.0)
            )
        }
        "bush" => {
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
        "rock" | "rubble" => {
            let radius = square * 0.16;
            let mut svg = String::new();
            for (dx, dy) in [(-0.25, -0.2), (0.22, -0.1), (-0.05, 0.22), (0.25, 0.25)] {
                svg.push_str(&format!(r#"<circle cx="{}" cy="{}" r="{radius}" fill="none" stroke="{GREY}" stroke-width="2"/>"#, cx + dx * bw, cy + dy * bh));
            }
            svg
        }
        "fire" | "hearth" | "lava" => {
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
        "trap" | "pit" => format!(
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
        "statue" => format!(r#"<circle cx="{cx}" cy="{cy}" r="{}" fill="none" stroke="black" stroke-width="2"/><circle cx="{cx}" cy="{cy}" r="{}" fill="black"/>"#, (bw.min(bh) / 2.0 - inset).max(4.0), (bw.min(bh) / 8.0).max(2.0)),
        "barrel" => format!(
            r#"<circle cx="{cx}" cy="{cy}" r="{}" fill="none" stroke="black" stroke-width="2"/><circle cx="{cx}" cy="{cy}" r="{}" fill="none" stroke="black" stroke-width="1.5"/>"#,
            (bw.min(bh) / 2.0 - inset).max(4.0),
            (bw.min(bh) / 4.0).max(2.0)
        ),
        _ => {
            // Something big and named, with no shape of its own: a dashed outline, its name in it
            if feature.label.trim().is_empty() {
                String::new()
            } else {
                format!(
                    r#"<rect x="{}" y="{}" width="{}" height="{}" fill="white" stroke="black" stroke-width="1.5" stroke-dasharray="4 4"/>{}"#,
                    x1 + inset,
                    y1 + inset,
                    bw - 2.0 * inset,
                    bh - 2.0 * inset,
                    named("black")
                )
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

    /// The inn as the model asked for it on 29 November: "B" for both the barkeep and the bar
    fn inn() -> MapRequest {
        serde_json::from_str(
            r#"{"title": "The Gilded Tankard Inn - Common Room and Upstairs Lodging", "kind": "room", "width": 14, "height": 10,
                "rooms": [{"x": 1, "y": 1, "w": 12, "h": 8, "label": "Common Room"}],
                "walls": [{"x1": 0, "y1": 0, "x2": 14, "y2": 0}, {"x1": 1, "y1": 1, "x2": 13, "y2": 1}],
                "doors": [{"x": 6, "y": 8, "side": "s", "kind": "open"}],
                "features": [{"x": 11, "y": 2, "kind": "bar", "label": "bar"}, {"x": 2, "y": 2, "kind": "table"}, {"x": 5, "y": 3, "kind": "table"}, {"x": 3, "y": 1, "kind": "lantern", "label": "lantern"}],
                "tokens": [{"x": 6, "y": 6, "label": "Z", "name": "Zextres", "side": "party"}, {"x": 11, "y": 3, "label": "B", "name": "Barkeep", "side": "other"}, {"x": 9, "y": 2, "label": "Ba", "name": "Bard", "side": "other"}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn map_is_an_svg_with_its_tokens_and_key() {
        for (svg, look) in [(crypt().svg(), "pen"), (crypt().colour_svg(), "colour")] {
            assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
            assert!(svg.contains(">W<"));
            assert!(svg.contains(">S2<"));
            assert!(svg.contains(">Aldric<"));
            assert!(svg.contains("1 square = 5 feet"));
            resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).expect("the SVG reads");
            if let Ok(path) = std::env::var("MAP_PNG") {
                let bitmap = crate::util::svg_to_bitmap(&svg, crate::device::VIRTUAL_WIDTH, crate::device::VIRTUAL_HEIGHT).unwrap();
                crate::util::write_bitmap_to_file(&bitmap, &format!("{path}.{look}.png")).unwrap();
            }
        }
        assert!(crypt().svg().contains(BLUE) && crypt().svg().contains(RED));
        assert!(crypt().colour_svg().contains(C_PARTY) && crypt().colour_svg().contains(C_ENEMY));
    }

    #[test]
    fn map_stays_on_the_page() {
        for svg in [crypt().svg(), crypt().colour_svg(), inn().svg(), inn().colour_svg()] {
            for number in svg.split(['"', ' ']).filter_map(|part| part.parse::<f32>().ok()) {
                assert!(number <= crate::device::VIRTUAL_HEIGHT as f32, "{number} is off the page");
            }
        }
    }

    #[test]
    fn a_long_title_is_made_to_fit() {
        let svg = inn().colour_svg();
        let title_line = svg.split("<text").find(|text| text.contains("Gilded")).unwrap();
        let size: u32 = title_line.split("font-size=\"").nth(1).unwrap().split('"').next().unwrap().parse().unwrap();
        assert!(size < TITLE_SIZE, "shrunk to fit: {size}");
        let shown = title_line.split('>').nth(1).unwrap().split('<').next().unwrap();
        let width = crate::device::VIRTUAL_WIDTH as f32 - 2.0 * COLOUR_MARGIN;
        assert!(text_width(&escape_xml(shown), size) as f32 <= width + 1.0, "{shown:?} at {size} is wider than the page");
    }

    #[test]
    fn no_two_names_share_a_letter() {
        let inn = inn();
        let letters = inn.letters(40.0, Look::Pen);
        // The tokens keep theirs; the bar, wanting "B" (the barkeep's), gets another
        assert_eq!(letters.tokens, vec!["Z", "B", "Ba"]);
        let bar = letters.features[0].clone().unwrap();
        assert!(bar != "B" && bar != "Ba", "{bar}");
        // Both tables are one thing in the key: the same letter, one line
        assert_eq!(letters.features[1], letters.features[2]);
        let key = inn.key(40.0, Look::Pen);
        let texts: Vec<&str> = key.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts.iter().filter(|text| **text == "table").count(), 1, "{texts:?}");
        // Two goblins called the same keep their own letters
        let crypt = crypt();
        assert_eq!(crypt.letters(40.0, Look::Pen).tokens, vec!["W", "S1", "S2"]);
    }

    #[test]
    fn everything_drawn_is_in_the_key() {
        let key = crypt().key(40.0, Look::Colour);
        let texts: Vec<&str> = key.iter().map(|line| line.text.as_str()).collect();
        assert!(texts.contains(&"pillar") && texts.contains(&"stairs") && texts.contains(&"Altar"), "{texts:?}");
        // In colour the inn's lantern and bar are drawn as what they are, with a picture in the key
        let key = inn().key(40.0, Look::Colour);
        assert!(key.iter().any(|line| line.text == "lantern" && line.icon == KeyIcon::Shape { kind: "light".into() }), "{key:?}");
        assert!(key.iter().any(|line| line.text == "bar" && line.icon == KeyIcon::Shape { kind: "bar".into() }), "{key:?}");
    }

    #[test]
    fn a_wall_over_a_rooms_own_edge_is_left_out() {
        let inn = inn();
        assert!(!inn.wall_on_a_room(&inn.walls[0]), "the outer wall is its own");
        assert!(inn.wall_on_a_room(&inn.walls[1]), "along the room's top edge");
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
        let layout = after.layout(Look::Pen);
        assert!(areas.contains(&(layout.left + 3.0 * layout.square, layout.top + 3.0 * layout.square, layout.left + 4.0 * layout.square, layout.top + 4.0 * layout.square)));
        assert_eq!(after.layout(Look::Pen), before.layout(Look::Pen));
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
        assert!(areas.contains(&renamed.layout(Look::Pen).key_area()));
    }

    #[test]
    fn summary_says_where_everyone_is() {
        let summary = crypt().summary();
        assert!(summary.contains("Battle map"));
        assert!(summary.contains("Aldric at (5, 9)"));
    }

    #[test]
    fn people_of_one_name_share_a_line_of_the_key() {
        let key = crypt().key(40.0, Look::Colour);
        let skeletons: Vec<&KeyLine> = key.iter().filter(|line| line.text.starts_with("Skeleton")).collect();
        assert_eq!(skeletons.len(), 1, "{key:?}");
        assert_eq!(skeletons[0].text, "Skeleton (S1, S2)");
        assert_eq!(shape_of("waterwheel"), Some("wheel"));
        let wheel = Feature { kind: "w".into(), label: "Waterwheel".into(), ..Default::default() };
        assert_eq!(shape_of(&wheel.word()), Some("wheel"));
    }

    #[test]
    fn empty_squares_at_the_edge_are_trimmed() {
        let request: MapRequest = serde_json::from_str(r#"{"width": 14, "height": 14, "rooms": [{"x": 1, "y": 1, "w": 12, "h": 7}]}"#).unwrap();
        assert_eq!(request.size(), (14, 9));
        // Asked smaller than what is on it: as asked (things past the edge stay at the edge)
        let request: MapRequest = serde_json::from_str(r#"{"width": 6, "height": 6, "tokens": [{"x": 9, "y": 2}]}"#).unwrap();
        assert_eq!(request.size(), (6, 6));
    }

    #[test]
    fn the_ground_suits_the_place() {
        let town: MapRequest = serde_json::from_str(r#"{"title": "Town Square at New Year's Feast", "rooms": [{"x": 0, "y": 0, "w": 3, "h": 2}], "features": [{"x": 7, "y": 5, "kind": "well"}]}"#).unwrap();
        assert_eq!(town.ground(), C_COBBLES);
        let crypt = crypt();
        assert_eq!(crypt.ground(), C_STONE);
        let wood: MapRequest = serde_json::from_str(r#"{"title": "Ambush in the woods", "features": [{"x": 2, "y": 2, "kind": "tree"}]}"#).unwrap();
        assert_eq!(wood.ground(), C_GROUND);
        assert_eq!(shape_of("light"), Some("light"));
        assert_eq!(shape_of("stone"), Some("stone"));
    }
}
