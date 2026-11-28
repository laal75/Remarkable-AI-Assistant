//! A picture of a page as ghostwriter would write on it, at one pixel to a page unit, for
//! seeing how it lays things out on the tablet it is built for:
//!   cargo run --release --example page_preview -- out.png            (Paper Pro)
//!   cargo run --release --features move --example page_preview -- out.png   (Paper Pro Move)
use ghostwriter::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};
use ghostwriter::marking::{place_marks, AnswerMark};
use ghostwriter::note_layout::{find_lines, place_note, NoteKind};

fn main() -> anyhow::Result<()> {
    let out = std::env::args().nth(1).unwrap_or_else(|| "page_preview.png".into());
    // The writer's handwriting, as grey bars: a question, then three answers to mark
    let writing: Vec<(u32, u32, u32, u32)> = vec![(80, 90, 300, 118), (80, 160, 220, 186), (80, 210, 250, 236), (80, 260, 200, 286)];
    let inked = |x: u32, y: u32| writing.iter().any(|&(l, t, r, b)| x >= l && x <= r && y >= t && y <= b);
    let lines = find_lines(inked);
    let rows = lines[1..].to_vec();
    let mark = |item: &str, near_y: u32, right: bool, fix: &str| AnswerMark { item: item.into(), near_y, right, fix: fix.into() };
    let marks = place_marks(&[mark("1", rows[0].middle(), true, ""), mark("2", rows[1].middle(), false, "amat"), mark("3", rows[2].middle(), true, "")], &rows, &lines);
    let answer = place_note(NoteKind::Answer, "Well done! Three more:\n4. The girl sings.\n5. The horse runs.\n6. We love the moon.", None, &lines);

    let mut svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{VIRTUAL_HEIGHT}">"#);
    for (l, t, r, b) in &writing {
        svg.push_str(&format!(r##"<rect x="{l}" y="{t}" width="{}" height="{}" fill="#000"/>"##, r - l, b - t));
    }
    let inner = |s: String| s.split_once('>').map(|(_, rest)| rest.trim_end_matches("</svg>").to_string()).unwrap_or_default();
    svg.push_str(&inner(marks.svg()));
    svg.push_str(&inner(answer.svg()));
    svg.push_str("</svg>");

    let bitmap = ghostwriter::util::svg_to_bitmap(&svg, VIRTUAL_WIDTH, VIRTUAL_HEIGHT)?;
    let mut image = image::GrayImage::from_pixel(VIRTUAL_WIDTH, VIRTUAL_HEIGHT, image::Luma([255]));
    for (y, row) in bitmap.iter().enumerate() {
        for (x, &ink) in row.iter().enumerate() {
            if ink {
                image.put_pixel(x as u32, y as u32, image::Luma([0]));
            }
        }
    }
    // The page's edge
    for x in 0..VIRTUAL_WIDTH {
        image.put_pixel(x, 0, image::Luma([0]));
        image.put_pixel(x, VIRTUAL_HEIGHT - 1, image::Luma([0]));
    }
    for y in 0..VIRTUAL_HEIGHT {
        image.put_pixel(0, y, image::Luma([0]));
        image.put_pixel(VIRTUAL_WIDTH - 1, y, image::Luma([0]));
    }
    image.save(&out)?;
    println!("{out}: {VIRTUAL_WIDTH} x {VIRTUAL_HEIGHT}, answer font {} in {} lines, marks {} ticks {} words", answer.font_size, answer.lines.len(), marks.ticks.len(), marks.texts.len());
    Ok(())
}
