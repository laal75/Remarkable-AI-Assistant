//! Rolls as the rules of Dungeons & Dragons 5th edition have them: the modifier from the
//! character sheet (or a monster's statistics), advantage and disadvantage, critical hits and
//! misses on attacks, doubled dice for critical damage, and the number to beat from what the
//! roll is against (an armour class, a passive Perception). The dice are rolled for real.
//!
//! The monsters' statistics are from the System Reference Document 5.1 (Wizards of the Coast),
//! licensed under CC-BY-4.0: all of them in prompts/srd_monsters.json (made by
//! tools/srd_tables.py), the common ones named in prompts/monsters_srd.json.

use crate::tabletop::{ability, modifier, roll_die, signed, Character, Dice, SKILLS};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Deserialize)]
pub struct MonsterAttack {
    pub name: String,
    pub bonus: i32,
    pub damage: String,
}

/// A monster's statistics, as much as rolls need
#[derive(Debug, Clone, Deserialize)]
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
fn challenge(cr: f32) -> String {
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
    line
}

/// The monster a name is of: "goblin scout", "the goblins", "Goblin boss" (the longest name in it)
pub fn monster(name: &str) -> Option<&'static Monster> {
    let name = name.to_lowercase();
    monsters()
        .iter()
        .filter(|monster| {
            let known = monster.name.to_lowercase();
            name.match_indices(&known).any(|(at, _)| {
                let before = name[..at].chars().last().is_none_or(|c| !c.is_alphanumeric());
                let rest = &name[at + known.len()..];
                let rest = rest.strip_prefix("es").or_else(|| rest.strip_prefix('s')).unwrap_or(rest);
                before && rest.chars().next().is_none_or(|c| !c.is_alphanumeric())
            })
        })
        .max_by_key(|monster| monster.name.len())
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
            _ => Kind::Plain,
        }
    }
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
}

/// A roll made
#[derive(Debug, Clone, PartialEq)]
pub struct Rolled {
    pub line: String,
    pub total: i32,
    pub success: Option<bool>,
    /// An attack that was a critical hit
    pub critical: bool,
}

/// Armour that makes its wearer clumsy at sneaking (the rules' Stealth disadvantage)
const NOISY_ARMOUR: [&str; 7] = ["padded", "scale mail", "half plate", "ring mail", "chain mail", "splint", "plate armor"];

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
fn roll_damage(damage: &str, critical: bool) -> Option<(i32, String)> {
    let damage = damage.trim().replace(" + ", "+").replace(" - ", "-");
    let (dice, kind) = damage.split_once(' ').unwrap_or((&damage, ""));
    let dice = Dice::parse(dice)?;
    let dice = if critical { Dice { count: dice.count * 2, ..dice } } else { dice };
    let rolled = dice.roll();
    Some((rolled.total().max(0), format!("{}{}{}", rolled.describe(), if kind.is_empty() { String::new() } else { format!(" {kind}") }, if critical { " (critical: dice doubled)" } else { "" })))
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
            let rolled = damage.as_deref().and_then(|damage| roll_damage(damage, self.critical)).or_else(|| self.dice.map(|dice| {
                let dice = if self.critical { Dice { count: dice.count * 2, ..dice } } else { dice };
                let rolled = dice.roll();
                (rolled.total().max(0), rolled.describe())
            }));
            return match rolled {
                Some((total, text)) => Rolled { line: format!("{label}: {text}"), total, success: None, critical: false },
                None => Rolled { line: format!("{label}: no damage dice"), total: 0, success: None, critical: false },
            };
        }
        if let (Kind::Spell, Some(spell)) = (self.kind, self.spell) {
            return self.cast(spell, &label);
        }
        if self.kind == Kind::DeathSave {
            // No modifier: the d20 as it comes; what it means is worked out on the character
            let die = roll_die(20);
            return Rolled { line: format!("{label}: death saving throw, d20: {die}"), total: die as i32, success: Some(die >= 10), critical: false };
        }
        if self.kind == Kind::Plain || (self.roller.is_none() && self.kind != Kind::Initiative && self.dice.is_some_and(|dice| dice.sides != 20)) {
            let Some(dice) = self.dice else {
                return Rolled { line: format!("{label}: no dice"), total: 0, success: None, critical: false };
            };
            let rolled = dice.roll();
            let success = self.target.map(|target| rolled.total() >= target);
            return Rolled { line: format!("{label}: {}{}", rolled.describe(), target_text(self.target, success)), total: rolled.total(), success, critical: false };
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
                Kind::Attack => against.armour_class().map(|ac| (ac, format!("{}'s AC {ac}", against.name()))),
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
        let (die, how) = d20(advantage, disadvantage);
        let total = die as i32 + modifier_now;
        let mut critical = false;
        let success = match (self.kind, target) {
            (Kind::Attack, _) if die == 20 => {
                critical = true;
                Some(true)
            }
            (Kind::Attack, Some(target)) if against_down && die != 1 && total >= target => {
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
                (Some(target), Some(true)) if critical => line.push_str(&format!(" (needs {target}): a HIT - a CRITICAL HIT on someone unconscious")),
                (Some(target), Some(true)) => line.push_str(&format!(" (needs {target}): a HIT")),
                (Some(target), Some(false)) => line.push_str(&format!(" (needs {target}): a MISS (no damage)")),
                _ => {}
            }
        } else {
            line.push_str(&target_text(target, success));
        }
        if let (Kind::Attack, Some(true)) = (self.kind, success) {
            let weapon = weapon_damage.as_deref().and_then(|damage| roll_damage(damage, critical));
            if let Some((_, text)) = &weapon {
                line.push_str(&format!("; damage {text}"));
            }
            let mut dealt = weapon.as_ref().map(|(total, _)| *total).unwrap_or(0);
            // Extra damage of its own kind (a smite's radiant), added to the weapon's
            if let Some((extra, text)) = self.extra_damage.as_deref().map(str::trim).filter(|extra| !extra.is_empty()).and_then(|extra| roll_damage(extra, critical)) {
                line.push_str(&format!("; plus {text}"));
                if let Some((weapon_total, _)) = weapon {
                    line.push_str(&format!("; {} damage in all", weapon_total + extra));
                }
                dealt += extra;
            }
            line.push_str(&drops(&self.against, dealt));
        }
        Rolled { line, total, success, critical }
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
            let (die, how) = d20(self.advantage, self.disadvantage);
            let total = die as i32 + bonus;
            let target = self.target.or_else(|| self.against.as_ref().and_then(Who::armour_class));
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
                if let Some((dealt, text)) = damage.as_deref().and_then(|damage| roll_damage(damage, critical)) {
                    line.push_str(&format!("; damage {text}"));
                    line.push_str(&drops(&self.against, dealt));
                }
            }
            return Rolled { line, total, success: Some(hit), critical };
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
            let saved = save_bonus.map(|bonus| {
                let (die, how) = d20(false, false);
                let total = die as i32 + bonus;
                line.push_str(&format!(": {} rolls {how}, {} = {total}", target_name.clone().unwrap_or_default(), signed(bonus)));
                total >= dc
            });
            match saved {
                Some(true) => line.push_str(" - SAVED"),
                Some(false) => line.push_str(" - FAILED"),
                None => {}
            }
            if let Some((total, text)) = damage.as_deref().and_then(|damage| roll_damage(damage, false)) {
                let on_save = if spell.save_success == "half" { "half on a save" } else { "none on a save" };
                match saved {
                    Some(true) if spell.save_success == "half" => {
                        line.push_str(&format!("; damage {text}, halved: {}", total / 2));
                        line.push_str(&drops(&self.against, total / 2));
                    }
                    Some(true) => line.push_str("; no damage"),
                    Some(false) => {
                        line.push_str(&format!("; damage {text}"));
                        line.push_str(&drops(&self.against, total));
                    }
                    None => line.push_str(&format!("; damage {text} ({on_save})")),
                }
            }
            return Rolled { line, total: dc, success: saved.map(|saved| !saved), critical: false };
        }
        // Healing
        if let Some(healing) = spell.healing(slot.max(1), modifier_now) {
            if let Some(rolled) = Dice::parse(&healing).map(|dice| dice.roll()) {
                line.push_str(&format!(": heals {}", rolled.describe()));
                return Rolled { line, total: rolled.total(), success: None, critical: false };
            }
        }
        // Damage that needs no roll to hit (Magic Missile)
        if let Some((total, text)) = damage.as_deref().and_then(|damage| roll_damage(damage, false)) {
            line.push_str(&format!(": damage {text}"));
            return Rolled { line, total, success: None, critical: false };
        }
        line.push_str(&format!(" - no dice: {}", spell.text.split(". ").next().unwrap_or("").trim()));
        Rolled { line, total: 0, success: None, critical: false }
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
fn drops(against: &Option<Who>, dealt: i32) -> String {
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
            dice: None,
            target: None,
            label: "Scimitar".into(),
        };
        let rolled = attack.roll();
        assert!(rolled.line.contains("with advantage") && rolled.line.contains("+4 = ") && (rolled.line.contains("Zextres's AC 18") || rolled.line.contains("natural")), "{}", rolled.line);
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
            assert!(bolt.line.contains("2d10"), "a cantrip's dice grow at level 5: {}", bolt.line);
        }
        assert!(cast("Magic Missile").line.contains("force"));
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
}

