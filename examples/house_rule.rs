//! Apply a hit point multiplier to a kept characters.json, as the house_rules tool does:
//! cargo run --release --example house_rule -- characters.json 10
//! Writes the changed characters.json next to it (.new) and prints each character's summary.
use ghostwriter::tabletop::Character;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (path, multiplier) = (&args[1], args[2].parse::<i32>()?);
    let mut all: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    for kept in &mut all {
        let mut character: Character = serde_json::from_value(kept["character"].clone())?;
        character.with_hit_point_multiplier(multiplier);
        println!("{}", character.summary());
        kept["character"] = serde_json::to_value(&character)?;
    }
    std::fs::write(format!("{path}.new"), serde_json::to_string_pretty(&all)?)?;
    Ok(())
}
