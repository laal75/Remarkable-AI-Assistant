//! Writing text along the middle of each letter, the way a pen writes, instead of filling
//! the letters in with bars.
//!
//! The notebook app keeps every stroke of the open page in memory, at a couple of kilobytes
//! each. Filled with bars, a line of writing takes several hundred strokes; a long page of
//! a game came to 600,000 of them, and the notebook app to well over a gigabyte. Along their
//! middles, letters take a few strokes each.
//!
//! The text is rendered, thinned to lines one pixel wide (see `skeleton`), and those lines
//! followed: big letters (a marker's) as long strokes broken only at sharp corners, small
//! ones (a fineliner's) as straight pieces, which the device draws without smoothing them.

use crate::skeleton;

/// A point in device pixels
pub type Point = (f32, f32);

/// How far a line may stray from the pixels of the letter's middle, in pixels: the steps of
/// the pixel grid are smoothed away, the shape kept. A wider pen's line hides more.
const STRAY: f32 = 0.9;

/// A turn sharper than this, in degrees, ends one stroke and starts the next: a corner. Under
/// a wide pen's line rounded corners hardly show, and only a turn sharper than
/// `SHARPEST_TURN_WIDE` is broken there.
const SHARPEST_TURN: f32 = 55.0;
const SHARPEST_TURN_WIDE: f32 = 110.0;
/// A pen at least this wide, in pixels, is a wide one: the markers, which write big letters
const WIDE: f32 = 7.0;
/// The shortest stroke drawn: a pen has to move to leave ink
const SHORTEST: f32 = 1.5;

/// How far apart the points of a stroke are, in pixels. The device smooths a pen's path as
/// it would a hand's, and a hand sends a point every pixel or two: points further apart
/// than that are taken for a jittery hand, and the line is pulled off them.
const STEP: f32 = 1.0;

/// Lines that meet this close, end to end, can be drawn as one stroke
const MEETING: f32 = 2.5;

/// How many times finer than the screen's pixels letters are traced: small letters traced at
/// the screen's own pixels lose their shape (the arch of an n closes up into a D)
pub const FINER: usize = 2;

/// The strokes, as lines of points in device pixels, that write the ink in `cells` along its
/// middle, with a pen whose line is `pen_width` pixels wide. `cells` are rows of whether each
/// point is inked, `scale` to a pixel, their top left corner at `corner` (in the same points).
/// The wider the pen, the fewer the strokes: little branches its line covers anyway are left
/// out, and lines are joined round turns its width hides.
pub fn along_the_middle(cells: &[Vec<bool>], corner: (usize, usize), pen_width: f32, scale: usize) -> Vec<Vec<Point>> {
    let height = cells.len();
    let Some(width) = cells.first().map(Vec::len) else { return Vec::new() };
    let scale = scale.max(1) as f32;
    // A border of bare paper, which thinning leaves alone
    let mut grid = vec![vec![false; width + 2]; height + 2];
    for (y, row) in cells.iter().enumerate() {
        for (x, &inked) in row.iter().enumerate() {
            grid[y + 1][x + 1] = inked;
        }
    }
    skeleton::thin_guo_hall(&mut grid);
    let (left, top) = (corner.0 as f32 - 1.0, corner.1 as f32 - 1.0);
    // Worked out in the finer points, then brought to the screen's pixels
    let to_pixels = |(x, y): Point| ((x + left + 0.5) / scale, (y + top + 0.5) / scale);
    let paths: Vec<Vec<Point>> = skeleton::trace_skeleton(&grid).into_iter().map(|path| path.into_iter().map(to_pixels).collect()).collect();
    let paths = without_spurs(paths, (pen_width * 0.8).max(2.0), 1.5 / scale);
    let stray = (STRAY / scale).max(pen_width * 0.15);
    let sharpest = if pen_width >= WIDE { SHARPEST_TURN_WIDE } else { SHARPEST_TURN };
    let paths: Vec<Vec<Point>> = paths.iter().map(|path| simplified(path, stray)).collect();
    let mut strokes = Vec::new();
    for path in joined(paths, sharpest, MEETING / scale) {
        // A marker writes big letters, drawn in long strokes. A narrow pen writes small ones,
        // drawn as straight pieces, a stroke from each point of the simplified middle line to
        // the next: the device draws a two-point stroke exactly, but smooths a longer one as it
        // goes, its line running a few pixels inside each bend. Seen on a Paper Pro, writing at
        // 18: n's and h's came out hooked when strokes were broken only at corners, and some
        // still when also broken at every bend over 25 degrees tighter than 12 pixels; drawing
        // slower made no difference; as straight pieces they were right, in about half as many
        // strokes as letters filled in.
        let pieces: Vec<Vec<Point>> = if pen_width >= WIDE { at_sharp_turns(&path, sharpest) } else { path.windows(2).map(|pair| pair.to_vec()).collect() };
        for piece in pieces {
            strokes.push(densified(&long_enough(piece)));
        }
    }
    // Specks too small to have a middle line, like a full stop thinned to a single point
    strokes.extend(lone_pixels(&grid).into_iter().map(|(x, y)| densified(&long_enough(vec![to_pixels((x as f32, y as f32))]))));
    strokes
}

fn length_of(path: &[Point]) -> f32 {
    path.windows(2).map(|pair| distance(pair[0], pair[1])).sum()
}

/// Which cell of a grid `size` pixels square a point is in
fn cell((x, y): Point, size: f32) -> (i32, i32) {
    ((x / size).floor() as i32, (y / size).floor() as i32)
}

/// The paths without the little branches thinning leaves where lines meet and at the corners
/// of thick letters: shorter than `shortest` and with an end within `near` of another line. A short line on
/// its own, like a dot, is kept.
fn without_spurs(paths: Vec<Vec<Point>>, shortest: f32, near: f32) -> Vec<Vec<Point>> {
    let mut points_at: std::collections::HashMap<(i32, i32), Vec<(usize, Point)>> = std::collections::HashMap::new();
    for (index, path) in paths.iter().enumerate() {
        for &point in path {
            points_at.entry(cell(point, 2.0)).or_default().push((index, point));
        }
    }
    let touches_another = |index: usize, point: Point| {
        let (cx, cy) = cell(point, 2.0);
        (cx - 1..=cx + 1).any(|x| {
            (cy - 1..=cy + 1).any(|y| points_at.get(&(x, y)).is_some_and(|nearby| nearby.iter().any(|&(other, at)| other != index && distance(at, point) <= near)))
        })
    };
    paths
        .iter()
        .enumerate()
        .filter(|(index, path)| length_of(path) >= shortest || !(touches_another(*index, path[0]) || touches_another(*index, path[path.len() - 1])))
        .map(|(_, path)| path.clone())
        .collect()
}

/// The paths joined end to end where their ends are within `meeting` and one runs on into
/// another (thinning breaks the middle of a letter wherever lines meet), the straightest joins
/// first, none round a turn sharper than `sharpest`
fn joined(paths: Vec<Vec<Point>>, sharpest: f32, meeting: f32) -> Vec<Vec<Point>> {
    if paths.len() < 2 {
        return paths;
    }
    // Ends: 2 i is the start of path i, 2 i + 1 its end
    let at = |end: usize| -> Point {
        let path = &paths[end / 2];
        if end % 2 == 0 { path[0] } else { path[path.len() - 1] }
    };
    // Which way the path heads out of an end
    let outward = |end: usize| -> Option<Point> {
        let path = &paths[end / 2];
        if path.len() < 2 {
            return None;
        }
        let (tip, inner) = if end % 2 == 0 { (path[0], path[1]) } else { (path[path.len() - 1], path[path.len() - 2]) };
        let length = distance(tip, inner);
        (length > 0.0).then(|| ((tip.0 - inner.0) / length, (tip.1 - inner.1) / length))
    };
    let mut ends_at: std::collections::HashMap<(i32, i32), Vec<usize>> = std::collections::HashMap::new();
    for end in 0..paths.len() * 2 {
        ends_at.entry(cell(at(end), meeting)).or_default().push(end);
    }
    let mut joins: Vec<(f32, usize, usize)> = Vec::new();
    for a in 0..paths.len() * 2 {
        let (cx, cy) = cell(at(a), meeting);
        for x in cx - 1..=cx + 1 {
            for y in cy - 1..=cy + 1 {
                for &b in ends_at.get(&(x, y)).map(Vec::as_slice).unwrap_or(&[]) {
                    if b / 2 <= a / 2 || distance(at(a), at(b)) > meeting {
                        continue;
                    }
                    let (Some(out_a), Some(out_b)) = (outward(a), outward(b)) else { continue };
                    // Running on from a into b: straight on when b heads the way a came out
                    let turn = (-(out_a.0 * out_b.0 + out_a.1 * out_b.1)).clamp(-1.0, 1.0).acos().to_degrees();
                    if turn <= sharpest {
                        joins.push((turn, a, b));
                    }
                }
            }
        }
    }
    joins.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut link: Vec<Option<usize>> = vec![None; paths.len() * 2];
    // Which run of joined paths each path is in, so that none is joined into a ring
    let mut run: Vec<usize> = (0..paths.len()).collect();
    fn root(run: &mut [usize], mut path: usize) -> usize {
        while run[path] != path {
            run[path] = run[run[path]];
            path = run[path];
        }
        path
    }
    for (_, a, b) in joins {
        if link[a].is_some() || link[b].is_some() {
            continue;
        }
        let (ra, rb) = (root(&mut run, a / 2), root(&mut run, b / 2));
        if ra == rb {
            continue;
        }
        run[ra] = rb;
        link[a] = Some(b);
        link[b] = Some(a);
    }
    // Each run, from one of its ends to the other
    let mut done = vec![false; paths.len()];
    let mut runs = Vec::new();
    for first in 0..paths.len() {
        if done[first] {
            continue;
        }
        // Back to the run's first path: the end it starts from
        let mut start = 2 * first;
        while let Some(other) = link[start] {
            start = other ^ 1;
        }
        let mut points: Vec<Point> = Vec::new();
        let mut entered = start;
        loop {
            let path = entered / 2;
            done[path] = true;
            if entered % 2 == 0 {
                points.extend(paths[path].iter().copied());
            } else {
                points.extend(paths[path].iter().rev().copied());
            }
            match link[entered ^ 1] {
                Some(next) => entered = next,
                None => break,
            }
        }
        runs.push(points);
    }
    runs
}

/// The stroke with points no more than `STEP` apart along it
fn densified(stroke: &[Point]) -> Vec<Point> {
    let mut points = vec![stroke[0]];
    for pair in stroke.windows(2) {
        let steps = (distance(pair[0], pair[1]) / STEP).ceil().max(1.0) as usize;
        for step in 1..=steps {
            let along = step as f32 / steps as f32;
            points.push((pair[0].0 + (pair[1].0 - pair[0].0) * along, pair[0].1 + (pair[1].1 - pair[0].1) * along));
        }
    }
    points
}

/// Pixels of the thinned grid with no inked neighbour: tracing leaves them out
fn lone_pixels(grid: &[Vec<bool>]) -> Vec<(usize, usize)> {
    let mut lone = Vec::new();
    for y in 1..grid.len().saturating_sub(1) {
        for x in 1..grid[y].len().saturating_sub(1) {
            if grid[y][x] && !(y - 1..=y + 1).any(|ny| (x - 1..=x + 1).any(|nx| (nx, ny) != (x, y) && grid[ny][nx])) {
                lone.push((x, y));
            }
        }
    }
    lone
}

/// A stroke made at least `SHORTEST` long, about its middle
fn long_enough(mut stroke: Vec<Point>) -> Vec<Point> {
    let length: f32 = stroke.windows(2).map(|pair| distance(pair[0], pair[1])).sum();
    if length >= SHORTEST {
        return stroke;
    }
    let (sx, sy) = stroke.iter().fold((0.0, 0.0), |(ax, ay), &(x, y)| (ax + x, ay + y));
    let (cx, cy) = (sx / stroke.len() as f32, sy / stroke.len() as f32);
    stroke.clear();
    stroke.push((cx - SHORTEST / 2.0, cy));
    stroke.push((cx + SHORTEST / 2.0, cy));
    stroke
}

fn distance(a: Point, b: Point) -> f32 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

/// How far `point` is from the line through `from` and `to`
fn off_line(point: Point, from: Point, to: Point) -> f32 {
    let length = distance(from, to);
    if length == 0.0 {
        return distance(point, from);
    }
    ((to.0 - from.0) * (from.1 - point.1) - (from.0 - point.0) * (to.1 - from.1)).abs() / length
}

/// The path with only the points it needs to stay within `stray` of where it was (Douglas-Peucker)
fn simplified(path: &[Point], stray: f32) -> Vec<Point> {
    if path.len() <= 2 {
        return path.to_vec();
    }
    let (first, last) = (path[0], path[path.len() - 1]);
    let (furthest, how_far) = path[1..path.len() - 1]
        .iter()
        .enumerate()
        .map(|(index, &point)| (index + 1, off_line(point, first, last)))
        .fold((0, 0.0), |best, this| if this.1 > best.1 { this } else { best });
    if how_far <= stray {
        return vec![first, last];
    }
    let mut before = simplified(&path[..=furthest], stray);
    let after = simplified(&path[furthest..], stray);
    before.pop();
    before.extend(after);
    before
}

/// The path broken into pieces wherever it turns more sharply than `sharpest` degrees
fn at_sharp_turns(path: &[Point], sharpest: f32) -> Vec<Vec<Point>> {
    let mut pieces = Vec::new();
    let mut piece = vec![path[0]];
    for index in 1..path.len() {
        piece.push(path[index]);
        if let Some(&next) = path.get(index + 1) {
            let (a, b) = (path[index - 1], path[index]);
            let (incoming, outgoing) = ((b.1 - a.1).atan2(b.0 - a.0), (next.1 - b.1).atan2(next.0 - b.0));
            let mut turn = (outgoing - incoming).to_degrees().abs();
            if turn > 180.0 {
                turn = 360.0 - turn;
            }
            if turn > sharpest {
                pieces.push(std::mem::replace(&mut piece, vec![b]));
            }
        }
    }
    pieces.push(piece);
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(width: usize, height: usize, inked: impl Fn(usize, usize) -> bool) -> Vec<Vec<bool>> {
        (0..height).map(|y| (0..width).map(|x| inked(x, y)).collect()).collect()
    }

    #[test]
    fn a_thick_bar_is_one_stroke_along_its_middle() {
        let bar = grid(40, 12, |x, y| (4..36).contains(&x) && (3..9).contains(&y));
        let strokes = along_the_middle(&bar, (100, 200), 2.0, 1);
        assert_eq!(strokes.len(), 1, "{strokes:?}");
        let (first, last) = (strokes[0][0], strokes[0][strokes[0].len() - 1]);
        assert!(strokes[0].iter().all(|&point| off_line(point, first, last) < 0.01), "a straight bar is a straight stroke: {strokes:?}");
        assert!(strokes[0].windows(2).all(|pair| distance(pair[0], pair[1]) <= STEP + 0.01), "{strokes:?}");
        for &(x, y) in &strokes[0] {
            assert!((203.0..=207.0).contains(&y), "along the middle: {strokes:?}");
            assert!((103.0..=137.0).contains(&x), "{strokes:?}");
        }
    }

    #[test]
    fn a_wide_pen_writes_a_corner_and_a_ring_in_a_stroke_or_two() {
        let ell = grid(30, 30, |x, y| ((3..7).contains(&x) && (3..27).contains(&y)) || ((3..27).contains(&x) && (23..27).contains(&y)));
        let strokes = along_the_middle(&ell, (0, 0), 8.0, 1);
        assert!(strokes.len() <= 2, "{strokes:?}");
        // However it is broken, it goes into the corner and out along both arms
        let points: Vec<Point> = strokes.iter().flatten().copied().collect();
        assert!(points.iter().any(|&p| distance(p, (5.0, 25.0)) <= 3.0), "{strokes:?}");
        assert!(points.iter().any(|&p| p.1 <= 6.0), "{strokes:?}");
        assert!(points.iter().any(|&p| p.0 >= 24.0), "{strokes:?}");
        let ring = grid(40, 40, |x, y| {
            let r = ((x as f32 - 20.0).powi(2) + (y as f32 - 20.0).powi(2)).sqrt();
            (11.0..16.0).contains(&r)
        });
        let strokes = along_the_middle(&ring, (0, 0), 8.0, 1);
        assert!(strokes.len() <= 2, "{strokes:?}");
        // With a narrow pen, small letters' lines are straight pieces
        let pieces = along_the_middle(&ring, (0, 0), 2.0, 1);
        assert!(pieces.len() > 4, "{pieces:?}");
        for piece in &pieces {
            let (first, last) = (piece[0], piece[piece.len() - 1]);
            assert!(piece.iter().all(|&point| off_line(point, first, last) < 0.01), "{piece:?}");
        }
    }

    #[test]
    fn a_dot_is_still_written() {
        let dot = grid(10, 10, |x, y| (4..6).contains(&x) && (4..6).contains(&y));
        let strokes = along_the_middle(&dot, (0, 0), 2.0, 1);
        assert_eq!(strokes.len(), 1);
        assert!(distance(strokes[0][0], *strokes[0].last().unwrap()) >= SHORTEST - 0.01);
    }

    /// Bars against middle lines for a page of writing: how many strokes each takes, and
    /// pictures of what each inks. `cargo test --release compare_with_bars -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn compare_with_bars() {
        use crate::note_layout::{place_exercises, WrittenLine};
        use crate::stroke_plan::{simulate, PenModel};
        let page_size = (1632, 2154);
        let lines = [WrittenLine { top: 100, bottom: 140, left: 100, right: 500 }];
        let text = "1. Puella rosam amat.\n2. Magistra puellam laudat.\n3. Mater filiam amat.\n4. Rosa in horto est pulchra.\n5. Puella librum legit, et nautae in insula habitant.";
        let svg = place_exercises(text, None, &lines).svg();
        let pen = PenModel::FINELINER_THIN;
        let bars: Vec<crate::pen::Stroke> = crate::stroke_plan::DrawingInParts::with_letters_filled(page_size).plan_more(&svg, &pen).unwrap().into_iter().flat_map(|(_, strokes)| strokes).collect();
        let pixmap = crate::util::render_svg(&svg, page_size.0, page_size.1).unwrap();
        let cells: Vec<Vec<bool>> = (0..page_size.1 as usize).map(|y| (0..page_size.0 as usize).map(|x| pixmap.pixels()[y * page_size.0 as usize + x].alpha() >= 128).collect()).collect();
        let middles = along_the_middle(&cells, (0, 0), 2.0, 1);
        let to_virtual = |(x, y): Point| (x * crate::device::VIRTUAL_WIDTH as f32 / page_size.0 as f32, y * crate::device::VIRTUAL_HEIGHT as f32 / page_size.1 as f32);
        let middle_strokes: Vec<crate::pen::Stroke> = middles.iter().map(|line| crate::pen::Stroke { points: line.iter().map(|&p| to_virtual(p)).collect(), pressure: crate::pen::FULL_PRESSURE }).collect();
        println!("bars: {} strokes, {} points", bars.len(), bars.iter().map(|s| s.points.len()).sum::<usize>());
        for (name, model) in [("fineliner", PenModel::FINELINER_THIN), ("marker thin", PenModel::marker(0)), ("marker medium", PenModel::marker(1)), ("marker thick", PenModel::marker(2))] {
            let strokes = crate::stroke_plan::plan_strokes(&svg, page_size, &model).unwrap();
            println!("{name}: {} strokes, {} points", strokes.len(), strokes.iter().map(|s| s.points.len()).sum::<usize>());
            let out = std::env::var("COMPARE_OUT").unwrap_or_else(|_| "/tmp".to_string());
            let inked = simulate(&strokes, page_size, &model);
            let mut image = image::GrayImage::new(page_size.0, 520);
            for y in 0..520 {
                for x in 0..page_size.0 {
                    image.put_pixel(x, y, image::Luma([if inked[y as usize + 250][x as usize] { 0 } else { 255 }]));
                }
            }
            image.save(format!("{out}/sim-{}.png", name.replace(' ', "-"))).unwrap();
        }
        println!("middles: {} strokes, {} points", middle_strokes.len(), middle_strokes.iter().map(|s| s.points.len()).sum::<usize>());
        let out = std::env::var("COMPARE_OUT").unwrap_or_else(|_| "/tmp".to_string());
        for (name, strokes) in [("bars", &bars), ("middles", &middle_strokes)] {
            let inked = simulate(strokes, page_size, &pen);
            let mut image = image::GrayImage::new(page_size.0, 520);
            for y in 0..520 {
                for x in 0..page_size.0 {
                    image.put_pixel(x, y, image::Luma([if inked[y as usize + 250][x as usize] { 0 } else { 255 }]));
                }
            }
            image.save(format!("{out}/{name}.png")).unwrap();
        }
    }

    #[test]
    fn a_note_is_written_in_a_few_strokes_a_letter() {
        use crate::stroke_plan::{plan_strokes, DrawingInParts, PenModel};
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="768" height="1024"><text x="100" y="200" font-family="Nimbus Mono PS" font-weight="bold" font-size="28" fill="black">Puella rosam amat</text><rect x="100" y="300" width="200" height="6" fill="black"/></svg>"#;
        let pen = PenModel::FINELINER_THIN;
        let page_size = (1632, 2154);
        let along = plan_strokes(svg, page_size, &pen).unwrap();
        let filled: Vec<_> = DrawingInParts::with_letters_filled(page_size).plan_more(svg, &pen).unwrap().into_iter().flat_map(|(_, strokes)| strokes).collect();
        assert!(along.len() * 2 < filled.len(), "{} strokes along the middle, {} filled", along.len(), filled.len());
        // The rule under it is still filled in, with bars
        assert!(along.iter().any(|stroke| stroke.points.iter().all(|&(_, y)| (299.0..=307.0).contains(&y))));
    }

    #[test]
    fn text_is_told_apart_from_the_rest() {
        let svg = r#"<svg width="10"><g transform="translate(5 5)"><text x="1">Hi</text><rect x="1" y="1"/><line x1="0"></line></g></svg>"#;
        assert_eq!(crate::stroke_plan::split_text(svg, true).unwrap(), r#"<svg width="10"><g transform="translate(5 5)"><text x="1">Hi</text></g></svg>"#);
        assert_eq!(crate::stroke_plan::split_text(svg, false).unwrap(), r#"<svg width="10"><g transform="translate(5 5)"><rect x="1" y="1"/><line x1="0"></line></g></svg>"#);
        assert!(crate::stroke_plan::split_text("<svg><rect/></svg>", true).is_none());
    }

    /// The strokes planned for a few small letters, each in its own colour, for looking at:
    /// `COMPARE_OUT=dir cargo test --release strokes_of_small_letters -- --ignored`
    #[test]
    #[ignore]
    fn strokes_of_small_letters() {
        use crate::stroke_plan::{plan_strokes, PenModel};
        let page_size = (1632, 2154);
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="768" height="1024"><text x="20" y="40" font-family="Nimbus Mono PS" font-weight="bold" font-size="18" fill="black">The innkeeper night He 1 11</text></svg>"#;
        let strokes = plan_strokes(svg, page_size, &PenModel::fineliner(1)).unwrap();
        let scale = 6.0;
        let (w, h) = (330.0 * 2.125, 30.0 * 2.1);
        let mut image = image::RgbImage::from_pixel((w * scale) as u32, (h * scale) as u32, image::Rgb([255, 255, 255]));
        let colours = [[220, 0, 0], [0, 140, 0], [0, 0, 220], [200, 120, 0], [150, 0, 150], [0, 150, 150]];
        for (index, stroke) in strokes.iter().enumerate() {
            let colour = image::Rgb(colours[index % colours.len()]);
            for pair in stroke.points.windows(2) {
                let to = |(x, y): (f32, f32)| ((x * 2.125 - 20.0 * 2.125 + 10.0) * scale, (y * 2.1035 - 20.0 * 2.1035) * scale);
                let (a, b) = (to(pair[0]), to(pair[1]));
                let steps = ((b.0 - a.0).hypot(b.1 - a.1) as usize).max(1);
                for step in 0..=steps {
                    let t = step as f32 / steps as f32;
                    let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                    for dx in -2..=2 {
                        for dy in -2..=2 {
                            let (px, py) = (x as i32 + dx, y as i32 + dy);
                            if px >= 0 && py >= 0 && (px as u32) < image.width() && (py as u32) < image.height() {
                                image.put_pixel(px as u32, py as u32, colour);
                            }
                        }
                    }
                }
            }
        }
        let out = std::env::var("COMPARE_OUT").unwrap_or_else(|_| "/tmp".to_string());
        image.save(format!("{out}/small-letters.png")).unwrap();
        println!("{} strokes", strokes.len());
    }
}
