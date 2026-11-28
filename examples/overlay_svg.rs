//! A page with what ghostwriter would write on it: `overlay_svg page.png written.svg out.png`.
//! The page is drawn in black, what is written in blue, at twice the page's units.
use ghostwriter::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (page, svg, out) = (&args[1], &args[2], &args[3]);
    let scale = 2;
    let page = image::open(page)?.resize_exact(VIRTUAL_WIDTH * scale, VIRTUAL_HEIGHT * scale, image::imageops::FilterType::Nearest).to_rgb8();
    let written = ghostwriter::util::svg_to_bitmap(&std::fs::read_to_string(svg)?, VIRTUAL_WIDTH * scale, VIRTUAL_HEIGHT * scale)?;
    let mut image = page;
    for (y, row) in written.iter().enumerate() {
        for (x, &ink) in row.iter().enumerate() {
            if ink {
                image.put_pixel(x as u32, y as u32, image::Rgb([20, 70, 200]));
            }
        }
    }
    image.save(out)?;
    Ok(())
}
