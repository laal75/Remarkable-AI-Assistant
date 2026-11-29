//! Marking the writer's answers: a tick beside each right one, a short fix beside each wrong one.
//!
//! Exercises are written one answer per line, and the lines are close together: as blocks of
//! writing (`find_lines`) they run into one, which leaves no margin to mark them in. So the
//! page is split into rows at the thin places between lines of writing, and each mark goes
//! beside its own row.
//!
//! The model is not exact about how far down the page each answer is: often a whole line out,
//! when lines are this close. So the rows are numbered in the image it is shown, in small
//! boxes at the left edge, and it says which row by number. Without a number, the marks it
//! gives in order are fitted to the rows as a whole, as near to the heights it gave as can be.

use crate::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};
use crate::note_layout::{
    below, escape_xml, place_note, scaled, text_width, NoteKind, PlacedNote, WrittenLine, ANSWER_FONT_SIZE, CORRECTION_FONT_SIZE, LINE_GAP, MIN_INK_PER_ROW, PAGE_BOTTOM_MARGIN, PAGE_LEFT,
    PAGE_RIGHT_MARGIN, PAGE_TOP, WRITING_RIGHT,
};
use crate::util::writing_font;
use image::RgbImage;
use std::sync::Mutex;

/// Smallest size a fix is written at in the margin
const SMALLEST_MARK_FONT_SIZE: u32 = 12;
/// How far the model's heights may all be out by, either way
const MOST_SHIFT: i32 = 40;

/// The rows of writing on the page: lines of writing, split where lines close together only
/// touch (a descender reaching the line below, say). `inked(x, y)` says whether a point has ink.
///
/// Each line of writing has a dense core, where most of its letters are; between lines there
/// are only the thin strokes of descenders and loops. So in each block of writing the cores are
/// the runs of pixel rows with at least a quarter of the block's usual ink, and the rows run
/// from halfway between one core and the one before to halfway to the one after.
pub fn find_rows(inked: impl Fn(u32, u32) -> bool) -> Vec<WrittenLine> {
    let bottom = VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN;
    // Not as far as the scroll bar
    let right = WRITING_RIGHT;
    let height = bottom as usize;

    // How much ink each row of pixels has, and where it starts and ends
    let mut ink = vec![0u32; height];
    let mut extent = vec![(u32::MAX, 0u32); height];
    for y in PAGE_TOP..bottom {
        for x in PAGE_LEFT..right {
            if inked(x, y) {
                ink[y as usize] += 1;
                let (left, right) = &mut extent[y as usize];
                (*left, *right) = ((*left).min(x), (*right).max(x));
            }
        }
    }
    let smooth: Vec<f32> = (0..height)
        .map(|y| {
            let window = y.saturating_sub(1)..(y + 2).min(height);
            ink[window.clone()].iter().sum::<u32>() as f32 / window.len() as f32
        })
        .collect();

    // Blocks of writing, as find_lines finds them
    let mut blocks: Vec<(u32, u32)> = Vec::new();
    for y in PAGE_TOP..bottom {
        if ink[y as usize] < MIN_INK_PER_ROW {
            continue;
        }
        match blocks.last_mut() {
            Some(block) if y <= block.1 + LINE_GAP => block.1 = y,
            _ => blocks.push((y, y)),
        }
    }

    let mut rows = Vec::new();
    for (top, bottom) in blocks {
        if bottom - top < 4 {
            continue;
        }
        let block = &smooth[top as usize..=bottom as usize];
        let mut sorted = block.to_vec();
        sorted.sort_by(f32::total_cmp);
        let usual = sorted[(sorted.len() - 1) * 9 / 10];
        let dense = (usual * 0.25).max(8.0);

        // The cores: dense runs, joined where only a few rows apart, and not mere specks
        let mut cores: Vec<(u32, u32)> = Vec::new();
        for (offset, &amount) in block.iter().enumerate() {
            let y = top + offset as u32;
            if amount < dense {
                continue;
            }
            match cores.last_mut() {
                Some(core) if y <= core.1 + 7 => core.1 = y,
                _ => cores.push((y, y)),
            }
        }
        cores.retain(|core| core.1 - core.0 >= 3);
        if cores.is_empty() {
            cores.push((top, bottom));
        }

        let mut edges = vec![top];
        edges.extend(cores.windows(2).map(|pair| (pair[0].1 + pair[1].0) / 2));
        edges.push(bottom);
        let span = |from: u32, to: u32| {
            (from..=to)
                .filter(|&y| ink[y as usize] >= MIN_INK_PER_ROW)
                .map(|y| extent[y as usize])
                .fold((u32::MAX, 0), |(left, right), (l, r)| (left.min(l), right.max(r)))
        };
        for (pair, core) in edges.windows(2).zip(&cores) {
            let (top, bottom) = (pair[0], pair[1]);
            let (left, _) = span(top, bottom);
            // How far right the row's own letters go: from its core, as the tall letters of
            // the line below, or the tails of the line above, reach into its rows
            let (_, right) = span(core.0.saturating_sub(2).max(top), (core.1 + 2).min(bottom));
            if left <= right {
                rows.push(WrittenLine { top, bottom, left, right });
            }
        }
    }
    rows
}

/// Which row each mark goes beside: `heights` are where the model said the answers are, top
/// to bottom. The rows chosen keep that order, and are as near those heights as can be once
/// they are all shifted by the same amount (the model is often out by the same amount for all).
pub fn fit_to_rows(heights: &[u32], rows: &[WrittenLine]) -> Vec<usize> {
    let nearest = |height: u32| (0..rows.len()).min_by_key(|&row| rows[row].middle().abs_diff(height)).unwrap_or(0);
    if rows.is_empty() {
        return vec![0; heights.len()];
    }
    if heights.len() > rows.len() {
        return heights.iter().map(|&height| nearest(height)).collect();
    }

    let mut best: Option<(f32, Vec<usize>)> = None;
    for shift in (-MOST_SHIFT..=MOST_SHIFT).step_by(2) {
        let cost = |mark: usize, row: usize| (rows[row].middle() as f32 - (heights[mark] as f32 + shift as f32)).abs();
        // cheapest[m][r]: the least cost of marks 0..=m with mark m beside row r
        let (marks, count) = (heights.len(), rows.len());
        let mut cheapest = vec![vec![f32::INFINITY; count]; marks];
        let mut came_from = vec![vec![0usize; count]; marks];
        for (row, first) in cheapest[0].iter_mut().enumerate() {
            *first = cost(0, row);
        }
        for mark in 1..marks {
            let (mut best_before, mut best_row) = (f32::INFINITY, 0);
            for row in 0..count {
                if row > 0 && cheapest[mark - 1][row - 1] < best_before {
                    (best_before, best_row) = (cheapest[mark - 1][row - 1], row - 1);
                }
                cheapest[mark][row] = best_before + cost(mark, row);
                came_from[mark][row] = best_row;
            }
        }
        let (last_row, total) = cheapest[marks - 1].iter().cloned().enumerate().fold((0, f32::INFINITY), |found, (row, total)| if total < found.1 { (row, total) } else { found });
        // A small price on shifting, so that no shift wins a tie
        let total = total + shift.unsigned_abs() as f32 * 0.5;
        if total.is_finite() && best.as_ref().is_none_or(|(best_total, _)| total < *best_total) {
            let mut chosen = vec![last_row; marks];
            for mark in (1..marks).rev() {
                chosen[mark - 1] = came_from[mark][chosen[mark]];
            }
            best = Some((total, chosen));
        }
    }
    best.map(|(_, chosen)| chosen).unwrap_or_else(|| heights.iter().map(|&height| nearest(height)).collect())
}

/// One answer, marked
#[derive(Debug, Clone, PartialEq)]
pub struct AnswerMark {
    /// The answer's number or name, as the writer gave it ("3", "b")
    pub item: String,
    /// How far down the page the model saw it
    pub near_y: u32,
    pub right: bool,
    /// For a wrong answer, what it should be
    pub fix: String,
}

/// The marks, placed on the page
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlacedMarks {
    /// Words: x, baseline, font size, text
    pub texts: Vec<(u32, u32, u32, String)>,
    /// Ticks: their three points
    pub ticks: Vec<[(u32, u32); 3]>,
    /// The marks there was no room for beside their answers, written as a list under the writing
    pub left_over: Option<crate::note_layout::PlacedNote>,
}

impl PlacedMarks {
    pub fn svg(&self) -> String {
        let mut body = String::new();
        let font = writing_font();
        let weight = crate::util::writing_font_weight();
        let mut text = |x: u32, y: u32, size: u32, words: &str| {
            body.push_str(&format!(
                r#"<text x="{x}" y="{y}" font-family="{font}" font-weight="{weight}" font-size="{size}" fill="black">{}</text>"#,
                escape_xml(words)
            ))
        };
        for (x, y, size, words) in &self.texts {
            text(*x, *y, *size, words);
        }
        if let Some(note) = &self.left_over {
            for (x, y, words) in &note.lines {
                text(*x, *y, note.font_size, words);
            }
        }
        for [(x1, y1), (x2, y2), (x3, y3)] in &self.ticks {
            body.push_str(&format!(r#"<polyline points="{x1},{y1} {x2},{y2} {x3},{y3}" fill="none" stroke="black" stroke-width="3"/>"#));
        }
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}">{body}</svg>"#)
    }

    /// How far down the page the marks reach
    pub fn bottom(&self) -> u32 {
        let texts = self.texts.iter().map(|(_, y, size, _)| y + size / 3);
        let ticks = self.ticks.iter().flat_map(|tick| tick.iter().map(|&(_, y)| y));
        texts.chain(ticks).chain(self.left_over.as_ref().map(|note| note.bottom())).max().unwrap_or(0)
    }
}

/// Place the marks beside the rows of writing they mark, the rows found from the heights the
/// model gave; any there is no room for beside theirs go in a list under the writing (`lines`,
/// as find_lines finds them)
pub fn place_marks(marks: &[AnswerMark], rows: &[WrittenLine], lines: &[WrittenLine]) -> PlacedMarks {
    let beside = fit_to_rows(&marks.iter().map(|mark| mark.near_y).collect::<Vec<_>>(), rows);
    let marks: Vec<(AnswerMark, Option<WrittenLine>)> = marks.iter().cloned().zip(beside.iter().map(|&row| rows.get(row).copied())).collect();
    place_marks_beside(&marks, lines)
}

/// Place each mark beside the row given with it; a mark without a row, or without room beside
/// it, goes in a list under the writing (`lines`, as find_lines finds them)
pub fn place_marks_beside(marks: &[(AnswerMark, Option<WrittenLine>)], lines: &[WrittenLine]) -> PlacedMarks {
    let page_right = VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN;
    let mut placed = PlacedMarks::default();
    let mut left_over = Vec::new();

    for (mark, row) in marks {
        let Some(row) = row else {
            left_over.push(mark);
            continue;
        };
        let x = row.right + 14;
        let room = page_right.saturating_sub(x);
        let height = row.bottom - row.top;
        if mark.right {
            // A tick, as tall as most of the row, up to 22 pixels
            let size = (height * 2 / 3).clamp(12, 22);
            if room < size + 4 {
                left_over.push(mark);
                continue;
            }
            let middle = row.middle();
            placed.ticks.push([(x, middle), (x + size / 3, middle + size / 3), (x + size, middle - size / 2)]);
        } else {
            let fix = fix_text(&mark.fix);
            // As big as fits beside the row, from the size of a correction down
            let font_size = (scaled(SMALLEST_MARK_FONT_SIZE)..=scaled(CORRECTION_FONT_SIZE).max(scaled(SMALLEST_MARK_FONT_SIZE)))
                .rev()
                .find(|&size| text_width(&fix, size) <= room && size <= height.max(scaled(SMALLEST_MARK_FONT_SIZE)));
            let Some(font_size) = font_size else {
                left_over.push(mark);
                continue;
            };
            // On the row's baseline, about three quarters of the way down it
            let baseline = row.top + (row.bottom - row.top) * 3 / 4;
            placed.texts.push((x, baseline.max(PAGE_TOP + font_size), font_size, fix));
        }
    }

    if !left_over.is_empty() {
        let list = left_over
            .iter()
            .map(|mark| {
                let what = if mark.right { "right".to_string() } else { fix_text(&mark.fix) };
                if mark.item.trim().is_empty() { what } else { format!("{}: {}", mark.item.trim().trim_end_matches(['.', ':']), what) }
            })
            .collect::<Vec<_>>()
            .join("\n");
        placed.left_over = Some(left_over_list(&list, lines));
    }
    placed
}

/// Whether a screen pixel has ink, as the page's writing is found. A notebook's ruled lines
/// are a light grey (191 on a Paper Pro) and are not ink; pen strokes are near black.
pub fn is_ink((red, green, blue): (u8, u8, u8)) -> bool {
    red.min(green).min(blue) < 160
}

/// The rows numbered in the image the model was last shown, as they were then
static ASKED_ROWS: Mutex<Vec<WrittenLine>> = Mutex::new(Vec::new());

pub fn set_asked_rows(rows: Vec<WrittenLine>) {
    *ASKED_ROWS.lock().unwrap() = rows;
}

/// Row `number` (from 1) as the model was shown it, if there was one
pub fn asked_row(number: u32) -> Option<WrittenLine> {
    let rows = ASKED_ROWS.lock().unwrap();
    rows.get((number as usize).checked_sub(1)?).copied()
}

/// The row on the screen now that is row `number` of the image the model was shown, the page
/// since moved by `scrolled_by` pixels (None: it is no longer on the screen)
pub fn row_now(number: u32, scrolled_by: Option<i32>, rows_now: &[WrittenLine]) -> Option<WrittenLine> {
    let then = asked_row(number)?;
    let middle = then.middle() as i32 + scrolled_by?;
    rows_now.iter().copied().filter(|row| (row.middle() as i32 - middle).abs() <= 14).min_by_key(|row| (row.middle() as i32 - middle).abs())
}

/// The rows the marks go beside, now: by the row numbers the model gave (`numbers`), if they
/// go down the page one per mark, as they should. Models often give the same number for
/// several answers, though; then the first row it named is taken as right, and the rest are
/// fitted to the rows after it by the heights it gave (`heights`, as it saw the page).
pub fn rows_for_marks(numbers: &[Option<u32>], heights: &[u32], scrolled_by: Option<i32>, rows_now: &[WrittenLine]) -> Vec<Option<WrittenLine>> {
    let named: Vec<Option<WrittenLine>> = numbers.iter().map(|number| number.and_then(|number| row_now(number, scrolled_by, rows_now))).collect();
    let one_each = named.iter().all(Option::is_some) && named.windows(2).all(|pair| pair[0].map(|row| row.middle()) < pair[1].map(|row| row.middle()));
    if one_each {
        return named;
    }
    let Some(by) = scrolled_by else {
        return named;
    };
    // The heights where the page is now, moved to agree with the first row named
    let mut heights: Vec<i32> = heights.iter().map(|&height| height as i32 + by).collect();
    if let Some((first, row)) = named.iter().enumerate().find_map(|(index, row)| row.map(|row| (index, row))) {
        let shift = row.middle() as i32 - heights[first];
        heights.iter_mut().for_each(|height| *height += shift);
    }
    let heights: Vec<u32> = heights.into_iter().map(|height| height.max(0) as u32).collect();
    fit_to_rows(&heights, rows_now).into_iter().map(|row| rows_now.get(row).copied()).collect()
}

/// For the prompt: what the numbers at the left edge of the image are
pub fn rows_for_prompt(count: usize) -> String {
    if count == 0 {
        return String::new();
    }
    format!(
        "\n\nROW NUMBERS - each row of writing on the page is numbered 1 to {count}, top to bottom, in a small boxed number at the left edge of the image. The numbers are not part of the page: never answer or correct them. When a tool asks for a row, give the number of the row the writing is in."
    )
}

/// Digits 0 to 9, three pixels wide and five high, a row of three bits per line
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b001, 0b001, 0b001],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// Number the rows, 1 at the top, in small boxes at the left edge of the image (the toolbar's
/// side, left of the page), level with each row
pub fn number_rows(image: &mut RgbImage, rows: &[WrittenLine]) {
    const SCALE: u32 = 2;
    let (width, height) = image.dimensions();
    for (index, row) in rows.iter().enumerate() {
        let number = (index + 1).to_string();
        let box_width = number.len() as u32 * 4 * SCALE + 2 * SCALE + 2;
        let box_height = 5 * SCALE + 6;
        let top = row.middle().saturating_sub(box_height / 2);
        let left = 4;
        for y in top..(top + box_height).min(height) {
            for x in left..(left + box_width).min(width) {
                let edge = y == top || y == top + box_height - 1 || x == left || x == left + box_width - 1;
                image.put_pixel(x, y, if edge { image::Rgb([0, 0, 0]) } else { image::Rgb([255, 255, 255]) });
            }
        }
        for (position, digit) in number.bytes().map(|byte| (byte - b'0') as usize).enumerate() {
            let digit_left = left + 1 + SCALE + position as u32 * 4 * SCALE;
            for (line, bits) in DIGITS[digit].iter().enumerate() {
                for column in 0..3 {
                    if bits & (0b100 >> column) == 0 {
                        continue;
                    }
                    for dy in 0..SCALE {
                        for dx in 0..SCALE {
                            let (x, y) = (digit_left + column * SCALE + dx, top + 3 + line as u32 * SCALE + dy);
                            if x < width && y < height {
                                image.put_pixel(x, y, image::Rgb([0, 0, 0]));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The marks there was no room for beside their answers, as a list under the writing: in one
/// column if it fits on the screen, or else in two side by side
fn left_over_list(list: &str, lines: &[WrittenLine]) -> PlacedNote {
    let one_column = place_note(NoteKind::Answer, list, None, lines);
    let page_bottom = VIRTUAL_HEIGHT - PAGE_BOTTOM_MARGIN;
    let items: Vec<&str> = list.lines().collect();
    if one_column.bottom() <= page_bottom || items.len() < 2 {
        return one_column;
    }
    let (page_left, page_right) = (PAGE_LEFT + 10, VIRTUAL_WIDTH - PAGE_RIGHT_MARGIN);
    let middle = (page_left + page_right) / 2;
    let lowest = lines.last().map_or(PAGE_TOP, |line| line.bottom);
    let (first, second) = items.split_at(items.len().div_ceil(2));
    let left = below(lowest, page_left, &first.join("\n"), scaled(ANSWER_FONT_SIZE), middle - 10, page_bottom);
    let right = below(lowest, middle + 10, &second.join("\n"), scaled(ANSWER_FONT_SIZE), page_right, page_bottom);
    // One size for both: the smaller
    let font_size = left.font_size.min(right.font_size);
    let left = below(lowest, page_left, &first.join("\n"), font_size, middle - 10, page_bottom);
    let right = below(lowest, middle + 10, &second.join("\n"), font_size, page_right, page_bottom);
    PlacedNote { font_size, lines: left.lines.into_iter().chain(right.lines).collect(), room_below: 0 }
}

/// A wrong answer's fix as it is written: with an arrow before it
fn fix_text(fix: &str) -> String {
    let fix = fix.trim();
    if fix.starts_with("->") || fix.starts_with('→') || fix.is_empty() {
        fix.replace('→', "->")
    } else {
        format!("-> {fix}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page with lines of writing `spacing` apart from `first`, each as wide as given,
    /// with a descender from each joining it to the next
    fn exercise_page(first: u32, spacing: u32, rights: &[u32]) -> impl Fn(u32, u32) -> bool + '_ {
        move |x, y| {
            rights.iter().enumerate().any(|(i, &right)| {
                let top = first + spacing * i as u32;
                let body = y >= top && y < top + spacing * 2 / 3 && x >= 70 && x <= right && (x + y) % 3 != 0;
                // A thin stroke down into the gap below
                let descender = x == 120 && y >= top && y < top + spacing + 2;
                body || descender
            })
        }
    }

    fn row_middles(rows: &[WrittenLine]) -> Vec<u32> {
        rows.iter().map(WrittenLine::middle).collect()
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn lines_close_together_are_separate_rows() {
        let rights = [300, 420, 650, 500, 700, 380, 520, 540];
        let rows = find_rows(exercise_page(290, 28, &rights));
        assert_eq!(rows.len(), 8, "rows at {:?}", row_middles(&rows));
        for (row, &right) in rows.iter().zip(&rights) {
            assert_eq!(row.right, right);
        }
        // As blocks, they are all one
        assert_eq!(crate::note_layout::find_lines(exercise_page(290, 28, &rights)).len(), 1);
    }

    #[test]
    fn marks_given_a_little_high_still_go_beside_their_answers() {
        let rows: Vec<WrittenLine> = (0..10).map(|i| WrittenLine { top: 280 + 28 * i, bottom: 300 + 28 * i, left: 70, right: 400 }).collect();
        // Answers 1 to 8 are rows 1 to 8 (row 0 is the heading); the model said each 10 px high
        let heights: Vec<u32> = (1..=8).map(|i| rows[i].middle() - 10).collect();
        assert_eq!(fit_to_rows(&heights, &rows), (1..=8).collect::<Vec<_>>());
        // And when it is about right
        let heights: Vec<u32> = (1..=8).map(|i| rows[i].middle() + 3).collect();
        assert_eq!(fit_to_rows(&heights, &rows), (1..=8).collect::<Vec<_>>());
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn right_answers_get_ticks_and_wrong_ones_fixes_beside_them() {
        let rows = vec![
            WrittenLine { top: 300, bottom: 326, left: 70, right: 400 },
            WrittenLine { top: 328, bottom: 354, left: 70, right: 735 },
            WrittenLine { top: 356, bottom: 382, left: 70, right: 420 },
        ];
        let mark = |item: &str, near_y: u32, right: bool, fix: &str| AnswerMark { item: item.into(), near_y, right, fix: fix.into() };
        let marks = [mark("1", 313, true, ""), mark("2", 341, false, "you act well"), mark("3", 369, false, "you (pl.) are doing")];

        let placed = place_marks(&marks, &rows, &rows);

        assert_eq!(placed.ticks.len(), 1);
        assert!(placed.ticks[0][0].0 > 400);
        // Answer 3's fix beside it
        assert_eq!(placed.texts.len(), 1);
        let (x, y, _, text) = &placed.texts[0];
        assert!(*x > 420 && *y > 356 && *y <= 382 && text == "-> you (pl.) are doing", "{:?}", placed.texts[0]);
        // Answer 2 runs to the edge of the page: its fix goes in a list under the writing
        let left_over = placed.left_over.as_ref().unwrap();
        assert_eq!(left_over.lines[0].2, "2: -> you act well");
        assert!(crate::util::parse_svg(&placed.svg()).is_ok());
    }

    #[test]
    fn rows_are_numbered_in_the_image_and_found_again_by_number() {
        let rows = vec![WrittenLine { top: 100, bottom: 124, left: 70, right: 400 }, WrittenLine { top: 300, bottom: 330, left: 70, right: 500 }];
        let mut image = RgbImage::from_pixel(768, 1024, image::Rgb([255, 255, 255]));
        number_rows(&mut image, &rows);
        // A boxed number level with each row, left of the page
        assert_eq!(image.get_pixel(4, rows[0].middle()), &image::Rgb([0, 0, 0]));
        assert!((0..60).any(|x| image.get_pixel(x, rows[1].middle()) == &image::Rgb([0, 0, 0])));
        assert!((64..768).all(|x| image.get_pixel(x, rows[1].middle()) == &image::Rgb([255, 255, 255])), "the page is left alone");

        set_asked_rows(rows.clone());
        assert_eq!(row_now(2, Some(0), &rows), Some(rows[1]));
        // Scrolled up 50 px since
        let moved: Vec<WrittenLine> = rows.iter().map(|row| WrittenLine { top: row.top - 50, bottom: row.bottom - 50, ..*row }).collect();
        assert_eq!(row_now(2, Some(-50), &moved), Some(moved[1]));
        assert_eq!(row_now(2, None, &moved), None);
        assert_eq!(row_now(3, Some(0), &rows), None);
    }

    #[test]
    fn the_same_row_named_for_every_answer_is_spread_over_the_rows_after_it() {
        // A heading, then three answers, 28 px apart
        let rows: Vec<WrittenLine> = (0..5).map(|i| WrittenLine { top: 130 + 28 * i, bottom: 152 + 28 * i, left: 70, right: 400 }).collect();
        set_asked_rows(rows.clone());
        // Row 2 is the first answer; the model said row 2 for all three, and heights 35 px apart
        let chosen = rows_for_marks(&[Some(2), Some(2), Some(2)], &[205, 240, 275], Some(0), &rows);
        assert_eq!(chosen, vec![Some(rows[1]), Some(rows[2]), Some(rows[3])]);
        // Given one each, they are used as they are
        let chosen = rows_for_marks(&[Some(2), Some(3), Some(5)], &[0, 0, 0], Some(0), &rows);
        assert_eq!(chosen, vec![Some(rows[1]), Some(rows[2]), Some(rows[4])]);
    }

    #[cfg(feature = "move")]
    #[test]
    fn on_the_move_ticks_and_fixes_stay_on_the_narrow_page() {
        let rows = vec![
            WrittenLine { top: 300, bottom: 326, left: 70, right: 200 },
            WrittenLine { top: 328, bottom: 354, left: 70, right: 360 },
            WrittenLine { top: 356, bottom: 382, left: 70, right: 180 },
        ];
        let mark = |item: &str, near_y: u32, right: bool, fix: &str| AnswerMark { item: item.into(), near_y, right, fix: fix.into() };
        let marks = [mark("1", 313, true, ""), mark("2", 341, false, "you act well"), mark("3", 369, false, "are"), ];

        let placed = place_marks(&marks, &rows, &rows);

        assert_eq!(placed.ticks.len(), 1);
        for tick in &placed.ticks {
            assert!(tick.iter().all(|&(x, y)| x <= VIRTUAL_WIDTH && y <= VIRTUAL_HEIGHT), "{tick:?}");
        }
        for (x, _, size, text) in &placed.texts {
            assert!(x + crate::note_layout::text_width(text, *size) <= VIRTUAL_WIDTH, "{text:?} at x {x} runs off the page");
        }
        // Answer 2 runs to the edge of the page: its fix goes in a list under the writing
        assert_eq!(placed.left_over.as_ref().unwrap().lines[0].2, "2: -> you act well");
    }
}
