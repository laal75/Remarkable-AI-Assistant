//! Part of a character's level path as an SVG of the screen, for finishing one drawn before:
//!   cargo run --release --example progression_part -- <out.svg> <class> <level reached> <name> <levels below or at> <page moved up px>
use ghostwriter::tabletop::{Character, CharacterRequest};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let class = ghostwriter::srd::class(&args[2]).ok_or_else(|| anyhow::anyhow!("no class"))?;
    let level: u32 = args[3].parse()?;
    let character = Character::roll(CharacterRequest { name: args[4].clone(), class: class.name.clone(), level, scores: Some([16, 10, 11, 10, 8, 13]), ..Default::default() });
    let up_to: usize = args[5].parse()?;
    let moved: f32 = args[6].parse()?;
    let pieces = ghostwriter::progression::pieces(class, Some(&character), 40.0);
    // Pieces: the title, then levels 20 down to 1
    let wanted: Vec<&ghostwriter::progression::Piece> = pieces.iter().enumerate().filter(|(index, _)| *index > 0 && 21 - index <= up_to).map(|(_, piece)| piece).collect();
    for piece in &wanted {
        println!("{:.0}..{:.0} on the screen", piece.top - moved, piece.bottom - moved);
    }
    std::fs::write(&args[1], ghostwriter::progression::svg_of(&wanted, moved))?;
    Ok(())
}
