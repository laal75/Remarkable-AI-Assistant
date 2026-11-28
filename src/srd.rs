//! The rules' tables, from the System Reference Document 5.1 by Wizards of the Coast LLC
//! (licensed under CC-BY-4.0), as the 5e-database project has them (MIT), made compact by
//! tools/srd_tables.py: every spell, each class level by level (features, spell slots), and
//! features, conditions, equipment, magic items and rules sections to look up by name.
//! The monsters are in rolls.rs.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Spell {
    pub name: String,
    /// 0 for a cantrip
    pub level: u32,
    pub school: String,
    pub classes: Vec<String>,
    pub casting_time: String,
    pub range: String,
    pub components: String,
    pub duration: String,
    pub concentration: bool,
    pub ritual: bool,
    pub text: String,
    pub higher: String,
    pub damage_type: String,
    /// Damage dice by the slot level it is cast with
    pub damage_at_slot: BTreeMap<String, String>,
    /// A cantrip's damage dice by the caster's level (from 1, 5, 11, 17)
    pub damage_at_level: BTreeMap<String, String>,
    /// Healing by slot level: "1d8 + MOD", the spellcasting modifier added
    pub heal_at_slot: BTreeMap<String, String>,
    /// The saving throw's ability (DEX), if the targets make one
    pub save: String,
    /// "half" or "none": what a successful save leaves
    pub save_success: String,
    /// "ranged" or "melee", for a spell attack
    pub attack: String,
}

impl Spell {
    /// The damage dice cast with a slot of this level (or, a cantrip, by the caster's level)
    pub fn damage(&self, slot: u32, caster_level: u32) -> Option<String> {
        let at = if self.level == 0 { &self.damage_at_level } else { &self.damage_at_slot };
        let by = if self.level == 0 { caster_level } else { slot };
        at.iter().filter(|(level, _)| level.parse::<u32>().is_ok_and(|level| level <= by)).max_by_key(|(level, _)| level.parse::<u32>().unwrap_or(0)).map(|(_, dice)| dice.clone())
    }

    /// The healing dice cast with a slot of this level, the spellcasting modifier added
    pub fn healing(&self, slot: u32, modifier: i32) -> Option<String> {
        let dice = self.heal_at_slot.iter().filter(|(level, _)| level.parse::<u32>().is_ok_and(|level| level <= slot)).max_by_key(|(level, _)| level.parse::<u32>().unwrap_or(0)).map(|(_, dice)| dice.clone())?;
        Some(dice.replace(" + MOD", &crate::tabletop::signed(modifier)).replace("MOD", &modifier.to_string()).replace(' ', ""))
    }

    /// The spell in a few lines, for the model
    pub fn for_prompt(&self) -> String {
        let level = if self.level == 0 { format!("{} cantrip", self.school) } else { format!("level {} {}", self.level, self.school.to_lowercase()) };
        let mut text = format!(
            "{} ({level}{}{}): {}; range {}; {}; {}{}. Classes: {}.\n{}",
            self.name,
            if self.ritual { ", ritual" } else { "" },
            if self.concentration { ", concentration" } else { "" },
            self.casting_time,
            self.range,
            self.components,
            self.duration,
            if self.concentration { " (concentration)" } else { "" },
            self.classes.join(", "),
            self.text
        );
        if !self.higher.is_empty() {
            text.push_str(&format!("\nAt higher levels: {}", self.higher));
        }
        text
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ClassLevel {
    pub prof: i32,
    pub features: Vec<String>,
    /// Spell slots of levels 1 to 9
    pub slots: [u32; 9],
    pub cantrips: u32,
    pub spells_known: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ClassTable {
    pub name: String,
    pub hit_die: u32,
    /// The spellcasting ability (CHA), if the class casts spells
    pub spellcasting: String,
    pub levels: BTreeMap<String, ClassLevel>,
    /// The subclasses in the rules (one a class in the SRD), with their features by level
    pub subclasses: Vec<Subclass>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Subclass {
    pub name: String,
    pub levels: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Entry {
    /// feature, condition, item, magic item, rule, trait
    pub kind: String,
    pub name: String,
    pub about: String,
    pub text: String,
}

fn table<T: for<'de> Deserialize<'de> + Default>(file: &str, key: &str) -> T {
    crate::embedded_assets::load_config(file)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|json| serde_json::from_value(json[key].clone()).ok())
        .unwrap_or_default()
}

pub fn spells() -> &'static [Spell] {
    static SPELLS: OnceLock<Vec<Spell>> = OnceLock::new();
    SPELLS.get_or_init(|| table("srd_spells.json", "spells"))
}

pub fn classes() -> &'static [ClassTable] {
    static CLASSES: OnceLock<Vec<ClassTable>> = OnceLock::new();
    CLASSES.get_or_init(|| table("srd_classes.json", "classes"))
}

pub fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| table("srd_rules.json", "entries"))
}

fn simple(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The one of these named `name`: by its whole name, or else the longest named in it, or that
/// has it in its name
fn find<'a, T>(all: &'a [T], name: &str, name_of: impl Fn(&T) -> &str) -> Option<&'a T> {
    let wanted = simple(name);
    if wanted.is_empty() {
        return None;
    }
    all.iter()
        .find(|item| simple(name_of(item)) == wanted)
        .or_else(|| all.iter().filter(|item| { let known = simple(name_of(item)); !known.is_empty() && format!(" {wanted} ").contains(&format!(" {known} ")) }).max_by_key(|item| name_of(item).len()))
        .or_else(|| all.iter().filter(|item| simple(name_of(item)).contains(&wanted)).min_by_key(|item| name_of(item).len()))
}

/// The spell of this name ("fireball", "Cast Cure Wounds")
pub fn spell(name: &str) -> Option<&'static Spell> {
    find(spells(), name, |spell| &spell.name)
}

/// A class's table, by the character's class ("Paladin", "Oath of Devotion paladin")
pub fn class(name: &str) -> Option<&'static ClassTable> {
    let name = name.to_lowercase();
    classes().iter().find(|class| name.contains(&class.name.to_lowercase()))
}

impl ClassTable {
    pub fn at(&self, level: u32) -> Option<&ClassLevel> {
        self.levels.get(&level.clamp(1, 20).to_string())
    }

    /// The class features gained at each level up to this one
    pub fn features_up_to(&self, level: u32) -> Vec<(u32, String)> {
        (1..=level.clamp(1, 20)).flat_map(|at| self.at(at).map(|row| row.features.iter().map(move |feature| (at, feature.clone())).collect::<Vec<_>>()).unwrap_or_default()).collect()
    }

    /// The level a class feature of this name comes at, if it is one of the class's
    pub fn level_of(&self, feature: &str) -> Option<u32> {
        let wanted = simple(feature);
        (1..=20).find(|&at| {
            self.at(at).is_some_and(|row| {
                row.features.iter().any(|known| {
                    let known = simple(known.split(':').next().unwrap_or(known));
                    known.len() > 3 && (wanted == known || wanted.starts_with(&format!("{known} ")) || wanted.contains(&known))
                })
            })
        })
    }
}

/// Something to look up by name, of a kind (spell, monster, feature, condition, item, magic
/// item, rule) or any: its rules text, cut to `most` characters
pub fn look_up(kind: &str, name: &str, most: usize) -> Option<String> {
    let kind = kind.trim().to_lowercase();
    let cut = |text: String| -> String {
        if text.chars().count() <= most {
            return text;
        }
        let cut: String = text.chars().take(most).collect();
        format!("{cut}...")
    };
    if kind.is_empty() || kind == "spell" {
        if let Some(spell) = spell(name) {
            return Some(cut(spell.for_prompt()));
        }
    }
    if kind.is_empty() || kind == "monster" || kind == "creature" {
        if let Some(monster) = crate::rolls::monster(name) {
            return Some(cut(crate::rolls::monster_line(monster)));
        }
    }
    let of_kind: Vec<&Entry> = entries().iter().filter(|entry| kind.is_empty() || entry.kind == kind || (kind == "item" && entry.kind == "magic item")).collect();
    let entry = find(&of_kind, name, |entry| &entry.name)?;
    Some(cut(format!("{} ({}, {}):\n{}", entry.name, entry.kind, entry.about, entry.text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spells_have_their_dice_by_slot_and_level() {
        let fireball = spell("fireball").unwrap();
        assert_eq!((fireball.level, fireball.save.as_str(), fireball.save_success.as_str()), (3, "DEX", "half"));
        assert_eq!(fireball.damage(3, 5).as_deref(), Some("8d6"));
        assert_eq!(fireball.damage(5, 9).as_deref(), Some("10d6"));
        let fire_bolt = spell("Fire Bolt").unwrap();
        assert_eq!(fire_bolt.damage(0, 4).as_deref(), Some("1d10"));
        assert_eq!(fire_bolt.damage(0, 11).as_deref(), Some("3d10"));
        assert_eq!(spell("cure wounds").unwrap().healing(2, 3).as_deref(), Some("2d8+3"));
        assert_eq!(spell("I cast Healing Word on him").unwrap().name, "Healing Word");
    }

    #[test]
    fn classes_have_their_slots_and_features_by_level() {
        let paladin = class("Paladin").unwrap();
        assert_eq!(paladin.at(1).unwrap().slots[0], 0);
        assert_eq!(paladin.at(2).unwrap().slots[0], 2);
        assert_eq!(&paladin.at(5).unwrap().slots[..2], &[4, 2]);
        assert_eq!(paladin.level_of("Divine Smite"), Some(2));
        assert_eq!(paladin.level_of("Channel Divinity: Smite"), Some(3));
        assert_eq!(paladin.level_of("Fighting Style: Defense (+1 AC)"), Some(2));
        assert_eq!(paladin.level_of("Lay on Hands 5 HP"), Some(1));
        assert_eq!(paladin.level_of("Holy symbol"), None);
    }

    #[test]
    fn rules_are_looked_up_by_name() {
        assert!(look_up("condition", "poisoned", 2000).unwrap().contains("disadvantage"));
        assert!(look_up("", "Bag of Holding", 2000).unwrap().contains("magic item"));
        assert!(look_up("spell", "shield", 2000).unwrap().contains("reaction"));
        assert!(look_up("monster", "owlbear", 2000).unwrap().contains("Owlbear"));
    }
}
