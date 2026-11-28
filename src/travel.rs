//! Towns, their wells and their waystones, kept with the campaign (a house rule of this game,
//! not the 5th edition rules). Every town has a well and a waystone:
//! - Drinking from a town's well makes it where a character who dies comes back, with full
//!   health and nothing lost; once a day a drink also heals fully, as a long rest does.
//! - Touching a town's waystone unlocks it; from an unlocked waystone the party can go to any
//!   other unlocked one at once, for a small fee.

use crate::play::price_text;
use crate::tabletop::Character;
use serde::{Deserialize, Serialize};

/// A waystone journey, in copper: 5 gold pieces
pub const WAYSTONE_FEE: u32 = 500;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Town {
    pub name: String,
    /// The party has touched its waystone
    pub waystone_unlocked: bool,
    /// The game day its well was last drunk from, for its once-a-day healing
    pub well_drunk_on: Option<u32>,
}

/// The towns the party knows, where they are, and the well they come back to
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Travel {
    pub towns: Vec<Town>,
    /// The town the party is in, if they are in one
    pub here: Option<String>,
    /// The town whose well they last drank from: where the dead come back
    pub bound_well: Option<String>,
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

impl Travel {
    fn town(&mut self, name: &str) -> &mut Town {
        let name = name.trim();
        if let Some(index) = self.towns.iter().position(|town| same(&town.name, name)) {
            return &mut self.towns[index];
        }
        self.towns.push(Town { name: name.to_string(), ..Default::default() });
        self.towns.last_mut().unwrap()
    }

    /// The party reaches a town (on foot, by road): it is known from now on, with its well and waystone
    pub fn arrive(&mut self, name: &str) -> String {
        let name = self.town(name).name.clone();
        self.here = Some(name.clone());
        format!("in {name} (its well and waystone are here)")
    }

    /// A drink from the well of the town the party is in (or of `town`): bound to it, and, if
    /// it has not been drunk from today, healed fully as by a long rest. Whether it heals.
    pub fn drink(&mut self, town: Option<&str>, today: u32) -> Result<(String, bool), String> {
        let name = town.map(str::to_string).or_else(|| self.here.clone()).ok_or("not in a town: there is no well here")?;
        let town = self.town(&name);
        let heals = town.well_drunk_on != Some(today);
        town.well_drunk_on = Some(today);
        let name = town.name.clone();
        self.here = Some(name.clone());
        self.bound_well = Some(name.clone());
        Ok(if heals {
            (format!("drank from the well of {name}: healed fully, as by a long rest; if they die, they come back here"), true)
        } else {
            (format!("drank from the well of {name} (it has healed them today already); if they die, they come back here"), false)
        })
    }

    /// The waystone of the town the party is in (or of `town`) touched: unlocked
    pub fn touch_waystone(&mut self, town: Option<&str>) -> Result<String, String> {
        let name = town.map(str::to_string).or_else(|| self.here.clone()).ok_or("not in a town: there is no waystone here")?;
        let town = self.town(&name);
        let new = !town.waystone_unlocked;
        town.waystone_unlocked = true;
        let name = town.name.clone();
        self.here = Some(name.clone());
        let unlocked: Vec<String> = self.towns.iter().filter(|town| town.waystone_unlocked).map(|town| town.name.clone()).collect();
        Ok(format!("{} the waystone of {name}; unlocked waystones: {}", if new { "unlocked" } else { "touched" }, unlocked.join(", ")))
    }

    /// From the waystone here to an unlocked one, for the fee, paid by the character. What
    /// happened, or why not.
    pub fn go_by_waystone(&mut self, to: &str, payer: &mut Character) -> Result<String, String> {
        let here = self.here.clone().ok_or("not at a waystone: the party is not in a town")?;
        if !self.towns.iter().any(|town| same(&town.name, &here) && town.waystone_unlocked) {
            return Err(format!("the waystone of {here} is not unlocked yet: touch it first"));
        }
        let Some(to) = self.towns.iter().find(|town| same(&town.name, to)).cloned() else {
            return Err(format!("{to} is not a town they know: its waystone has to be touched first"));
        };
        if !to.waystone_unlocked {
            return Err(format!("the waystone of {} is not unlocked: they have to go there and touch it first", to.name));
        }
        if same(&to.name, &here) {
            return Err(format!("they are in {here} already"));
        }
        if !payer.pay(WAYSTONE_FEE) {
            return Err(format!("the waystone asks {}, and {} has only {}", price_text(WAYSTONE_FEE), payer.request.name, payer.coins_text()));
        }
        self.here = Some(to.name.clone());
        Ok(format!("went by waystone from {here} to {} for {}", to.name, price_text(WAYSTONE_FEE)))
    }

    /// A character who died comes back at the well they last drank from (or, never having drunk
    /// from one, at the town they are in or were in last), with full health and nothing lost.
    /// Where, or none: no town to come back to, so they stay dead.
    pub fn bring_back(&mut self, character: &mut Character) -> Option<String> {
        if !character.state.dead {
            return None;
        }
        let town = self.bound_well.clone().or_else(|| self.here.clone()).or_else(|| self.towns.last().map(|town| town.name.clone()))?;
        character.state.dead = false;
        character.state.stable = false;
        character.state.death_saves = Default::default();
        character.state.hit_points = None;
        character.state.temporary_hit_points = 0;
        for field in ["HPCurrent"] {
            if !character.state.sheet_out_of_date.iter().any(|kept| kept == field) {
                character.state.sheet_out_of_date.push(field.to_string());
            }
        }
        self.here = Some(town.clone());
        Some(format!("{} DIED - and comes back at the well of {town}, with full health and nothing lost", character.request.name))
    }

    /// For the game master
    pub fn for_prompt(&self) -> String {
        let mut text = String::from(
            "Every town has a well and a waystone (house rules): drinking from a town's well (travel, drink) makes it where a character who dies comes back, with full health and nothing lost, and once a day also heals fully, as a long rest; touching a waystone (travel, touch_waystone) unlocks it; from an unlocked waystone the party can go at once to any other unlocked one (travel, waystone, to) for 5 gp.",
        );
        if self.towns.is_empty() {
            text.push_str(" No towns known yet: when the party reaches one, call travel with arrive.");
            return text;
        }
        text.push_str(&format!(" The party is {}.", self.here.as_ref().map(|here| format!("in {here}")).unwrap_or_else(|| "out of town".to_string())));
        text.push_str(&format!(
            " Where they come back if they die: {}.",
            self.bound_well.as_ref().map(|well| format!("the well of {well}")).unwrap_or_else(|| "no well drunk from yet (the town they are in, or were in last)".to_string())
        ));
        let towns: Vec<String> = self.towns.iter().map(|town| format!("{}{}", town.name, if town.waystone_unlocked { " (waystone unlocked)" } else { "" })).collect();
        text.push_str(&format!(" Towns known: {}.", towns.join(", ")));
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::Change;
    use crate::tabletop::CharacterRequest;

    fn zextres() -> Character {
        Character::roll(CharacterRequest { name: "Zextres".into(), class: "Paladin".into(), scores: Some([16, 10, 11, 10, 8, 13]), gold: Some(20), ..Default::default() })
    }

    #[test]
    fn a_well_heals_once_a_day_and_is_where_the_dead_come_back() {
        let mut travel = Travel::default();
        assert!(travel.drink(None, 1).is_err(), "no well out of town");
        travel.arrive("Mossford");
        let (_, heals) = travel.drink(None, 1).unwrap();
        assert!(heals);
        let (_, again) = travel.drink(None, 1).unwrap();
        assert!(!again, "once a day");
        assert!(travel.drink(None, 2).unwrap().1, "the next day it heals again");

        travel.arrive("Greywater");
        let mut zextres = zextres();
        zextres.apply(&Change { damage: zextres.hit_points * 2, ..Default::default() });
        assert!(zextres.state.dead);
        let back = travel.bring_back(&mut zextres).unwrap();
        assert!(back.contains("Mossford"), "{back}");
        assert!(!zextres.state.dead && zextres.hit_points_now() == zextres.hit_points);
        assert_eq!(travel.here.as_deref(), Some("Mossford"));
    }

    #[test]
    fn waystones_unlock_by_touch_and_take_a_fee() {
        let mut travel = Travel::default();
        let mut zextres = zextres();
        travel.arrive("Mossford");
        travel.touch_waystone(None).unwrap();
        travel.arrive("Greywater");
        assert!(travel.go_by_waystone("Mossford", &mut zextres).is_err(), "Greywater's not touched yet");
        travel.touch_waystone(None).unwrap();
        assert!(travel.go_by_waystone("Lakeside", &mut zextres).is_err(), "unknown town");
        let gone = travel.go_by_waystone("Mossford", &mut zextres).unwrap();
        assert!(gone.contains("5 gp"), "{gone}");
        assert_eq!(travel.here.as_deref(), Some("Mossford"));
        assert_eq!(zextres.coins()[3], 15);
    }

    #[test]
    fn with_no_town_the_dead_stay_dead() {
        let mut zextres = zextres();
        zextres.apply(&Change { damage: zextres.hit_points * 2, ..Default::default() });
        assert!(Travel::default().bring_back(&mut zextres).is_none());
        assert!(zextres.state.dead);
    }
}
