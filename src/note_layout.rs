//! Placing a note in handwriting next to the writing it is about.
//!
//! The model is not good at saying where on the page something should go, so it only says
//! what to write, whether it answers or corrects, and roughly how far down the page the
//! writing it means is. The lines of writing are found in the screenshot, and the note is
//! put in empty space: an answer below the newest writing, a correction in the margin
//! beside the line it corrects.

use crate::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};
use crate::util::{writing_font, writing_font_width};

/// The toolbar runs down the left edge and its icons along the top: not part of the page
pub(crate) const PAGE_LEFT: u32 = 64;
pub(crate) const PAGE_TOP: u32 = 56;
pub(crate) const PAGE_RIGHT_MARGIN: u32 = 24;
pub(crate) const PAGE_BOTTOM_MARGIN: u32 = 24;
/// Writing is looked for left of this: once the page has been scrolled, a scroll bar shows
/// down the right edge (at x 736 to 739), and it is not writing
pub(crate) const WRITING_RIGHT: u32 = crate::device::VIRTUAL_WIDTH - 36;

/// Ink this far apart, up and down, is the same line of writing
pub(crate) const LINE_GAP: u32 = 14;
/// Fewer inked pixels than this in a row of the page is specks, not writing
pub(crate) const MIN_INK_PER_ROW: u32 = 2;

pub(crate) const ANSWER_FONT_SIZE: u32 = 28;
pub(crate) const CORRECTION_FONT_SIZE: u32 = 24;
const SMALLEST_FONT_SIZE: u32 = 18;

/// How big ghostwriter writes, in percent of the sizes above (the text_size setting)
static TEXT_SCALE_PERCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

/// Write bigger or smaller: `text_size` is small, medium, large, or a percentage.
pub fn set_text_size(text_size: &str) {
    TEXT_SCALE_PERCENT.store(text_scale_percent(text_size), std::sync::atomic::Ordering::Relaxed);
}

/// The percentage a text_size setting stands for, kept between 50 and 200
pub fn text_scale_percent(text_size: &str) -> u32 {
    match text_size.trim().to_ascii_lowercase().as_str() {
        "small" => 80,
        "large" => 125,
        "medium" | "" => 100,
        other => other.trim_end_matches('%').parse::<u32>().unwrap_or(100).clamp(50, 200),
    }
}

/// A font size at the text size set, in the font written in: one font's letters come out
/// smaller than another's at the same size, so each is scaled to look the same size
pub(crate) fn scaled(size: u32) -> u32 {
    let percent = TEXT_SCALE_PERCENT.load(std::sync::atomic::Ordering::Relaxed) * crate::util::writing_font_size_percent() / 100;
    scaled_by(size, percent)
}

fn scaled_by(size: u32, percent: u32) -> u32 {
    (size * percent).div_ceil(100).max(10)
}
const LINE_SPACING: f32 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteKind {
    Answer,
    Correction,
}

impl NoteKind {
    pub fn from_name(name: &str) -> NoteKind {
        if name.eq_ignore_ascii_case("correction") {
            NoteKind::Correction
        } else {
            NoteKind::Answer
        }
    }
}

/// A line of writing on the page: the box around its ink
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WrittenLine {
    pub top: u32,
    pub bottom: u32,
    pub left: u32,
    pub right: u32,
}

impl WrittenLine {
    pub fn middle(&self) -> u32 {
        (self.top + self.bottom) / 2
    }
}

/// The lines of writing on the page, top to bottom. `inked(x, y)` says whether there is
/// ink at a point of the 768x1024 page.
pub fn find_lines(inked: impl Fn(u32, u32) -> bool) -> Vec<WrittenLine> {
    let mut lines: Vec<WrittenLine> = Vec::new();
    let bottom = VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN;
    let right = WRITING_RIGHT;

    for y in PAGE_TOP..bottom {
        let inked_xs: Vec<u32> = (PAGE_LEFT..right).filter(|&x| inked(x, y)).collect();
        if (inked_xs.len() as u32) < MIN_INK_PER_ROW {
            continue;
        }
        let (row_left, row_right) = (inked_xs[0], inked_xs[inked_xs.len() - 1]);
        match lines.last_mut() {
            Some(line) if y <= line.bottom + LINE_GAP => {
                line.bottom = y;
                line.left = line.left.min(row_left);
                line.right = line.right.max(row_right);
            }
            _ => lines.push(WrittenLine {
                top: y,
                bottom: y,
                left: row_left,
                right: row_right,
            }),
        }
    }
    // A line only a few pixels tall is a stray mark or the dots of an i
    lines.retain(|line| line.bottom - line.top >= 4);
    lines
}

/// Where and how big to write a note: lines of text, each with the position of its baseline
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedNote {
    pub font_size: u32,
    pub lines: Vec<(u32, u32, String)>,
    /// Empty page kept under the last line, as part of the note: where the writer answers the
    /// last of a list of exercises
    pub room_below: u32,
}

impl PlacedNote {
    /// How far down the page the note reaches
    pub fn bottom(&self) -> u32 {
        self.lines.iter().map(|(_, baseline, _)| baseline + self.font_size / 3).max().unwrap_or(0) + self.room_below
    }

    /// The note as an SVG of the whole page
    pub fn svg(&self) -> String {
        let font = writing_font();
        let weight = crate::util::writing_font_weight();
        let texts: String = self
            .lines
            .iter()
            .map(|(x, y, text)| {
                format!(
                    r#"<text x="{x}" y="{y}" font-family="{font}" font-weight="{weight}" font-size="{}" fill="black">{}</text>"#,
                    self.font_size,
                    escape_xml(text)
                )
            })
            .collect();
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}">{texts}</svg>"#)
    }
}

/// Place `text` on a page with these lines of writing. `near_y` is how far down the page
/// the writing the note is about is, as the model saw it, if it said.
pub fn place_note(kind: NoteKind, text: &str, near_y: Option<u32>, lines: &[WrittenLine]) -> PlacedNote {
    place_note_above(kind, text, near_y, lines, VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN)
}

/// How many pixels more than the screen has, below the writing, the note needs, even made
/// as small as it may be; 0 if it fits.
pub fn note_shortfall(kind: NoteKind, text: &str, near_y: Option<u32>, lines: &[WrittenLine]) -> u32 {
    place_note(kind, text, near_y, lines).bottom().saturating_sub(VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN)
}

/// How many pixels more than the screen has, below the writing, the note needs at its full
/// size; 0 if it fits.
pub fn note_shortfall_at_full_size(kind: NoteKind, text: &str, near_y: Option<u32>, lines: &[WrittenLine]) -> u32 {
    place_note_above(kind, text, near_y, lines, u32::MAX / 2).bottom().saturating_sub(VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN)
}

/// Place a note as `place_note` does, on a page whose bottom is at `page_bottom`.
fn place_note_above(kind: NoteKind, text: &str, near_y: Option<u32>, lines: &[WrittenLine], page_bottom: u32) -> PlacedNote {
    let page_right = VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN;

    // The line meant: the one nearest where the model looked, or else the newest (lowest)
    let meant = match near_y {
        Some(y) => lines.iter().min_by_key(|line| line.middle().abs_diff(y)),
        None => lines.last(),
    };

    if kind == NoteKind::Correction {
        if let Some(line) = meant {
            // Beside the line, in the margin to its right, if a correction fits there
            let x = line.right + 16;
            let width = page_right.saturating_sub(x);
            for font_size in (scaled(SMALLEST_FONT_SIZE)..=scaled(CORRECTION_FONT_SIZE)).rev().step_by(2) {
                let wrapped = wrap(text, width, font_size);
                if wrapped.len() <= 2 && fits(&wrapped, width, font_size) {
                    let line_height = (font_size as f32 * LINE_SPACING) as u32;
                    // Level with the line: its last text line sits on the line's baseline
                    let first_baseline = line.bottom.saturating_sub(line_height * (wrapped.len() as u32 - 1)).max(PAGE_TOP + font_size);
                    return placed(font_size, x, first_baseline, line_height, wrapped);
                }
            }
            // No room beside it: just under it, as small as allowed
            return below(line.bottom, line.left, text, scaled(SMALLEST_FONT_SIZE), page_right, page_bottom);
        }
    }

    // An answer goes under the newest writing, lined up with where the writing it answers starts
    let left = meant.map_or(PAGE_LEFT + 40, |line| line.left);
    let lowest = lines.last().map_or(PAGE_TOP + 40, |line| line.bottom);
    below(lowest, left, text, scaled(ANSWER_FONT_SIZE), page_right, page_bottom)
}

/// Room left empty under each exercise for the writer's answer: a line of handwriting, with
/// enough space above and below it to be told apart from the exercises around it
pub const ANSWER_SPACE: u32 = 96;
/// As little as that room is made, when the exercises would not otherwise fit on the screen
const LEAST_ANSWER_SPACE: u32 = 64;

/// Exercises (one per line of `text`: sentences to translate, questions, sums) written under the
/// writing as an answer is, each with an empty line under it for the writer to answer in
pub fn place_exercises(text: &str, near_y: Option<u32>, lines: &[WrittenLine]) -> PlacedNote {
    place_exercises_above(text, near_y, lines, VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN)
}

/// How many pixels more than the screen has, below the writing, the exercises and the room to
/// answer them need at full size; 0 if they fit.
pub fn exercises_shortfall_at_full_size(text: &str, near_y: Option<u32>, lines: &[WrittenLine]) -> u32 {
    place_exercises_above(text, near_y, lines, u32::MAX / 2).bottom().saturating_sub(VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN)
}

fn place_exercises_above(text: &str, near_y: Option<u32>, lines: &[WrittenLine], page_bottom: u32) -> PlacedNote {
    let meant = match near_y {
        Some(y) => lines.iter().min_by_key(|line| line.middle().abs_diff(y)),
        None => lines.last(),
    };
    let left = meant.map_or(PAGE_LEFT + 40, |line| line.left).clamp(PAGE_LEFT, (VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN).saturating_sub(200));
    let lowest = lines.last().map_or(PAGE_TOP + 40, |line| line.bottom);
    let page_right = VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN;
    let width = page_right - left;
    // Smaller writing first, then less room between, until it fits
    let sizes = (scaled(SMALLEST_FONT_SIZE)..=scaled(ANSWER_FONT_SIZE)).rev().step_by(2).map(|size| (size, ANSWER_SPACE));
    let spaces = (LEAST_ANSWER_SPACE..ANSWER_SPACE).rev().step_by(8).map(|space| (scaled(SMALLEST_FONT_SIZE), space));
    let mut last = None;
    for (font_size, space) in sizes.chain(spaces) {
        let line_height = (font_size as f32 * LINE_SPACING) as u32;
        let mut baseline = lowest + line_height + font_size / 3;
        let mut placed = Vec::new();
        for exercise in text.lines().map(str::trim).filter(|exercise| !exercise.is_empty()) {
            for line in wrap(exercise, width, font_size) {
                placed.push((left, baseline, line));
                baseline += line_height;
            }
            baseline += space;
        }
        let note = PlacedNote { font_size, lines: placed, room_below: space };
        if note.bottom() <= page_bottom {
            return note;
        }
        last = Some(note);
    }
    last.unwrap_or_else(|| PlacedNote { font_size: scaled(ANSWER_FONT_SIZE), lines: Vec::new(), room_below: 0 })
}

/// The note written under `top`, starting at `left`, made smaller if it would run off the page.
pub(crate) fn below(top: u32, left: u32, text: &str, font_size: u32, page_right: u32, page_bottom: u32) -> PlacedNote {
    let left = left.clamp(PAGE_LEFT, page_right.saturating_sub(200));
    let width = page_right - left;
    let mut font_size = font_size;
    loop {
        let line_height = (font_size as f32 * LINE_SPACING) as u32;
        let wrapped = wrap(text, width, font_size);
        let first_baseline = top + line_height + font_size / 3;
        let last_baseline = first_baseline + line_height * (wrapped.len() as u32).saturating_sub(1);
        if last_baseline <= page_bottom || font_size <= scaled(SMALLEST_FONT_SIZE) {
            return placed(font_size, left, first_baseline, line_height, wrapped);
        }
        font_size -= 2;
    }
}

const TABLE_FONT_SIZE: u32 = 24;
const SMALLEST_TABLE_FONT_SIZE: u32 = 14;
/// Room between a cell's text and its lines, as a share of the font size
const CELL_PADDING: f32 = 0.45;
/// A row is this many times as tall as the font
const ROW_HEIGHT: f32 = 1.55;

/// A table, with an optional title above it, placed on the page
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedTable {
    pub font_size: u32,
    /// Text to write: x, baseline and words
    pub texts: Vec<(u32, u32, String)>,
    /// Lines to draw: from (x, y) to (x, y)
    pub rules: Vec<(u32, u32, u32, u32)>,
}

impl PlacedTable {
    /// How far down the page the table reaches
    pub fn bottom(&self) -> u32 {
        self.rules.iter().map(|&(_, y1, _, y2)| y1.max(y2)).max().unwrap_or(0)
    }

    /// The table as an SVG of the whole page, in handwriting with ruled lines
    pub fn svg(&self) -> String {
        let font = writing_font();
        let weight = crate::util::writing_font_weight();
        let texts: String = self
            .texts
            .iter()
            .map(|(x, y, text)| {
                format!(
                    r#"<text x="{x}" y="{y}" font-family="{font}" font-weight="{weight}" font-size="{}" fill="black">{}</text>"#,
                    self.font_size,
                    escape_xml(text)
                )
            })
            .collect();
        let rules: String = self
            .rules
            .iter()
            .map(|(x1, y1, x2, y2)| format!(r#"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" fill="none" stroke="black" stroke-width="2"/>"#))
            .collect();
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}">{texts}{rules}</svg>"#)
    }
}

/// A table to write: an optional title, its column headings, and its rows of cells
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Table {
    pub title: Option<String>,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    pub fn new(title: Option<&str>, headers: &[String], rows: &[Vec<String>]) -> Table {
        Table {
            title: title.map(str::trim).filter(|title| !title.is_empty()).map(str::to_string),
            headers: headers.to_vec(),
            rows: rows.to_vec(),
        }
    }

    /// The headings (if any) and rows, every one with a cell for each column
    fn grid(&self) -> Vec<Vec<String>> {
        let columns = self.headers.len().max(self.rows.iter().map(Vec::len).max().unwrap_or(0)).max(1);
        let cell = |row: &[String], column: usize| row.get(column).map(|text| text.trim().to_string()).unwrap_or_default();
        let mut grid: Vec<Vec<String>> = Vec::new();
        if !self.headers.is_empty() {
            grid.push((0..columns).map(|column| cell(&self.headers, column)).collect());
        }
        grid.extend(self.rows.iter().map(|row| (0..columns).map(|column| cell(row, column)).collect()));
        grid
    }

    /// Its columns' widths, and its height with its title, at this font size
    fn measure(&self, grid: &[Vec<String>], font_size: u32) -> (Vec<u32>, u32) {
        let padding = (font_size as f32 * CELL_PADDING).ceil() as u32;
        let row_height = (font_size as f32 * ROW_HEIGHT) as u32;
        let columns = grid.first().map_or(1, Vec::len);
        let widths = (0..columns)
            .map(|column| grid.iter().map(|row| text_width(&row[column], font_size)).max().unwrap_or(0).max(font_size) + 2 * padding)
            .collect();
        let title_height = if self.title.is_some() { row_height } else { 0 };
        (widths, title_height + row_height * grid.len() as u32)
    }

    /// Add its words and lines, at this font size, with its top left corner (title included) here
    fn draw(&self, grid: &[Vec<String>], widths: &[u32], font_size: u32, (left, top): (u32, u32), placed: &mut PlacedTable) {
        let padding = (font_size as f32 * CELL_PADDING).ceil() as u32;
        let row_height = (font_size as f32 * ROW_HEIGHT) as u32;
        let title_height = if self.title.is_some() { row_height } else { 0 };
        if let Some(title) = &self.title {
            placed.texts.push((left, top + font_size, title.clone()));
        }
        let table_top = top + title_height;
        let table_bottom = table_top + row_height * grid.len() as u32;
        for (r, row) in grid.iter().enumerate() {
            let baseline = table_top + row_height * r as u32 + (row_height + font_size * 2 / 3) / 2;
            let mut x = left;
            for (column, text) in row.iter().enumerate() {
                if !text.is_empty() {
                    placed.texts.push((x + padding, baseline, text.clone()));
                }
                x += widths[column];
            }
        }

        let right = left + widths.iter().sum::<u32>();
        placed.rules.push((left, table_top, right, table_top));
        placed.rules.push((left, table_bottom, right, table_bottom));
        if !self.headers.is_empty() && grid.len() > 1 {
            placed.rules.push((left, table_top + row_height, right, table_top + row_height));
        }
        let mut x = left;
        placed.rules.push((x, table_top, x, table_bottom));
        for column_width in widths {
            x += column_width;
            placed.rules.push((x, table_top, x, table_bottom));
        }
    }
}

/// Place a table under the newest writing, lined up with the writing that asked for it.
/// Every row is given as many cells as there are headers; columns are as wide as their
/// widest cell, and the whole is made smaller until it fits the page.
pub fn place_table(title: Option<&str>, headers: &[String], rows: &[Vec<String>], near_y: Option<u32>, lines: &[WrittenLine]) -> PlacedTable {
    place_tables(&[Table::new(title, headers, rows)], near_y, lines)
}

/// How many pixels more than the screen has, below the writing, the table needs, even made
/// as small as it may be; 0 if it fits.
pub fn table_shortfall(title: Option<&str>, headers: &[String], rows: &[Vec<String>], near_y: Option<u32>, lines: &[WrittenLine]) -> u32 {
    tables_shortfall(&[Table::new(title, headers, rows)], near_y, lines)
}

/// Place tables under the newest writing, lined up with the writing that asked for them:
/// side by side while they fit across the page, in rows one under another, all made smaller
/// together until they fit the page.
pub fn place_tables(tables: &[Table], near_y: Option<u32>, lines: &[WrittenLine]) -> PlacedTable {
    place_tables_above(tables, near_y, lines, VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN)
}

/// How many pixels more than the screen has, below the writing, the tables need, even made
/// as small as they may be; 0 if they fit.
pub fn tables_shortfall(tables: &[Table], near_y: Option<u32>, lines: &[WrittenLine]) -> u32 {
    place_tables(tables, near_y, lines).bottom().saturating_sub(VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN)
}

/// How many pixels more than the screen has, below the writing, the tables need at their
/// full size; 0 if they fit.
pub fn tables_shortfall_at_full_size(tables: &[Table], near_y: Option<u32>, lines: &[WrittenLine]) -> u32 {
    place_tables_above(tables, near_y, lines, u32::MAX / 2).bottom().saturating_sub(VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN)
}

/// Place tables as `place_tables` does, on a page whose bottom is at `page_bottom`.
fn place_tables_above(tables: &[Table], near_y: Option<u32>, lines: &[WrittenLine], page_bottom: u32) -> PlacedTable {
    let page_right = VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN;
    let grids: Vec<Vec<Vec<String>>> = tables.iter().map(Table::grid).collect();

    let meant = match near_y {
        Some(y) => lines.iter().min_by_key(|line| line.middle().abs_diff(y)),
        None => lines.last(),
    };
    let lowest = lines.last().map_or(PAGE_TOP + 20, |line| line.bottom);
    let start = meant.map_or(PAGE_LEFT + 40, |line| line.left).clamp(PAGE_LEFT, page_right.saturating_sub(200));

    let mut font_size = scaled(TABLE_FONT_SIZE);
    loop {
        let measured: Vec<(Vec<u32>, u32)> = tables.iter().zip(&grids).map(|(table, grid)| table.measure(grid, font_size)).collect();
        // How much room across each takes: its columns, or its title if that is wider
        let room: Vec<u32> = tables
            .iter()
            .zip(&measured)
            .map(|(table, (widths, _))| widths.iter().sum::<u32>().max(table.title.as_deref().map_or(0, |title| text_width(title, font_size))))
            .collect();
        let widest = room.iter().copied().max().unwrap_or(0);
        // Too wide where the writing starts: start further left
        let left = if start + widest > page_right { PAGE_LEFT.max(page_right.saturating_sub(widest)) } else { start };
        let gap = font_size * 2;

        // Side by side while they fit across, then on under the row before
        let mut spots = Vec::new();
        let (mut x, mut row_top, mut row_height) = (left, lowest + font_size, 0);
        for ((_, height), &width) in measured.iter().zip(&room) {
            if x > left && x + width > page_right {
                (x, row_top, row_height) = (left, row_top + row_height + font_size, 0);
            }
            spots.push((x, row_top));
            x += width + gap;
            row_height = row_height.max(*height);
        }
        let bottom = row_top + row_height;

        let fits = left + widest <= page_right && bottom <= page_bottom;
        if !fits && font_size > scaled(SMALLEST_TABLE_FONT_SIZE) {
            font_size -= 2;
            continue;
        }

        let mut placed = PlacedTable { font_size, texts: Vec::new(), rules: Vec::new() };
        for (((table, grid), (widths, _)), spot) in tables.iter().zip(&grids).zip(&measured).zip(spots) {
            table.draw(grid, widths, font_size, spot, &mut placed);
        }
        return placed;
    }
}

fn placed(font_size: u32, x: u32, first_baseline: u32, line_height: u32, wrapped: Vec<String>) -> PlacedNote {
    PlacedNote {
        font_size,
        lines: wrapped
            .into_iter()
            .enumerate()
            .map(|(i, text)| (x, first_baseline + line_height * i as u32, text))
            .collect(),
        room_below: 0,
    }
}

pub(crate) fn text_width(text: &str, font_size: u32) -> u32 {
    (text.chars().count() as f32 * font_size as f32 * writing_font_width()).ceil() as u32
}

fn fits(wrapped: &[String], width: u32, font_size: u32) -> bool {
    wrapped.iter().all(|line| text_width(line, font_size) <= width)
}

/// Break `text` into lines no wider than `width`, at spaces where it can be, keeping the writer's line breaks.
pub fn wrap(text: &str, width: u32, font_size: u32) -> Vec<String> {
    let max_chars = ((width as f32 / (font_size as f32 * writing_font_width())) as usize).max(1);
    let mut lines = Vec::new();
    for paragraph in text.lines().map(str::trim).filter(|paragraph| !paragraph.is_empty()) {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > max_chars {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// The rows of the page, top and bottom, where something changed between two screenshots;
/// `changed(x, y)` says whether a point differs. A row needs a few changed points to count,
/// so that a blinking cursor alone does not.
pub fn changed_rows(changed: impl Fn(u32, u32) -> bool) -> Option<(u32, u32)> {
    let rows: Vec<u32> = (PAGE_TOP..VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN)
        .filter(|&y| (PAGE_LEFT..WRITING_RIGHT).filter(|&x| changed(x, y)).take(3).count() >= 3)
        .collect();
    Some((*rows.first()?, *rows.last()?))
}

/// Where typed text should sit to be just below all the writing on the page, if anywhere
pub fn below_the_writing(lines: &[WrittenLine]) -> Option<u32> {
    lines.last().map(|line| line.bottom + 36)
}

/// How many new lines put text whose bottom is at `typed_bottom` at or below `target`,
/// when each new line moves it down by `line_height`.
pub fn new_lines_to_reach(typed_bottom: u32, line_height: u32, target: u32) -> u32 {
    if typed_bottom >= target || line_height == 0 {
        return 0;
    }
    (target - typed_bottom).div_ceil(line_height).min(60)
}

/// The text with any line breaks written out as \n (a backslash and an n) made real ones
pub fn with_line_breaks(text: &str) -> String {
    text.replace("\\r\\n", "\n").replace("\\n", "\n")
}

/// Text as it goes in the SVG: escaped, and with the crosses the handwriting font has no
/// shape for (nor any other font on the tablet) written as an x
pub fn escape_xml(text: &str) -> String {
    text.replace(['✗', '✘', '❌'], "x").replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// How much empty page to leave under the lowest writing after marking, for the writer to
/// write their next answers in: about six lines of handwriting
pub const ROOM_TO_WRITE: u32 = 280;

/// How far to scroll the page up so that there is `room` px of empty page under the lowest
/// writing on the screen; 0 if there is that much already. A page with no writing has room.
pub fn scroll_for_room(lines: &[WrittenLine], room: u32) -> u32 {
    let Some(lowest) = lines.iter().map(|line| line.bottom).max() else { return 0 };
    let free = (VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN).saturating_sub(lowest);
    room.saturating_sub(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page with a line of writing in each of these boxes (left, top, right, bottom)
    fn page(boxes: &[(u32, u32, u32, u32)]) -> impl Fn(u32, u32) -> bool + '_ {
        move |x, y| boxes.iter().any(|&(left, top, right, bottom)| x >= left && x <= right && y >= top && y <= bottom)
    }

    const THREE_LINES: [(u32, u32, u32, u32); 3] = [(100, 100, 400, 130), (100, 170, 350, 200), (100, 240, 300, 270)];

    #[test]
    fn scrolls_for_room_only_when_the_writing_is_low() {
        let line = |top, bottom| WrittenLine { top, bottom, left: 100, right: 400 };
        let bottom = VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN;
        // Writing well up the page: plenty free under it
        let high = bottom - ROOM_TO_WRITE - 50;
        assert_eq!(scroll_for_room(&[line(60, 90), line(high - 30, high)], ROOM_TO_WRITE), 0);
        // Writing ends 100 px above the bottom margin: 180 short
        let low = bottom - 100;
        assert_eq!(scroll_for_room(&[line(60, 90), line(low - 30, low)], ROOM_TO_WRITE), ROOM_TO_WRITE - 100);
        // The lowest line counts, whatever order the lines come in
        assert_eq!(scroll_for_room(&[line(low - 30, low), line(60, 90)], 100), 0);
        // No writing: nothing to scroll for
        assert_eq!(scroll_for_room(&[], ROOM_TO_WRITE), 0);
    }

    #[test]
    fn finds_each_line_of_writing() {
        let lines = find_lines(page(&THREE_LINES));

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1], WrittenLine { top: 170, bottom: 200, left: 100, right: 350 });
    }

    #[test]
    fn ignores_the_toolbar_and_specks() {
        let lines = find_lines(page(&[(10, 100, 50, 900), (300, 500, 301, 501)]));

        assert!(lines.is_empty());
    }

    #[test]
    fn an_answer_goes_under_the_newest_writing_lined_up_with_it() {
        let lines = find_lines(page(&THREE_LINES));

        let note = place_note(NoteKind::Answer, "Friend", Some(255), &lines);

        let (x, y, text) = &note.lines[0];
        assert_eq!((*x, text.as_str()), (100, "Friend"));
        assert!(*y > 270 && *y < 330, "baseline {y} should be just under the last line");
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn a_correction_goes_beside_the_line_nearest_where_the_model_looked() {
        let lines = find_lines(page(&THREE_LINES));

        // The model said 165, but the line is at 170-200
        let note = place_note(NoteKind::Correction, "-> 12, not 14", Some(165), &lines);

        let (x, y, _) = &note.lines[0];
        assert!(*x > 350 && *x < 400, "x {x} should be just right of the line");
        assert_eq!(*y, 200, "level with the line's baseline");
    }

    #[test]
    fn a_correction_with_no_room_beside_its_line_goes_under_it() {
        let lines = find_lines(page(&[(100, 300, 730, 330)]));

        let note = place_note(NoteKind::Correction, "-> because", Some(310), &lines);

        let (x, y, _) = &note.lines[0];
        assert_eq!(*x, 100);
        assert!(*y > 330);
    }

    #[test]
    fn long_answers_are_wrapped_to_the_page() {
        let lines = find_lines(page(&THREE_LINES));
        let answer = "Amicus means friend. It is a second declension masculine noun, like dominus, and gives us the English word amicable.";

        let note = place_note(NoteKind::Answer, answer, None, &lines);

        assert!(note.lines.len() > 1);
        for (x, _, text) in &note.lines {
            assert!(x + text_width(text, note.font_size) <= VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN, "{text} runs off the page");
        }
    }

    #[test]
    fn an_answer_on_a_full_page_is_made_smaller() {
        let lines = find_lines(page(&[(100, 100, 400, 960)]));

        let note = place_note(NoteKind::Answer, "one two three four five six seven eight nine ten", None, &lines);

        assert!(note.font_size < ANSWER_FONT_SIZE);
    }

    fn strings(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|cell| cell.to_string()).collect()
    }

    #[test]
    fn a_table_goes_under_the_writing_with_its_rows_and_columns_ruled() {
        let lines = find_lines(page(&THREE_LINES));
        let headers = strings(&["Latin", "English"]);
        let rows = vec![strings(&["natura", "nature"]), strings(&["anima", "soul"]), strings(&["silva", "forest"])];

        let table = place_table(Some("Nature and the soul"), &headers, &rows, Some(255), &lines);

        // Title, then two cells in each of four rows
        assert_eq!(table.texts.len(), 1 + 2 * 4);
        assert_eq!(table.texts[0].2, "Nature and the soul");
        assert!(table.texts.iter().all(|(x, y, _)| *x >= 100 && *y > 270), "all under the writing, lined up with it");
        // Top, bottom, under the headers, and three column lines
        assert_eq!(table.rules.len(), 6);
        let latin = table.texts.iter().find(|(_, _, text)| text == "natura").unwrap();
        let english = table.texts.iter().find(|(_, _, text)| text == "nature").unwrap();
        assert_eq!(latin.1, english.1, "a row's cells share a baseline");
        assert!(english.0 > latin.0 + text_width("natura", table.font_size));
        assert!(crate::util::parse_svg(&table.svg()).is_ok());
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn a_wide_or_long_table_is_made_smaller_to_fit() {
        let lines = find_lines(page(&[(100, 100, 400, 600)]));
        let headers = strings(&["Case", "Singular", "Plural"]);
        let rows: Vec<Vec<String>> = (0..12).map(|i| strings(&[&format!("case {i}"), "dominus domini domino", "domini dominorum dominis"])).collect();

        let table = place_table(None, &headers, &rows, None, &lines);

        assert!(table.font_size < TABLE_FONT_SIZE);
        for &(x1, y1, x2, y2) in &table.rules {
            assert!(x1.max(x2) <= VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN && y1.max(y2) <= VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN);
        }
    }

    #[test]
    fn short_rows_get_empty_cells() {
        let headers = strings(&["a", "b", "c"]);
        let rows = vec![strings(&["1"])];

        let table = place_table(None, &headers, &rows, None, &[]);

        assert_eq!(table.texts.len(), 3 + 1);
        assert_eq!(table.rules.len(), 3 + 4);
    }

    #[test]
    fn a_note_or_table_that_fits_is_short_of_nothing() {
        let lines = find_lines(page(&THREE_LINES));
        assert_eq!(note_shortfall(NoteKind::Answer, "Friend", None, &lines), 0);
        assert_eq!(table_shortfall(None, &strings(&["a", "b"]), &[strings(&["1", "2"])], None, &lines), 0);
    }

    #[test]
    fn a_note_or_table_under_writing_near_the_bottom_is_short_of_room() {
        let lines = find_lines(page(&[(100, 100, 400, 900)]));
        let answer = (1..=8).map(|i| format!("{i}. Puella in horto ambulat.")).collect::<Vec<_>>().join("\n");

        let short = note_shortfall(NoteKind::Answer, &answer, None, &lines);
        assert!(short > 40, "short by {short}");
        // Placed on the screen as it is, it is made as small as it may be
        assert!(place_note(NoteKind::Answer, &answer, None, &lines).font_size < ANSWER_FONT_SIZE);

        let rows: Vec<Vec<String>> = (0..6).map(|i| strings(&[&format!("word {i}"), "meaning"])).collect();
        assert!(table_shortfall(Some("Vocab"), &strings(&["Latin", "English"]), &rows, None, &lines) > 40);
    }

    fn conjugation(title: &str, forms: [&str; 6]) -> Table {
        let row = |person: &str, singular: &str, plural: &str| strings(&[person, singular, plural]);
        Table::new(
            Some(title),
            &strings(&["Person", "Singular", "Plural"]),
            &[row("1st", forms[0], forms[3]), row("2nd", forms[1], forms[4]), row("3rd", forms[2], forms[5])],
        )
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn several_tables_go_side_by_side_and_fit_under_the_writing() {
        // Writing down to the middle of the screen, as when four tenses of agere were asked for
        let lines = find_lines(page(&[(100, 100, 600, 420)]));
        let tables = [
            conjugation("Present", ["ago", "agis", "agit", "agimus", "agitis", "agunt"]),
            conjugation("Imperfect", ["agebam", "agebas", "agebat", "agebamus", "agebatis", "agebant"]),
            conjugation("Future", ["agam", "ages", "aget", "agemus", "agetis", "agent"]),
            conjugation("Perfect", ["egi", "egisti", "egit", "egimus", "egistis", "egerunt"]),
        ];

        assert_eq!(tables_shortfall(&tables, None, &lines), 0);
        let placed = place_tables(&tables, None, &lines);
        assert!(placed.bottom() <= VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN);
        assert!(placed.rules.iter().all(|&(x1, _, x2, _)| x1.max(x2) <= VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN));
        let at = |text: &str| placed.texts.iter().find(|(_, _, t)| t == text).map(|&(x, y, _)| (x, y)).unwrap();
        // Side by side, not all in one column: some of the tables start further across than others
        let mut columns: Vec<u32> = ["Present", "Imperfect", "Future", "Perfect"].iter().map(|title| at(title).0).collect();
        columns.dedup();
        columns.sort();
        columns.dedup();
        assert!(columns.len() > 1, "all four tables in one column");
        // All four written
        for word in ["agunt", "agebant", "agent", "egerunt"] {
            at(word);
        }
        assert!(crate::util::parse_svg(&placed.svg()).is_ok());
    }

    #[test]
    fn a_table_with_a_long_title_leaves_room_for_it_beside() {
        let narrow = Table::new(Some("Thora Ironheart: Dwarf Cleric 1"), &strings(&["Ability", "Score"]), &[strings(&["STR", "13"])]);
        let beside = Table::new(Some("Details"), &[], &[strings(&["HP", "10"])]);
        let placed = place_tables(&[narrow, beside], None, &[]);
        let at = |text: &str| placed.texts.iter().find(|(_, _, t)| t == text).map(|&(x, y, _)| (x, y)).unwrap();
        let (title_x, title_y) = at("Thora Ironheart: Dwarf Cleric 1");
        let (details_x, details_y) = at("Details");
        assert!(details_y != title_y || details_x >= title_x + text_width("Thora Ironheart: Dwarf Cleric 1", placed.font_size), "the titles overlap");
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn eight_sentences_under_writing_low_on_the_screen_fit_made_smaller() {
        // As on the page where "make them 8 please" ended about 790 px down
        let lines = find_lines(page(&[(100, 100, 600, 790)]));
        let answer = "Here are eight sentences to translate:\n1. Agis bene.\n2. Quid agis?\n3. Nos bonam epistulam agimus.\n4. Tu male agis cum amico.\n5. Puella in horto agit.\n6. Agebam cum fratre meo.\n7. Agemus cras in schola.\n8. Vos quid agitis?";

        assert_eq!(note_shortfall(NoteKind::Answer, answer, None, &lines), 0);
        // At its full size it does not: there is a choice to scroll or turn the page instead
        assert!(note_shortfall_at_full_size(NoteKind::Answer, answer, None, &lines) > 0);
        let note = place_note(NoteKind::Answer, answer, None, &lines);
        assert_eq!(note.lines.len(), 9);
        assert!(note.bottom() <= VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN);
    }

    #[test]
    fn the_scroll_bar_is_not_writing() {
        // Writing down to 300, and the scroll bar down the right edge, as after scrolling
        let writing = page(&[(100, 100, 400, 300)]);
        let lines = find_lines(|x, y| writing(x, y) || ((736..=739).contains(&x) && (120..=906).contains(&y)));
        assert_eq!(lines.last().map(|line| line.bottom), Some(300));
        // So an answer goes just under the writing, not at the bottom of the screen
        assert!(place_note(NoteKind::Answer, "Friend", None, &lines).lines[0].1 < 360);
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn line_breaks_written_out_become_lines() {
        let text = with_line_breaks("1. Puella rosam amat.\\n2. Equus currit.");
        assert_eq!(text, "1. Puella rosam amat.\n2. Equus currit.");

        let note = place_note(NoteKind::Answer, &text, None, &[]);
        assert_eq!(note.lines.iter().map(|(_, _, line)| line.as_str()).collect::<Vec<_>>(), vec!["1. Puella rosam amat.", "2. Equus currit."]);
    }

    #[test]
    fn text_sizes_scale_the_fonts() {
        assert_eq!(text_scale_percent("small"), 80);
        assert_eq!(text_scale_percent("Large"), 125);
        assert_eq!(text_scale_percent("medium"), 100);
        assert_eq!(text_scale_percent("110%"), 110);
        assert_eq!(text_scale_percent("900"), 200);
        assert_eq!(text_scale_percent("huge"), 100);

        assert_eq!(scaled_by(ANSWER_FONT_SIZE, 100), 28);
        assert_eq!(scaled_by(ANSWER_FONT_SIZE, 125), 35);
        assert_eq!(scaled_by(SMALLEST_FONT_SIZE, 50), 10);
    }

    #[test]
    fn finds_where_typed_text_appeared() {
        // A word typed at 190-205, and a cursor, two points of one row, blinking at 600
        let changed = |x: u32, y: u32| ((190..=205).contains(&y) && (110..200).contains(&x)) || (y == 600 && (x == 300 || x == 301));

        assert_eq!(changed_rows(changed), Some((190, 205)));
        assert_eq!(changed_rows(|_, _| false), None);
    }

    #[test]
    fn counts_the_new_lines_that_move_text_below_the_writing() {
        let lines = find_lines(page(&THREE_LINES));
        let target = below_the_writing(&lines).unwrap();
        assert_eq!(target, 306);

        assert_eq!(new_lines_to_reach(205, 25, target), 5);
        assert_eq!(new_lines_to_reach(400, 25, target), 0);
        assert_eq!(new_lines_to_reach(205, 0, target), 0);
        assert_eq!(below_the_writing(&[]), None);
    }

    #[test]
    fn exercises_each_have_an_empty_line_under_them_to_answer_in() {
        let lines = find_lines(page(&[(100, 100, 400, 140)]));
        let text = "1. Puella rosam amat.\n2. Nautae in insula habitant.\n3. Agricola laborat.";
        let note = place_exercises(text, Some(120), &lines);

        assert_eq!(note.lines.len(), 3);
        assert!(note.lines.iter().all(|(x, _, _)| *x == 100), "lined up with the writing");
        assert!(note.lines[0].1 > 140, "under the writing");
        let line_height = (note.font_size as f32 * LINE_SPACING) as u32;
        for pair in note.lines.windows(2) {
            // An exercise, then a whole empty line of handwriting, then the next
            assert_eq!(pair[1].1 - pair[0].1, line_height + ANSWER_SPACE);
        }
        // Room to answer the last one too
        assert_eq!(note.bottom(), note.lines[2].1 + note.font_size / 3 + ANSWER_SPACE);
        assert_eq!(exercises_shortfall_at_full_size(text, Some(120), &lines), 0);
    }

    #[test]
    fn a_long_exercise_wraps_and_its_room_comes_after_all_of_it() {
        let lines = find_lines(page(&[(100, 100, 400, 140)]));
        let long = "1. Romani, postquam oppidum ceperunt, multos captivos in Italiam duxerunt et ibi vendiderunt.";
        let note = place_exercises(&format!("{long}\n2. Puer currit."), None, &lines);
        assert!(note.lines.len() >= 3, "the first exercise is wrapped");
        let line_height = (note.font_size as f32 * LINE_SPACING) as u32;
        let wrapped = note.lines.len() - 1;
        for i in 1..wrapped {
            assert_eq!(note.lines[i].1 - note.lines[i - 1].1, line_height, "its lines kept together");
        }
        assert_eq!(note.lines[wrapped].1 - note.lines[wrapped - 1].1, line_height + ANSWER_SPACE);
    }

    #[test]
    fn exercises_low_on_the_screen_are_made_to_fit_or_say_how_much_more_they_need() {
        let lines = find_lines(page(&[(100, 700, 400, 740)]));
        let text = "1. a\n2. b\n3. c\n4. d\n5. e";
        assert!(exercises_shortfall_at_full_size(text, None, &lines) > 0, "the page is scrolled for them");
        let note = place_exercises(text, None, &lines);
        assert_eq!(note.lines.len(), 5);
        assert!(note.room_below >= LEAST_ANSWER_SPACE);
    }

    #[test]
    fn the_svg_is_in_handwriting_and_escaped() {
        let note = PlacedNote {
            font_size: 24,
            lines: vec![(10, 20, "a < b & c".to_string())],
            room_below: 0,
        };

        let svg = note.svg();

        assert!(svg.contains(&format!(r#"font-family="{}""#, writing_font())));
        assert!(svg.contains("a &lt; b &amp; c"));
        assert!(crate::util::parse_svg(&svg).is_ok());
    }

    // The Paper Pro Move's page, 395 x 698: what is written stays on it

    #[cfg(feature = "move")]
    fn on_the_page(note: &PlacedNote) {
        for (x, y, text) in &note.lines {
            assert!(*x >= PAGE_LEFT && x + text_width(text, note.font_size) <= VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN, "{text:?} at x {x} runs off the page");
            assert!(*y <= VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN, "{text:?} at y {y} is off the page");
        }
    }

    #[cfg(feature = "move")]
    #[test]
    fn on_the_move_an_answer_wraps_to_the_narrow_page() {
        let lines = find_lines(page(&[(80, 100, 330, 130), (80, 160, 300, 190)]));
        let answer = "The moon rose over the quiet hills, and the bears went down to the river to drink in the blue June night.";

        let note = place_note(NoteKind::Answer, answer, None, &lines);

        assert!(note.lines.len() >= 3, "{note:?}");
        assert_eq!(note.font_size, scaled(ANSWER_FONT_SIZE), "the same size as on the Paper Pro");
        assert!(note.lines[0].1 > 190, "under the writing");
        on_the_page(&note);
    }

    #[cfg(feature = "move")]
    #[test]
    fn on_the_move_an_answer_under_low_writing_is_made_smaller_or_needs_a_scroll() {
        let lines = find_lines(page(&[(80, 100, 330, 520)]));
        let answer = "Here are five sentences to translate:\n1. Agis bene.\n2. Quid agis?\n3. Nos bonam epistulam agimus.\n4. Tu male agis cum amico.\n5. Puella in horto agit.";

        assert!(note_shortfall_at_full_size(NoteKind::Answer, answer, None, &lines) > 0);
        let note = place_note(NoteKind::Answer, answer, None, &lines);
        assert!(note.bottom() <= VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN);
        on_the_page(&note);
    }

    #[cfg(feature = "move")]
    #[test]
    fn on_the_move_a_correction_goes_beside_a_short_line_or_under_a_long_one() {
        let lines = find_lines(page(&[(80, 100, 200, 130), (80, 200, 340, 230)]));

        let beside = place_note(NoteKind::Correction, "-> 12", Some(115), &lines);
        assert!(beside.lines[0].0 > 200, "{beside:?}");
        on_the_page(&beside);

        let under = place_note(NoteKind::Correction, "-> because it rained", Some(215), &lines);
        assert!(under.lines[0].1 > 230, "{under:?}");
        on_the_page(&under);
    }

    #[cfg(feature = "move")]
    #[test]
    fn on_the_move_a_table_fits_the_page() {
        let lines = find_lines(page(&[(80, 100, 300, 300)]));
        let headers = strings(&["Case", "Singular", "Plural"]);
        let rows: Vec<Vec<String>> = (0..6).map(|i| strings(&[&format!("case {i}"), "dominus", "domini"])).collect();

        let table = place_table(None, &headers, &rows, None, &lines);

        for &(x1, y1, x2, y2) in &table.rules {
            assert!(x1.max(x2) <= VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN && y1.max(y2) <= VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN, "{:?}", table.rules);
        }
    }
}
