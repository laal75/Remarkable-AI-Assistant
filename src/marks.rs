//! Circles and underlines just drawn, so that the model looks at what was marked first.
//!
//! On the page, an old circle looks the same as a new one. The pen watcher sees every
//! stroke as it is made, though, so it keeps the shape of each and picks out the ones that
//! circle or underline something. When a reply is asked for, the marks made since the last
//! reply are put in the prompt, newest first.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Marks older than this are no longer recent
const RECENT: Duration = Duration::from_secs(10 * 60);
/// At most this many are kept
const MOST_MARKS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MarkKind {
    /// A loop around something (or a box)
    Circle,
    /// A line under something
    Underline,
}

/// A circle or underline drawn on the page, in virtual page pixels (768 x 1024)
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub kind: MarkKind,
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub at: Instant,
}

/// What a stroke through these points (virtual page pixels) is, if it is a mark
pub fn classify(points: &[(f32, f32)]) -> Option<MarkKind> {
    let (first, last) = (*points.first()?, *points.last()?);
    let (mut left, mut top, mut right, mut bottom) = (first.0, first.1, first.0, first.1);
    for &(x, y) in points {
        (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
    }
    let (width, height) = (right - left, bottom - top);
    let length: f32 = points.windows(2).map(|pair| (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1)).sum();
    let gap = (last.0 - first.0).hypot(last.1 - first.1);

    // Long, flat and nearly straight: a line under something
    if width >= 40.0 && height <= (width * 0.08).max(10.0) && length <= width * 1.25 {
        return Some(MarkKind::Underline);
    }
    // Bigger than a letter, ending near where it started, having gone all the way round
    let (larger, smaller) = (width.max(height), width.min(height));
    if larger >= 50.0 && smaller >= 20.0 && gap <= larger * 0.35 && length >= 1.5 * (width + height) {
        return Some(MarkKind::Circle);
    }
    None
}

static MARKS: Mutex<Vec<Mark>> = Mutex::new(Vec::new());

/// A stroke has been finished through these points: keep it if it is a mark
pub fn stroke_finished(points: &[(f32, f32)]) {
    let Some(kind) = classify(points) else {
        return;
    };
    let fold = |(left, top, right, bottom): (f32, f32, f32, f32), &(x, y): &(f32, f32)| (left.min(x), top.min(y), right.max(x), bottom.max(y));
    let (left, top, right, bottom) = points.iter().fold((f32::MAX, f32::MAX, 0.0, 0.0), fold);
    let mark = Mark {
        kind,
        left: left.max(0.0) as u32,
        top: top.max(0.0) as u32,
        right: right.max(0.0) as u32,
        bottom: bottom.max(0.0) as u32,
        at: Instant::now(),
    };
    log::info!("Marks: the writer drew {:?} at x {}-{}, y {}-{}", mark.kind, mark.left, mark.right, mark.top, mark.bottom);
    let mut marks = MARKS.lock().unwrap();
    marks.push(mark);
    let excess = marks.len().saturating_sub(MOST_MARKS);
    marks.drain(..excess);
}

/// The marks made recently and not yet shown to the model, newest first; they are forgotten,
/// so that the next reply only hears of marks made after this one
pub fn take_recent() -> Vec<Mark> {
    let mut marks: Vec<Mark> = std::mem::take(&mut *MARKS.lock().unwrap()).into_iter().filter(|mark| mark.at.elapsed() <= RECENT).collect();
    marks.reverse();
    marks
}

/// The marks, for the prompt; nothing if there are none
pub fn for_prompt(marks: &[Mark]) -> String {
    if marks.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = marks
        .iter()
        .map(|mark| {
            let ago = mark.at.elapsed().as_secs();
            match mark.kind {
                MarkKind::Circle => format!(
                    "- circled the writing at x {}-{}, y {}-{} ({} s ago)",
                    mark.left, mark.right, mark.top, mark.bottom, ago
                ),
                MarkKind::Underline => format!(
                    "- underlined the writing just above y {}, from x {} to {} ({} s ago)",
                    mark.top, mark.left, mark.right, ago
                ),
            }
        })
        .collect();
    format!(
        "\n\nJUST MARKED - since your last reply the writer has marked these, newest first (in px of the {} x {} page). What they marked is what they want looked at: deal with it first and above all else on the page - answer it, explain it, translate it, or correct it, as the writing around it asks. Use its y for near_y.\n{}",
        crate::device::VIRTUAL_WIDTH,
        crate::device::VIRTUAL_HEIGHT,
        lines.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32, turns: f32) -> Vec<(f32, f32)> {
        (0..=100).map(|i| i as f32 / 100.0 * turns * std::f32::consts::TAU).map(|a| (cx + rx * a.cos(), cy + ry * a.sin())).collect()
    }

    #[test]
    fn a_loop_around_a_word_is_a_circle() {
        assert_eq!(classify(&ellipse(300.0, 400.0, 90.0, 30.0, 1.0)), Some(MarkKind::Circle));
        // Not quite closed, as by hand
        assert_eq!(classify(&ellipse(300.0, 400.0, 90.0, 30.0, 0.92)), Some(MarkKind::Circle));
    }

    #[test]
    fn a_flat_line_is_an_underline() {
        let line: Vec<(f32, f32)> = (0..50).map(|i| (100.0 + i as f32 * 5.0, 500.0 + (i % 3) as f32)).collect();
        assert_eq!(classify(&line), Some(MarkKind::Underline));
    }

    #[test]
    fn letters_and_words_are_not_marks() {
        // An "o"
        assert_eq!(classify(&ellipse(300.0, 400.0, 10.0, 10.0, 1.0)), None);
        // Half a loop, like a "c" or a "u"
        assert_eq!(classify(&ellipse(300.0, 400.0, 60.0, 30.0, 0.5)), None);
        // Joined-up writing: a wave along the line, ending far from its start
        let word: Vec<(f32, f32)> = (0..200).map(|i| (100.0 + i as f32 * 1.5, 400.0 + 12.0 * (i as f32 / 5.0).sin())).collect();
        assert_eq!(classify(&word), None);
    }

    #[test]
    fn marks_are_told_newest_first() {
        let old = Mark { kind: MarkKind::Underline, left: 100, top: 500, right: 300, bottom: 504, at: Instant::now() };
        let new = Mark { kind: MarkKind::Circle, left: 120, top: 380, right: 340, bottom: 440, ..old.clone() };
        let text = for_prompt(&[new, old]);
        assert!(text.find("circled").unwrap() < text.find("underlined").unwrap());
        assert!(text.contains("x 120-340, y 380-440"));
        assert!(for_prompt(&[]).is_empty());
    }
}
