//! Whether the screen is still showing the page ghostwriter was asked about.
//!
//! Between the screenshot the model looks at and the moment its answer is written, the
//! writer may have closed the notebook or turned the page. Writing then would put pen
//! strokes on whatever is on the screen now. So a coarse picture of the screen is kept
//! when ghostwriter is asked, and compared with the screen just before it writes: a little
//! new writing changes it a little, another page or another screen changes it a lot.
//!
//! A page scrolled up or down is still the page: its writing is there, only higher or
//! lower. So the comparison is also made with the old picture moved up and down, and
//! where it lines up, the page is the same and the answer is placed that much higher or lower.

use std::sync::Mutex;

use crate::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};

/// One brightness for every this many pixels across and down
const CELL: u32 = 8;
/// Points whose brightness differs by more than this have changed
const CHANGED_BY: u8 = 64;
/// Points darker than this are ink
const INKED_BELOW: u8 = 128;
/// More than this share of the screen changed means it is not the same page. Measured on a
/// Paper Pro: another page of handwriting changes 2-5% of the points, leaving the notebook
/// about 25%, while e-ink settling or a small note on the same page changes 0.1-0.2%
pub const MOST_CHANGE_FOR_SAME_PAGE: f32 = 0.015;
/// The toolbar down the left and the icons along the top come and go: left out. So do
/// notices along the bottom ("Copied to clipboard...")
const PAGE_LEFT: u32 = 64;
const PAGE_TOP: u32 = 56;
const PAGE_BOTTOM: u32 = crate::device::VIRTUAL_HEIGHT - 50;
/// So does the AI settings panel (xovi/ghostwriter-button.qmd), over the bottom left of
/// the page beside the toolbar, while it is open: left out then, with a little room around it
/// The panel is sized in screen pixels: 560 wide, 140 from the left edge, its bottom 60 above
/// the screen's, and at most about 1400 tall. That is a different part of the smaller page of
/// the Paper Pro Move.
#[cfg(not(feature = "move"))]
const PANEL: (u32, u32, u32, u32) = (60, 340, 345, 1000);
#[cfg(feature = "move")]
const PANEL: (u32, u32, u32, u32) = (52, 95, 300, 680);
/// The panel writes "open" or "closed" here as it opens and closes
const PANEL_STATE_FILE: &str = "/tmp/ghostwriter-panel";

fn under_panel(x: u32, y: u32) -> bool {
    x >= PANEL.0 && x <= PANEL.2 && y >= PANEL.1 && y <= PANEL.3
}

/// Whether the snapshot point at this index is where the panel is when it is open
fn point_under_panel(index: usize) -> bool {
    let width = Snapshot::width();
    let (column, row) = ((index % width) as u32, (index / width) as u32);
    under_panel(PAGE_LEFT + CELL / 2 + column * CELL, PAGE_TOP + CELL / 2 + row * CELL)
}

/// Whether the AI panel is open now. (Closed by a tap beside it, it may not say so: an "open"
/// more than a few minutes old is taken to be closed.)
fn panel_open() -> bool {
    let recent = std::fs::metadata(PANEL_STATE_FILE).and_then(|meta| meta.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age < std::time::Duration::from_secs(300));
    recent && std::fs::read_to_string(PANEL_STATE_FILE).is_ok_and(|state| state.trim() == "open")
}

/// A coarse picture of the screen: brightness at a grid of points, and whether the AI
/// panel was open over the page, where then nothing is known of it
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    points: Vec<u8>,
    panel: bool,
    /// For every row of pixels of the page, top to bottom, how many are inked in each of
    /// BANDS bands across it: a scroll moves these rows up or down as they are, so they
    /// line up again to the pixel, however thin the strokes
    profile: Vec<[u16; BANDS]>,
}

/// How many bands across the page a row's ink is counted in
const BANDS: usize = 16;

/// Whether ink counted in this band of this row of the page is where the panel is when open
fn band_under_panel(row: usize, band: usize) -> bool {
    let y = PAGE_TOP + row as u32;
    let band_width = (VIRTUAL_WIDTH - PAGE_LEFT) as f32 / BANDS as f32;
    let (left, right) = (PAGE_LEFT + (band as f32 * band_width) as u32, PAGE_LEFT + ((band + 1) as f32 * band_width) as u32);
    y >= PANEL.1 && y <= PANEL.3 && right >= PANEL.0 && left <= PANEL.2
}

impl Snapshot {
    /// Take one from a screen whose pixel at a point of the 768x1024 page is `pixel(x, y)`
    pub fn of(pixel: impl Fn(u32, u32) -> Option<(u8, u8, u8)>) -> Snapshot {
        Self::with_panel(pixel, panel_open())
    }

    /// Take one, saying whether the AI panel is open
    pub fn with_panel(pixel: impl Fn(u32, u32) -> Option<(u8, u8, u8)>, panel: bool) -> Snapshot {
        // The scroll bar, which shows down the right edge once the page has been scrolled, is
        // left out: it is not the page
        let brightness = |x, y| {
            if x >= crate::note_layout::WRITING_RIGHT {
                return 255;
            }
            pixel(x, y).map_or(255, |(r, g, b)| ((r as u32 + g as u32 + b as u32) / 3) as u8)
        };
        let mut points = Vec::with_capacity(((VIRTUAL_WIDTH / CELL) * (VIRTUAL_HEIGHT / CELL)) as usize);
        for y in (PAGE_TOP + CELL / 2..PAGE_BOTTOM).step_by(CELL as usize) {
            for x in (PAGE_LEFT + CELL / 2..VIRTUAL_WIDTH).step_by(CELL as usize) {
                points.push(brightness(x, y));
            }
        }
        let page_width = VIRTUAL_WIDTH - PAGE_LEFT;
        let profile = (PAGE_TOP..PAGE_BOTTOM)
            .map(|y| {
                let mut row = [0u16; BANDS];
                for x in PAGE_LEFT..VIRTUAL_WIDTH {
                    if brightness(x, y) < INKED_BELOW {
                        row[((x - PAGE_LEFT) as usize * BANDS / page_width as usize).min(BANDS - 1)] += 1;
                    }
                }
                row
            })
            .collect();
        Snapshot { points, panel, profile }
    }

    /// Save as a greyscale PGM picture, to see what changed when pages are told apart wrongly
    pub fn save_pgm(&self, path: &str) -> std::io::Result<()> {
        let width = Self::width() as u32;
        let height = self.points.len() as u32 / width;
        let mut data = format!("P5\n{width} {height}\n255\n").into_bytes();
        data.extend_from_slice(&self.points);
        std::fs::write(path, data)
    }

    /// Whether `other` is this screen with only some writing added: (nearly) all of this one's
    /// ink still there, where it was, and no more than a part of the page changed. Another page
    /// loses the old ink.
    pub fn only_ink_added(&self, other: &Snapshot) -> bool {
        if self.points.len() != other.points.len() || self.panel || other.panel {
            return false;
        }
        let inked: Vec<usize> = (0..self.points.len()).filter(|&index| self.points[index] < INKED_BELOW).collect();
        let kept = inked.iter().filter(|&&index| other.points[index] < INKED_BELOW + CHANGED_BY).count();
        inked.len() >= 20 && kept as f32 >= inked.len() as f32 * 0.95 && self.changed_share(other) <= 0.3
    }

    /// The share of points that changed between this and `other`, leaving out where the
    /// panel was open in either
    pub fn changed_share(&self, other: &Snapshot) -> f32 {
        if self.points.len() != other.points.len() || self.points.is_empty() {
            return 1.0;
        }
        let masked = self.panel || other.panel;
        let (mut changed, mut compared) = (0usize, 0usize);
        for (index, (a, b)) in self.points.iter().zip(&other.points).enumerate() {
            if masked && point_under_panel(index) {
                continue;
            }
            compared += 1;
            if a.abs_diff(*b) > CHANGED_BY {
                changed += 1;
            }
        }
        changed as f32 / compared.max(1) as f32
    }

    /// How many points there are across, as taken: from the middle of the first cell to the page's edge
    fn width() -> usize {
        (VIRTUAL_WIDTH - PAGE_LEFT - CELL / 2).div_ceil(CELL) as usize
    }

    /// How the ink of this snapshot's rows, moved `shift` pixels down (up if negative),
    /// compares with `other`'s, where they overlap by at least `least_overlap` rows: the
    /// difference as a share of all the ink there (about 0 where the writing lines up,
    /// about 1 where it does not), this one's ink in the overlap, and all of this one's ink.
    fn profile_overlap(&self, other: &Snapshot, shift: i32, least_overlap: i32) -> Option<ProfileOverlap> {
        let height = self.profile.len() as i32;
        let (from, to) = (0.max(-shift), height.min(height - shift));
        if other.profile.len() as i32 != height || to - from < least_overlap {
            return None;
        }
        let (mut difference, mut ink, mut their_ink) = (0u32, 0u32, 0u32);
        for row in from..to {
            let (mine, theirs) = (&self.profile[row as usize], &other.profile[(row + shift) as usize]);
            for band in 0..BANDS {
                // Where the panel was open, in either picture, nothing is known
                if (self.panel && band_under_panel(row as usize, band)) || (other.panel && band_under_panel((row + shift) as usize, band)) {
                    continue;
                }
                difference += mine[band].abs_diff(theirs[band]) as u32;
                ink += mine[band] as u32;
                their_ink += theirs[band] as u32;
            }
        }
        Some(ProfileOverlap {
            mismatch: difference as f32 / (ink + their_ink).max(1) as f32,
            ink,
        })
    }

    /// All of this snapshot's ink, where it is known
    fn all_ink(&self) -> u32 {
        self.profile
            .iter()
            .enumerate()
            .map(|(row, bands)| (0..BANDS).filter(|&band| !(self.panel && band_under_panel(row, band))).map(|band| bands[band] as u32).sum::<u32>())
            .sum()
    }

    /// The shift, among `shifts`, at which this lines up with `other` best, if it does
    /// clearly: its writing in the overlap is at least `least_ink` (and `least_share` of
    /// all of it), it is out by at most `most_mismatch`, and anything else (not right beside
    /// it) is out by half as much again at least.
    fn best_shift(&self, other: &Snapshot, shifts: std::ops::RangeInclusive<i32>, least_overlap: i32, least_share: f32, most_mismatch: f32) -> Option<(i32, f32)> {
        const BESIDE: i32 = 6;
        let all_ink = self.all_ink() as f32;
        let candidates: Vec<(i32, ProfileOverlap)> = shifts
            .filter_map(|shift| self.profile_overlap(other, shift, least_overlap).map(|overlap| (shift, overlap)))
            .filter(|(_, overlap)| overlap.ink >= LEAST_PROFILE_INK && overlap.ink as f32 >= least_share * all_ink)
            .collect();
        let &(best_shift, best) = candidates
            .iter()
            .min_by(|a, b| a.1.mismatch.total_cmp(&b.1.mismatch).then(a.0.abs().cmp(&b.0.abs())))?;
        if best.mismatch > most_mismatch {
            return None;
        }
        let runner_up = candidates
            .iter()
            .filter(|(shift, _)| (shift - best_shift).abs() > BESIDE)
            .map(|(_, overlap)| overlap.mismatch)
            .fold(f32::INFINITY, f32::min);
        (best.mismatch <= CLEAR_MATCH || runner_up >= best.mismatch * 1.5).then_some((best_shift, best.mismatch))
    }

    /// If `other` is this page scrolled by the writer, how far its content moved, in pixels
    /// (negative is up, as when scrolling down the page), and how far out the best match is;
    /// None if it does not clearly line up. Writers scroll a long way to see more of the page
    /// while waiting, so anything up to nearly a screen either way is looked for: a strip of
    /// at least 120 px of this page with some writing in it must line up, and line up
    /// clearly better than anywhere else.
    pub fn scrolled_to(&self, other: &Snapshot) -> Option<(i32, f32)> {
        const LEAST_OVERLAP: i32 = 120;
        let most = self.profile.len() as i32 - LEAST_OVERLAP;
        self.best_shift(other, -most..=most, LEAST_OVERLAP, 0.0, 0.3)
    }

    /// After ghostwriter scrolled the page up itself, how far its content moved up, in
    /// pixels (negative), and how far out the best match is. The page may jump much further
    /// than the drag: on the Paper Pro, letting go flings it on, often to the page's end
    /// (822 px from the top), which leaves only 96 rows of what is compared (the top and
    /// bottom of the screen are left out) still showing. So anything up to nearly a screen is
    /// looked for: a strip of at least 64 px of the old page with some writing in it must
    /// line up. Ghostwriter knows it scrolled up, so the match may be less exact than for the
    /// writer's scroll: ink just drawn looks a little different once it has settled.
    pub fn scrolled_up_to(&self, other: &Snapshot) -> Option<(i32, f32)> {
        const LEAST_OVERLAP: i32 = 64;
        let height = self.profile.len() as i32;
        self.best_shift(other, -(height - LEAST_OVERLAP)..=-1, LEAST_OVERLAP, 0.0, 0.4)
    }
}

/// A scroll is only taken to be one if at least this many inked pixels line up
const LEAST_PROFILE_INK: u32 = 150;
/// A match this close is taken however close the next best is
const CLEAR_MATCH: f32 = 0.1;

/// How two snapshots' rows of ink compare where they overlap
#[derive(Debug, Clone, Copy)]
struct ProfileOverlap {
    /// The difference, as a share of all the ink in the overlap, in both
    mismatch: f32,
    /// How much of the first snapshot's ink is in the overlap
    ink: u32,
}

/// Whether the screen still shows the page ghostwriter was asked about
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageCheck {
    pub same_page: bool,
    /// The share of points that changed, where it lines up best
    pub changed: f32,
    /// How far the page was scrolled, in pixels: its content moved this far down (up if negative)
    pub scrolled_by: i32,
}

/// The screen as it was when ghostwriter was asked
static ASKED_ABOUT: Mutex<Option<Snapshot>> = Mutex::new(None);

pub fn set_asked_about(snapshot: Option<Snapshot>) {
    // The notebook and page open as it was asked (from the AI button's patch), the first time
    // only: looking again after a scroll is still the same page
    match &snapshot {
        Some(_) => {
            let mut asked_on = ASKED_ON.lock().unwrap();
            if asked_on.is_none() {
                *asked_on = std::fs::read_to_string(crate::memory::OPEN_DOCUMENT_FILE).ok();
            }
        }
        None => *ASKED_ON.lock().unwrap() = None,
    }
    *ASKED_ABOUT.lock().unwrap() = snapshot;
}

/// The notebook and page open when ghostwriter was asked, as the AI button's patch wrote them
static ASKED_ON: Mutex<Option<String>> = Mutex::new(None);

/// Whether the same page of the same notebook is open now as when it was asked: then the screen
/// looking different is the view changing (zoomed in or out, scrolled), not the page turned or
/// the notebook closed
pub fn same_document_page_open() -> bool {
    let asked = ASKED_ON.lock().unwrap().clone();
    let now = std::fs::read_to_string(crate::memory::OPEN_DOCUMENT_FILE).ok();
    asked.zip(now).is_some_and(|(asked, now)| same_open(&asked, &now))
}

/// "<id> <page>" both times, for a document (not the library, "none"), and the same
fn same_open(asked: &str, now: &str) -> bool {
    let words = |text: &str| text.split_whitespace().map(str::to_string).collect::<Vec<_>>();
    let (asked, now) = (words(asked), words(now));
    asked.len() == 2 && asked[0] != "none" && asked[1].parse::<usize>().is_ok() && asked == now
}

/// Whether `now` is the page ghostwriter was asked about with only the writer's new writing added
/// (they wrote on while the answer was worked out)
pub fn same_page_written_on(now: &Snapshot) -> bool {
    ASKED_ABOUT.lock().unwrap().as_ref().is_some_and(|asked_about| asked_about.only_ink_added(now))
}

/// Whether `now` still shows the page ghostwriter was asked about, perhaps scrolled.
/// With nothing to compare against, it is taken to be.
pub fn still_the_page(now: &Snapshot) -> PageCheck {
    let Some(asked_about) = ASKED_ABOUT.lock().unwrap().clone() else {
        return PageCheck { same_page: true, changed: 0.0, scrolled_by: 0 };
    };
    let changed = asked_about.changed_share(now);
    if changed <= MOST_CHANGE_FOR_SAME_PAGE {
        return PageCheck { same_page: true, changed, scrolled_by: 0 };
    }
    if let Some((scrolled_by, changed)) = asked_about.scrolled_to(now) {
        return PageCheck { same_page: true, changed, scrolled_by };
    }
    // Both, to see what changed
    let _ = asked_about.save_pgm("/tmp/ghostwriter-asked-about.pgm");
    let _ = now.save_pgm("/tmp/ghostwriter-before-writing.pgm");
    PageCheck { same_page: false, changed, scrolled_by: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A white page with black ink in these boxes (left, top, right, bottom)
    fn page(boxes: &'static [(u32, u32, u32, u32)]) -> impl Fn(u32, u32) -> Option<(u8, u8, u8)> {
        move |x, y| {
            let inked = boxes.iter().any(|&(left, top, right, bottom)| x >= left && x <= right && y >= top && y <= bottom);
            Some(if inked { (0, 0, 0) } else { (255, 255, 255) })
        }
    }

    #[test]
    fn a_little_new_ink_is_still_the_same_page() {
        let before = Snapshot::of(page(&[(100, 100, 600, 300)]));
        // A short new word under the old writing
        let after = Snapshot::of(page(&[(100, 100, 600, 300), (100, 340, 160, 360)]));

        assert!(before.changed_share(&after) <= MOST_CHANGE_FOR_SAME_PAGE);
    }

    #[test]
    fn another_screen_is_not_the_same_page() {
        let notebook = Snapshot::of(page(&[(100, 100, 600, 300)]));
        // A screen full of covers and folders
        let my_files = Snapshot::of(page(&[(0, 0, 768, 60), (20, 300, 150, 500), (170, 300, 300, 500), (320, 300, 450, 500), (470, 300, 600, 500), (20, 540, 150, 740)]));

        assert!(notebook.changed_share(&my_files) > MOST_CHANGE_FOR_SAME_PAGE);
    }

    #[test]
    fn another_page_of_writing_is_not_the_same_page() {
        let page_one = Snapshot::of(page(&[(100, 100, 600, 160), (100, 200, 600, 260), (100, 300, 600, 360)]));
        let page_two = Snapshot::of(page(&[(100, 500, 600, 560), (100, 600, 600, 660), (100, 700, 600, 760)]));

        assert!(page_one.changed_share(&page_two) > MOST_CHANGE_FOR_SAME_PAGE);
    }

    #[test]
    fn the_toolbar_opening_or_closing_is_not_a_change() {
        let toolbar_closed = Snapshot::of(page(&[(100, 100, 600, 300)]));
        let toolbar_open = Snapshot::of(page(&[(100, 100, 600, 300), (0, 0, 55, 1024), (0, 0, 768, 50)]));

        assert_eq!(toolbar_closed.changed_share(&toolbar_open), 0.0);
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn the_ai_panel_opening_is_not_a_change() {
        let panel_closed = Snapshot::with_panel(page(&[(100, 100, 600, 300)]), false);
        // The panel: a white box with a black border and black text and buttons
        let panel_open = Snapshot::with_panel(page(&[(100, 100, 600, 300), (66, 564, 332, 570), (66, 989, 332, 995), (80, 600, 300, 640), (80, 700, 300, 760)]), true);

        assert_eq!(panel_closed.changed_share(&panel_open), 0.0);
    }

    #[test]
    fn a_notice_along_the_bottom_is_not_a_change() {
        let without = Snapshot::of(page(&[(100, 100, 600, 300)]));
        let with_notice = Snapshot::of(page(&[(100, 100, 600, 300), (64, 980, 768, 1024)]));

        assert_eq!(without.changed_share(&with_notice), 0.0);
    }

    #[test]
    fn without_a_snapshot_to_compare_it_is_taken_to_be_the_page() {
        set_asked_about(None);
        assert!(still_the_page(&Snapshot::of(page(&[]))).same_page);
    }

    const WRITING: [(u32, u32, u32, u32); 4] = [(100, 300, 600, 330), (100, 380, 500, 410), (100, 460, 650, 490), (100, 540, 400, 570)];
    const SCROLLED_UP_200: [(u32, u32, u32, u32); 4] = [(100, 100, 600, 130), (100, 180, 500, 210), (100, 260, 650, 290), (100, 340, 400, 370)];

    #[test]
    fn a_page_scrolled_down_is_the_same_page_moved_up() {
        let before = Snapshot::of(page(&WRITING));
        let after = Snapshot::of(page(&SCROLLED_UP_200));

        assert!(before.changed_share(&after) > MOST_CHANGE_FOR_SAME_PAGE);
        let (moved, changed) = before.scrolled_to(&after).unwrap();
        assert_eq!(moved, -200);
        assert!(changed <= MOST_CHANGE_FOR_SAME_PAGE);
    }

    #[test]
    fn writing_where_the_panel_opens_counts_while_it_is_closed() {
        let before = Snapshot::with_panel(page(&[(100, 100, 600, 300)]), false);
        // A table written low on the left, where the panel would be
        let after = Snapshot::with_panel(page(&[(100, 100, 600, 300), (80, 500, 330, 900)]), false);

        assert!(before.changed_share(&after) > MOST_CHANGE_FOR_SAME_PAGE);
    }

    #[test]
    fn a_scroll_that_leaves_only_the_last_lines_on_the_screen_is_found() {
        // Ten lines of writing, then scrolled 460 px down the page: two lines still showing
        let lines: Vec<(u32, u32, u32, u32)> = (0..10).map(|i| (100, 100 + 50 * i, 300 + 37 * i % 350, 125 + 50 * i)).collect();
        let lines: &'static [(u32, u32, u32, u32)] = Box::leak(lines.into_boxed_slice());
        let moved: Vec<(u32, u32, u32, u32)> = lines.iter().filter(|line| line.3 > 520).map(|&(l, t, r, b)| (l, t - 460, r, b - 460)).collect();
        let moved: &'static [(u32, u32, u32, u32)] = Box::leak(moved.into_boxed_slice());
        let before = Snapshot::of(page(lines));
        let after = Snapshot::of(page(moved));

        let (by, _) = before.scrolled_to(&after).unwrap();
        assert_eq!(by, -460);
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn a_long_scroll_up_is_found_after_scrolling_on_purpose() {
        // Writing low on the screen, then the page scrolled up by 600 px
        let before = Snapshot::of(page(&[(100, 300, 600, 330), (100, 700, 500, 730), (100, 760, 650, 790), (100, 820, 400, 850)]));
        let after = Snapshot::of(page(&[(100, 100, 500, 130), (100, 160, 650, 190), (100, 220, 400, 250)]));

        let (moved, _) = before.scrolled_up_to(&after).unwrap();
        assert_eq!(moved, -600);
        // As it is when the writer scrolls that far themselves, to see more of the page
        let (moved, _) = before.scrolled_to(&after).unwrap();
        assert_eq!(moved, -600);
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn a_scroll_is_found_even_where_fresh_ink_has_since_darkened() {
        // Writing low on the screen, some of it still grey; then scrolled up 600 px, all of it black
        let grey = |boxes: &'static [(u32, u32, u32, u32)], grey: &'static [(u32, u32, u32, u32)]| {
            move |x: u32, y: u32| {
                let inside = |list: &[(u32, u32, u32, u32)]| list.iter().any(|&(l, t, r, b)| x >= l && x <= r && y >= t && y <= b);
                Some(if inside(grey) { (150, 150, 150) } else if inside(boxes) { (0, 0, 0) } else { (255, 255, 255) })
            }
        };
        let before = Snapshot::with_panel(grey(&[(100, 700, 500, 730), (100, 760, 650, 790), (100, 820, 400, 850)], &[(100, 870, 600, 930)]), false);
        let after = Snapshot::with_panel(page(&[(100, 100, 500, 130), (100, 160, 650, 190), (100, 220, 400, 250), (100, 270, 600, 330)]), false);

        let (moved, _) = before.scrolled_up_to(&after).unwrap();
        assert_eq!(moved, -600);
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn a_fling_to_the_end_of_the_page_is_found() {
        // A level path drawn down to the bottom of the screen, then the page flung up 822 px:
        // only its last three levels still show, along the top
        let before = Snapshot::of(page(&[(100, 300, 600, 330), (100, 600, 500, 630), (80, 842, 430, 866), (80, 904, 415, 928), (80, 966, 330, 990), (118, 400, 122, 1000)]));
        let after = Snapshot::of(page(&[(80, 20, 430, 44), (80, 82, 415, 106), (80, 144, 330, 168), (118, 0, 122, 178)]));

        let (moved, _) = before.scrolled_up_to(&after).unwrap();
        assert_eq!(moved, -822);
    }

    #[test]
    fn writing_added_is_the_same_page_and_another_page_is_not() {
        let before = Snapshot::with_panel(page(&[(100, 100, 600, 160), (100, 200, 600, 260)]), false);
        let written_on = Snapshot::with_panel(page(&[(100, 100, 600, 160), (100, 200, 600, 260), (100, 300, 650, 360), (100, 400, 500, 460)]), false);
        assert!(before.changed_share(&written_on) > MOST_CHANGE_FOR_SAME_PAGE, "too much to be taken as the same page by itself");
        assert!(before.only_ink_added(&written_on));
        let another = Snapshot::with_panel(page(&[(100, 500, 600, 560), (100, 600, 600, 660)]), false);
        assert!(!before.only_ink_added(&another));
    }

    #[test]
    fn a_blank_screen_after_scrolling_does_not_line_up() {
        let before = Snapshot::of(page(&WRITING));
        let blank = Snapshot::of(page(&[]));

        assert!(before.scrolled_up_to(&blank).is_none());
    }

    #[test]
    fn a_blank_page_after_a_written_one_is_not_a_scroll() {
        let written = Snapshot::of(page(&WRITING));
        let blank = Snapshot::of(page(&[]));

        assert!(written.scrolled_to(&blank).is_none());
    }

    #[test]
    #[cfg_attr(feature = "move", ignore = "laid out on the Paper Pro's page")]
    fn another_page_of_writing_is_not_a_scroll() {
        let page_one = Snapshot::of(page(&WRITING));
        let page_two = Snapshot::of(page(&[(120, 200, 700, 230), (300, 330, 650, 360), (100, 600, 450, 630)]));

        assert!(page_one.scrolled_to(&page_two).is_none());
    }

    // The Paper Pro Move's page, 395 x 698

    #[cfg(feature = "move")]
    #[test]
    fn on_the_move_the_scroll_made_for_room_is_found() {
        // Writing low on the page, then scrolled up as far as ghostwriter scrolls (300 px)
        let before = Snapshot::of(page(&[(80, 150, 330, 175), (80, 420, 300, 445), (80, 470, 340, 495), (80, 520, 250, 545)]));
        let after = Snapshot::of(page(&[(80, 120, 300, 145), (80, 170, 340, 195), (80, 220, 250, 245)]));

        let (moved, _) = before.scrolled_up_to(&after).unwrap();
        assert_eq!(moved, -300);
    }

    #[cfg(feature = "move")]
    #[test]
    fn on_the_move_the_ai_panel_opening_is_not_a_change() {
        let panel_closed = Snapshot::with_panel(page(&[(80, 100, 340, 300)]), false);
        // The panel: a white box with a black border and black text and buttons
        let panel_open = Snapshot::with_panel(page(&[(80, 100, 340, 300), (58, 102, 288, 106), (58, 670, 288, 674), (70, 140, 280, 170), (70, 400, 280, 440)]), true);

        assert_eq!(panel_closed.changed_share(&panel_open), 0.0);
    }

    #[cfg(feature = "move")]
    #[test]
    fn on_the_move_another_page_of_writing_is_not_a_scroll() {
        let page_one = Snapshot::of(page(&[(80, 100, 330, 130), (80, 200, 300, 230), (80, 300, 340, 330)]));
        let page_two = Snapshot::of(page(&[(120, 140, 350, 170), (200, 260, 330, 290), (90, 500, 250, 530)]));

        assert!(page_one.scrolled_to(&page_two).is_none());
    }

    #[test]
    fn the_same_page_open_is_known_by_the_buttons_report() {
        assert!(same_open("35af7ffb-6c21 0\n", "35af7ffb-6c21 0"));
        assert!(!same_open("35af7ffb-6c21 0", "35af7ffb-6c21 1"), "page turned");
        assert!(!same_open("35af7ffb-6c21 0", "4e3c3260-d9ea 0"), "another notebook");
        assert!(!same_open("none", "none"), "the library");
        assert!(!same_open("35af7ffb-6c21", "35af7ffb-6c21"), "no page known");
    }
}
