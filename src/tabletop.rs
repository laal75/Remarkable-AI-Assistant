//! Tabletop role-playing games (Dungeons & Dragons and the like): real dice, and characters.
//!
//! The model never makes up a roll: it asks for one, and the dice are rolled here, from the
//! system's random numbers. Characters' ability scores are rolled the usual way, four six-sided
//! dice with the lowest left out, and the rest of the sheet worked out from them.

use crate::note_layout::Table;
use serde::{Deserialize, Serialize};
use std::io::Read;

/// A number from 0 to `below` - 1, every one as likely, from the system's random numbers
pub fn random_below(below: u32) -> u32 {
    assert!(below > 0);
    // Numbers past the last whole multiple of `below` would make the low ones likelier
    let limit = u32::MAX - (u32::MAX % below);
    let mut urandom = std::fs::File::open("/dev/urandom").ok();
    loop {
        let mut bytes = [0u8; 4];
        let value = match urandom.as_mut().map(|file| file.read_exact(&mut bytes)) {
            Some(Ok(())) => u32::from_le_bytes(bytes),
            // No /dev/urandom: the clock's nanoseconds, mixed
            _ => {
                let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.subsec_nanos()).unwrap_or(0);
                nanos.wrapping_mul(2_654_435_761) ^ (nanos >> 7)
            }
        };
        if value < limit {
            return value % below;
        }
    }
}

/// Roll one die with this many sides: 1 to `sides`
pub fn roll_die(sides: u32) -> u32 {
    random_below(sides) + 1
}

/// The dice there are
const SIDES: [u32; 9] = [2, 3, 4, 6, 8, 10, 12, 20, 100];

/// Dice as written: "d20", "2d6+3", "1d8 - 1", "D4"
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dice {
    pub count: u32,
    pub sides: u32,
    pub modifier: i32,
}

impl Dice {
    pub fn parse(text: &str) -> Option<Dice> {
        let text: String = text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
        let (count, rest) = text.split_once('d')?;
        let count = if count.is_empty() { 1 } else { count.parse().ok()? };
        let (sides, modifier) = match rest.find(['+', '-']) {
            Some(at) => (&rest[..at], rest[at..].parse::<i32>().ok()?),
            None => (rest, 0),
        };
        let sides: u32 = sides.parse().ok()?;
        (SIDES.contains(&sides) && (1..=20).contains(&count) && modifier.abs() <= 50).then_some(Dice { count, sides, modifier })
    }

    pub fn roll(&self) -> DiceRoll {
        DiceRoll { dice: *self, rolled: (0..self.count).map(|_| roll_die(self.sides)).collect() }
    }

    /// As it is written: "d20", "2d6+3"
    pub fn name(&self) -> String {
        let count = if self.count == 1 { String::new() } else { self.count.to_string() };
        let modifier = match self.modifier {
            0 => String::new(),
            m if m > 0 => format!("+{m}"),
            m => m.to_string(),
        };
        format!("{count}d{}{modifier}", self.sides)
    }
}

/// Dice, rolled
#[derive(Debug, Clone, PartialEq)]
pub struct DiceRoll {
    pub dice: Dice,
    pub rolled: Vec<u32>,
}

impl DiceRoll {
    pub fn total(&self) -> i32 {
        self.rolled.iter().sum::<u32>() as i32 + self.dice.modifier
    }

    /// The roll as it is written down: "d20: 14", "2d6+3: 4 + 5 + 3 = 12", with a natural 20
    /// or 1 on a single d20 said
    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = self.rolled.iter().map(u32::to_string).collect();
        if self.dice.modifier != 0 {
            parts.push(self.dice.modifier.abs().to_string());
        }
        let sum = if parts.len() == 1 {
            parts[0].clone()
        } else {
            let mut sum = parts[0].clone();
            for (index, part) in parts.iter().enumerate().skip(1) {
                let minus = index == parts.len() - 1 && self.dice.modifier < 0;
                sum.push_str(if minus { " - " } else { " + " });
                sum.push_str(part);
            }
            format!("{sum} = {}", self.total())
        };
        let natural = match (self.dice.count, self.dice.sides, self.rolled.first()) {
            (1, 20, Some(20)) => " (natural 20!)",
            (1, 20, Some(1)) => " (natural 1!)",
            _ => "",
        };
        format!("{}: {sum}{natural}", self.dice.name())
    }
}

/// The six abilities, in the order a sheet lists them
pub const ABILITIES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];

/// The skills, each with the ability it goes by, in the order a sheet lists them
pub const SKILLS: [(&str, usize); 18] = [
    ("Acrobatics", 1),
    ("Animal Handling", 4),
    ("Arcana", 3),
    ("Athletics", 0),
    ("Deception", 5),
    ("History", 3),
    ("Insight", 4),
    ("Intimidation", 5),
    ("Investigation", 3),
    ("Medicine", 4),
    ("Nature", 3),
    ("Perception", 4),
    ("Performance", 5),
    ("Persuasion", 5),
    ("Religion", 3),
    ("Sleight of Hand", 1),
    ("Stealth", 1),
    ("Survival", 4),
];

/// The saving throws a class is proficient in, in the order of ABILITIES
pub fn saving_throws(class: &str) -> [bool; 6] {
    let class = class.to_ascii_lowercase();
    let pick = |abilities: &[usize]| {
        let mut saves = [false; 6];
        abilities.iter().for_each(|&ability| saves[ability] = true);
        saves
    };
    let classes: [(&str, &[usize]); 12] = [
        ("barbarian", &[0, 2]),
        ("bard", &[1, 5]),
        ("cleric", &[4, 5]),
        ("druid", &[3, 4]),
        ("fighter", &[0, 2]),
        ("monk", &[0, 1]),
        ("paladin", &[4, 5]),
        ("ranger", &[0, 1]),
        ("rogue", &[1, 3]),
        ("sorcerer", &[2, 5]),
        ("warlock", &[4, 5]),
        ("wizard", &[3, 4]),
    ];
    classes.iter().find(|(name, _)| class.contains(name)).map_or([false; 6], |(_, abilities)| pick(abilities))
}

/// An ability's short name from however the model wrote it ("Strength", "str", "Dex")
pub fn ability(name: &str) -> Option<usize> {
    let short: String = name.trim().chars().take(3).collect::<String>().to_ascii_uppercase();
    ABILITIES.iter().position(|&ability| ability == short)
}

/// An ability score's modifier: (score - 10) / 2, rounded down
pub fn modifier(score: u32) -> i32 {
    (score as i32 - 10).div_euclid(2)
}

pub fn signed(value: i32) -> String {
    if value >= 0 { format!("+{value}") } else { value.to_string() }
}

/// An ability score, rolled: four six-sided dice, the lowest left out. The score, and the dice.
pub fn roll_ability_score() -> (u32, [u32; 4]) {
    let dice = [roll_die(6), roll_die(6), roll_die(6), roll_die(6)];
    let lowest = *dice.iter().min().unwrap_or(&0);
    (dice.iter().sum::<u32>() - lowest, dice)
}

/// The hit die of a class: how many hit points it has at first level, before Constitution
pub fn hit_die(class: &str) -> u32 {
    let class = class.to_ascii_lowercase();
    let has = |name: &str| class.contains(name);
    if has("barbarian") {
        12
    } else if has("fighter") || has("paladin") || has("ranger") {
        10
    } else if has("sorcerer") || has("wizard") {
        6
    } else {
        8
    }
}

/// What a class has at first level, by the rules: its features, its armour, weapon and tool
/// proficiencies, and the dice its starting gold is rolled with (times 10, but for a monk)
struct ClassRules {
    names: &'static [&'static str],
    features: &'static [&'static str],
    proficiencies: &'static [&'static str],
    gold_dice: u32,
}

const CLASS_RULES: [ClassRules; 12] = [
    ClassRules { names: &["barbarian"], features: &["Rage (2 a day, +2 damage)", "Unarmoured Defence"], proficiencies: &["Light and medium armour, shields", "Simple and martial weapons"], gold_dice: 2 },
    ClassRules { names: &["bard"], features: &["Spellcasting (Charisma)", "Bardic Inspiration (d6)"], proficiencies: &["Light armour", "Simple weapons, hand crossbows, longswords, rapiers, shortswords", "Three musical instruments"], gold_dice: 5 },
    ClassRules { names: &["cleric"], features: &["Spellcasting (Wisdom)", "Divine Domain"], proficiencies: &["Light and medium armour, shields", "Simple weapons"], gold_dice: 5 },
    ClassRules { names: &["druid"], features: &["Druidic", "Spellcasting (Wisdom)"], proficiencies: &["Light and medium armour, shields (not metal)", "Clubs, daggers, darts, javelins, maces, quarterstaffs, scimitars, sickles, slings, spears", "Herbalism kit"], gold_dice: 2 },
    ClassRules { names: &["fighter"], features: &["Fighting Style", "Second Wind (1d10 + level)"], proficiencies: &["All armour, shields", "Simple and martial weapons"], gold_dice: 5 },
    ClassRules { names: &["monk"], features: &["Unarmoured Defence", "Martial Arts (d4)"], proficiencies: &["Simple weapons, shortswords", "One artisan's tool or instrument"], gold_dice: 5 },
    ClassRules { names: &["paladin"], features: &["Divine Sense", "Lay on Hands (5 x level hit points)"], proficiencies: &["All armour, shields", "Simple and martial weapons"], gold_dice: 5 },
    ClassRules { names: &["ranger"], features: &["Favoured Enemy", "Natural Explorer"], proficiencies: &["Light and medium armour, shields", "Simple and martial weapons"], gold_dice: 5 },
    ClassRules { names: &["rogue"], features: &["Expertise", "Sneak Attack (1d6)", "Thieves' Cant"], proficiencies: &["Light armour", "Simple weapons, hand crossbows, longswords, rapiers, shortswords", "Thieves' tools"], gold_dice: 4 },
    ClassRules { names: &["sorcerer"], features: &["Spellcasting (Charisma)", "Sorcerous Origin"], proficiencies: &["Daggers, darts, slings, quarterstaffs, light crossbows"], gold_dice: 3 },
    ClassRules { names: &["warlock"], features: &["Otherworldly Patron", "Pact Magic (Charisma)"], proficiencies: &["Light armour", "Simple weapons"], gold_dice: 4 },
    ClassRules { names: &["wizard"], features: &["Spellcasting (Intelligence)", "Arcane Recovery"], proficiencies: &["Daggers, darts, slings, quarterstaffs, light crossbows"], gold_dice: 4 },
];

/// What a race has, by the rules: its languages and its traits. In order, so that "half-elf"
/// is found before "elf".
const RACE_RULES: [(&str, &[&str], &[&str]); 9] = [
    ("half-elf", &["Common", "Elvish", "one more of your choice"], &["Darkvision 60 ft", "Fey Ancestry"]),
    ("half-orc", &["Common", "Orc"], &["Darkvision 60 ft", "Relentless Endurance", "Savage Attacks"]),
    ("elf", &["Common", "Elvish"], &["Darkvision 60 ft", "Fey Ancestry", "Trance", "Keen Senses"]),
    ("dwarf", &["Common", "Dwarvish"], &["Darkvision 60 ft", "Dwarven Resilience", "Stonecunning"]),
    ("halfling", &["Common", "Halfling"], &["Lucky", "Brave", "Halfling Nimbleness"]),
    ("gnome", &["Common", "Gnomish"], &["Darkvision 60 ft", "Gnome Cunning"]),
    ("tiefling", &["Common", "Infernal"], &["Darkvision 60 ft", "Hellish Resistance", "Infernal Legacy"]),
    ("dragonborn", &["Common", "Draconic"], &["Draconic Ancestry", "Breath Weapon", "Damage Resistance"]),
    ("human", &["Common", "one more of your choice"], &[]),
];

impl CharacterRequest {
    /// The request with what the model left out and the rules say (for the class and race it
    /// names) put in: features, proficiencies, languages, and starting gold rolled for real
    pub fn with_the_rules_filled_in(mut self) -> CharacterRequest {
        let class = self.class.to_ascii_lowercase();
        let race = self.race.to_ascii_lowercase();
        let class_rules = CLASS_RULES.iter().find(|rules| rules.names.iter().any(|name| class.contains(name)));
        let race_rules = RACE_RULES.iter().find(|(name, _, _)| race.contains(name));
        let mut added = Vec::new();
        if self.features.is_empty() {
            let from_class = class_rules.map(|rules| rules.features).unwrap_or_default();
            let from_race = race_rules.map(|(_, _, traits)| *traits).unwrap_or_default();
            self.features = from_class.iter().chain(from_race).map(|feature| feature.to_string()).collect();
            if !self.features.is_empty() {
                added.push("features");
            }
        }
        if self.proficiencies.is_empty() {
            if let Some(rules) = class_rules {
                self.proficiencies = rules.proficiencies.iter().map(|proficiency| proficiency.to_string()).collect();
                added.push("proficiencies");
            }
        }
        if self.languages.is_empty() {
            if let Some((_, languages, _)) = race_rules {
                self.languages = languages.iter().map(|language| language.to_string()).collect();
                added.push("languages");
            }
        }
        if self.gold.is_none() {
            if let Some(rules) = class_rules {
                let rolled: u32 = (0..rules.gold_dice).map(|_| roll_die(4)).sum();
                let monk = rules.names.contains(&"monk");
                self.gold = Some(if monk { rolled } else { rolled * 10 });
                added.push("gold");
            }
        }
        if !added.is_empty() {
            log::info!("Filled in from the rules for a {} {}: {}", self.race, self.class, added.join(", "));
        }
        self
    }
}

/// A weapon a character carries
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Weapon {
    pub name: String,
    /// The ability it attacks with: STR, or DEX for finesse and ranged weapons
    pub ability: String,
    /// Its damage dice and type, before the ability's modifier: "1d8 bludgeoning"
    pub damage: String,
}

/// What the model asks for in a character: it chooses, the dice decide the scores
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CharacterRequest {
    pub name: String,
    /// Who plays them
    pub player: String,
    /// Male, female, or as the player says: kept, so that portraits and the story get it right
    pub sex: String,
    /// How they look (face, hair, build, clothes), for portraits
    pub look: String,
    pub race: String,
    pub class: String,
    pub level: u32,
    pub background: String,
    pub alignment: String,
    /// Abilities, most important first, for the highest rolls to go to
    pub ability_order: Vec<String>,
    /// Racial and other bonuses to abilities
    pub bonuses: Vec<(String, i32)>,
    pub armor_class: Option<u32>,
    pub speed: Option<u32>,
    pub skills: Vec<String>,
    pub equipment: Vec<String>,
    pub features: Vec<String>,
    pub weapons: Vec<Weapon>,
    pub languages: Vec<String>,
    /// Armour, weapon and tool proficiencies
    pub proficiencies: Vec<String>,
    pub personality: String,
    pub ideals: String,
    pub bonds: String,
    pub flaws: String,
    pub gold: Option<u32>,
    /// Scores the character already has (STR to CHA, bonuses included): used as they are, not rolled
    pub scores: Option<[u32; 6]>,
    /// The abilities (STR to CHA) whose scores were given, not rolled
    pub given: Vec<String>,
}

fn one() -> i32 {
    1
}

/// A character, rolled up
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Character {
    pub request: CharacterRequest,
    /// Scores in the order of ABILITIES, bonuses added
    pub scores: [u32; 6],
    /// The six scores as rolled, highest first
    pub rolled: Vec<u32>,
    /// Their most hit points, the house rule's multiplier included
    pub hit_points: i32,
    pub armor_class: u32,
    pub proficiency: i32,
    /// How many times the rules' hit points they have, by the campaign's house rule (1: as the rules have it)
    #[serde(default = "one")]
    pub hit_point_multiplier: i32,
    /// Hit points, experience, money and so on, as the game goes on
    #[serde(default)]
    pub state: crate::play::PlayState,
}

impl Character {
    /// Roll a character up: six scores, the highest to the abilities the model put first
    pub fn roll(request: CharacterRequest) -> Character {
        let request = request.with_the_rules_filled_in();
        // A character who has scores already keeps them
        if let Some(scores) = request.scores {
            let mut character = Self::from_scores(CharacterRequest { ability_order: ABILITIES.iter().map(|a| a.to_string()).collect(), bonuses: Vec::new(), ..request }, &scores);
            character.rolled = Vec::new();
            return character;
        }
        let mut rolled: Vec<u32> = (0..6).map(|_| roll_ability_score().0).collect();
        rolled.sort_unstable_by(|a, b| b.cmp(a));
        Self::from_scores(request, &rolled)
    }

    /// The character with these scores (highest first) given out by the model's order
    pub fn from_scores(request: CharacterRequest, rolled: &[u32]) -> Character {
        let mut order: Vec<usize> = Vec::new();
        for name in &request.ability_order {
            if let Some(index) = ability(name).filter(|index| !order.contains(index)) {
                order.push(index);
            }
        }
        // Any left out, in the usual order
        order.extend((0..6).filter(|index| !order.contains(index)).collect::<Vec<_>>());

        let mut scores = [10u32; 6];
        for (&index, &score) in order.iter().zip(rolled) {
            scores[index] = score;
        }
        for (name, amount) in &request.bonuses {
            if let Some(index) = ability(name) {
                scores[index] = (scores[index] as i32 + amount).clamp(1, 30) as u32;
            }
        }

        let level = request.level.clamp(1, 20);
        let constitution = modifier(scores[2]);
        let die = hit_die(&request.class) as i32;
        // Full at first level, then the die's average (rounded up) for each level after
        let hit_points = (die + constitution + (level as i32 - 1) * (die / 2 + 1 + constitution)).max(1);
        let armor_class = request.armor_class.unwrap_or((10 + modifier(scores[1])).max(1) as u32);
        let proficiency = 2 + (level as i32 - 1) / 4;
        Character { request: CharacterRequest { level, ..request }, scores, rolled: rolled.to_vec(), hit_points, armor_class, proficiency, hit_point_multiplier: 1, state: Default::default() }
    }

    /// How many attacks they make with the Attack action, by their class and level (Extra Attack)
    pub fn attacks_per_turn(&self) -> usize {
        let class = self.request.class.to_lowercase();
        let level = self.request.level;
        if class.contains("fighter") {
            return match level { 20.. => 4, 11.. => 3, 5.. => 2, _ => 1 };
        }
        if ["barbarian", "paladin", "ranger", "monk"].iter().any(|name| class.contains(name)) && level >= 5 {
            return 2;
        }
        1
    }

    /// The character under a house rule of `multiplier` times the rules' hit points: their most
    /// hit points scaled from the multiplier they had to this one, and the damage they have taken
    /// kept as it is (damage is as the rules have it). Whether anything changed.
    pub fn with_hit_point_multiplier(&mut self, multiplier: i32) -> bool {
        let multiplier = multiplier.clamp(1, 20);
        let had = self.hit_point_multiplier.max(1);
        if multiplier == had {
            return false;
        }
        let scale = |points: i32| ((points as i64 * multiplier as i64 + had as i64 / 2) / had as i64).max(1) as i32;
        let taken = self.state.hit_points.map(|now| (self.hit_points - now.max(0)).max(0));
        self.hit_points = scale(self.hit_points);
        self.state.hit_points = taken.map(|taken| (self.hit_points - taken).max(0));
        self.hit_point_multiplier = multiplier;
        for field in ["HPMax", "HPCurrent"] {
            if !self.state.sheet_out_of_date.iter().any(|kept| kept == field) {
                self.state.sheet_out_of_date.push(field.to_string());
            }
        }
        true
    }

    /// The bonus to a saving throw, by ability (its index in ABILITIES)
    pub fn save_bonus(&self, ability: usize) -> (i32, bool) {
        let proficient = saving_throws(&self.request.class)[ability];
        (modifier(self.scores[ability]) + if proficient { self.proficiency } else { 0 }, proficient)
    }

    /// The bonus to a skill (its index in SKILLS), and whether the character is proficient in it
    pub fn skill_bonus(&self, skill: usize) -> (i32, bool) {
        let (name, ability) = SKILLS[skill];
        let simple = |text: &str| text.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphabetic()).collect::<String>();
        let proficient = self.request.skills.iter().any(|known| {
            let (known, name) = (simple(known), simple(name));
            !known.is_empty() && (known == name || name.starts_with(&known) || known.starts_with(&name))
        });
        (modifier(self.scores[ability]) + if proficient { self.proficiency } else { 0 }, proficient)
    }

    /// A weapon's attack bonus and damage, with the ability's modifier
    pub fn attack(&self, weapon: &Weapon) -> (String, String) {
        let ability = ability(&weapon.ability).unwrap_or(0);
        let bonus = modifier(self.scores[ability]);
        let damage = weapon.damage.trim().replace(" + ", "+").replace(" - ", "-");
        let (dice, kind) = damage.split_once(' ').unwrap_or((&damage, ""));
        // Just the dice: a modifier the model put in already is the ability's, worked out here
        let dice = Dice::parse(dice).map(|dice| format!("{}d{}", dice.count, dice.sides)).unwrap_or_else(|| dice.to_string());
        let damage = match bonus {
            0 => format!("{dice} {kind}").trim().to_string(),
            _ => format!("{dice}{} {kind}", signed(bonus)).trim().to_string(),
        };
        (signed(bonus + self.proficiency), damage)
    }

    /// The sheet, as tables to write: abilities, then the rest
    pub fn tables(&self) -> Vec<Table> {
        let request = &self.request;
        let strings = |cells: &[&str]| cells.iter().map(|cell| cell.to_string()).collect::<Vec<_>>();
        let title = format!("{}: {} {} {}", request.name, request.race, request.class, request.level);
        let abilities: Vec<Vec<String>> = ABILITIES
            .iter()
            .zip(self.scores)
            .map(|(ability, score)| strings(&[ability, &score.to_string(), &signed(modifier(score))]))
            .collect();
        let mut details = vec![
            strings(&["HP", &self.hit_points.to_string()]),
            strings(&["AC", &self.armor_class.to_string()]),
            strings(&["Speed", &format!("{} ft", request.speed.unwrap_or(30))]),
            strings(&["Prof.", &signed(self.proficiency)]),
            strings(&["Init.", &signed(modifier(self.scores[1]))]),
        ];
        if !request.background.trim().is_empty() {
            details.push(strings(&["Bkgd.", request.background.trim()]));
        }
        if !request.alignment.trim().is_empty() {
            details.push(strings(&["Align.", request.alignment.trim()]));
        }
        let mut tables = vec![
            Table::new(Some(&title), &strings(&["Ability", "Score", "Mod"]), &abilities),
            Table::new(Some("Details"), &[], &details),
        ];
        // Skills, gear and features side by side, a row each
        let lists = [("Skills", &request.skills), ("Gear", &request.equipment), ("Features", &request.features)];
        let lists: Vec<(&str, &Vec<String>)> = lists.into_iter().filter(|(_, items)| !items.is_empty()).collect();
        if !lists.is_empty() {
            let rows = lists.iter().map(|(_, items)| items.len()).max().unwrap_or(0).min(10);
            let headers: Vec<String> = lists.iter().map(|(name, _)| name.to_string()).collect();
            let cells: Vec<Vec<String>> = (0..rows).map(|row| lists.iter().map(|(_, items)| items.get(row).cloned().unwrap_or_default()).collect()).collect();
            tables.push(Table::new(None, &headers, &cells));
        }
        tables
    }

    /// The sheet in a line or two of text, for remembering
    pub fn summary(&self) -> String {
        let request = &self.request;
        let scores: Vec<String> = ABILITIES.iter().zip(self.scores).map(|(ability, score)| format!("{ability} {score} ({})", signed(modifier(score)))).collect();
        let sex = request.sex.trim();
        let mut text = format!(
            "{}{}: {} {} level {}; {}; HP {}, AC {}, speed {} ft, proficiency {}",
            request.name,
            if sex.is_empty() { String::new() } else { format!(" ({sex})") },
            request.race,
            request.class,
            request.level,
            scores.join(", "),
            self.hit_points,
            self.armor_class,
            request.speed.unwrap_or(30),
            signed(self.proficiency)
        );
        for (name, items) in [("looks", vec![request.look.clone()]), ("background", vec![request.background.clone()]), ("alignment", vec![request.alignment.clone()]), ("skills", request.skills.clone()), ("gear", request.equipment.clone()), ("features", request.features.clone())] {
            let items: Vec<String> = items.into_iter().filter(|item| !item.trim().is_empty()).collect();
            if !items.is_empty() {
                text.push_str(&format!("; {name}: {}", items.join(", ")));
            }
        }
        text.push_str(&format!("; {}", self.play_summary()));
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_damage_modifier_is_added_once() {
        let character = Character::roll(CharacterRequest { class: "Rogue".into(), scores: Some([8, 14, 13, 12, 13, 11]), ..Default::default() });
        for damage in ["1d6 slashing", "1d6+2 slashing", "1d6 + 2 slashing"] {
            let weapon = Weapon { name: "Shortsword".into(), ability: "DEX".into(), damage: damage.into() };
            assert_eq!(character.attack(&weapon).1, "1d6+2 slashing", "{damage}");
        }
        // With an ability modifier of +0 (Charisma 11), none
        let staff = Weapon { name: "Staff".into(), ability: "CHA".into(), damage: "1d6+1 bludgeoning".into() };
        assert_eq!(character.attack(&staff).1, "1d6 bludgeoning");
    }

    #[test]
    fn what_the_model_leaves_out_the_rules_fill_in() {
        let request = CharacterRequest { name: "Zextres".into(), race: "Human".into(), class: "Paladin".into(), level: 1, ..Default::default() }.with_the_rules_filled_in();
        assert!(request.features.iter().any(|feature| feature == "Divine Sense"));
        assert_eq!(request.proficiencies, vec!["All armour, shields", "Simple and martial weapons"]);
        assert_eq!(request.languages[0], "Common");
        let gold = request.gold.expect("gold rolled");
        assert!((50..=200).contains(&gold) && gold % 10 == 0, "{gold}");

        // A half-elf is not taken for an elf, and what the model gave is kept
        let request = CharacterRequest { race: "Half-elf".into(), class: "Bard".into(), features: vec!["Song".into()], gold: Some(7), ..Default::default() }.with_the_rules_filled_in();
        assert_eq!(request.features, vec!["Song"]);
        assert_eq!(request.gold, Some(7));
        assert!(request.languages.contains(&"Elvish".to_string()) && request.languages.len() == 3);
    }

    #[test]
    fn dice_are_read_as_they_are_written() {
        assert_eq!(Dice::parse("d20"), Some(Dice { count: 1, sides: 20, modifier: 0 }));
        assert_eq!(Dice::parse("2d6+3"), Some(Dice { count: 2, sides: 6, modifier: 3 }));
        assert_eq!(Dice::parse(" 1D8 - 1 "), Some(Dice { count: 1, sides: 8, modifier: -1 }));
        assert_eq!(Dice::parse("D4"), Some(Dice { count: 1, sides: 4, modifier: 0 }));
        assert_eq!(Dice::parse("d7"), None);
        assert_eq!(Dice::parse("50d6"), None);
        assert_eq!(Dice::parse("twenty"), None);
    }

    #[test]
    fn every_face_comes_up_and_no_other() {
        let mut seen = [0u32; 21];
        for _ in 0..4000 {
            seen[roll_die(20) as usize] += 1;
        }
        assert_eq!(seen[0], 0);
        // Each face about 200 times in 4000
        assert!(seen[1..].iter().all(|&count| (100..=320).contains(&count)), "{seen:?}");
    }

    #[test]
    fn rolls_are_written_with_their_sums() {
        let roll = |count, sides, modifier, rolled: &[u32]| DiceRoll { dice: Dice { count, sides, modifier }, rolled: rolled.to_vec() };
        assert_eq!(roll(1, 20, 0, &[14]).describe(), "d20: 14");
        assert_eq!(roll(2, 6, 3, &[4, 5]).describe(), "2d6+3: 4 + 5 + 3 = 12");
        assert_eq!(roll(1, 8, -1, &[6]).describe(), "d8-1: 6 - 1 = 5");
        assert_eq!(roll(1, 20, 0, &[20]).describe(), "d20: 20 (natural 20!)");
        assert_eq!(roll(1, 20, 5, &[1]).describe(), "d20+5: 1 + 5 = 6 (natural 1!)");
    }

    #[test]
    fn ability_scores_are_the_best_three_of_four_dice() {
        for _ in 0..200 {
            let (score, dice) = roll_ability_score();
            assert!((3..=18).contains(&score));
            assert_eq!(score, dice.iter().sum::<u32>() - dice.iter().min().unwrap());
        }
        assert_eq!(modifier(10), 0);
        assert_eq!(modifier(15), 2);
        assert_eq!(modifier(8), -1);
        assert_eq!(modifier(3), -4);
    }

    #[test]
    fn the_highest_rolls_go_to_the_abilities_put_first() {
        let request = CharacterRequest {
            name: "Brina".into(),
            race: "Half-orc".into(),
            class: "Barbarian".into(),
            level: 1,
            ability_order: vec!["Strength".into(), "con".into(), "DEX".into()],
            bonuses: vec![("STR".into(), 2), ("Con".into(), 1)],
            skills: vec!["Athletics".into(), "Survival".into()],
            equipment: vec!["Greataxe".into()],
            ..Default::default()
        };
        let character = Character::from_scores(request, &[16, 15, 14, 12, 10, 8]);
        assert_eq!(character.scores, [18, 14, 16, 12, 10, 8]);
        // A barbarian's d12, plus Constitution 16's +3
        assert_eq!(character.hit_points, 15);
        // No armour given: 10 + Dexterity's +2
        assert_eq!(character.armor_class, 12);
        assert_eq!(character.proficiency, 2);

        let tables = character.tables();
        assert_eq!(tables.len(), 3);
        assert_eq!(tables[0].title.as_deref(), Some("Brina: Half-orc Barbarian 1"));
        assert_eq!(tables[0].rows[0], vec!["STR", "18", "+4"]);
        assert!(character.summary().contains("STR 18 (+4)") && character.summary().contains("HP 15"));
    }

    #[test]
    fn saves_skills_and_attacks_add_proficiency_where_the_character_has_it() {
        let request = CharacterRequest {
            name: "Thora".into(),
            class: "Cleric".into(),
            skills: vec!["medicine".into(), "Sleight".into()],
            scores: Some([14, 10, 16, 8, 16, 12]),
            weapons: vec![Weapon { name: "Warhammer".into(), ability: "STR".into(), damage: "1d8 bludgeoning".into() }],
            ..Default::default()
        };
        let character = Character::roll(request);
        assert_eq!(character.scores, [14, 10, 16, 8, 16, 12], "scores given are kept");
        // Clerics save with Wisdom and Charisma
        assert_eq!(character.save_bonus(4), (5, true));
        assert_eq!(character.save_bonus(0), (2, false));
        let skill = |name: &str| SKILLS.iter().position(|(skill, _)| *skill == name).unwrap();
        assert_eq!(character.skill_bonus(skill("Medicine")), (5, true));
        assert_eq!(character.skill_bonus(skill("Sleight of Hand")), (2, true));
        assert_eq!(character.skill_bonus(skill("Arcana")), (-1, false));
        assert_eq!(character.attack(&character.request.weapons[0]), ("+4".to_string(), "1d8+2 bludgeoning".to_string()));
    }

    #[test]
    fn a_house_rule_multiplies_hit_points_and_keeps_the_damage_taken() {
        let mut zextres = Character::roll(CharacterRequest { name: "Zextres".into(), class: "Fighter".into(), scores: Some([16, 10, 11, 10, 8, 13]), ..Default::default() });
        assert_eq!(zextres.hit_points, 10);
        zextres.state.hit_points = Some(7);
        assert!(zextres.with_hit_point_multiplier(10));
        assert_eq!((zextres.hit_points, zextres.state.hit_points), (100, Some(97)));
        assert!(zextres.state.sheet_out_of_date.contains(&"HPMax".to_string()));
        assert!(!zextres.with_hit_point_multiplier(10), "already so");
        assert!(zextres.with_hit_point_multiplier(1));
        assert_eq!((zextres.hit_points, zextres.state.hit_points), (10, Some(7)));
        // Down at 0 of 10: 10 taken, so 90 of 100
        zextres.state.hit_points = Some(0);
        zextres.with_hit_point_multiplier(10);
        assert_eq!(zextres.state.hit_points, Some(90));
    }
}
