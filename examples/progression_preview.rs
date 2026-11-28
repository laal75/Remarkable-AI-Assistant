//! A picture of the level path (skill tree) ghostwriter draws, all of it, as tall as it is:
//!   cargo run --release --example progression_preview -- out.png [class] [level]
use ghostwriter::device::VIRTUAL_WIDTH;
use ghostwriter::tabletop::{Character, CharacterRequest};

fn main() -> anyhow::Result<()> {
    let out = std::env::args().nth(1).unwrap_or_else(|| "progression_preview.png".into());
    let class_name = std::env::args().nth(2).unwrap_or_else(|| "Paladin".into());
    let level: u32 = std::env::args().nth(3).and_then(|level| level.parse().ok()).unwrap_or(1);
    let class = ghostwriter::srd::class(&class_name).ok_or_else(|| anyhow::anyhow!("no class {class_name}"))?;
    let character = Character::roll(CharacterRequest { name: "Zextres".into(), class: class.name.clone(), level, scores: Some([16, 10, 11, 10, 8, 13]), ..Default::default() });
    let pieces = ghostwriter::progression::pieces(class, Some(&character), 40.0);
    let height = pieces.last().map(|piece| piece.bottom as u32 + 20).unwrap_or(1024);
    let body: String = pieces.iter().map(|piece| piece.body.as_str()).collect();
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{VIRTUAL_WIDTH}" height="{height}">{body}</svg>"#);
    println!("{} px tall ({} screens of 1024)", height, height as f32 / 1024.0);
    let bitmap = ghostwriter::util::svg_to_bitmap(&svg, VIRTUAL_WIDTH, height)?;
    let mut image = image::GrayImage::from_pixel(VIRTUAL_WIDTH, height, image::Luma([255]));
    for (y, row) in bitmap.iter().enumerate() {
        for (x, &ink) in row.iter().enumerate() {
            if ink {
                image.put_pixel(x as u32, y as u32, image::Luma([0]));
            }
        }
    }
    // Where the first screen ends
    for x in 0..VIRTUAL_WIDTH {
        if x % 8 < 4 {
            image.put_pixel(x, 1023.min(height - 1), image::Luma([150]));
        }
    }
    image.save(&out)?;
    Ok(())
}
