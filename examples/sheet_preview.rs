//! A picture of the character sheet ghostwriter draws on an empty notebook page, filled in with
//! a character, at twice the page's units (as it is drawn):
//!   cargo run --release --example sheet_preview -- out.png [empty]
use ghostwriter::device::{VIRTUAL_HEIGHT, VIRTUAL_WIDTH};
use ghostwriter::note_layout::WrittenLine;
use ghostwriter::tabletop::{Character, CharacterRequest, Weapon};

fn main() -> anyhow::Result<()> {
    let out = std::env::args().nth(1).unwrap_or_else(|| "sheet_preview.png".into());
    let empty = std::env::args().nth(2).is_some_and(|arg| arg == "empty");
    // The request, written at the top of the page
    let request = WrittenLine { top: 64, bottom: 100, left: 80, right: 520 };
    let (fit, short_by) = ghostwriter::drawn_sheet::place(&[request]);
    println!("Sheet at {fit:?}; {short_by} px short");
    let character = Character::roll(CharacterRequest {
        name: "Thora Ironheart".into(),
        race: "Hill dwarf".into(),
        class: "Cleric".into(),
        level: 1,
        background: "Acolyte".into(),
        alignment: "Lawful good".into(),
        scores: Some([14, 10, 16, 8, 16, 12]),
        skills: vec!["Medicine".into(), "Religion".into(), "Insight".into()],
        weapons: vec![
            Weapon { name: "Warhammer".into(), ability: "STR".into(), damage: "1d8 bludgeoning".into() },
            Weapon { name: "Light crossbow".into(), ability: "DEX".into(), damage: "1d8 piercing".into() },
        ],
        equipment: vec!["Chain mail".into(), "Shield".into(), "Holy symbol".into(), "Priest's pack".into()],
        features: vec!["Darkvision 60 ft".into(), "Dwarven resilience".into(), "Spellcasting (Wisdom)".into(), "Divine domain: Life".into()],
        languages: vec!["Common".into(), "Dwarvish".into()],
        proficiencies: vec!["All armour, shields".into(), "Simple weapons".into()],
        personality: "I quote holy texts in almost every situation.".into(),
        ideals: "Faith: the gods guide my hammer.".into(),
        bonds: "My clan's temple was burned; I will rebuild it.".into(),
        flaws: "I trust no one who is not a dwarf.".into(),
        armor_class: Some(18),
        speed: Some(25),
        gold: Some(15),
        ..Default::default()
    });
    let svg = ghostwriter::drawn_sheet::svg(&fit, (!empty).then_some(&character));
    // The SVG too, beside the picture
    let svg_out = format!("{out}.svg");
    std::fs::write(&svg_out, &svg)?;
    let scale = 2;
    let bitmap = ghostwriter::util::svg_to_bitmap(&svg, VIRTUAL_WIDTH * scale, VIRTUAL_HEIGHT * scale)?;
    let mut image = image::GrayImage::from_pixel(VIRTUAL_WIDTH * scale, VIRTUAL_HEIGHT * scale, image::Luma([255]));
    for (y, row) in bitmap.iter().enumerate() {
        for (x, &ink) in row.iter().enumerate() {
            if ink {
                image.put_pixel(x as u32, y as u32, image::Luma([0]));
            }
        }
    }
    // The request, as a grey bar
    for y in request.top * scale..request.bottom * scale {
        for x in request.left * scale..request.right * scale {
            image.put_pixel(x, y, image::Luma([170]));
        }
    }
    image.save(&out)?;
    println!("Wrote {out}");
    Ok(())
}
