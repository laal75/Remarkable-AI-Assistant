//! Rolls as the rules of Dungeons & Dragons 5th edition have them: the modifier from the
//! character sheet (or a monster's statistics), advantage and disadvantage, critical hits and
//! misses on attacks, doubled dice for critical damage, and the number to beat from what the
//! roll is against (an armour class, a passive Perception). The dice are rolled for real.
//!
//! The monsters' statistics are from the System Reference Document 5.1 (Wizards of the Coast),
//! licensed under CC-BY-4.0: all of them in prompts/srd_monsters.json (made by
//! tools/srd_tables.py), the common ones named in prompts/monsters_srd.json.

use crate::tabletop::{ability, modifier, roll_die, signed, Character, Dice, SKILLS};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct MonsterAttack {
    pub name: String,
    pub bonus: i32,
    pub damage: String,
}

/// A monster's statistics, as much as rolls need
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Monster {
    pub name: String,
    pub ac: i32,
    pub hp: i32,
    /// Dexterity modifier: initiative
    pub dex: i32,
    pub passive_perception: i32,
    /// Stealth bonus
    pub stealth: i32,
    pub xp: u32,
    pub attacks: Vec<MonsterAttack>,
    /// Challenge rating
    #[serde(default)]
    pub cr: f32,
    /// Size and type: "Small humanoid"
    #[serde(default)]
    pub kind: String,
    /// Multiattack, traits, other actions, resistances and immunities, in a line
    #[serde(default)]
    pub notes: String,
    /// Saving throw bonuses, by ability (DEX)
    #[serde(default)]
    pub saves: std::collections::BTreeMap<String, i32>,
    /// Other names the story calls it by ("the beast"): a campaign's own creatures only
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Its special abilities with a saving throw (a breath weapon, a glare), some recharging
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub specials: Vec<Special>,
}

/// A special ability its targets make a saving throw against
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Special {
    pub name: String,
    /// It comes back on a d6 roll of this or more at the start of its turn (5: "Recharge 5-6");
    /// 0 if it can be used every turn
    pub recharge: u32,
    /// The saving throw: STR, DEX, CON, INT, WIS or CHA
    pub save: String,
    pub dc: i32,
    /// Its damage, e.g. "4d8 fire" (may be none)
    pub damage: String,
    /// Half damage on a saved throw (else none)
    pub half_on_save: bool,
    /// A condition on those who fail ("frightened")
    pub effect: String,
}

/// The attacks a monster makes with its Multiattack, by name ("The bear makes two attacks: one
/// with its bite and one with its claws": Bite, Claws); none if it has no Multiattack
pub fn multiattack(monster: &Monster) -> Vec<String> {
    let Some(sentence) = monster.notes.split(';').map(|part| part.trim().to_lowercase()).find(|part| part.starts_with("multiattack") || (part.contains("makes") && part.contains("attack"))) else {
        return Vec::new();
    };
    let number = |word: &str| match word {
        "one" | "a" | "an" => Some(1),
        "two" | "twice" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        _ => None,
    };
    let attack_named = |word: &str| -> Option<String> {
        let word = word.trim_end_matches(|c: char| !c.is_alphanumeric());
        let singular = word.trim_end_matches('s');
        monster.attacks.iter().find(|attack| {
            let name = attack.name.to_lowercase();
            !singular.is_empty() && (name == word || name == singular || name.trim_end_matches('s') == singular || name.split_whitespace().any(|part| part == word || part.trim_end_matches('s') == singular))
        }).map(|attack| attack.name.clone())
    };
    let words: Vec<&str> = sentence.split(|c: char| !c.is_alphanumeric() && c != '-').filter(|word| !word.is_empty()).collect();
    let mut attacks = Vec::new();
    // "one with its bite and two with its claws"
    for (at, word) in words.iter().enumerate() {
        if let (Some(count), Some(&"with"), Some(&"its")) = (number(word), words.get(at + 1), words.get(at + 2)) {
            if let Some(name) = words.get(at + 3).and_then(|word| attack_named(word)) {
                attacks.extend(std::iter::repeat_n(name, count));
            }
        }
    }
    if attacks.is_empty() {
        // "makes three tentacle attacks", "makes two attacks"
        if let Some(at) = words.iter().position(|word| *word == "makes") {
            if let Some(count) = words.get(at + 1).and_then(|word| number(word)) {
                let named = words.get(at + 2).filter(|word| !word.starts_with("attack") && !matches!(**word, "melee" | "ranged" | "weapon")).and_then(|word| attack_named(word));
                if let Some(name) = named.or_else(|| monster.attacks.first().map(|attack| attack.name.clone())) {
                    attacks.extend(std::iter::repeat_n(name, count));
                }
            }
        }
    }
    if attacks.is_empty() {
        // "Multiattack: Bite and Claws"
        attacks = monster.attacks.iter().filter(|attack| sentence.contains(&attack.name.to_lowercase())).map(|attack| attack.name.clone()).collect();
    }
    attacks.truncate(6);
    attacks
}

fn monster_table(file: &str) -> Vec<Monster> {
    crate::embedded_assets::load_config(file)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|json| serde_json::from_value(json["monsters"].clone()).ok())
        .unwrap_or_default()
}

/// Every monster of the rules
pub fn monsters() -> &'static [Monster] {
    static MONSTERS: OnceLock<Vec<Monster>> = OnceLock::new();
    MONSTERS.get_or_init(|| {
        let all = monster_table("srd_monsters.json");
        if all.is_empty() { monster_table("monsters_srd.json") } else { all }
    })
}

/// The monsters met most often at low levels, whose statistics the model is always shown
fn common_monsters() -> Vec<&'static Monster> {
    static COMMON: OnceLock<Vec<String>> = OnceLock::new();
    let names = COMMON.get_or_init(|| monster_table("monsters_srd.json").into_iter().map(|monster| monster.name).collect());
    monsters().iter().filter(|monster| names.iter().any(|name| name.eq_ignore_ascii_case(&monster.name))).collect()
}

/// A challenge rating as the rules write it: 1/4
pub fn challenge(cr: f32) -> String {
    match cr {
        cr if cr == 0.125 => "1/8".to_string(),
        cr if cr == 0.25 => "1/4".to_string(),
        cr if cr == 0.5 => "1/2".to_string(),
        cr => format!("{}", cr as u32),
    }
}

/// A monster's statistics in a line, for the model
pub fn monster_line(monster: &Monster) -> String {
    let attacks: Vec<String> = monster.attacks.iter().map(|attack| format!("{} {} ({})", attack.name, signed(attack.bonus), attack.damage)).collect();
    let mut line = format!(
        "{}: AC {}, HP {}, initiative {}, passive Perception {}, Stealth {}, XP {}; {}",
        monster.name,
        monster.ac,
        monster.hp,
        signed(monster.dex),
        monster.passive_perception,
        signed(monster.stealth),
        monster.xp,
        attacks.join(", ")
    );
    if !monster.kind.is_empty() {
        line.push_str(&format!("; {}, CR {}", monster.kind, challenge(monster.cr)));
    }
    if !monster.notes.is_empty() {
        line.push_str(&format!("; {}", monster.notes));
    }
    for special in &monster.specials {
        line.push_str(&format!(
            "; special: {}{} - DC {} {} save{}{}",
            special.name,
            if special.recharge > 0 { format!(" (recharge {}-6)", special.recharge) } else { String::new() },
            special.dc,
            special.save,
            if special.damage.is_empty() { String::new() } else { format!(", {}{}", special.damage, if special.half_on_save { " (half on a save)" } else { "" }) },
            if special.effect.is_empty() { String::new() } else { format!(", {} on a failed save", special.effect) }
        ));
    }
    line
}

/// Whether `name` (lower case) has `known` in it, at word boundaries, or its plural
fn names(name: &str, known: &str) -> bool {
    let known = known.trim().to_lowercase();
    !known.is_empty()
        && name.match_indices(&known).any(|(at, _)| {
            let before = name[..at].chars().last().is_none_or(|c| !c.is_alphanumeric());
            let rest = &name[at + known.len()..];
            let rest = rest.strip_prefix("es").or_else(|| rest.strip_prefix('s')).unwrap_or(rest);
            before && rest.chars().next().is_none_or(|c| !c.is_alphanumeric())
        })
}

/// The open campaign's (or notebook's) own creatures, made for its story (make_creature): found
/// before the rules' monsters, by their names or what the story calls them
static CREATURES: std::sync::Mutex<Vec<&'static Monster>> = std::sync::Mutex::new(Vec::new());

/// These are the creatures of the game being played now
pub fn set_creatures(creatures: &[Monster]) {
    let mut kept = CREATURES.lock().unwrap();
    // Each kept once for good (a few, small): the same ones again are not kept again
    let mut now = Vec::new();
    for creature in creatures {
        match kept.iter().find(|known| **known == creature) {
            Some(known) => now.push(*known),
            None => now.push(&*Box::leak(Box::new(creature.clone()))),
        }
    }
    *kept = now;
}

/// A creature as make_creature gives it: the monster it is based on (if the rules have it),
/// changed by whatever else is given. None without a name, or with no attack at all.
pub fn creature_from(arguments: &serde_json::Value) -> Option<Monster> {
    let name = arguments["name"].as_str().map(str::trim).filter(|name| !name.is_empty())?.to_string();
    let based_on = arguments["based_on"].as_str().and_then(|based_on| monsters().iter().filter(|monster| names(&based_on.to_lowercase(), &monster.name)).max_by_key(|monster| monster.name.len()));
    let mut creature = based_on.cloned().unwrap_or_default();
    creature.name = name;
    let number = |field: &str| arguments[field].as_i64().map(|value| value.clamp(-10, 1000) as i32);
    if let Some(kind) = arguments["kind"].as_str().map(str::trim).filter(|kind| !kind.is_empty()) {
        creature.kind = kind.to_string();
    }
    if let Some(cr) = arguments["cr"].as_f64() {
        creature.cr = cr.clamp(0.0, 30.0) as f32;
    }
    creature.ac = number("ac").map(|ac| ac.clamp(5, 30)).unwrap_or(if creature.ac > 0 { creature.ac } else { 12 });
    creature.hp = number("hp").map(|hp| hp.max(1)).unwrap_or(if creature.hp > 0 { creature.hp } else { 10 });
    if let Some(dex) = number("initiative") {
        creature.dex = dex.clamp(-5, 10);
    }
    if let Some(perception) = number("passive_perception") {
        creature.passive_perception = perception.clamp(1, 30);
    } else if creature.passive_perception == 0 {
        creature.passive_perception = 10;
    }
    if let Some(stealth) = number("stealth") {
        creature.stealth = stealth.clamp(-5, 15);
    }
    if let Some(xp) = arguments["xp"].as_u64() {
        creature.xp = xp.min(100_000) as u32;
    }
    let attacks: Vec<MonsterAttack> = arguments["attacks"]
        .as_array()
        .map(|attacks| {
            attacks
                .iter()
                .filter_map(|attack| {
                    let name = attack["name"].as_str().map(str::trim).filter(|name| !name.is_empty())?.to_string();
                    let damage = attack["damage"].as_str().map(str::trim).filter(|damage| !damage.is_empty())?.to_string();
                    Some(MonsterAttack { name, bonus: attack["bonus"].as_i64().unwrap_or(3).clamp(-5, 20) as i32, damage })
                })
                .collect()
        })
        .unwrap_or_default();
    if !attacks.is_empty() {
        creature.attacks = attacks;
    }
    if let Some(notes) = arguments["notes"].as_str().map(str::trim).filter(|notes| !notes.is_empty()) {
        creature.notes = notes.to_string();
    }
    if let Some(specials) = arguments["specials"].as_array() {
        creature.specials = specials
            .iter()
            .filter_map(|special| {
                let name = special["name"].as_str().map(str::trim).filter(|name| !name.is_empty())?.to_string();
                Some(Special {
                    name,
                    recharge: special["recharge"].as_u64().unwrap_or(0).min(6) as u32,
                    save: special["save"].as_str().unwrap_or("DEX").trim().to_uppercase(),
                    dc: special["dc"].as_i64().unwrap_or(12).clamp(5, 30) as i32,
                    damage: special["damage"].as_str().unwrap_or("").trim().to_string(),
                    half_on_save: special["half_on_save"].as_bool().unwrap_or(true),
                    effect: special["effect"].as_str().unwrap_or("").trim().to_string(),
                })
            })
            .collect();
    }
    creature.aliases = arguments["aliases"].as_array().map(|aliases| aliases.iter().filter_map(|alias| alias.as_str().map(str::trim).filter(|alias| alias.len() >= 3).map(str::to_string)).collect()).unwrap_or_default();
    (!creature.attacks.is_empty()).then_some(creature)
}

/// The game's own creatures
pub fn creatures() -> Vec<&'static Monster> {
    CREATURES.lock().unwrap().clone()
}

/// The monster a name is of: "goblin scout", "the goblins", "Goblin boss" (the longest name in
/// it); the game's own creatures first ("the beast")
pub fn monster(name: &str) -> Option<&'static Monster> {
    let name = name.to_lowercase();
    let own = creatures()
        .into_iter()
        .filter_map(|creature| std::iter::once(&creature.name).chain(&creature.aliases).filter(|known| names(&name, known)).map(|known| known.len()).max().map(|length| (creature, length)))
        .max_by_key(|(_, length)| *length)
        .map(|(creature, _)| creature);
    own.or_else(|| monsters().iter().filter(|monster| names(&name, &monster.name)).max_by_key(|monster| monster.name.len()))
}

/// The monsters' statistics, for the model: the common ones in full, the rest by name and
/// challenge rating (their statistics are used for rolls all the same, and can be looked up)
pub fn monsters_for_prompt() -> String {
    let common = common_monsters();
    let mut text: Vec<String> = common.iter().map(|monster| monster_line(monster)).collect();
    let mut by_challenge: std::collections::BTreeMap<u32, Vec<&str>> = std::collections::BTreeMap::new();
    for monster in monsters().iter().filter(|monster| !common.iter().any(|common| common.name == monster.name)) {
        by_challenge.entry((monster.cr * 8.0) as u32).or_default().push(&monster.name);
    }
    text.push("All the others in the rules, by challenge rating (roll_dice works out their attacks, AC and saves by name; look_up shows their statistics):".to_string());
    for (cr, names) in by_challenge {
        text.push(format!("CR {}: {}", challenge(cr as f32 / 8.0), names.join(", ")));
    }
    text.join("\n")
}

/// Who rolls, or is rolled against
#[derive(Debug, Clone)]
pub enum Who {
    Character(Box<Character>),
    Monster(&'static Monster),
    /// Someone not known: a name only
    Other(String),
}

impl Who {
    pub fn name(&self) -> String {
        match self {
            Who::Character(character) => character.request.name.clone(),
            Who::Monster(monster) => monster.name.clone(),
            Who::Other(name) => name.clone(),
        }
    }

    fn armour_class(&self) -> Option<i32> {
        match self {
            Who::Character(character) => Some(character.armor_class as i32),
            Who::Monster(monster) => Some(monster.ac),
            Who::Other(_) => None,
        }
    }

    fn passive_perception(&self) -> Option<i32> {
        match self {
            Who::Character(character) => SKILLS.iter().position(|(name, _)| *name == "Perception").map(|index| 10 + character.skill_bonus(index).0),
            Who::Monster(monster) => Some(monster.passive_perception),
            Who::Other(_) => None,
        }
    }
}

/// What kind of roll
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Check,
    Save,
    Attack,
    Damage,
    Initiative,
    /// A death saving throw, at 0 hit points: a d20 alone
    DeathSave,
    /// A spell cast: its attack or the targets' save, and its damage or healing, from the rules
    Spell,
    /// A monster's special ability (a breath weapon, a glare): its targets' saving throw
    Special,
    /// Just the dice asked for
    Plain,
}

impl Kind {
    pub fn from_name(name: &str) -> Kind {
        match name.trim().to_lowercase().as_str() {
            "check" | "skill" | "ability" => Kind::Check,
            "save" | "saving throw" => Kind::Save,
            "attack" => Kind::Attack,
            "damage" => Kind::Damage,
            "initiative" => Kind::Initiative,
            "death save" | "death_save" | "death saving throw" | "death" => Kind::DeathSave,
            "spell" | "cast" | "spell attack" => Kind::Spell,
            "special" | "breath" | "breath weapon" | "recharge" | "special ability" => Kind::Special,
            _ => Kind::Plain,
        }
    }
}

/// What is known of those involved in a roll beyond their statistics: their conditions, as the
/// fight or the character has them, and how far off it is made
#[derive(Debug, Clone, Default)]
pub struct Situation {
    pub roller_conditions: Vec<String>,
    pub roller_exhaustion: u32,
    pub against_conditions: Vec<String>,
    /// The target's hit points now, where the fight keeps them: then that is what is said
    pub against_hit_points: Option<i32>,
    /// Cover between them: +2 AC (half), +5 (three-quarters)
    pub cover: u32,
    /// At long range (disadvantage)
    pub long_range: bool,
}

/// A roll to make
#[derive(Debug, Clone)]
pub struct Roll {
    pub kind: Kind,
    pub roller: Option<Who>,
    /// A skill (Stealth) or an ability (DEX) for a check; an ability for a save
    pub skill: String,
    /// The weapon or attack, for an attack or damage
    pub weapon: String,
    pub against: Option<Who>,
    pub advantage: bool,
    pub disadvantage: bool,
    /// Damage from a critical hit: the dice doubled
    pub critical: bool,
    /// Damage added on a hit, of its own type ("2d8 radiant" for Divine Smite, Sneak Attack,
    /// Hunter's Mark), its dice doubled too on a critical hit
    pub extra_damage: Option<String>,
    /// The spell cast (Kind::Spell), from the rules
    pub spell: Option<&'static crate::srd::Spell>,
    /// The spell slot's level it is cast with (none: the spell's own level)
    pub slot_level: Option<u32>,
    /// The dice as the model gave them, for what cannot be worked out
    pub dice: Option<Dice>,
    pub target: Option<i32>,
    pub label: String,
    pub situation: Situation,
}

/// A roll made
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rolled {
    pub line: String,
    pub total: i32,
    pub success: Option<bool>,
    /// An attack that was a critical hit
    pub critical: bool,
    /// The damage it did to its target (after resistances), if any
    pub dealt: i32,
}

/// Armour that makes its wearer clumsy at sneaking (the rules' Stealth disadvantage)
const NOISY_ARMOUR: [&str; 7] = ["padded", "scale mail", "half plate", "ring mail", "chain mail", "splint", "plate armor"];

/// Dice written in a text ("Healing potion (2d4+2)"): the first that are dice
pub fn dice_in(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | ':' | ';'))
        .map(str::trim)
        .find(|word| word.contains('d') && Dice::parse(word).is_some())
        .map(str::to_string)
}

/// The abilities, as the rules shorten them, in the order of the scores
const ABILITY_NAMES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];

/// Weapons that take both hands (the rules' Two-Handed property), and other names for them
const TWO_HANDED: [&str; 16] = ["greatsword", "great sword", "claymore", "zweihander", "two-handed", "greataxe", "great axe", "maul", "glaive", "halberd", "pike", "greatclub", "heavy crossbow", "light crossbow", "longbow", "shortbow"];

/// Whether this weapon takes both hands
pub fn two_handed(weapon: &str) -> bool {
    let weapon = weapon.to_lowercase();
    TWO_HANDED.iter().any(|name| weapon.contains(name))
}

/// A character's armour class as they fight: a shield does not count while they fight with a
/// two-handed weapon (their first, main one), and why, if so
pub fn fighting_armour_class(character: &Character) -> (i32, Option<String>) {
    let ac = character.armor_class as i32;
    let shield = character.request.equipment.iter().any(|item| item.to_lowercase().contains("shield"));
    match character.request.weapons.first().filter(|weapon| shield && two_handed(&weapon.name)) {
        Some(weapon) => (ac - 2, Some(format!("no shield: the {} takes both hands", weapon.name))),
        None => (ac, None),
    }
}

/// Whether the player's writing has their character guarding, not attacking ("I brace myself",
/// "I raise my shield and block", "a defensive stance"): the Dodge action, so attacks against
/// them have disadvantage until their next turn. What is in brackets (out of character) is left out.
pub fn takes_the_dodge(writing: &str) -> bool {
    let (_, in_character) = out_of_character(writing);
    let text = format!(" {} ", in_character.to_lowercase().replace(|c: char| !c.is_alphanumeric() && c != '\'', " "));
    let guarding = [" guard ", " guarding ", " block ", " blocking ", " brace ", " bracing ", " braced ", " dodge ", " dodging ", " defensive ", " defend ", " defending ", " parry ", " parrying ", " stance ", " pose ", " take cover ", " shield up "];
    // Their own attack: then it is not the Dodge (waiting to swing back is the Ready action)
    let attacking = [" i attack", " i swing", " i strike", " i slash", " i stab", " i hit ", " i cast", " i shoot", " swing at ", " swing back", " and swing", " and attack", " and strike", " counter", " attack it", " attack the", " strike back", " strike it", " hit back"];
    guarding.iter().any(|word| text.contains(word)) && !attacking.iter().any(|word| text.contains(word))
}

fn wears_noisy_armour(character: &Character) -> Option<String> {
    character
        .request
        .equipment
        .iter()
        .find(|item| {
            let item = item.to_lowercase().replace("armour", "armor");
            NOISY_ARMOUR.iter().any(|noisy| item.contains(noisy)) && !item.contains("chain shirt")
        })
        .cloned()
}

/// The skill of this name, its index in SKILLS
fn skill_index(name: &str) -> Option<usize> {
    let name = name.trim().to_lowercase();
    SKILLS.iter().position(|(skill, _)| skill.to_lowercase() == name || (name.len() >= 4 && skill.to_lowercase().starts_with(&name)))
}

/// A d20, with advantage or disadvantage (both: neither): the die kept, and how it went
fn d20(advantage: bool, disadvantage: bool) -> (u32, String) {
    let first = roll_die(20);
    match (advantage, disadvantage) {
        (true, false) => {
            let second = roll_die(20);
            (first.max(second), format!("d20 with advantage: {first} and {second}, kept {}", first.max(second)))
        }
        (false, true) => {
            let second = roll_die(20);
            (first.min(second), format!("d20 with disadvantage: {first} and {second}, kept {}", first.min(second)))
        }
        _ => (first, format!("d20: {first}")),
    }
}

/// Damage dice as written ("1d8+3 slashing"), rolled, doubled for a critical hit
/// The kinds of damage
const DAMAGE_TYPES: [&str; 13] = ["acid", "bludgeoning", "cold", "fire", "force", "lightning", "necrotic", "piercing", "poison", "psychic", "radiant", "slashing", "thunder"];

/// Kinds of damage someone takes none of, half of, or twice
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Resistances {
    pub immune: Vec<&'static str>,
    pub resists: Vec<&'static str>,
    pub vulnerable: Vec<&'static str>,
    /// Kinds resisted only from weapons that are not magical (or silvered)
    pub only_nonmagical: Vec<&'static str>,
}

/// What someone resists: a monster as its statistics say, a character by their race and Rage
pub fn resistances(who: &Who) -> Resistances {
    let mut found = Resistances::default();
    match who {
        Who::Monster(monster) => {
            for part in monster.notes.split(';').map(|part| part.trim().to_lowercase()) {
                let kinds: Vec<&'static str> = DAMAGE_TYPES.iter().copied().filter(|kind| part.contains(kind)).collect();
                let list = if part.starts_with("resists") || part.starts_with("resistant") {
                    &mut found.resists
                } else if part.starts_with("immune") {
                    &mut found.immune
                } else if part.starts_with("vulnerable") {
                    &mut found.vulnerable
                } else {
                    continue;
                };
                list.extend(kinds.iter().copied());
                if part.contains("nonmagical") {
                    found.only_nonmagical.extend(kinds.iter().copied().filter(|kind| matches!(*kind, "bludgeoning" | "piercing" | "slashing")));
                }
            }
        }
        Who::Character(character) => {
            let race = character.request.race.to_lowercase();
            if race.contains("dwarf") {
                found.resists.push("poison");
            }
            if race.contains("tiefling") {
                found.resists.push("fire");
            }
            if character.state.conditions.iter().any(|condition| condition == "raging") {
                found.resists.extend(["bludgeoning", "piercing", "slashing"]);
            }
        }
        Who::Other(_) => {}
    }
    found
}

/// Damage rolled ("1d8+3 piercing plus 2d6 fire": each part, of its own kind), its dice doubled
/// on a critical hit, and what the target's resistances, immunities and vulnerabilities make of it
fn roll_damage_against(damage: &str, critical: bool, against: Option<(&Who, &str)>) -> Option<(i32, String)> {
    let mut total = 0;
    let mut texts = Vec::new();
    let resist = against.map(|(who, weapon)| (resistances(who), {
        let weapon = weapon.to_lowercase();
        ["magic", "+1", "+2", "+3", "silver", "holy", "flame", "frost"].iter().any(|word| weapon.contains(word))
    }));
    for part in damage.split(" plus ").map(str::trim).filter(|part| !part.is_empty()) {
        let part = part.replace(" + ", "+").replace(" - ", "-");
        let (dice, kind) = part.split_once(' ').unwrap_or((&part, ""));
        let Some(dice) = Dice::parse(dice) else {
            continue;
        };
        let dice = if critical { Dice { count: dice.count * 2, ..dice } } else { dice };
        let rolled = dice.roll();
        let mut amount = rolled.total().max(0);
        let mut text = format!("{}{}", rolled.describe(), if kind.is_empty() { String::new() } else { format!(" {kind}") });
        let kind_word = DAMAGE_TYPES.iter().copied().find(|known| kind.to_lowercase().contains(known));
        if let (Some((resist, magical)), Some(kind_word)) = (&resist, kind_word) {
            let name = against.map(|(who, _)| who.name()).unwrap_or_default();
            let counts = |list: &[&str]| list.contains(&kind_word) && !(*magical && resist.only_nonmagical.contains(&kind_word));
            if counts(&resist.immune) {
                text.push_str(&format!(", but {name} is immune to {kind_word}: 0"));
                amount = 0;
            } else if counts(&resist.resists) {
                amount /= 2;
                text.push_str(&format!(", halved: {name} resists {kind_word}: {amount}"));
            } else if resist.vulnerable.contains(&kind_word) {
                amount *= 2;
                text.push_str(&format!(", doubled: {name} is vulnerable to {kind_word}: {amount}"));
            }
        }
        total += amount;
        texts.push(text);
    }
    if texts.is_empty() {
        return None;
    }
    let mut text = texts.join(" plus ");
    if texts.len() > 1 {
        text.push_str(&format!(" = {total}"));
    }
    if critical {
        text.push_str(" (critical: dice doubled)");
    }
    Some((total, text))
}

impl Roll {
    /// Roll it, as the rules have it
    pub fn roll(&self) -> Rolled {
        let who = self.roller.as_ref().map(Who::name).unwrap_or_default();
        let label = if self.label.is_empty() { who.clone() } else if who.is_empty() || self.label.contains(&who) { self.label.clone() } else { format!("{who}, {}", self.label) };

        if self.kind == Kind::Damage {
            let damage = match &self.roller {
                Some(Who::Character(character)) => character.request.weapons.iter().find(|weapon| weapon.name.to_lowercase().contains(&self.weapon.to_lowercase()) || self.weapon.to_lowercase().contains(&weapon.name.to_lowercase())).map(|weapon| character.attack(weapon).1),
                Some(Who::Monster(monster)) => monster.attacks.iter().find(|attack| attack.name.eq_ignore_ascii_case(&self.weapon)).or(monster.attacks.first()).map(|attack| attack.damage.clone()),
                _ => None,
            };
            let rolled = damage.as_deref().and_then(|damage| roll_damage_against(damage, self.critical, self.against.as_ref().map(|who| (who, self.weapon.as_str())))).or_else(|| self.dice.map(|dice| {
                let dice = if self.critical { Dice { count: dice.count * 2, ..dice } } else { dice };
                let rolled = dice.roll();
                (rolled.total().max(0), rolled.describe())
            }));
            return match rolled {
                Some((total, text)) => Rolled { line: format!("{label}: {text}"), total, success: None, critical: false, dealt: total },
                None => Rolled { line: format!("{label}: no damage dice"), total: 0, success: None, critical: false, dealt: 0 },
            };
        }
        if let (Kind::Spell, Some(spell)) = (self.kind, self.spell) {
            return self.cast(spell, &label);
        }
        if self.kind == Kind::Special {
            if let Some(special) = self.special() {
                return self.use_special(&special, &label);
            }
        }
        if self.kind == Kind::DeathSave {
            // No modifier: the d20 as it comes; what it means is worked out on the character
            let die = roll_die(20);
            return Rolled { line: format!("{label}: death saving throw, d20: {die}"), total: die as i32, success: Some(die >= 10), critical: false, dealt: 0 };
        }
        if self.kind == Kind::Plain || (self.roller.is_none() && self.kind != Kind::Initiative && self.dice.is_some_and(|dice| dice.sides != 20)) {
            let Some(dice) = self.dice else {
                return Rolled { line: format!("{label}: no dice"), total: 0, success: None, critical: false, dealt: 0 };
            };
            let rolled = dice.roll();
            let success = self.target.map(|target| rolled.total() >= target);
            return Rolled { line: format!("{label}: {}{}", rolled.describe(), target_text(self.target, success)), total: rolled.total(), success, critical: false, dealt: 0 };
        }

        // A d20: the modifier from the sheet or the statistics
        let mut notes: Vec<String> = Vec::new();
        let mut disadvantage = self.disadvantage;
        let given = self.dice.map(|dice| dice.modifier).unwrap_or(0);
        let mut target = self.target;
        let mut weapon_damage = None;
        let modifier_now = match (&self.roller, self.kind) {
            (Some(Who::Character(character)), Kind::Initiative) => modifier(character.scores[1]),
            (Some(Who::Monster(monster)), Kind::Initiative) => monster.dex,
            (Some(Who::Character(character)), Kind::Save) => ability(&self.skill).map(|index| character.save_bonus(index).0).unwrap_or(given),
            (Some(Who::Character(character)), Kind::Check) => {
                if let Some(index) = skill_index(&self.skill) {
                    if SKILLS[index].0 == "Stealth" {
                        if let Some(armour) = wears_noisy_armour(character) {
                            disadvantage = true;
                            notes.push(format!("disadvantage: {armour}"));
                        }
                    }
                    character.skill_bonus(index).0
                } else {
                    ability(&self.skill).map(|index| modifier(character.scores[index])).unwrap_or(given)
                }
            }
            (Some(Who::Monster(monster)), Kind::Check) => match skill_index(&self.skill).map(|index| SKILLS[index].0) {
                Some("Stealth") => monster.stealth,
                Some("Perception") => monster.passive_perception - 10,
                _ => given,
            },
            (Some(Who::Character(character)), Kind::Attack) => {
                let wanted = self.weapon.to_lowercase();
                match character.request.weapons.iter().find(|weapon| !wanted.is_empty() && (weapon.name.to_lowercase().contains(&wanted) || wanted.contains(&weapon.name.to_lowercase()))) {
                    Some(weapon) => {
                        let (bonus, damage) = character.attack(weapon);
                        weapon_damage = Some(damage);
                        bonus.parse::<i32>().unwrap_or(given)
                    }
                    None if wanted.contains("unarmed") || wanted.contains("fist") || wanted.contains("punch") => {
                        let strength = modifier(character.scores[0]);
                        weapon_damage = Some(format!("1{} bludgeoning", signed(strength)));
                        strength + character.proficiency
                    }
                    None => {
                        // Something picked up and thrown or swung: no proficiency
                        notes.push("improvised weapon: no proficiency".to_string());
                        let strength = modifier(character.scores[0]);
                        weapon_damage = Some(format!("1d4{} bludgeoning", if strength == 0 { String::new() } else { signed(strength) }));
                        strength
                    }
                }
            }
            (Some(Who::Monster(monster)), Kind::Attack) => {
                let attack = monster.attacks.iter().find(|attack| attack.name.eq_ignore_ascii_case(&self.weapon)).or(monster.attacks.first());
                weapon_damage = attack.map(|attack| attack.damage.clone());
                attack.map(|attack| attack.bonus).unwrap_or(given)
            }
            _ => given,
        };
        if let Some(against) = &self.against {
            let found = match self.kind {
                Kind::Attack => match against {
                    Who::Character(character) => {
                        let (ac, why) = fighting_armour_class(character);
                        Some((ac, format!("{}'s AC {ac}{}", against.name(), why.map(|why| format!(", {why}")).unwrap_or_default())))
                    }
                    _ => against.armour_class().map(|ac| (ac, format!("{}'s AC {ac}", against.name()))),
                },
                Kind::Check if skill_index(&self.skill).is_some_and(|index| SKILLS[index].0 == "Stealth") => {
                    against.passive_perception().map(|perception| (perception, format!("{}'s passive Perception {perception}", against.name())))
                }
                _ => None,
            };
            if let Some((number, why)) = found {
                target = Some(number);
                notes.push(why);
            }
        }
        // An unconscious character is attacked with advantage, and a hit from within 5 feet is critical
        let against_down = self.kind == Kind::Attack && matches!(&self.against, Some(Who::Character(character)) if character.is_down());
        let mut advantage = self.advantage;
        if against_down {
            advantage = true;
            notes.push(format!("advantage: {} is unconscious", self.against.as_ref().map(Who::name).unwrap_or_default()));
        }
        // The conditions on those involved (prone, frightened, restrained...), as the rules have them
        let situation = &self.situation;
        let against_name = self.against.as_ref().map(Who::name).unwrap_or_default();
        let ranged = crate::fight::ranged_weapon(&self.weapon) || crate::fight::ranged_weapon(&self.label);
        let condition_kind = match self.kind {
            Kind::Attack => Some(crate::fight::RollKind::Attack { ranged }),
            Kind::Check => Some(crate::fight::RollKind::Check),
            Kind::Save => ability(&self.skill).map(|index| crate::fight::RollKind::Save(ABILITY_NAMES[index])),
            _ => None,
        };
        let mut melee_critical = false;
        if let Some(kind) = condition_kind {
            let effects = crate::fight::effects(kind, &who, &situation.roller_conditions, situation.roller_exhaustion, &against_name, &situation.against_conditions);
            if let Some(why) = effects.fails_save {
                return Rolled { line: format!("{label}: {why} - FAILED{}", target.map(|dc| format!(" (DC {dc})")).unwrap_or_default()), total: 0, success: Some(false), critical: false, dealt: 0 };
            }
            if !effects.advantage.is_empty() {
                advantage = true;
                notes.push(format!("advantage: {}", effects.advantage.join(", ")));
            }
            if !effects.disadvantage.is_empty() {
                disadvantage = true;
                notes.push(format!("disadvantage: {}", effects.disadvantage.join(", ")));
            }
            melee_critical = effects.melee_critical && !against_down;
        }
        if self.kind == Kind::Attack && situation.long_range {
            disadvantage = true;
            notes.push("disadvantage: long range".to_string());
        }
        if self.kind == Kind::Attack && situation.cover > 0 {
            if let Some(armour_class) = target.as_mut() {
                *armour_class += situation.cover as i32;
                notes.push(format!("+{} AC for {} cover", situation.cover, if situation.cover >= 5 { "three-quarters" } else { "half" }));
            }
        }
        let (die, how) = d20(advantage, disadvantage);
        let total = die as i32 + modifier_now;
        let mut critical = false;
        let success = match (self.kind, target) {
            (Kind::Attack, _) if die == 20 => {
                critical = true;
                Some(true)
            }
            (Kind::Attack, Some(target)) if (against_down || melee_critical) && die != 1 && total >= target => {
                critical = true;
                Some(true)
            }
            (Kind::Attack, _) if die == 1 => Some(false),
            (_, Some(target)) => Some(total >= target),
            _ => None,
        };
        let mut line = format!("{label}: {how}, {} = {total}", signed(modifier_now));
        if !notes.is_empty() {
            line.push_str(&format!(" ({})", notes.join("; ")));
        }
        if self.kind == Kind::Attack && die == 20 {
            line.push_str(" - natural 20: a CRITICAL HIT");
        } else if self.kind == Kind::Attack && die == 1 {
            line.push_str(" - natural 1: a MISS (no damage)");
        } else if self.kind == Kind::Attack {
            match (target, success) {
                (Some(target), Some(true)) if critical => line.push_str(&format!(" (needs {target}): a HIT - a CRITICAL HIT on someone who cannot defend themselves")),
                (Some(target), Some(true)) => line.push_str(&format!(" (needs {target}): a HIT")),
                (Some(target), Some(false)) => line.push_str(&format!(" (needs {target}): a MISS (no damage)")),
                _ => {}
            }
        } else {
            line.push_str(&target_text(target, success));
        }
        if let (Kind::Attack, Some(true)) = (self.kind, success) {
            let target_now = self.against.as_ref().map(|who| (who, self.weapon.as_str()));
            let weapon = weapon_damage.as_deref().and_then(|damage| roll_damage_against(damage, critical, target_now));
            if let Some((_, text)) = &weapon {
                line.push_str(&format!("; damage {text}"));
            }
            let mut dealt = weapon.as_ref().map(|(total, _)| *total).unwrap_or(0);
            // A raging barbarian's melee attacks hit harder
            if let (Some(Who::Character(character)), Some(_), false) = (&self.roller, &weapon, ranged) {
                let rage = character.rage_damage();
                if rage > 0 {
                    dealt += rage;
                    line.push_str(&format!("; +{rage} Rage, {dealt} in all"));
                }
            }
            // Extra damage of its own kind (a smite's radiant), added to the weapon's
            if let Some((extra, text)) = self.extra_damage.as_deref().map(str::trim).filter(|extra| !extra.is_empty()).and_then(|extra| roll_damage_against(extra, critical, target_now)) {
                line.push_str(&format!("; plus {text}"));
                if let Some((weapon_total, _)) = weapon {
                    line.push_str(&format!("; {} damage in all", weapon_total + extra));
                }
                dealt += extra;
            }
            line.push_str(&drops(&self.against, dealt, situation));
            return Rolled { line, total, success, critical, dealt };
        }
        Rolled { line, total, success, critical, dealt: 0 }
    }

    /// The roller's special ability this is (by the weapon or label naming it)
    pub fn special(&self) -> Option<Special> {
        let Some(Who::Monster(monster)) = &self.roller else {
            return None;
        };
        let wanted = format!("{} {}", self.weapon, self.label).to_lowercase();
        monster.specials.iter().find(|special| wanted.contains(&special.name.to_lowercase())).or(monster.specials.first().filter(|_| self.weapon.trim().is_empty())).cloned()
    }

    /// A special ability used: the target's saving throw against its DC, then its damage (half
    /// or none on a save) and its condition on a failed one. Success is the target failing.
    fn use_special(&self, special: &Special, label: &str) -> Rolled {
        let target_name = self.against.as_ref().map(Who::name).unwrap_or_else(|| "the target".to_string());
        let ability_name = ability(&special.save).map(|index| ABILITY_NAMES[index]).unwrap_or("DEX");
        let mut line = format!("{label}: {} - {target_name} makes a {ability_name} saving throw against DC {}", special.name, special.dc);
        let bonus = match &self.against {
            Some(Who::Monster(monster)) => monster.saves.get(ability_name).copied().unwrap_or(0),
            Some(Who::Character(character)) => ability(ability_name).map(|index| character.save_bonus(index).0).unwrap_or(0),
            _ => 0,
        };
        let effects = crate::fight::effects(crate::fight::RollKind::Save(ability_name), &target_name, &self.situation.against_conditions, 0, "", &[]);
        let saved = if let Some(why) = &effects.fails_save {
            line.push_str(&format!(": {why}"));
            false
        } else {
            let bonus = bonus + if ability_name == "DEX" { self.situation.cover as i32 } else { 0 };
            let (die, how) = d20(!effects.advantage.is_empty(), !effects.disadvantage.is_empty());
            let total = die as i32 + bonus;
            line.push_str(&format!(": {how}, {} = {total}", signed(bonus)));
            total >= special.dc
        };
        line.push_str(if saved { " - SAVED" } else { " - FAILED" });
        let mut dealt = 0;
        if let Some((total, text)) = Some(special.damage.trim()).filter(|damage| !damage.is_empty()).and_then(|damage| roll_damage_against(damage, false, self.against.as_ref().map(|who| (who, "magic")))) {
            dealt = match (saved, special.half_on_save) {
                (false, _) => total,
                (true, true) => total / 2,
                (true, false) => 0,
            };
            line.push_str(&format!("; damage {text}{}", if saved { if special.half_on_save { format!(", halved: {dealt}") } else { ", none on a save".to_string() } } else { String::new() }));
        }
        if !saved && !special.effect.trim().is_empty() {
            line.push_str(&format!("; {target_name} is {}", special.effect.trim()));
        }
        Rolled { line, total: special.dc, success: Some(!saved), critical: false, dealt }
    }

    /// A spell cast, as the rules have it: a spell attack against the target's armour class, or
    /// the target's saving throw against the caster's spell save DC, then its damage (doubled
    /// dice on a critical hit, half or none on a saved throw) or its healing
    fn cast(&self, spell: &crate::srd::Spell, label: &str) -> Rolled {
        let slot = if spell.level == 0 { 0 } else { self.slot_level.unwrap_or(spell.level).max(spell.level).min(9) };
        let (modifier_now, proficiency, caster_level) = match &self.roller {
            Some(Who::Character(character)) => {
                let (modifier_now, proficiency) = character.spellcasting().unwrap_or((0, character.proficiency));
                (modifier_now, proficiency, character.request.level)
            }
            _ => (self.dice.map(|dice| dice.modifier).unwrap_or(0), 0, 1),
        };
        let at = if spell.level == 0 { "a cantrip".to_string() } else { format!("a level {slot} slot") };
        let mut line = format!("{label}: casts {} ({at})", spell.name);
        let damage = spell.damage(slot, caster_level).map(|dice| format!("{} {}", dice.replace(' ', ""), spell.damage_type.to_lowercase()));
        let target_name = self.against.as_ref().map(Who::name);
        // A spell attack
        if !spell.attack.is_empty() {
            let bonus = modifier_now + proficiency;
            let who = self.roller.as_ref().map(Who::name).unwrap_or_default();
            let ranged = !spell.attack.to_lowercase().contains("melee");
            let effects = crate::fight::effects(crate::fight::RollKind::Attack { ranged }, &who, &self.situation.roller_conditions, self.situation.roller_exhaustion, &target_name.clone().unwrap_or_default(), &self.situation.against_conditions);
            let mut reasons: Vec<String> = Vec::new();
            if !effects.advantage.is_empty() {
                reasons.push(format!("advantage: {}", effects.advantage.join(", ")));
            }
            if !effects.disadvantage.is_empty() {
                reasons.push(format!("disadvantage: {}", effects.disadvantage.join(", ")));
            }
            let (die, how) = d20(self.advantage || !effects.advantage.is_empty(), self.disadvantage || !effects.disadvantage.is_empty() || self.situation.long_range);
            let total = die as i32 + bonus;
            let target = self.target.or_else(|| self.against.as_ref().and_then(Who::armour_class)).map(|armour_class| armour_class + self.situation.cover as i32);
            if self.situation.cover > 0 {
                reasons.push(format!("+{} AC for cover", self.situation.cover));
            }
            if !reasons.is_empty() {
                line.push_str(&format!(" ({})", reasons.join("; ")));
            }
            let critical = die == 20;
            let hit = critical || (die != 1 && target.is_none_or(|target| total >= target));
            line.push_str(&format!(", {} spell attack: {how}, {} = {total}", spell.attack, signed(bonus)));
            match (target, &target_name) {
                (Some(target), Some(name)) => line.push_str(&format!(" ({name}'s AC {target})")),
                (Some(target), None) => line.push_str(&format!(" (needs {target})")),
                _ => {}
            }
            line.push_str(if critical { " - natural 20: a CRITICAL HIT" } else if die == 1 { " - natural 1: a MISS (no damage)" } else if hit { ": a HIT" } else { ": a MISS (no damage)" });
            if hit {
                if let Some((dealt, text)) = damage.as_deref().and_then(|damage| roll_damage_against(damage, critical, self.against.as_ref().map(|who| (who, "magic")))) {
                    line.push_str(&format!("; damage {text}"));
                    line.push_str(&drops(&self.against, dealt, &self.situation));
                    return Rolled { line, total, success: Some(hit), critical, dealt };
                }
            }
            return Rolled { line, total, success: Some(hit), critical, dealt: 0 };
        }
        // A saving throw against the caster's DC
        if !spell.save.is_empty() {
            let dc = 8 + proficiency + modifier_now;
            let dc = if matches!(self.roller, Some(Who::Character(_))) { dc } else { self.target.unwrap_or(dc) };
            line.push_str(&format!(", {} saving throw against DC {dc}", spell.save));
            let save_bonus = match &self.against {
                Some(Who::Monster(monster)) => Some(monster.saves.get(&spell.save.to_uppercase()).copied().unwrap_or(0)),
                Some(Who::Character(character)) => ability(&spell.save).map(|index| character.save_bonus(index).0),
                _ => None,
            };
            // The target's conditions on their save (a stunned one fails DEX saves outright), and
            // cover's bonus to DEX saves
            let ability_name = ability(&spell.save).map(|index| ABILITY_NAMES[index]).unwrap_or("");
            let effects = crate::fight::effects(crate::fight::RollKind::Save(ability_name), &target_name.clone().unwrap_or_default(), &self.situation.against_conditions, 0, "", &[]);
            let cover = if ability_name == "DEX" { self.situation.cover as i32 } else { 0 };
            if let (Some(why), Some(_)) = (&effects.fails_save, &save_bonus) {
                line.push_str(&format!(": {why}"));
            }
            let save_bonus = if effects.fails_save.is_some() { None } else { save_bonus };
            let failed_outright = effects.fails_save.is_some();
            let saved = save_bonus.map(|bonus| {
                let bonus = bonus + cover;
                let (die, how) = d20(!effects.advantage.is_empty(), !effects.disadvantage.is_empty());
                let total = die as i32 + bonus;
                line.push_str(&format!(": {} rolls {how}, {} = {total}", target_name.clone().unwrap_or_default(), signed(bonus)));
                total >= dc
            });
            let saved = if failed_outright { Some(false) } else { saved };
            match saved {
                Some(true) => line.push_str(" - SAVED"),
                Some(false) => line.push_str(" - FAILED"),
                None => {}
            }
            if let Some((total, text)) = damage.as_deref().and_then(|damage| roll_damage_against(damage, false, self.against.as_ref().map(|who| (who, "magic")))) {
                let on_save = if spell.save_success == "half" { "half on a save" } else { "none on a save" };
                let dealt = match saved {
                    Some(true) if spell.save_success == "half" => {
                        line.push_str(&format!("; damage {text}, halved: {}", total / 2));
                        line.push_str(&drops(&self.against, total / 2, &self.situation));
                        total / 2
                    }
                    Some(true) => {
                        line.push_str("; no damage");
                        0
                    }
                    Some(false) => {
                        line.push_str(&format!("; damage {text}"));
                        line.push_str(&drops(&self.against, total, &self.situation));
                        total
                    }
                    None => {
                        line.push_str(&format!("; damage {text} ({on_save})"));
                        0
                    }
                };
                return Rolled { line, total: dc, success: saved.map(|saved| !saved), critical: false, dealt };
            }
            return Rolled { line, total: dc, success: saved.map(|saved| !saved), critical: false, dealt: 0 };
        }
        // Healing
        if let Some(healing) = spell.healing(slot.max(1), modifier_now) {
            if let Some(rolled) = Dice::parse(&healing).map(|dice| dice.roll()) {
                line.push_str(&format!(": heals {}", rolled.describe()));
                return Rolled { line, total: rolled.total(), success: None, critical: false, dealt: 0 };
            }
        }
        // Damage that needs no roll to hit (Magic Missile)
        if let Some((total, text)) = damage.as_deref().and_then(|damage| roll_damage_against(damage, false, self.against.as_ref().map(|who| (who, "magic")))) {
            line.push_str(&format!(": damage {text}"));
            return Rolled { line, total, success: None, critical: false, dealt: total };
        }
        line.push_str(&format!(" - no dice: {}", spell.text.split(". ").next().unwrap_or("").trim()));
        Rolled { line, total: 0, success: None, critical: false, dealt: 0 }
    }
}

/// What the player wrote, as its out-of-character part (in brackets, or after "OOC") and the
/// story going on outside it
pub fn out_of_character(writing: &str) -> (String, String) {
    let mut outside = String::new();
    let mut inside = String::new();
    let mut depth = 0;
    for c in writing.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => outside.push(c),
            _ => inside.push(c),
        }
    }
    // "OOC: ..." with no brackets: up to the end of that sentence
    let lower = outside.to_lowercase();
    if inside.trim().is_empty() {
        for marker in ["ooc:", "ooc -", "out of character:", "out of character"] {
            if let Some(at) = lower.find(marker) {
                let rest = &outside[at..];
                let end = rest.find(['?', '.', '!', '\n']).map(|end| end + 1).unwrap_or(rest.len());
                inside = rest[..end].to_string();
                outside = format!("{}{}", &outside[..at], &rest[end..]);
                break;
            }
        }
    }
    (inside.trim().to_string(), outside.trim().to_string())
}

/// Whether what the player wrote has both an out-of-character question and the story going on
/// (a few words of it, not just "thanks")
pub fn asks_and_plays(writing: &str) -> bool {
    let (inside, outside) = out_of_character(writing);
    let words = outside.split_whitespace().filter(|word| word.chars().any(char::is_alphabetic)).count();
    !inside.is_empty() && words >= 3
}

/// Whether what the player wrote is only out of character, correcting what they wrote before
/// ("(OOC I meant Black Smiths)"): then the story is to carry on as corrected, not just be noted
pub fn corrects_itself(writing: &str) -> bool {
    let (inside, outside) = out_of_character(writing);
    let story_words = outside.split_whitespace().filter(|word| word.chars().any(char::is_alphabetic)).count();
    let inside = format!(" {} ", inside.to_lowercase());
    let correcting = [" meant ", " i mean ", " should be ", " should say ", " should have ", " typo", " instead", " misspel", " correction", " wrong ", " not the "];
    story_words < 3 && correcting.iter().any(|marker| inside.contains(marker))
}

/// Whether what the player wrote is something they do in the game that chance decides (an
/// attack, a spell, sneaking, a check): then a reply with no dice rolled has left it untold. What
/// is in brackets (out of character) and questions are left out.
pub fn acts_with_chance(writing: &str) -> bool {
    // Out of character, in brackets, is not an action
    let mut in_character = String::new();
    let mut depth = 0;
    for c in writing.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => in_character.push(c),
            _ => {}
        }
    }
    const DOING: [&str; 34] = [
        "attack", "attacks", "swing", "swings", "strike", "strikes", "stab", "stabs", "slash", "slashes", "shoot", "shoots",
        "fire", "fires", "cast", "casts", "hit", "hits", "punch", "kick", "charge", "charges", "sneak", "sneaks", "hide",
        "hides", "climb", "climbs", "grapple", "shove", "smite", "pickpocket", "steal", "lunge",
    ];
    in_character
        .split(['.', '!', '\n', ';'])
        .filter(|sentence| !sentence.trim_end().ends_with('?'))
        .any(|sentence| {
            sentence
                .split(|c: char| !c.is_alphanumeric() && c != '\'')
                .any(|word| DOING.contains(&word.to_lowercase().as_str()))
        })
}

/// Damage at least a monster's whole hit points, said plainly: one of them unhurt before drops
fn drops(against: &Option<Who>, dealt: i32, situation: &Situation) -> String {
    // The fight keeps its hit points: what is left is said once it comes off
    if situation.against_hit_points.is_some() {
        return String::new();
    }
    match against {
        Some(Who::Monster(monster)) if dealt >= monster.hp => format!(" - {dealt} is at least a {}'s full {} hit points: one unhurt before DROPS (dead)", monster.name, monster.hp),
        Some(Who::Monster(monster)) => format!(" (a {} has {} hit points unhurt)", monster.name, monster.hp),
        _ => String::new(),
    }
}

/// Who makes a roll, and against whom, where the model did not say: worked out from what the
/// roll is for ("Initiative: goblins", "Attack on the goblin"), what the writing is about, and
/// the rolls made before it in the same go (`made`: kind and roller's name). A second roll of a
/// kind the player's character has made already, or one aimed at them, is the enemies'.
pub fn who_rolls(kind: &str, label: &str, about: &str, given: Option<Who>, against_given: Option<Who>, player: Option<&Character>, made: &[(String, String)]) -> (Option<Who>, Option<Who>) {
    let lower = label.to_lowercase();
    let (before, after) = match [" against ", " vs ", " on ", " at "].iter().filter_map(|word| lower.find(word)).min() {
        Some(at) => (&label[..at], &label[at..]),
        None => (label, ""),
    };
    let player_name = player.map(|character| character.request.name.to_lowercase()).unwrap_or_default();
    let names_player = |text: &str| !player_name.is_empty() && text.to_lowercase().contains(&player_name);
    let as_player = || player.map(|character| Who::Character(Box::new(character.clone())));
    let at_player = matches!(&against_given, Some(Who::Character(character)) if character.request.name.to_lowercase() == player_name) || names_player(after);
    let player_rolled_this = made.iter().any(|(made_kind, name)| made_kind == kind && *name == player_name);

    let roller = given.or_else(|| monster(before).map(Who::Monster)).or_else(|| {
        if names_player(before) || (!at_player && !player_rolled_this && matches!(kind, "check" | "save" | "attack" | "initiative")) {
            as_player()
        } else {
            // Someone else's: the monsters the writing is about, or the enemies
            Some(monster(about).map(Who::Monster).unwrap_or_else(|| Who::Other("the enemies".to_string())))
        }
    });
    let roller_is_player = matches!(&roller, Some(Who::Character(character)) if character.request.name.to_lowercase() == player_name);
    // A monster's special ability (a breath, a glare) is aimed like an attack
    let kind = if Kind::from_name(kind) == Kind::Special { "attack" } else { kind };
    let against = against_given.or_else(|| monster(after).map(Who::Monster)).or_else(|| {
        if kind != "attack" && kind != "check" {
            None
        } else if roller_is_player {
            // The character's attack or sneaking: against the monsters the writing is about
            monster(about).map(Who::Monster)
        } else if kind == "attack" && !matches!(roller, Some(Who::Character(_))) {
            // A monster's attack: against the player's character
            as_player()
        } else {
            None
        }
    });
    (roller, against)
}

fn target_text(target: Option<i32>, success: Option<bool>) -> String {
    match (target, success) {
        (Some(target), Some(made)) => format!(" (needs {target}): {}", if made { "SUCCESS" } else { "FAILURE" }),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabletop::{CharacterRequest, Weapon};

    fn zextres() -> Character {
        Character::roll(CharacterRequest {
            name: "Zextres".into(),
            race: "Human".into(),
            class: "Paladin".into(),
            level: 1,
            scores: Some([16, 10, 11, 10, 8, 13]),
            skills: vec!["Athletics".into()],
            weapons: vec![Weapon { name: "Claymore".into(), ability: "STR".into(), damage: "2d6 slashing".into() }],
            equipment: vec!["Scale mail".into(), "Shield".into()],
            armor_class: Some(18),
            ..Default::default()
        })
    }

    fn many(roll: &Roll) -> Vec<Rolled> {
        (0..400).map(|_| roll.roll()).collect()
    }

    #[test]
    fn who_rolls_when_the_model_does_not_say() {
        let zextres = zextres();
        let about = "I draw my sword as the goblin warriors charge";
        let name = |who: &Option<Who>| who.as_ref().map(Who::name).unwrap_or_default();
        // Two initiative rolls, no one named: the player's, then the goblins'
        let mut made = Vec::new();
        let (first, _) = who_rolls("initiative", "Initiative", about, None, None, Some(&zextres), &made);
        made.push(("initiative".to_string(), name(&first).to_lowercase()));
        let (second, _) = who_rolls("initiative", "Initiative", about, None, None, Some(&zextres), &made);
        assert_eq!((name(&first), name(&second)), ("Zextres".to_string(), "Goblin".to_string()));
        // The player's attack, at the goblins; then one aimed at the player: the goblin's
        let (roller, against) = who_rolls("attack", "Attack on goblin warrior", about, None, None, Some(&zextres), &[]);
        assert_eq!((name(&roller), name(&against)), ("Zextres".to_string(), "Goblin".to_string()));
        let (roller, against) = who_rolls("attack", "Scimitar attack on Zextres", about, None, None, Some(&zextres), &[]);
        assert_eq!((name(&roller), name(&against)), ("Goblin".to_string(), "Zextres".to_string()));
        // A monster named first is the one rolling; a second attack of the same go is the enemies'
        let (roller, against) = who_rolls("attack", "Hobgoblin attacks", "", None, None, Some(&zextres), &[]);
        assert_eq!((name(&roller), name(&against)), ("Hobgoblin".to_string(), "Zextres".to_string()));
        let made = vec![("attack".to_string(), "zextres".to_string())];
        let (roller, _) = who_rolls("attack", "Attack", about, None, None, Some(&zextres), &made);
        assert_eq!(name(&roller), "Goblin");
        // Hiding: the player's Stealth, against the goblins watching
        let (roller, against) = who_rolls("check", "Stealth", "Zextres hides from the goblins", None, None, Some(&zextres), &[]);
        assert_eq!((name(&roller), name(&against)), ("Zextres".to_string(), "Goblin".to_string()));
    }

    #[test]
    fn monsters_are_found_by_what_they_are_called() {
        assert_eq!(monster("goblin scout").unwrap().name, "Goblin");
        assert_eq!(monster("the Hobgoblin captain's guard").unwrap().ac, 18);
        assert_eq!(monster("three goblins").unwrap().ac, 15);
        assert!(monster("dragon").is_none());
        assert_eq!(monster("an owlbear").unwrap().hp, 59, "any monster of the rules");
        assert!(monsters_for_prompt().contains("Goblin: AC 15, HP 7"));
    }

    #[test]
    fn sneaking_in_scale_mail_past_goblins() {
        let roll = Roll {
            kind: Kind::Check,
            roller: Some(Who::Character(Box::new(zextres()))),
            skill: "Stealth".into(),
            weapon: String::new(),
            against: Some(Who::Monster(monster("goblin").unwrap())),
            advantage: false,
            disadvantage: false,
            critical: false,
            extra_damage: None,
            spell: None,
            slot_level: None,
            situation: Default::default(),
            dice: None,
            target: None,
            label: "Stealth".into(),
        };
        for rolled in many(&roll) {
            assert!(rolled.line.contains("with disadvantage") && rolled.line.contains("Scale mail") && rolled.line.contains("Goblin's passive Perception 9"), "{}", rolled.line);
            assert_eq!(rolled.success, Some(rolled.total >= 9));
        }
    }

    #[test]
    fn attacks_hit_on_a_natural_20_and_miss_on_a_1_with_damage_on_a_hit() {
        let roll = Roll {
            kind: Kind::Attack,
            roller: Some(Who::Character(Box::new(zextres()))),
            skill: String::new(),
            weapon: "claymore".into(),
            against: Some(Who::Monster(monster("goblin").unwrap())),
            advantage: false,
            disadvantage: false,
            critical: false,
            extra_damage: None,
            spell: None,
            slot_level: None,
            situation: Default::default(),
            dice: Some(Dice::parse("d20+9").unwrap()),
            target: None,
            label: "Attack".into(),
        };
        for rolled in many(&roll) {
            // STR 16 (+3) and proficiency +2, whatever the model said
            assert!(rolled.line.contains(", +5 = "), "{}", rolled.line);
            let die = rolled.total - 5;
            match die {
                20 => assert!(rolled.critical && rolled.line.contains("CRITICAL HIT") && rolled.line.contains("4d6+3"), "{}", rolled.line),
                1 => assert_eq!(rolled.success, Some(false)),
                _ => assert_eq!(rolled.success, Some(rolled.total >= 15)),
            }
            if rolled.success == Some(true) {
                assert!(rolled.line.contains("damage"), "{}", rolled.line);
            }
        }
        // A thrown rock: no proficiency
        let rock = Roll { weapon: "rock".into(), ..roll };
        assert!(rock.roll().line.contains("+3 = ") && rock.roll().line.contains("improvised"));
    }

    #[test]
    fn monsters_attack_and_go_in_initiative_order() {
        let goblin = monster("goblin").unwrap();
        let attack = Roll {
            kind: Kind::Attack,
            roller: Some(Who::Monster(goblin)),
            skill: String::new(),
            weapon: "scimitar".into(),
            against: Some(Who::Character(Box::new(zextres()))),
            advantage: true,
            disadvantage: false,
            critical: false,
            extra_damage: None,
            spell: None,
            slot_level: None,
            situation: Default::default(),
            dice: None,
            target: None,
            label: "Scimitar".into(),
        };
        let rolled = attack.roll();
        assert!(rolled.line.contains("with advantage") && rolled.line.contains("+4 = ") && (rolled.line.contains("Zextres's AC 16, no shield: the Claymore takes both hands") || rolled.line.contains("natural")), "{}", rolled.line);
        let initiative = Roll { kind: Kind::Initiative, weapon: String::new(), against: None, advantage: false, ..attack };
        assert!(initiative.roll().line.contains(", +2 = "));
    }

    #[test]
    fn actions_that_chance_decides_are_told_from_questions() {
        assert!(acts_with_chance("(Out of Character What Strength does Zextres have?) I use my Claymore and swing again."));
        assert!(acts_with_chance("I sneak past the guards"));
        assert!(acts_with_chance("Zextres attacks the goblin!"));
        assert!(!acts_with_chance("(Out of Character: can I attack twice?)"));
        assert!(!acts_with_chance("Can I swing at it from here?"));
        assert!(!acts_with_chance("I walk into the tavern and order an ale."));
    }

    #[test]
    fn extra_damage_on_a_hit_keeps_its_own_kind() {
        let zextres = Character::roll(crate::tabletop::CharacterRequest {
            name: "Zextres".into(),
            class: "Paladin".into(),
            level: 2,
            scores: Some([16, 10, 11, 10, 8, 13]),
            weapons: vec![crate::tabletop::Weapon { name: "Claymore".into(), damage: "2d6 slashing".into(), ..Default::default() }],
            ..Default::default()
        });
        let roll = Roll {
            kind: Kind::Attack,
            roller: Some(Who::Character(Box::new(zextres))),
            skill: String::new(),
            weapon: "Claymore".into(),
            against: None,
            advantage: false,
            disadvantage: false,
            critical: false,
            extra_damage: Some("2d8 radiant".into()),
            spell: None,
            slot_level: None,
            situation: Default::default(),
            dice: None,
            target: Some(-100),
            label: "Divine Smite".into(),
        };
        for _ in 0..20 {
            let rolled = roll.roll();
            if rolled.success == Some(true) {
                assert!(rolled.line.contains("slashing") && rolled.line.contains("plus") && rolled.line.contains("radiant") && rolled.line.contains("in all"), "{}", rolled.line);
            }
        }
    }

    #[test]
    fn spells_are_cast_by_the_rules() {
        let wizard = Character::roll(crate::tabletop::CharacterRequest { name: "Mira".into(), class: "Wizard".into(), level: 5, scores: Some([8, 14, 12, 16, 12, 10]), ..Default::default() });
        let goblin = monster("goblin").unwrap();
        let cast = |spell: &str| Roll {
            kind: Kind::Spell,
            roller: Some(Who::Character(Box::new(wizard.clone()))),
            skill: String::new(),
            weapon: String::new(),
            against: Some(Who::Monster(goblin)),
            advantage: false,
            disadvantage: false,
            critical: false,
            extra_damage: None,
            spell: crate::srd::spell(spell),
            slot_level: None,
            situation: Default::default(),
            dice: None,
            target: None,
            label: "Mira".into(),
        }
        .roll();
        let fireball = cast("Fireball");
        assert!(fireball.line.contains("DEX saving throw against DC 14") && fireball.line.contains("fire"), "{}", fireball.line);
        let bolt = cast("Fire Bolt");
        assert!(bolt.line.contains("spell attack") && bolt.line.contains("+6") && bolt.line.contains("AC 15"), "{}", bolt.line);
        if bolt.success == Some(true) {
            // Doubled on a critical hit (a natural 20)
            let dice = if bolt.critical { "4d10" } else { "2d10" };
            assert!(bolt.line.contains(dice), "a cantrip's dice grow at level 5: {}", bolt.line);
        }
        assert!(cast("Magic Missile").line.contains("force"));
    }

    #[test]
    fn guarding_is_the_dodge_and_waiting_to_swing_is_not() {
        assert!(takes_the_dodge("I Stand in a paladin pose and Ready my self for the beast to attack again."));
        assert!(takes_the_dodge("I raise my shield and brace for the charge"));
        assert!(takes_the_dodge("I take a defensive stance"));
        assert!(!takes_the_dodge("I wait for the beast to strike and swing back."), "the Ready action");
        assert!(!takes_the_dodge("as the beast is close I swing at it"));
        assert!(!takes_the_dodge("(OOC can I block?) I walk to the gate"), "out of character");
    }

    #[test]
    fn a_two_handed_weapon_leaves_no_hand_for_a_shield() {
        let mut zextres = zextres();
        zextres.armor_class = 16;
        zextres.request.equipment = vec!["Scale mail".into(), "Shield".into(), "Claymore".into()];
        let (ac, why) = fighting_armour_class(&zextres);
        assert_eq!(ac, 14);
        assert!(why.unwrap().contains("Claymore"));
        zextres.request.weapons[0].name = "Longsword".into();
        assert_eq!(fighting_armour_class(&zextres), (16, None), "a hand free for the shield");
        let goblin = monster("goblin").unwrap();
        let mut with_claymore = zextres.clone();
        with_claymore.request.weapons[0].name = "Claymore".into();
        let roll = Roll {
            kind: Kind::Attack,
            roller: Some(Who::Monster(goblin)),
            skill: String::new(),
            weapon: "scimitar".into(),
            against: Some(Who::Character(Box::new(with_claymore))),
            advantage: false,
            disadvantage: false,
            critical: false,
            extra_damage: None,
            spell: None,
            slot_level: None,
            situation: Default::default(),
            dice: None,
            target: None,
            label: "Goblin's scimitar on Zextres".into(),
        };
        let rolled = roll.roll();
        assert!(rolled.line.contains("AC 14, no shield: the Claymore takes both hands"), "{}", rolled.line);
    }

    #[test]
    fn conditions_and_cover_change_an_attack() {
        let goblin = monster("goblin").unwrap();
        let attack = |situation: Situation| Roll {
            kind: Kind::Attack,
            roller: Some(Who::Character(Box::new(zextres()))),
            skill: String::new(),
            weapon: "claymore".into(),
            against: Some(Who::Monster(goblin)),
            advantage: false,
            disadvantage: false,
            critical: false,
            extra_damage: None,
            spell: None,
            slot_level: None,
            dice: None,
            target: None,
            label: "Claymore on the goblin".into(),
            situation,
        }
        .roll();
        let prone = attack(Situation { against_conditions: vec!["prone".into()], cover: 2, ..Default::default() });
        assert!(prone.line.contains("with advantage") && prone.line.contains("Goblin is prone") && prone.line.contains("+2 AC for half cover"), "{}", prone.line);
        assert!(prone.line.contains("needs 17") || prone.line.contains("natural"), "AC 15 and half cover: {}", prone.line);
        let frightened = attack(Situation { roller_conditions: vec!["frightened".into()], ..Default::default() });
        assert!(frightened.line.contains("with disadvantage") && frightened.line.contains("Zextres is frightened"), "{}", frightened.line);
        for _ in 0..20 {
            let rolled = attack(Situation { against_hit_points: Some(7), ..Default::default() });
            assert_eq!(rolled.success == Some(true), rolled.dealt > 0, "a hit deals damage: {}", rolled.line);
            assert!(!rolled.line.contains("hit points unhurt"), "the fight says what is left: {}", rolled.line);
        }
    }

    #[test]
    fn monsters_make_all_their_multiattack() {
        assert_eq!(multiattack(monster("brown bear").unwrap()), vec!["Bite".to_string(), "Claws".to_string()]);
        let dragon = monsters().iter().find(|monster| monster.name == "Adult Red Dragon").unwrap();
        assert_eq!(multiattack(dragon), vec!["Bite".to_string(), "Claw".to_string(), "Claw".to_string()]);
        let aboleth = monsters().iter().find(|monster| monster.name == "Aboleth").unwrap();
        assert_eq!(multiattack(aboleth).len(), 3);
        assert!(multiattack(monster("goblin").unwrap()).is_empty());
        let beast = Monster { name: "Beast".into(), notes: "Multiattack: Bite and Claws; Keen Hearing".into(), attacks: vec![MonsterAttack { name: "Bite".into(), bonus: 6, damage: "2d6+4 piercing".into() }, MonsterAttack { name: "Claws".into(), bonus: 6, damage: "2d4+4 slashing".into() }], ..Default::default() };
        assert_eq!(multiattack(&beast), vec!["Bite".to_string(), "Claws".to_string()]);
    }

    #[test]
    fn damage_is_rolled_in_parts_and_resisted_as_the_statistics_say() {
        let (total, text) = roll_damage_against("1d4+3 piercing plus 2d6 fire", false, None).unwrap();
        assert!((6..=19).contains(&total) && text.contains(" plus ") && text.contains(&format!("= {total}")), "{text}");
        let skeleton = Who::Monster(monster("skeleton").unwrap());
        let (_, text) = roll_damage_against("2d6 bludgeoning", false, Some((&skeleton, "mace"))).unwrap();
        assert!(text.contains("doubled: Skeleton is vulnerable to bludgeoning"), "{text}");
        let (poisoned, text) = roll_damage_against("4d6 poison", false, Some((&skeleton, "dagger"))).unwrap();
        assert!(poisoned == 0 && text.contains("immune to poison"), "{text}");
        let ghost = Who::Monster(monster("ghost").unwrap());
        assert!(roll_damage_against("4d6 slashing", false, Some((&ghost, "longsword"))).unwrap().1.contains("halved"), "nonmagical");
        assert!(!roll_damage_against("4d6 slashing", false, Some((&ghost, "+1 longsword"))).unwrap().1.contains("halved"), "a magic weapon");
        let mut raging = zextres();
        raging.state.conditions.push("raging".into());
        assert!(roll_damage_against("6d6 slashing", false, Some((&Who::Character(Box::new(raging)), "claws"))).unwrap().1.contains("halved: Zextres resists slashing"));
    }

    #[test]
    fn a_special_ability_is_saved_against_and_leaves_its_condition() {
        let beast = Monster {
            name: "The Beast".into(),
            specials: vec![Special { name: "Ember Glare".into(), recharge: 5, save: "WIS".into(), dc: 40, damage: String::new(), half_on_save: true, effect: "frightened".into() }],
            attacks: vec![MonsterAttack { name: "Bite".into(), bonus: 6, damage: "2d6+4 piercing".into() }],
            ..Default::default()
        };
        let beast: &'static Monster = Box::leak(Box::new(beast));
        let roll = Roll {
            kind: Kind::Special,
            roller: Some(Who::Monster(beast)),
            skill: String::new(),
            weapon: "Ember Glare".into(),
            against: Some(Who::Character(Box::new(zextres()))),
            advantage: false,
            disadvantage: false,
            critical: false,
            extra_damage: None,
            spell: None,
            slot_level: None,
            dice: None,
            target: None,
            label: "The Beast's Ember Glare on Zextres".into(),
            situation: Default::default(),
        };
        let rolled = roll.roll();
        assert_eq!(rolled.success, Some(true), "DC 40 cannot be saved: {}", rolled.line);
        assert!(rolled.line.contains("WIS saving throw against DC 40") && rolled.line.contains("Zextres is frightened"), "{}", rolled.line);
        let (_, against) = who_rolls("special", "The Beast's Ember Glare", "", Some(Who::Monster(beast)), None, Some(&zextres()), &[]);
        assert!(matches!(against, Some(Who::Character(_))), "aimed at the player's character");
    }

    #[test]
    fn dice_written_in_a_label_are_found() {
        assert_eq!(dice_in("Healing potion (2d4+2)").as_deref(), Some("2d4+2"));
        assert_eq!(dice_in("Zextres heals himself with Lay on Hands (1d4+1)").as_deref(), Some("1d4+1"));
        assert_eq!(dice_in("Divine Sense"), None);
        assert_eq!(dice_in("the dragon's breath"), None);
    }

    #[test]
    fn a_games_own_creatures_are_found_first() {
        let beast = Monster { name: "The Beast of the Old Mill".into(), aliases: vec!["beast".into()], ac: 13, hp: 60, dex: 1, attacks: vec![MonsterAttack { name: "Bite".into(), bonus: 6, damage: "2d6+4 piercing".into() }], ..Default::default() };
        set_creatures(&[beast.clone()]);
        assert_eq!(monster("the beast").unwrap().hp, 60);
        assert_eq!(monster("Bite attack on the Beast of the Old Mill").unwrap().ac, 13);
        assert_eq!(monster("a goblin").unwrap().name, "Goblin", "the rules' monsters all the same");
        let zextres = zextres();
        let (roller, against) = who_rolls("attack", "The beast's bite on Zextres", "the beast lunges", None, None, Some(&zextres), &[]);
        assert!(matches!(roller, Some(Who::Monster(monster)) if monster.name == beast.name), "{roller:?}");
        assert!(matches!(against, Some(Who::Character(_))), "{against:?}");
        set_creatures(&[]);
        assert!(monster("the beast").is_none());
    }

    #[test]
    fn a_creature_is_made_from_the_monster_it_is_based_on() {
        let beast = creature_from(&serde_json::json!({ "name": "The Beast of the Old Mill", "aliases": ["beast"], "based_on": "a Winter Wolf", "hp": 60, "attacks": [{ "name": "Bite", "bonus": 6, "damage": "2d6+4 piercing" }] })).unwrap();
        assert_eq!((beast.ac, beast.hp, beast.dex), (13, 60, 1), "the Winter Wolf's, with fewer hit points");
        assert_eq!(beast.attacks[0].damage, "2d6+4 piercing");
        assert_eq!(beast.aliases, vec!["beast".to_string()]);
        let wolf = creature_from(&serde_json::json!({ "name": "Grey Hunter", "based_on": "Dire Wolf" })).unwrap();
        assert_eq!(wolf.attacks[0].name, "Bite", "the attacks it is based on");
        assert!(creature_from(&serde_json::json!({ "name": "Nothing much" })).is_none(), "no attack to roll");
        assert!(creature_from(&serde_json::json!({ "based_on": "Wolf" })).is_none(), "no name");
    }

    #[test]
    fn out_of_character_questions_are_told_from_the_story() {
        assert!(asks_and_plays("(Out of Character What Strength does Zextres have?) I use my Claymore and swing again."));
        assert!(asks_and_plays("OOC: what is my AC? I walk up to the innkeeper and ask about the goblins."));
        assert!(!asks_and_plays("(Out of character Can you carry on Host Reply)"));
        assert!(!asks_and_plays("I walk up to the innkeeper."));
        assert!(!asks_and_plays("(OOC how much gold do I have?) thanks"));
        assert_eq!(out_of_character("(What is my AC?) I draw my sword").1, "I draw my sword");
    }

    #[test]
    fn out_of_character_corrections_are_told_from_questions() {
        assert!(corrects_itself("(OOC I meant Black Smiths)"));
        assert!(corrects_itself("OOC: should be the north gate, sorry"));
        assert!(corrects_itself("(typo - Brenna, not Branna)"));
        assert!(!corrects_itself("(OOC how much gold do I have?)"));
        assert!(!corrects_itself("(Out of character Can you carry on Host Reply)"));
        assert!(!corrects_itself("I head out to the blacksmith's"));
        // With the story going on as well, it is answered as both already
        assert!(!corrects_itself("(I meant the smithy) I push open the door and greet the smith"));
    }
}

