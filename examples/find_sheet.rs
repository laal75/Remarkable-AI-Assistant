//! Where the drawn character sheet is in a screenshot (any size: scaled to the virtual page),
//! looked for at each zoom given, anywhere on the screen:
//!   cargo run --release --example find_sheet -- shot.png 1.11 2.22
use ghostwriter::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};
use ghostwriter::official_sheet::{find_sheet_near, SheetFit};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let image = image::open(&args[1])?.to_luma8();
    let image = image::imageops::resize(&image, VIRTUAL_WIDTH, VIRTUAL_HEIGHT, image::imageops::FilterType::Triangle);
    let inked = |x: u32, y: u32| image.get_pixel_checked(x, y).is_some_and(|pixel| pixel[0] < 160);
    for scale in args[2..].iter().filter_map(|scale| scale.parse::<f32>().ok()) {
        // Anywhere: from well off the screen to the left and top, to the screen's own middle
        let span_x = (612.0 * scale) as i32;
        let span_y = (780.0 * scale) as i32;
        let expected = SheetFit { scale, left: (VIRTUAL_WIDTH as i32 / 2 - span_x / 2) as f32, top: (VIRTUAL_HEIGHT as i32 / 2 - span_y / 2) as f32, score: 0.0, drawn: true };
        let found = find_sheet_near(&expected, inked, (span_x / 2 + 100, span_y / 2 + 200));
        println!("at scale {scale}: {found:?}");
    }
    Ok(())
}
