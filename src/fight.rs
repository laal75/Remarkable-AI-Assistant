//! A fight as it goes: who is in it, each enemy's hit points as they are now, and the
//! conditions on them (prone, frightened...), kept between replies so that damage comes off for
//! real and conditions give advantage and disadvantage as the rules of D&D 5th edition have them.
//! The characters' own hit points and conditions are kept on the characters.

use crate::rolls::Monster;
use serde::{Deserialize, Serialize};

/// The rules' conditions
pub const CONDITIONS: [&str; 15] = [
    "blinded",
    "charmed",
    "deafened",
    "frightened",
    "grappled",
    "incapacitated",
    "invisible",
    "paralyzed",
    "petrified",
    "poisoned",
    "prone",
    "restrained",
    "stunned",
    "unconscious",
    "raging",
];

/// The rules' name of a condition, however it is written ("knocked prone", "Paralysed"); raging
/// (a barbarian's Rage) is kept as one too
pub fn condition_name(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase().replace("paralysed", "paralyzed").replace("rage", "raging").replace("ragingd", "raging");
    CONDITIONS.iter().copied().find(|condition| text.contains(condition) || (condition.len() > 6 && text.contains(&condition[..condition.len() - 2])))
}

/// One of the enemies (or anyone else in the fight who is not a character)
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Combatant {
    /// As it is called in the fight: "Goblin 2", "The Beast of the Old Mill"
    pub name: String,
    /// The monster (or the game's own creature) whose statistics it has
    pub stats: String,
    pub hit_points: i32,
    pub most_hit_points: i32,
    pub conditions: Vec<String>,
    /// Abilities used that must recharge before they are used again (a breath weapon)
    pub spent: Vec<String>,
}

impl Combatant {
    pub fn is_down(&self) -> bool {
        self.hit_points <= 0
    }

    pub fn has(&self, condition: &str) -> bool {
        self.conditions.iter().any(|known| known == condition)
    }

    /// Its hit points and conditions, in a few words
    pub fn status(&self) -> String {
        let mut text = if self.is_down() { format!("{}: DOWN (0/{} HP)", self.name, self.most_hit_points) } else { format!("{}: {}/{} HP", self.name, self.hit_points, self.most_hit_points) };
        if !self.conditions.is_empty() {
            text.push_str(&format!(", {}", self.conditions.join(", ")));
        }
        if !self.spent.is_empty() {
            text.push_str(&format!("; used, to recharge: {}", self.spent.join(", ")));
        }
        text
    }
}

/// The fight going on, if one is
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fight {
    pub combatants: Vec<Combatant>,
    /// The experience for this fight has been given (its enemies all down, or it was ended)
    pub rewarded: bool,
    /// The fights won before, oldest first: kept for good, so that the story remembers them
    pub won: Vec<Won>,
}

/// A fight won: when, against whom, and the experience it gave
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Won {
    pub day: u32,
    pub hour: u32,
    /// Those beaten: "The Beast of the Old Mill", "Goblin", "Goblin 2"
    pub foes: Vec<String>,
    pub xp: u32,
    /// Who it was given to
    pub given_to: Vec<String>,
}

impl Won {
    /// "day 1, 18:00: The Beast of the Old Mill - 450 XP (Zextres)"
    pub fn line(&self) -> String {
        format!(
            "day {}, {:02}:00: {} - {} XP{}",
            self.day,
            self.hour,
            if self.foes.is_empty() { "enemies".to_string() } else { self.foes.join(", ") },
            self.xp,
            if self.given_to.is_empty() { String::new() } else { format!(" ({})", self.given_to.join(", ")) }
        )
    }
}

impl Fight {
    /// A new fight: the last one's enemies gone, the fights won before kept
    pub fn next_fight(&mut self) {
        self.combatants.clear();
        self.rewarded = false;
    }

    /// The experience for beating this fight's enemies (those down, or all of them, if they
    /// fled or gave up): its total by the rules (each monster's XP), and who they were. None if
    /// it was given already, or there is no one to give it for.
    pub fn experience(&self, all: bool, xp_of: impl Fn(&str) -> Option<u32>) -> Option<(u32, Vec<String>)> {
        if self.rewarded {
            return None;
        }
        let beaten: Vec<&Combatant> = self.combatants.iter().filter(|combatant| all || combatant.is_down()).collect();
        if beaten.is_empty() {
            return None;
        }
        let xp = beaten.iter().map(|combatant| xp_of(&combatant.stats).unwrap_or(0)).sum();
        Some((xp, beaten.iter().map(|combatant| combatant.name.clone()).collect()))
    }

    /// The fight is won (or over): kept among the fights won, its experience given
    pub fn record_win(&mut self, won: Won) {
        self.rewarded = true;
        self.won.push(won);
    }

    /// The fights won, the latest few, for the game master
    pub fn won_for_prompt(&self) -> String {
        let shown = self.won.len().saturating_sub(8);
        self.won[shown..].iter().map(|won| format!("- {}", won.line())).collect::<Vec<_>>().join("\n")
    }

    /// Whether this creature (by its statistics' name) has been beaten in a fight won
    pub fn beaten(&self, stats: &str) -> Option<&Won> {
        self.won.iter().rev().find(|won| won.foes.iter().any(|foe| foe.eq_ignore_ascii_case(stats) || foe.to_lowercase().starts_with(&format!("{} ", stats.to_lowercase()))))
    }

    /// Whether anyone is still standing against the party
    pub fn is_on(&self) -> bool {
        self.combatants.iter().any(|combatant| !combatant.is_down())
    }

    /// A monster joins the fight, at its full hit points, named so that two of a kind are told
    /// apart ("Goblin", then "Goblin 2"); which one it is
    pub fn join(&mut self, name: &str, monster: &Monster) -> usize {
        let name = name.trim();
        let name = if name.is_empty() { monster.name.as_str() } else { name };
        let taken = |wanted: &str| self.combatants.iter().any(|combatant| combatant.name.eq_ignore_ascii_case(wanted));
        let mut named = name.to_string();
        let mut number = 2;
        while taken(&named) {
            named = format!("{name} {number}");
            number += 1;
        }
        self.combatants.push(Combatant { name: named, stats: monster.name.clone(), hit_points: monster.hp, most_hit_points: monster.hp, ..Default::default() });
        self.combatants.len() - 1
    }

    /// Which one `text` means ("the second goblin" is not understood: "Goblin 2" is): one named
    /// in it (the longest name), else the first still standing with that monster's statistics
    pub fn find(&self, text: &str, monster: Option<&Monster>) -> Option<usize> {
        let text = text.to_lowercase();
        let named = self
            .combatants
            .iter()
            .enumerate()
            .filter(|(_, combatant)| {
                let name = combatant.name.to_lowercase();
                text.match_indices(&name).any(|(at, _)| {
                    let rest = &text[at + name.len()..];
                    rest.chars().next().is_none_or(|c| !c.is_alphanumeric())
                })
            })
            .max_by_key(|(_, combatant)| combatant.name.len())
            .map(|(index, _)| index);
        let of_kind = |stats: &str, down: bool| self.combatants.iter().position(|combatant| combatant.stats == stats && combatant.is_down() == down);
        match named {
            // Named only by what it is ("the goblin"), and that one is down: one still standing
            Some(index) if self.combatants[index].is_down() && self.combatants[index].name.eq_ignore_ascii_case(&self.combatants[index].stats) => of_kind(&self.combatants[index].stats, false).or(Some(index)),
            Some(index) => Some(index),
            None => {
                let monster = monster?;
                of_kind(&monster.name, false).or_else(|| of_kind(&monster.name, true))
            }
        }
    }

    /// The one `text` means, joining the fight if it is not in it yet (when it has statistics)
    pub fn find_or_join(&mut self, text: &str, monster: Option<&Monster>) -> Option<usize> {
        self.find(text, monster).or_else(|| monster.map(|monster| self.join(&monster.name, monster)))
    }

    /// Damage to one of them: what it leaves, said plainly
    pub fn damage(&mut self, index: usize, dealt: i32) -> String {
        let combatant = &mut self.combatants[index];
        if dealt <= 0 {
            return combatant.status();
        }
        let was_down = combatant.is_down();
        combatant.hit_points = (combatant.hit_points - dealt).max(0);
        if combatant.is_down() && !was_down {
            combatant.conditions.retain(|condition| condition == "unconscious");
            format!("{} DROPS: 0/{} HP", combatant.name, combatant.most_hit_points)
        } else {
            format!("{}: {}/{} HP left", combatant.name, combatant.hit_points, combatant.most_hit_points)
        }
    }

    /// Healing for one of them
    pub fn heal(&mut self, index: usize, healed: i32) -> String {
        let combatant = &mut self.combatants[index];
        combatant.hit_points = (combatant.hit_points + healed.max(0)).min(combatant.most_hit_points);
        combatant.status()
    }

    /// A condition put on one of them, or taken off
    pub fn set_condition(&mut self, index: usize, condition: &str, on: bool) -> String {
        let combatant = &mut self.combatants[index];
        combatant.conditions.retain(|known| known != condition);
        if on {
            combatant.conditions.push(condition.to_string());
        }
        combatant.status()
    }

    /// The fight as it stands, for the model
    pub fn for_prompt(&self) -> String {
        self.combatants.iter().map(|combatant| format!("- {}", combatant.status())).collect::<Vec<_>>().join("\n")
    }
}

/// What the conditions on those involved do to a roll, as the rules have them: advantage and
/// disadvantage (and why), a melee hit that is a critical one, a saving throw failed outright
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Effects {
    pub advantage: Vec<String>,
    pub disadvantage: Vec<String>,
    /// A hit from within 5 feet is a critical hit (the target is paralyzed or unconscious)
    pub melee_critical: bool,
    /// The saving throw fails without a roll (paralyzed, stunned, unconscious, petrified: STR and DEX)
    pub fails_save: Option<String>,
}

/// What a roll's kind is, for conditions
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RollKind {
    Attack { ranged: bool },
    Check,
    /// A saving throw of this ability (STR, DEX...)
    Save(&'static str),
}

/// The conditions' effects on a roll by someone with `roller` conditions (and `exhaustion`
/// levels) against someone with `against` conditions
pub fn effects(kind: RollKind, roller_name: &str, roller: &[String], exhaustion: u32, against_name: &str, against: &[String]) -> Effects {
    let mut effects = Effects::default();
    let has = |list: &[String], condition: &str| list.iter().any(|known| known == condition);
    match kind {
        RollKind::Attack { ranged } => {
            for condition in ["blinded", "frightened", "poisoned", "prone", "restrained"] {
                if has(roller, condition) {
                    effects.disadvantage.push(format!("{roller_name} is {condition}"));
                }
            }
            if exhaustion >= 3 {
                effects.disadvantage.push(format!("{roller_name}'s exhaustion"));
            }
            if has(roller, "invisible") {
                effects.advantage.push(format!("{roller_name} is invisible"));
            }
            for condition in ["blinded", "paralyzed", "petrified", "restrained", "stunned", "unconscious"] {
                if has(against, condition) {
                    effects.advantage.push(format!("{against_name} is {condition}"));
                }
            }
            if has(against, "prone") {
                if ranged {
                    effects.disadvantage.push(format!("{against_name} is prone, and the attack is from afar"));
                } else {
                    effects.advantage.push(format!("{against_name} is prone"));
                }
            }
            if has(against, "invisible") {
                effects.disadvantage.push(format!("{against_name} is invisible"));
            }
            effects.melee_critical = !ranged && (has(against, "paralyzed") || has(against, "unconscious"));
        }
        RollKind::Check => {
            for condition in ["frightened", "poisoned"] {
                if has(roller, condition) {
                    effects.disadvantage.push(format!("{roller_name} is {condition}"));
                }
            }
            if exhaustion >= 1 {
                effects.disadvantage.push(format!("{roller_name}'s exhaustion"));
            }
        }
        RollKind::Save(ability) => {
            if ability == "DEX" && has(roller, "restrained") {
                effects.disadvantage.push(format!("{roller_name} is restrained"));
            }
            if ability == "DEX" && has(roller, "raging") {
                // Rage gives advantage on Strength checks and saves, not Dexterity
            }
            if ability == "STR" && has(roller, "raging") {
                effects.advantage.push(format!("{roller_name} is raging"));
            }
            if exhaustion >= 3 {
                effects.disadvantage.push(format!("{roller_name}'s exhaustion"));
            }
            if matches!(ability, "STR" | "DEX") {
                if let Some(condition) = ["paralyzed", "stunned", "unconscious", "petrified"].into_iter().find(|condition| has(roller, condition)) {
                    effects.fails_save = Some(format!("{roller_name} is {condition}: fails STR and DEX saves"));
                }
            }
        }
    }
    effects
}

/// Whether a weapon or attack is made from afar (a bow, a sling, a thrown dart)
pub fn ranged_weapon(weapon: &str) -> bool {
    let weapon = weapon.to_lowercase();
    ["bow", "sling", "dart", "ranged", "shoot", "arrow", "bolt", "throw", "thrown", "spit"].iter().any(|word| weapon.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goblin() -> Monster {
        Monster { name: "Goblin".into(), ac: 15, hp: 7, ..Default::default() }
    }

    #[test]
    fn damage_comes_off_and_they_drop_at_nothing() {
        let goblin = goblin();
        let mut fight = Fight::default();
        let first = fight.join("Goblin", &goblin);
        let second = fight.join("Goblin", &goblin);
        assert_eq!(fight.combatants[second].name, "Goblin 2");
        assert_eq!(fight.damage(first, 4), "Goblin: 3/7 HP left");
        assert!(fight.is_on());
        assert_eq!(fight.find("the attack on Goblin 2", Some(&goblin)), Some(second));
        assert_eq!(fight.find("the goblin", Some(&goblin)), Some(first), "the first still standing");
        assert_eq!(fight.damage(first, 9), "Goblin DROPS: 0/7 HP");
        assert_eq!(fight.find("the goblin", Some(&goblin)), Some(second), "the one still standing");
        fight.damage(second, 7);
        assert!(!fight.is_on());
    }

    #[test]
    fn conditions_are_known_however_they_are_written() {
        assert_eq!(condition_name("knocked Prone"), Some("prone"));
        assert_eq!(condition_name("Paralysed"), Some("paralyzed"));
        assert_eq!(condition_name("frightened of the beast"), Some("frightened"));
        assert_eq!(condition_name("enters a Rage"), Some("raging"));
        assert_eq!(condition_name("hungry"), None);
    }

    #[test]
    fn conditions_give_advantage_and_disadvantage_as_the_rules_have_them() {
        let prone = vec!["prone".to_string()];
        let melee = effects(RollKind::Attack { ranged: false }, "Zextres", &[], 0, "Goblin", &prone);
        assert_eq!(melee.advantage, vec!["Goblin is prone".to_string()]);
        let ranged = effects(RollKind::Attack { ranged: true }, "Zextres", &[], 0, "Goblin", &prone);
        assert_eq!(ranged.disadvantage.len(), 1);
        let frightened = effects(RollKind::Attack { ranged: false }, "Zextres", &["frightened".to_string()], 0, "Goblin", &[]);
        assert_eq!(frightened.disadvantage, vec!["Zextres is frightened".to_string()]);
        let paralyzed = effects(RollKind::Attack { ranged: false }, "Zextres", &[], 0, "Goblin", &["paralyzed".to_string()]);
        assert!(paralyzed.melee_critical && !paralyzed.advantage.is_empty());
        let stunned = effects(RollKind::Save("DEX"), "Goblin", &["stunned".to_string()], 0, "", &[]);
        assert!(stunned.fails_save.is_some());
        assert!(effects(RollKind::Save("WIS"), "Goblin", &["stunned".to_string()], 0, "", &[]).fails_save.is_none());
        assert_eq!(effects(RollKind::Check, "Zextres", &[], 1, "", &[]).disadvantage.len(), 1, "exhaustion");
    }

    #[test]
    fn a_fight_won_is_remembered_and_rewarded_once() {
        let goblin = crate::rolls::monster("Goblin").unwrap();
        let mut fight = Fight::default();
        fight.join("Goblin", goblin);
        fight.join("Goblin", goblin);
        let xp = |name: &str| crate::rolls::monster(name).map(|monster| monster.xp);
        assert_eq!(fight.experience(false, xp), None, "nobody is down yet");
        fight.damage(0, 100);
        fight.damage(1, 100);
        assert!(!fight.is_on());
        let (total, foes) = fight.experience(false, xp).unwrap();
        assert_eq!((total, foes.clone()), (100, vec!["Goblin".to_string(), "Goblin 2".to_string()]));
        fight.record_win(Won { day: 1, hour: 18, foes, xp: total, given_to: vec!["Zextres".to_string()] });
        assert_eq!(fight.experience(false, xp), None, "given once only");
        assert!(fight.won_for_prompt().contains("day 1, 18:00: Goblin, Goblin 2 - 100 XP (Zextres)"), "{}", fight.won_for_prompt());
        assert!(fight.beaten("Goblin").is_some());
        assert!(fight.beaten("Wolf").is_none());
        // The next fight: a clean start, the win remembered
        fight.next_fight();
        assert!(fight.combatants.is_empty() && !fight.rewarded && fight.won.len() == 1);
        // A fight file from before this, without the record, still loads
        let old: Fight = serde_json::from_str(r#"{"combatants":[]}"#).unwrap();
        assert!(old.won.is_empty());
    }
}
