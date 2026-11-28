//! Small writing on a character sheet drawn with the page zoomed in: the pen's strokes are
//! placed more finely, so that small letters and numbers come out whole. (The pen's line stays
//! as thick on the page, so the strokes are planned for a line as many times thicker on the
//! screen as the page is zoomed.)
//!
//! Here: the sheet's drawing split into its small writing and the rest, the small writing put
//! into windows that each fit the screen zoomed in, and drawn where the zoomed page puts it.

use crate::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};
use crate::official_sheet::SheetFit;

/// Writing smaller than this (font size, in the page's pixels) is drawn zoomed in
pub const SMALL_TEXT: f32 = 15.0;
/// How far the page is zoomed in for it
pub const ZOOM: f32 = 2.0;
/// Where the pen may write on the zoomed screen: clear of the tool palette down the left (which
/// can be open while zoomed in, and which a pen stroke would press, picking the eraser or another
/// tool), the zoom badge and buttons along the top, and the close button at the top right
const CLEAR_LEFT: f32 = 84.0;
const CLEAR_TOP: f32 = 72.0;
const CLEAR_RIGHT: f32 = VIRTUAL_WIDTH as f32 - 24.0;
const CLEAR_BOTTOM: f32 = VIRTUAL_HEIGHT as f32 - 24.0;
#[cfg(test)]
const EDGE: f32 = CLEAR_TOP;

/// A piece of small writing: its SVG element, and the box it takes on the page (left, top,
/// right, bottom)
#[derive(Debug, Clone, PartialEq)]
pub struct SmallText {
    pub element: String,
    pub bounds: (f32, f32, f32, f32),
}

/// The value of an attribute of an element
fn attribute(element: &str, name: &str) -> Option<f32> {
    let start = element.find(&format!(" {name}=\""))? + name.len() + 3;
    let end = start + element[start..].find('"')?;
    element[start..end].parse().ok()
}

/// The elements of an SVG (one level in), as they are written
fn elements(svg: &str) -> Vec<&str> {
    let Some(open_end) = svg.find('>') else {
        return Vec::new();
    };
    let body = &svg[open_end + 1..svg.rfind("</svg>").unwrap_or(svg.len())];
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let end = if rest.starts_with("<text") {
            rest.find("</text>").map(|end| end + "</text>".len())
        } else {
            rest.find("/>").map(|end| end + 2).or_else(|| rest.find('>').map(|end| end + 1))
        };
        let Some(end) = end else { break };
        found.push(&rest[..end]);
        rest = &rest[end..];
    }
    found
}

/// The drawing split: an SVG of all but the small writing, and the small writing
pub fn split(svg: &str) -> (String, Vec<SmallText>) {
    let header_end = svg.find('>').map(|end| end + 1).unwrap_or(0);
    let mut rest = svg[..header_end].to_string();
    let mut small = Vec::new();
    for element in elements(svg) {
        let size = attribute(element, "font-size");
        match (element.starts_with("<text"), size, attribute(element, "x"), attribute(element, "y")) {
            (true, Some(size), Some(x), Some(y)) if size < SMALL_TEXT => {
                let words = element[element.find('>').map(|end| end + 1).unwrap_or(0)..element.rfind("</text>").unwrap_or(element.len())].to_string();
                // Escaped characters are one each
                let characters = words.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").chars().count();
                let width = characters as f32 * size * crate::util::writing_font_width().max(0.6);
                small.push(SmallText { element: element.to_string(), bounds: (x - 1.0, y - size, x + width + 1.0, y + size * 0.3) });
            }
            _ => rest.push_str(element),
        }
    }
    rest.push_str("</svg>");
    (rest, small)
}

/// The page's area that the screen shows zoomed in, clear of its edges: width and height
/// The middle of where the pen may write on the zoomed screen: where a window is brought
pub fn clear_middle() -> (f32, f32) {
    ((CLEAR_LEFT + CLEAR_RIGHT) / 2.0, (CLEAR_TOP + CLEAR_BOTTOM) / 2.0)
}

fn window_size() -> (f32, f32) {
    // A little inside the clear area, for the page landing a few pixels from where it is meant to
    ((CLEAR_RIGHT - CLEAR_LEFT - 16.0) / ZOOM, (CLEAR_BOTTOM - CLEAR_TOP - 16.0) / ZOOM)
}

/// The small writing grouped into windows, each fitting the screen zoomed in: the middle of each
/// on the page, and which pieces it holds. A piece too big for any window is left out.
pub fn windows(small: &[SmallText]) -> Vec<((f32, f32), Vec<usize>)> {
    let (width, height) = window_size();
    let mut order: Vec<usize> = (0..small.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (small[a].bounds, small[b].bounds);
        (a.1 as i32 / 40, a.0 as i32).cmp(&(b.1 as i32 / 40, b.0 as i32))
    });
    let mut left_over: Vec<usize> = order.into_iter().filter(|&index| {
        let (x0, y0, x1, y1) = small[index].bounds;
        x1 - x0 <= width && y1 - y0 <= height
    }).collect();
    let mut found = Vec::new();
    while let Some(&first) = left_over.first() {
        let (x0, y0, _, _) = small[first].bounds;
        // From the first piece's top left, with a little room
        let (left, top) = (x0 - 4.0, y0 - 4.0);
        let inside: Vec<usize> = left_over
            .iter()
            .copied()
            .filter(|&index| {
                let (a, b, c, d) = small[index].bounds;
                a >= left && b >= top && c <= left + width && d <= top + height
            })
            .collect();
        left_over.retain(|index| !inside.contains(index));
        found.push(((left + width / 2.0, top + height / 2.0), inside));
    }
    found
}

/// Where the sheet should be on the zoomed screen, zoomed about a page point (`about`) that ends
/// up at `to` on the screen (for a pinch about a fixed point, the same)
pub fn expected_zoomed(fit: &SheetFit, about: (f32, f32), to: (f32, f32)) -> SheetFit {
    SheetFit { scale: fit.scale * ZOOM, left: to.0 + (fit.left - about.0) * ZOOM, top: to.1 + (fit.top - about.1) * ZOOM, ..*fit }
}

/// Where the zoomed sheet should be for this window's pieces all to be on the screen, clear of
/// its edges (`zoomed` as it is now): None if they are already
pub fn window_on_screen(small: &[SmallText], pieces: &[usize], fit: &SheetFit, zoomed: &SheetFit) -> Option<(f32, f32)> {
    let scale = zoomed.scale / fit.scale;
    let (dx, dy) = (zoomed.left - fit.left * scale, zoomed.top - fit.top * scale);
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &index in pieces {
        let (a, b, c, d) = small[index].bounds;
        (x0, y0, x1, y1) = (x0.min(a * scale + dx), y0.min(b * scale + dy), x1.max(c * scale + dx), y1.max(d * scale + dy));
    }
    if x0 == f32::MAX {
        return None;
    }
    let (left_edge, top_edge, right_edge, bottom_edge) = (CLEAR_LEFT + 6.0, CLEAR_TOP + 6.0, CLEAR_RIGHT - 6.0, CLEAR_BOTTOM - 6.0);
    let shift_x = if x0 < left_edge { left_edge - x0 } else if x1 > right_edge { right_edge - x1 } else { 0.0 };
    let shift_y = if y0 < top_edge { top_edge - y0 } else if y1 > bottom_edge { bottom_edge - y1 } else { 0.0 };
    (shift_x != 0.0 || shift_y != 0.0).then_some((zoomed.left + shift_x, zoomed.top + shift_y))
}

/// The small writing as it is to be drawn on the zoomed screen, where the sheet was found
/// zoomed (`zoomed`, against `fit` unzoomed), as an SVG of the screen; and the pieces that are
/// within the screen, clear of its edges (the others are not in it)
pub fn zoomed_svg(small: &[SmallText], pieces: &[usize], fit: &SheetFit, zoomed: &SheetFit) -> (String, Vec<usize>) {
    let scale = zoomed.scale / fit.scale;
    let (dx, dy) = (zoomed.left - fit.left * scale, zoomed.top - fit.top * scale);
    let on_screen = |(x0, y0, x1, y1): (f32, f32, f32, f32)| {
        let (a, b, c, d) = (x0 * scale + dx, y0 * scale + dy, x1 * scale + dx, y1 * scale + dy);
        a >= CLEAR_LEFT && b >= CLEAR_TOP && c <= CLEAR_RIGHT && d <= CLEAR_BOTTOM
    };
    let drawn: Vec<usize> = pieces.iter().copied().filter(|&index| on_screen(small[index].bounds)).collect();
    let body: String = drawn.iter().map(|&index| small[index].element.as_str()).collect();
    (
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}"><g transform="matrix({scale} 0 0 {scale} {dx} {dy})">{body}</g></svg>"#
        ),
        drawn,
    )
}

/// The small writing of these pieces, unzoomed, as an SVG of the screen
pub fn plain_svg(small: &[SmallText], pieces: &[usize]) -> String {
    let body: String = pieces.iter().map(|&index| small[index].element.as_str()).collect();
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}">{body}</svg>"#)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::note_layout::WrittenLine;

    #[test]
    // Zoomed sheet drawing is for the Paper Pro (the Move's sheet is laid out at half size)
    #[cfg_attr(feature = "move", ignore)]
    fn the_sheet_is_found_zoomed_in_and_partly_off_the_screen() {
        let (fit, _) = crate::drawn_sheet::place(&[WrittenLine { top: 60, bottom: 100, left: 80, right: 500 }]);
        for middle in [(200.0, 300.0), (550.0, 700.0)] {
            let middle_of_screen = (VIRTUAL_WIDTH as f32 / 2.0, VIRTUAL_HEIGHT as f32 / 2.0);
            let expected = expected_zoomed(&fit, middle, middle_of_screen);
            // The page as the zoomed screen shows it, a few pixels from where it was expected
            let shown = SheetFit { left: expected.left + 9.0, top: expected.top - 7.0, ..expected };
            // Only its lines and big writing drawn so far: the small writing comes after
            let (lines_only, _) = split(&crate::drawn_sheet::svg(&shown, None));
            let bitmap = crate::util::svg_to_bitmap(&lines_only, VIRTUAL_WIDTH, VIRTUAL_HEIGHT).unwrap();
            let inked = |x: u32, y: u32| bitmap.get(y as usize).and_then(|row| row.get(x as usize)).copied().unwrap_or(false);
            let found = crate::official_sheet::find_sheet_near(&expected, inked, (40, 40)).expect("found");
            assert!((found.left - shown.left).abs() <= 2.0 && (found.top - shown.top).abs() <= 2.0 && (found.scale / shown.scale - 1.0).abs() < 0.01, "{found:?} for {shown:?}");
        }
        // Zoomed out, scrolled 220 px up from where it was: found anywhere up or down
        let scrolled = fit.moved(-220);
        let (lines_only, _) = split(&crate::drawn_sheet::svg(&scrolled, None));
        let bitmap = crate::util::svg_to_bitmap(&lines_only, VIRTUAL_WIDTH, VIRTUAL_HEIGHT).unwrap();
        let inked = |x: u32, y: u32| bitmap.get(y as usize).and_then(|row| row.get(x as usize)).copied().unwrap_or(false);
        let found = crate::official_sheet::find_sheet_near(&fit, inked, (60, 700)).expect("found scrolled");
        assert!((found.top - scrolled.top).abs() <= 2.0, "{found:?}");
        // Nothing there: not found
        assert!(crate::official_sheet::find_sheet_near(&fit, |_, _| false, (60, 700)).is_none());
    }

    #[test]
    fn a_sheet_splits_into_its_small_writing_and_the_rest() {
        let (fit, _) = crate::drawn_sheet::place(&[WrittenLine { top: 60, bottom: 100, left: 80, right: 500 }]);
        let svg = crate::drawn_sheet::svg(&fit, None);
        let (rest, small) = split(&svg);
        assert!(crate::util::parse_svg(&rest).is_ok());
        assert!(rest.contains("<rect") && !small.is_empty());
        assert!(small.iter().all(|piece| attribute(&piece.element, "font-size").unwrap() < SMALL_TEXT));
        assert_eq!(elements(&svg).len(), elements(&rest).len() + small.len(), "nothing lost");
        // Every piece in exactly one window, and each window fits the zoomed screen
        let windows = windows(&small);
        let mut all: Vec<usize> = windows.iter().flat_map(|(_, pieces)| pieces.clone()).collect();
        all.sort();
        assert_eq!(all, (0..small.len()).collect::<Vec<_>>());
        assert!(windows.len() <= 12, "{} windows", windows.len());
        // Zoomed where it is expected, every piece of a window is on the screen
        for (middle, pieces) in &windows {
            // Zoomed about the point that brings the window's middle to the middle of the clear area
            let target = clear_middle();
            let about = ((ZOOM * middle.0 - target.0) / (ZOOM - 1.0), (ZOOM * middle.1 - target.1) / (ZOOM - 1.0));
            let zoomed = expected_zoomed(&fit, about, about);
            let (svg, drawn) = zoomed_svg(&small, pieces, &fit, &zoomed);
            assert_eq!(drawn.len(), pieces.len(), "{middle:?}");
            assert!(crate::util::parse_svg(&svg).is_ok());
        }
    }
}
