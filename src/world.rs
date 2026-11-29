//! The game world's standing with the party, its law, its money and its calendar (Dungeons &
//! Dragons 5th edition, with ideas from open-world role-playing games): how social groups,
//! towns and factions think of the party, fame and infamy, what each person thinks of them and
//! how to talk them round, crime and bounties, banks, loans and property, and festivals.
//!
//! The model says what happens; the sums are done here, and the dice rolled for real.

use crate::play::{contains_words, price_text, simple_name, GameClock, Shop};
use crate::tabletop::{roll_die, Character, SKILLS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The social groups everyone belongs to, as the party is known among them
pub const GROUPS: [&str; 5] = ["commoners", "merchants", "nobility", "scholars", "underworld"];

/// Standing runs from -5 to +5
const MOST: i32 = 5;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Region {
    /// The party's name there: -5 (outlaws) to +5 (heroes)
    pub standing: i32,
    /// The price on the party's heads there, in copper
    pub bounty: u32,
    /// Prices there, in percent: 100 as usual, more far from anywhere, less where things are made
    pub price_level: u32,
}

impl Region {
    pub fn price_level(&self) -> u32 {
        if self.price_level == 0 { 100 } else { self.price_level.clamp(50, 300) }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Faction {
    /// How it regards the party: -5 to +5
    pub standing: i32,
    /// Whether the party belongs to it
    pub member: bool,
    /// Their rank in it, 0 to 10, as members
    pub rank: u32,
    pub rank_title: String,
    pub allies: Vec<String>,
    pub rivals: Vec<String>,
}

/// Something about the party that changes how people take them, while it is known (a curse,
/// a disguise, a famous deed): so much on or off everyone's attitude
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Condition {
    pub name: String,
    pub attitude: i32,
    /// For those of the underworld only, or for everyone else only, or all (empty)
    pub only: String,
}

/// Someone the party has met
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Npc {
    pub name: String,
    /// What they are: "dwarf smith", "captain of the watch"
    pub role: String,
    /// Their social group (GROUPS)
    pub group: String,
    pub region: String,
    pub faction: String,
    /// What they think of the party themselves, on top of what their group, town and faction
    /// do: -50 to +50
    pub personal: i32,
    /// The way of talking to them they like, and the one they hate: admire, boast, threaten,
    /// joke, deceive, bribe
    pub likes: String,
    pub hates: String,
    /// Where they are through the day: "smithy 8-18, the Rusty Tankard in the evening, home at night"
    pub schedule: String,
    /// The day they were last met
    pub met_on: u32,
}

/// The party's standing in the world, for a campaign
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Standing {
    /// Among each social group: -5 to +5
    pub groups: BTreeMap<String, i32>,
    pub regions: BTreeMap<String, Region>,
    pub factions: BTreeMap<String, Faction>,
    /// 0 to 100 each
    pub fame: u32,
    pub infamy: u32,
    pub conditions: Vec<Condition>,
    pub npcs: Vec<Npc>,
    /// Gear the party stole, by name: only fences buy it
    pub stolen: Vec<String>,
    /// The region the party is in now
    pub here: String,
}

/// A key: lowercased and trimmed
fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The entry of a map whose name is this, or names it, or is named by it
fn find_key<V>(map: &BTreeMap<String, V>, name: &str) -> Option<String> {
    let wanted = key(name);
    if wanted.is_empty() {
        return None;
    }
    map.keys().find(|known| **known == wanted).or_else(|| map.keys().find(|known| contains_words(known, &wanted) || contains_words(&wanted, known))).cloned()
}

/// Attitude in a word
pub fn attitude_word(attitude: i32) -> &'static str {
    match attitude {
        80.. => "devoted",
        60..=79 => "friendly",
        40..=59 => "neutral",
        20..=39 => "unfriendly",
        _ => "hostile",
    }
}

impl Standing {
    pub fn group(&self, group: &str) -> i32 {
        self.groups.get(&key(group)).copied().unwrap_or(0)
    }

    pub fn region(&self, name: &str) -> Option<&Region> {
        find_key(&self.regions, name).and_then(|found| self.regions.get(&found))
    }

    /// The region of this name, made if it is new
    pub fn region_mut(&mut self, name: &str) -> &mut Region {
        let found = find_key(&self.regions, name).unwrap_or_else(|| key(name));
        self.regions.entry(found).or_default()
    }

    pub fn faction(&self, name: &str) -> Option<&Faction> {
        find_key(&self.factions, name).and_then(|found| self.factions.get(&found))
    }

    pub fn faction_mut(&mut self, name: &str) -> &mut Faction {
        let found = find_key(&self.factions, name).unwrap_or_else(|| key(name));
        self.factions.entry(found).or_default()
    }

    pub fn npc(&self, name: &str) -> Option<&Npc> {
        let wanted = simple_name(name.trim());
        self.npcs.iter().find(|npc| {
            let known = simple_name(&npc.name);
            !wanted.is_empty() && (known == wanted || contains_words(&known, &wanted) || contains_words(&wanted, &known))
        })
    }

    /// The person of this name, met now if they are new
    pub fn npc_mut(&mut self, name: &str) -> &mut Npc {
        let index = self.npc(name).and_then(|found| self.npcs.iter().position(|npc| npc.name == found.name));
        match index {
            Some(index) => &mut self.npcs[index],
            None => {
                self.npcs.push(Npc { name: name.trim().to_string(), group: "commoners".to_string(), ..Default::default() });
                self.npcs.last_mut().expect("just added")
            }
        }
    }

    /// Change the standing with a group, a region or a faction; a faction's allies and rivals
    /// feel it too (half as much)
    pub fn change_group(&mut self, group: &str, by: i32) {
        let entry = self.groups.entry(key(group)).or_insert(0);
        *entry = (*entry + by).clamp(-MOST, MOST);
    }

    pub fn change_faction(&mut self, name: &str, by: i32) -> Vec<String> {
        let mut felt = Vec::new();
        let (allies, rivals) = {
            let faction = self.faction_mut(name);
            faction.standing = (faction.standing + by).clamp(-MOST, MOST);
            (faction.allies.clone(), faction.rivals.clone())
        };
        let half = by / 2;
        if half != 0 {
            for ally in allies {
                let faction = self.faction_mut(&ally);
                faction.standing = (faction.standing + half).clamp(-MOST, MOST);
                felt.push(format!("{ally} {half:+}"));
            }
            for rival in rivals {
                let faction = self.faction_mut(&rival);
                faction.standing = (faction.standing - half).clamp(-MOST, MOST);
                felt.push(format!("{rival} {:+}", -half));
            }
        }
        felt
    }

    /// What someone thinks of the party, 0 to 100: their group's, town's and faction's view,
    /// fame or infamy, what is known of the party, and their own feelings
    pub fn attitude(&self, npc: &Npc) -> i32 {
        let underworld = key(&npc.group) == "underworld";
        let mut attitude = 50 + 4 * self.group(&npc.group);
        if let Some(region) = self.region(&npc.region) {
            attitude += 3 * region.standing;
            // Wanted there: decent folk will have little to do with them
            if region.bounty > 0 && !underworld {
                attitude -= 10;
            }
        }
        if let Some(faction) = self.faction(&npc.faction) {
            attitude += 3 * faction.standing + if faction.member { 2 * faction.rank as i32 + 5 } else { 0 };
        }
        // Members of a faction they are rivals of
        for (name, faction) in &self.factions {
            if faction.member && self.faction(&npc.faction).is_some_and(|theirs| theirs.rivals.iter().any(|rival| key(rival) == *name)) {
                attitude -= 10;
            }
        }
        let (fame, infamy) = (self.fame.min(100) as i32, self.infamy.min(100) as i32);
        attitude += if underworld { infamy / 10 - fame / 20 } else { fame / 10 - infamy / 10 };
        for condition in &self.conditions {
            let applies = match key(&condition.only).as_str() {
                "underworld" => underworld,
                "others" | "everyone else" => !underworld,
                _ => true,
            };
            if applies {
                attitude += condition.attitude;
            }
        }
        (attitude + npc.personal).clamp(0, 100)
    }

    /// How a shop's seller stands with the party beyond the shop itself, in percent off its
    /// prices (negative: on), with the reasons; whether they will trade at all
    pub fn shop_terms(&self, shop: &Shop) -> (i32, Vec<String>, Option<String>) {
        let mut percent = 0;
        let mut reasons = Vec::new();
        let fence = shop.is_fence();
        let group = if shop.group.is_empty() { if fence { "underworld" } else { "merchants" } } else { shop.group.as_str() };
        let standing = self.group(group);
        if standing != 0 {
            percent += 2 * standing;
            reasons.push(format!("{group} {standing:+}"));
        }
        let mut refuses = None;
        if let Some(region) = self.region(&shop.region) {
            if region.standing != 0 {
                percent += region.standing;
                reasons.push(format!("{} {:+}", shop.region, region.standing));
            }
            if region.bounty >= 10000 && !fence {
                refuses = Some(format!("will not trade with wanted outlaws ({} bounty in {})", price_text(region.bounty), shop.region));
            }
        }
        if let Some(faction) = self.faction(&shop.faction) {
            if faction.member {
                let discount = 5 + 2 * faction.rank as i32;
                percent += discount;
                reasons.push(format!("member of {}", shop.faction));
            } else if faction.standing != 0 {
                percent += faction.standing;
                reasons.push(format!("{} {:+}", shop.faction, faction.standing));
            }
        }
        let (fame, infamy) = (self.fame.min(100) as i32, self.infamy.min(100) as i32);
        let renown = if fence { infamy / 20 - fame / 20 } else { fame / 20 - infamy / 20 };
        if renown != 0 {
            percent += renown;
            reasons.push(if renown > 0 { "your name".to_string() } else { "your name".to_string() + " (against you)" });
        }
        // A fence deals only with those the underworld knows
        if fence && self.group("underworld") < 1 && self.infamy < 10 {
            refuses = Some("does not know you: deals only with those known in the underworld".to_string());
        }
        if let Some(npc) = self.npc(&shop.seller) {
            if self.attitude(npc) < 20 {
                refuses = Some(format!("{} is hostile and will not trade", npc.name));
            }
        }
        (percent, reasons, refuses)
    }

    /// Whether an item the party has is stolen
    pub fn is_stolen(&self, item: &str) -> bool {
        let wanted = simple_name(item);
        self.stolen.iter().any(|stolen| {
            let stolen = simple_name(stolen);
            stolen == wanted || contains_words(&stolen, &wanted) || contains_words(&wanted, &stolen)
        })
    }

    /// Keep only the stolen things that the party still has
    pub fn forget_gone_stolen(&mut self, gear: &[String]) {
        self.stolen.retain(|stolen| {
            let stolen = simple_name(stolen);
            gear.iter().any(|item| {
                let item = simple_name(item);
                item == stolen || contains_words(&item, &stolen) || contains_words(&stolen, &item)
            })
        });
    }

    /// The standing, for the model
    pub fn for_prompt(&self, today: u32) -> String {
        let mut lines = Vec::new();
        let groups: Vec<String> = GROUPS.iter().map(|group| format!("{group} {:+}", self.group(group))).collect();
        lines.push(format!("Among: {}. Fame {}, infamy {} (of 100).", groups.join(", "), self.fame, self.infamy));
        if !self.here.is_empty() {
            lines.push(format!("The party is in: {}.", self.here));
        }
        for (name, region) in &self.regions {
            let mut text = format!("Region {name}: standing {:+}", region.standing);
            if region.price_level() != 100 {
                text.push_str(&format!(", prices {}%", region.price_level()));
            }
            if region.bounty > 0 {
                text.push_str(&format!(", BOUNTY {}", price_text(region.bounty)));
            }
            lines.push(text);
        }
        for (name, faction) in &self.factions {
            let mut text = format!("Faction {name}: standing {:+}", faction.standing);
            if faction.member {
                text.push_str(&format!(", member, rank {}{}", faction.rank, if faction.rank_title.is_empty() { String::new() } else { format!(" ({})", faction.rank_title) }));
            }
            if !faction.allies.is_empty() {
                text.push_str(&format!(", allies {}", faction.allies.join(", ")));
            }
            if !faction.rivals.is_empty() {
                text.push_str(&format!(", rivals {}", faction.rivals.join(", ")));
            }
            lines.push(text);
        }
        for condition in &self.conditions {
            lines.push(format!("Known about the party: {} ({:+} attitude{})", condition.name, condition.attitude, if condition.only.is_empty() { String::new() } else { format!(", {} only", condition.only) }));
        }
        if !self.stolen.is_empty() {
            lines.push(format!("Stolen goods carried (only fences buy them): {}", self.stolen.join(", ")));
        }
        // The people met most lately
        let mut npcs: Vec<&Npc> = self.npcs.iter().collect();
        npcs.sort_by_key(|npc| std::cmp::Reverse(npc.met_on));
        for npc in npcs.iter().take(25) {
            let attitude = self.attitude(npc);
            let mut text = format!("{}{}: {} ({attitude}/100)", npc.name, if npc.role.is_empty() { String::new() } else { format!(", {}", npc.role) }, attitude_word(attitude));
            for (label, value) in [("group", &npc.group), ("in", &npc.region), ("faction", &npc.faction), ("likes being spoken to with", &npc.likes), ("hates", &npc.hates), ("through the day", &npc.schedule)] {
                if !value.trim().is_empty() {
                    text.push_str(&format!("; {label} {value}"));
                }
            }
            if today > npc.met_on && npc.met_on > 0 {
                text.push_str(&format!("; last met day {}", npc.met_on));
            }
            lines.push(text);
        }
        lines.join("\n")
    }
}

/// The ways of talking someone round
pub const APPROACHES: [&str; 6] = ["admire", "boast", "threaten", "joke", "deceive", "bribe"];

/// The skill each way of talking is rolled with
fn skill_for(approach: &str) -> &'static str {
    match approach {
        "boast" | "joke" => "Performance",
        "threaten" => "Intimidation",
        "deceive" => "Deception",
        _ => "Persuasion",
    }
}

/// The ways each social group is used to being spoken to: rolled with advantage
fn group_ways(group: &str) -> &'static [&'static str] {
    match key(group).as_str() {
        "nobility" => &["admire"],
        "scholars" => &["admire", "boast"],
        "merchants" => &["admire", "joke"],
        "commoners" => &["joke", "boast"],
        "underworld" => &["threaten", "deceive"],
        _ => &[],
    }
}

/// How much gold each point of attitude costs to buy, by group
fn bribe_cost(group: &str) -> u32 {
    match key(group).as_str() {
        "commoners" => 1,
        "underworld" => 2,
        "merchants" | "scholars" => 3,
        "nobility" => 10,
        _ => 2,
    }
}

/// What came of talking to someone
#[derive(Debug, Clone, PartialEq)]
pub struct Talked {
    pub before: i32,
    pub after: i32,
    /// What happened, for the page
    pub said: String,
    /// The change in attitude
    pub change: i32,
    /// Gold paid (a bribe), in copper
    pub paid: u32,
}

impl Standing {
    /// Talk someone round, the way the player chose, the skill rolled for real (with advantage
    /// if it is their group's way); a bribe of `bribe_gold`. `pay` takes the gold, if it can.
    pub fn persuade(&mut self, npc_name: &str, approach: &str, character: &Character, bribe_gold: u32, today: u32, pay: impl FnOnce(u32) -> bool) -> Talked {
        let approach = key(approach);
        let approach = APPROACHES.iter().find(|known| approach.starts_with(*known)).copied().unwrap_or("admire");
        let (before, likes, hates, group) = {
            let npc = self.npc_mut(npc_name);
            npc.met_on = today;
            (0, key(&npc.likes), key(&npc.hates), npc.group.clone())
        };
        let npc_now = self.npc(npc_name).cloned().unwrap_or_default();
        let before = before + self.attitude(&npc_now);
        let liked = !likes.is_empty() && likes.contains(approach);
        let hated = !hates.is_empty() && hates.contains(approach);
        let mut paid = 0;

        let (change, said) = if approach == "bribe" {
            let gold = bribe_gold.max(1);
            if hated || before < 15 {
                (-5, format!("{} is insulted by the offer of {gold} gp and refuses it", npc_now.name))
            } else if !pay(gold * 100) {
                (0, format!("you have not {gold} gp to offer"))
            } else {
                paid = gold * 100;
                let points = ((gold / bribe_cost(&group)) as i32).min(20) * if liked { 2 } else { 1 };
                (points, format!("{} takes {gold} gp", npc_now.name))
            }
        } else {
            let skill = skill_for(approach);
            let bonus = SKILLS.iter().position(|(name, _)| *name == skill).map(|index| character.skill_bonus(index).0).unwrap_or(0);
            let advantage = group_ways(&group).contains(&approach);
            let first = roll_die(20);
            let second = if advantage { roll_die(20) } else { first };
            let die = first.max(second);
            let total = die as i32 + bonus;
            let difficulty = (10 + (50 - before) / 5).clamp(5, 25);
            let success = die == 20 || (die != 1 && total >= difficulty);
            let mut change = match (success, liked, hated) {
                (true, true, _) => 12,
                (true, _, true) => -4,
                (true, _, _) => 6,
                (false, true, _) => -1,
                (false, _, true) => -10,
                (false, _, _) => -3,
            };
            if die == 20 && change > 0 {
                change *= 2;
            }
            if die == 1 {
                change = change.min(-10);
            }
            let rolled = if advantage { format!("rolled {first} and {second} with advantage ({group}'s way), took {die}") } else { format!("rolled {die}") };
            let feeling = if liked { format!(" ({} likes that)", npc_now.name) } else if hated { format!(" ({} hates that)", npc_now.name) } else { String::new() };
            (
                change,
                format!("{approach} with {skill}: {rolled}, {:+} = {total} against {difficulty}: {}{feeling}", bonus, if success { "it works" } else { "it fails" }),
            )
        };
        let npc = self.npc_mut(npc_name);
        npc.personal = (npc.personal + change).clamp(-50, 50);
        let npc_after = npc.clone();
        let after = self.attitude(&npc_after);
        Talked {
            before,
            after,
            said: format!("{said}. {}: {} {before} -> {after}", npc_after.name, attitude_word(after)),
            change: after - before,
            paid,
        }
    }
}

/// Crimes, and the bounty for each when it is seen, in copper
pub fn crime_bounty(crime: &str, value: u32) -> u32 {
    let crime = key(crime);
    if crime.contains("murder") || crime.contains("kill") {
        100_000
    } else if crime.contains("assault") || crime.contains("attack") {
        4000
    } else if crime.contains("pickpocket") {
        2500 + value
    } else if crime.contains("trespass") || crime.contains("break") {
        500
    } else {
        // Theft, and anything else: what was taken, and at least 5 gp
        value.max(500)
    }
}

/// How bad a crime is: how much it costs the party's name, and adds to their infamy
fn crime_weight(crime: &str) -> (i32, u32) {
    let crime = key(crime);
    if crime.contains("murder") || crime.contains("kill") {
        (4, 20)
    } else if crime.contains("assault") || crime.contains("attack") {
        (2, 5)
    } else {
        (1, 1)
    }
}

impl Standing {
    /// A crime in a region: if it was seen, a bounty there, their name there worse, and infamy;
    /// stolen things marked. What happened.
    pub fn crime(&mut self, region: &str, crime: &str, value: u32, witnessed: bool, stolen: &[String]) -> String {
        for item in stolen {
            if !item.trim().is_empty() {
                self.stolen.push(item.trim().to_string());
            }
        }
        if !witnessed {
            return format!("{crime}: no one saw");
        }
        let bounty = crime_bounty(crime, value);
        let (name_cost, infamy) = crime_weight(crime);
        let region_entry = self.region_mut(region);
        region_entry.bounty += bounty;
        region_entry.standing = (region_entry.standing - name_cost).clamp(-MOST, MOST);
        let total = region_entry.bounty;
        self.infamy = (self.infamy + infamy).min(100);
        format!("{crime} was seen: a bounty of {} in {region} (now {}), infamy {}", price_text(bounty), price_text(total), self.infamy)
    }

    /// The bounty in a region dealt with: the stolen goods are taken away, and the bounty cleared
    fn clear_bounty(&mut self, region: &str, character: &mut Character) -> Vec<String> {
        self.region_mut(region).bounty = 0;
        let mut taken = Vec::new();
        for stolen in std::mem::take(&mut self.stolen) {
            if character.lose_item(&stolen) {
                taken.push(stolen);
            }
        }
        taken
    }

    /// Pay off the bounty in a region. What happened.
    pub fn pay_fine(&mut self, region: &str, character: &mut Character) -> String {
        let bounty = self.region(region).map(|region| region.bounty).unwrap_or(0);
        if bounty == 0 {
            return format!("no bounty in {region}");
        }
        if !character.pay(bounty) {
            return format!("cannot pay the fine of {}: has {}", price_text(bounty), character.coins_text());
        }
        let taken = self.clear_bounty(region, character);
        format!("paid the fine of {} in {region}{}", price_text(bounty), if taken.is_empty() { String::new() } else { format!("; the stolen {} taken away", taken.join(", ")) })
    }

    /// Serve time in a region's jail: a day for every 100 gp of bounty (at least one). The days,
    /// and what happened.
    pub fn jail(&mut self, region: &str, character: &mut Character) -> (u32, String) {
        let bounty = self.region(region).map(|region| region.bounty).unwrap_or(0);
        if bounty == 0 {
            return (0, format!("no bounty in {region}"));
        }
        let days = (bounty / 10000).max(1);
        let taken = self.clear_bounty(region, character);
        (days, format!("{days} days in jail in {region}; the bounty is cleared{}", if taken.is_empty() { String::new() } else { format!(", the stolen {} taken away", taken.join(", ")) }))
    }

    /// Stand trial in a region: the character argues their case (Persuasion, or Deception if they
    /// lie), rolled for real against 15 (20 for a murder bounty). Cleared on a win for a small
    /// bounty, halved for a big one; jail on a loss. The jail days, if any, and what happened.
    pub fn trial(&mut self, region: &str, character: &mut Character, lie: bool) -> (u32, String) {
        let bounty = self.region(region).map(|region| region.bounty).unwrap_or(0);
        if bounty == 0 {
            return (0, format!("no bounty in {region}"));
        }
        let skill = if lie { "Deception" } else { "Persuasion" };
        let bonus = SKILLS.iter().position(|(name, _)| *name == skill).map(|index| character.skill_bonus(index).0).unwrap_or(0);
        let die = roll_die(20);
        let difficulty = if bounty >= 100_000 { 20 } else { 15 };
        let total = die as i32 + bonus;
        let rolled = format!("{skill}: rolled {die}, {bonus:+} = {total} against {difficulty}");
        if die == 20 || (die != 1 && total >= difficulty) {
            if bounty < 10000 {
                self.clear_bounty(region, character);
                (0, format!("{rolled}: the court lets them go; the bounty is cleared"))
            } else {
                self.region_mut(region).bounty = bounty / 2;
                (0, format!("{rolled}: the court halves the bounty to {}", price_text(bounty / 2)))
            }
        } else {
            let (days, done) = self.jail(region, character);
            (days, format!("{rolled}: found guilty; {done}"))
        }
    }
}

/// A loan from a bank, to be paid back by a day
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Loan {
    pub region: String,
    /// What is owed, in copper
    pub owed: u32,
    pub due_day: u32,
    pub defaulted: bool,
}

/// Something the party owns: a house, a ship
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Property {
    pub name: String,
    pub kind: String,
    pub region: String,
    /// What it cost, in copper
    pub price: u32,
    pub bought_on: u32,
}

/// The party's money in banks, their loans and property, for a campaign
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bank {
    /// In each region's bank, in copper
    pub accounts: BTreeMap<String, u32>,
    pub loans: Vec<Loan>,
    pub properties: Vec<Property>,
}

/// What a letter of credit costs, of what it carries, in percent
const LETTER_FEE: u32 = 2;

impl Bank {
    fn account(&mut self, region: &str) -> &mut u32 {
        let found = find_key(&self.accounts, region).unwrap_or_else(|| key(region));
        self.accounts.entry(found).or_insert(0)
    }

    pub fn deposit(&mut self, region: &str, copper: u32, character: &mut Character) -> String {
        if !character.pay(copper) {
            return format!("cannot deposit {}: has {}", price_text(copper), character.coins_text());
        }
        let account = self.account(region);
        *account += copper;
        format!("deposited {} in the bank of {region} (balance {})", price_text(copper), price_text(*account))
    }

    pub fn withdraw(&mut self, region: &str, copper: u32, character: &mut Character) -> String {
        let account = self.account(region);
        if *account < copper {
            return format!("the bank of {region} holds only {} for them", price_text(*account));
        }
        *account -= copper;
        let left = *account;
        character.gain_coins([(copper % 10) as i32, ((copper / 10) % 10) as i32, 0, (copper / 100) as i32, 0]);
        format!("withdrew {} from the bank of {region} (balance {})", price_text(copper), price_text(left))
    }

    /// Move money from one region's bank to another's by a letter of credit, for a fee
    pub fn transfer(&mut self, from: &str, to: &str, copper: u32) -> String {
        let fee = (copper * LETTER_FEE).div_ceil(100);
        let account = self.account(from);
        if *account < copper + fee {
            return format!("the bank of {from} holds only {} (a letter of credit for {} costs {} more)", price_text(*account), price_text(copper), price_text(fee));
        }
        *account -= copper + fee;
        *self.account(to) += copper;
        format!("a letter of credit carried {} from {from} to {to} (fee {})", price_text(copper), price_text(fee))
    }

    /// The most a region's bank will lend a character: more to the well regarded
    pub fn loan_limit(standing: &Standing, region: &str, character: &Character) -> u32 {
        let regard = standing.region(region).map(|region| region.standing).unwrap_or(0);
        let wanted = standing.region(region).is_some_and(|region| region.bounty > 0);
        if regard < -1 || wanted {
            return 0;
        }
        5000 * character.request.level.max(1) * (5 + regard.max(0) as u32) / 5
    }

    pub fn borrow(&mut self, standing: &Standing, region: &str, copper: u32, days: u32, interest: u32, today: u32, character: &mut Character) -> String {
        let limit = Self::loan_limit(standing, region, character);
        let owing: u32 = self.loans.iter().filter(|loan| key(&loan.region) == key(region) && !loan.defaulted).map(|loan| loan.owed).sum();
        if copper + owing > limit {
            return format!("the bank of {region} will lend them no more than {} (they owe {})", price_text(limit.saturating_sub(owing)), price_text(owing));
        }
        let interest = interest.clamp(0, 100);
        let owed = copper + copper * interest / 100;
        let due_day = today + days.max(1);
        self.loans.push(Loan { region: region.to_string(), owed, due_day, defaulted: false });
        character.gain_coins([(copper % 10) as i32, ((copper / 10) % 10) as i32, 0, (copper / 100) as i32, 0]);
        format!("borrowed {} from the bank of {region}: {} to pay back by day {due_day}", price_text(copper), price_text(owed))
    }

    pub fn repay(&mut self, region: &str, copper: u32, character: &mut Character) -> String {
        let Some(loan) = self.loans.iter_mut().find(|loan| key(&loan.region) == key(region) && loan.owed > 0) else {
            return format!("no loan from the bank of {region}");
        };
        let paying = copper.min(loan.owed);
        if !character.pay(paying) {
            return format!("cannot pay {}: has {}", price_text(paying), character.coins_text());
        }
        loan.owed -= paying;
        let left = loan.owed;
        self.loans.retain(|loan| loan.owed > 0);
        if left == 0 { format!("paid off the loan from {region}") } else { format!("paid {} to the bank of {region}; {} still owed", price_text(paying), price_text(left)) }
    }

    /// Loans past their day and unpaid: their region's name for the party worse, infamy, and the
    /// debt a bounty. What happened.
    pub fn default_overdue(&mut self, standing: &mut Standing, today: u32) -> Vec<String> {
        let mut done = Vec::new();
        for loan in self.loans.iter_mut().filter(|loan| !loan.defaulted && today > loan.due_day) {
            loan.defaulted = true;
            let region = standing.region_mut(&loan.region);
            region.standing = (region.standing - 2).clamp(-MOST, MOST);
            region.bounty += loan.owed;
            standing.infamy = (standing.infamy + 3).min(100);
            done.push(format!("the loan of {} from {} was due on day {} and is unpaid: it is now a bounty there", price_text(loan.owed), loan.region, loan.due_day));
        }
        done
    }

    pub fn buy_property(&mut self, name: &str, kind: &str, region: &str, copper: u32, from_bank: bool, today: u32, character: &mut Character) -> String {
        let paid = if from_bank {
            let account = self.account(region);
            if *account >= copper {
                *account -= copper;
                true
            } else {
                false
            }
        } else {
            character.pay(copper)
        };
        if !paid {
            return format!("cannot afford {name} ({})", price_text(copper));
        }
        self.properties.push(Property { name: name.to_string(), kind: kind.to_string(), region: region.to_string(), price: copper, bought_on: today });
        format!("bought {name} in {region} for {}", price_text(copper))
    }

    pub fn sell_property(&mut self, name: &str, copper: Option<u32>, character: &mut Character) -> String {
        let wanted = simple_name(name);
        let Some(index) = self.properties.iter().position(|property| simple_name(&property.name).contains(&wanted) || wanted.contains(&simple_name(&property.name))) else {
            return format!("owns no {name}");
        };
        let property = self.properties.remove(index);
        let price = copper.unwrap_or(property.price / 2);
        character.gain_coins([(price % 10) as i32, ((price / 10) % 10) as i32, 0, (price / 100) as i32, 0]);
        format!("sold {} for {}", property.name, price_text(price))
    }

    pub fn for_prompt(&self) -> String {
        let mut lines = Vec::new();
        for (region, copper) in self.accounts.iter().filter(|(_, copper)| **copper > 0) {
            lines.push(format!("In the bank of {region}: {}", price_text(*copper)));
        }
        for loan in &self.loans {
            lines.push(format!("Loan from {}: {} owed by day {}{}", loan.region, price_text(loan.owed), loan.due_day, if loan.defaulted { " (DEFAULTED)" } else { "" }));
        }
        for property in &self.properties {
            lines.push(format!("Owns {}{} in {} (bought day {})", property.name, if property.kind.is_empty() { String::new() } else { format!(", a {}", property.kind) }, property.region, property.bought_on));
        }
        lines.join("\n")
    }
}

/// A festival or holiday, every year
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Festival {
    pub name: String,
    /// 1 to 12
    pub month: u32,
    /// 1 to 30
    pub day: u32,
    /// How many days it lasts
    pub days: u32,
    /// Percent off in the shops of these kinds (all, if none)
    pub sale_percent: u32,
    pub sale_kinds: Vec<String>,
    /// Shops shut
    pub closed: bool,
    pub about: String,
}

/// The calendar of a campaign: twelve months of thirty days, and its festivals
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Calendar {
    pub months: Vec<String>,
    pub festivals: Vec<Festival>,
}

impl Default for Calendar {
    /// A calendar of our own: month names, and a few festivals to start with
    fn default() -> Self {
        let festival = |name: &str, month, day, days, sale_percent, kinds: &[&str], closed, about: &str| Festival {
            name: name.to_string(),
            month,
            day,
            days,
            sale_percent,
            sale_kinds: kinds.iter().map(|kind| kind.to_string()).collect(),
            closed,
            about: about.to_string(),
        };
        Calendar {
            months: ["Deepwinter", "Icemelt", "Thaw", "Seedtime", "Blossom", "Highsun", "Midsummer", "Harvest", "Leaffall", "Mist", "Frost", "Longnight"].iter().map(|name| name.to_string()).collect(),
            festivals: vec![
                festival("New Year's Feast", 1, 1, 1, 0, &[], true, "shops shut; feasting in the streets and the inns"),
                festival("Spring Market", 4, 15, 3, 15, &["general", "tailor", "food"], false, "travelling traders, everything cheaper"),
                festival("Midsummer Fair", 7, 15, 2, 10, &[], false, "games, contests and crowds"),
                festival("Harvest Festival", 8, 28, 3, 20, &["food", "general", "alchemist"], false, "food and herbs cheap and plentiful"),
                festival("Night of Lanterns", 10, 30, 1, 0, &[], true, "the dead remembered; shops shut at dusk"),
                festival("Smiths' Day", 11, 10, 1, 25, &["smith", "armourer", "weaponsmith"], false, "the smiths' guild sells off its stock"),
            ],
        }
    }
}

impl Calendar {
    /// The year, month (1-12) and day of the month (1-30) of a campaign day (day 1 is the
    /// first of the first month of year 1)
    pub fn date(day: u32) -> (u32, u32, u32) {
        let index = day.max(1) - 1;
        (index / 360 + 1, (index % 360) / 30 + 1, index % 30 + 1)
    }

    pub fn date_text(&self, day: u32) -> String {
        let (year, month, of_month) = Self::date(day);
        let name = self.months.get(month as usize - 1).cloned().unwrap_or_else(|| format!("month {month}"));
        format!("{of_month} {name}, year {year}")
    }

    /// The festival on a campaign day, if one is
    pub fn festival_on(&self, day: u32) -> Option<&Festival> {
        let (_, month, of_month) = Self::date(day);
        let day_of_year = (month - 1) * 30 + of_month;
        self.festivals.iter().find(|festival| {
            let start = (festival.month.clamp(1, 12) - 1) * 30 + festival.day.clamp(1, 30);
            day_of_year >= start && day_of_year < start + festival.days.max(1)
        })
    }

    /// The next festival from a day on, and the day it starts
    pub fn next_festival(&self, day: u32) -> Option<(&Festival, u32)> {
        (day + 1..day + 361).find_map(|later| self.festival_on(later).filter(|festival| self.festival_on(later - 1) != Some(festival)).map(|festival| (festival, later)))
    }

    pub fn for_prompt(&self, clock: &GameClock) -> String {
        let mut text = format!("Today is {}.", self.date_text(clock.day));
        if let Some(festival) = self.festival_on(clock.day) {
            text.push_str(&format!(" It is {}: {}{}.", festival.name, festival.about, if festival.sale_percent > 0 { format!(" ({}% off in {})", festival.sale_percent, if festival.sale_kinds.is_empty() { "every shop".to_string() } else { format!("{} shops", festival.sale_kinds.join(", ")) }) } else { String::new() }));
        }
        if let Some((festival, on)) = self.next_festival(clock.day) {
            text.push_str(&format!(" Next: {} on day {} ({}, in {} days).", festival.name, on, self.date_text(on), on - clock.day));
        }
        text
    }
}

/// A shop's terms with the party today: the world's standing (its seller's group, its region,
/// its faction, fame and infamy), its region's prices, any festival, and whether it is open
pub fn set_terms(shop: &mut Shop, standing: &Standing, calendar: &Calendar, clock: &GameClock) {
    let (percent, reasons, refuses) = standing.shop_terms(shop);
    let festival = calendar.festival_on(clock.day);
    // A festival that shuts the shops leaves the inns and taverns open: the feasting is there
    let feasting_place = {
        let kind = shop.kind.to_lowercase();
        ["inn", "tavern", "alehouse", "taproom"].iter().any(|place| kind.contains(place))
    };
    let closed = if let Some(festival) = festival.filter(|festival| festival.closed && !feasting_place) {
        Some(format!("shut for {}", festival.name))
    } else if !shop.open_at(clock.hour) {
        shop.hours.map(|(from, _)| format!("closed until {from:02}:00"))
    } else {
        None
    };
    shop.terms = crate::play::Terms {
        percent,
        reasons,
        refuses,
        closed,
        price_level: standing.region(&shop.region).map(|region| region.price_level()).unwrap_or(100),
        festival: festival.map(|festival| (festival.name.clone(), festival.sale_percent, festival.sale_kinds.clone())),
    };
}

/// What kind of thing an item is, for which shops buy it
pub fn item_kind(item: &str) -> &'static str {
    let item = simple_name(item);
    let has = |words: &[&str]| words.iter().any(|word| contains_words(&item, word));
    if item.contains("+1") || item.contains("+2") || item.contains("+3") || has(&["scroll", "wand", "ring of", "staff of", "amulet of", "cloak of", "boots of", "magic", "enchanted", "spell scroll"]) {
        "magic"
    } else if has(&["potion", "elixir", "antitoxin", "herb", "herbs", "ingredient", "poison", "acid", "alchemist's fire", "salve", "tonic"]) {
        "potion"
    } else if has(&["armor", "mail", "plate", "shield", "breastplate", "helm", "helmet", "gauntlets", "chain shirt"]) {
        "armour"
    } else if has(&[
        "sword", "longsword", "shortsword", "greatsword", "axe", "handaxe", "battleaxe", "greataxe", "bow", "longbow", "shortbow", "dagger", "mace", "hammer", "warhammer",
        "spear", "crossbow", "club", "greatclub", "quarterstaff", "javelin", "flail", "pike", "halberd", "glaive", "trident", "whip", "sling", "dart", "arrows", "bolts",
        "morningstar", "rapier", "scimitar", "maul", "lance", "war pick", "sickle",
    ]) {
        "weapon"
    } else if has(&["ring", "amulet", "necklace", "gem", "jewel", "pearl", "diamond", "ruby", "emerald", "sapphire", "brooch", "crown", "circlet"]) {
        "jewellery"
    } else if has(&["clothes", "cloak", "robe", "robes", "boots", "hat", "gloves", "costume", "tunic", "dress", "coat", "cape"]) {
        "clothing"
    } else if has(&["rations", "ale", "wine", "bread", "cheese", "meat", "meal", "food", "beer", "mead", "fish", "fruit"]) {
        "food"
    } else if has(&["book", "tome", "spellbook", "map", "journal", "ink", "paper", "parchment"]) {
        "book"
    } else {
        "gear"
    }
}

/// Whether a shop of this kind buys things of this kind
pub fn shop_buys(shop_kind: &str, item_kind: &str) -> bool {
    let shop = key(shop_kind);
    let is = |words: &[&str]| words.iter().any(|word| shop.contains(word));
    if shop.is_empty() || is(&["any", "fence", "pawn", "trader", "merchant"]) {
        return true;
    }
    if is(&["general", "store", "market"]) {
        return !["magic", "jewellery"].contains(&item_kind);
    }
    let buys: &[&str] = if is(&["armourer", "armorer"]) {
        &["armour"]
    } else if is(&["weaponsmith", "fletcher", "bowyer"]) {
        &["weapon"]
    } else if is(&["smith", "forge"]) {
        &["weapon", "armour"]
    } else if is(&["alchemist", "apothecary", "herbalist", "healer"]) {
        &["potion"]
    } else if is(&["magic", "mage", "wizard", "enchanter", "arcane"]) {
        &["magic", "potion", "book", "jewellery"]
    } else if is(&["temple", "shrine"]) {
        &["potion", "magic", "book"]
    } else if is(&["tailor", "clothier", "outfitter"]) {
        &["clothing"]
    } else if is(&["jewel", "goldsmith"]) {
        &["jewellery"]
    } else if is(&["inn", "tavern", "grocer", "baker", "butcher", "food"]) {
        &["food"]
    } else if is(&["book", "library", "scribe", "cartographer"]) {
        &["book"]
    } else {
        return true;
    };
    buys.contains(&item_kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabletop::CharacterRequest;

    fn pip() -> Character {
        let mut pip = Character::roll(CharacterRequest {
            name: "Pip".into(),
            race: "Halfling".into(),
            class: "Rogue".into(),
            level: 2,
            scores: Some([8, 16, 12, 10, 13, 14]),
            skills: vec!["Persuasion".into(), "Deception".into()],
            equipment: vec!["Dagger".into()],
            gold: Some(200),
            ..Default::default()
        });
        pip.state.coins = Some([0, 0, 0, 200, 0]);
        pip
    }

    #[test]
    fn attitude_comes_from_group_town_faction_fame_and_feeling() {
        let mut world = Standing::default();
        let npc = Npc { name: "Lady Vess".into(), group: "nobility".into(), region: "Saltmere".into(), faction: "Merchant Princes".into(), ..Default::default() };
        world.npcs.push(npc.clone());
        assert_eq!(world.attitude(&npc), 50);
        world.change_group("nobility", 2);
        world.region_mut("Saltmere").standing = 1;
        world.fame = 40;
        assert_eq!(world.attitude(&npc), 50 + 8 + 3 + 4);
        world.region_mut("saltmere").bounty = 2000;
        assert_eq!(world.attitude(&npc), 65 - 10, "wanted there");
        world.conditions.push(Condition { name: "known vampire".into(), attitude: -30, only: String::new() });
        assert_eq!(attitude_word(world.attitude(&npc)), "unfriendly");
        // The underworld likes infamy
        world.infamy = 50;
        let thief = Npc { name: "Nix".into(), group: "underworld".into(), ..Default::default() };
        assert_eq!(world.attitude(&thief), 50 + 5 - 2 - 30);
    }

    #[test]
    fn helping_a_faction_moves_its_allies_and_rivals() {
        let mut world = Standing::default();
        world.faction_mut("Smiths' Guild").rivals = vec!["Iron Syndicate".into()];
        world.faction_mut("Smiths' Guild").allies = vec!["Merchants' Guild".into()];
        let felt = world.change_faction("smiths' guild", 2);
        assert_eq!(felt, vec!["Merchants' Guild +1", "Iron Syndicate -1"]);
        assert_eq!(world.faction("iron syndicate").unwrap().standing, -1);
    }

    #[test]
    fn talking_someone_round() {
        let mut world = Standing::default();
        let npc = world.npc_mut("Gorim");
        npc.group = "merchants".into();
        npc.likes = "joke".into();
        npc.hates = "threaten".into();
        let pip = pip();
        let talked = world.persuade("Gorim", "threaten", &pip, 0, 3, |_| true);
        assert!(talked.change < 0, "he hates threats, done well or badly: {talked:?}");
        assert_eq!(world.npc("gorim").unwrap().met_on, 3);
        // A bribe, paid
        let mut paid = 0;
        let talked = world.persuade("Gorim", "bribe", &pip, 30, 3, |copper| {
            paid = copper;
            true
        });
        assert_eq!((paid, talked.change), (3000, 10), "30 gp at 3 gp a point for a merchant: {talked:?}");
        // Not paid: nothing changes
        let talked = world.persuade("Gorim", "bribe", &pip, 30, 3, |_| false);
        assert_eq!(talked.change, 0);
    }

    #[test]
    fn crime_bounties_fines_jail_and_trial() {
        let mut world = Standing::default();
        let mut pip = pip();
        pip.request.equipment.push("Silver candlestick".into());
        let said = world.crime("Saltmere", "theft", 2500, true, &["Silver candlestick".to_string()]);
        assert!(said.contains("a bounty of 25 gp"), "{said}");
        assert_eq!((world.region("saltmere").unwrap().standing, world.infamy), (-1, 1));
        assert!(world.is_stolen("silver candlestick"));
        let said = world.pay_fine("Saltmere", &mut pip);
        assert!(said.contains("paid the fine of 25 gp") && said.contains("candlestick taken away"), "{said}");
        assert!(!pip.request.equipment.iter().any(|item| item.contains("candlestick")));
        assert_eq!(world.region("saltmere").unwrap().bounty, 0);

        world.crime("Saltmere", "assault", 0, true, &[]);
        let (days, _) = world.jail("Saltmere", &mut pip);
        assert_eq!(days, 1);
        // Unseen: no bounty
        assert_eq!(world.crime("Saltmere", "theft", 100, false, &[]), "theft: no one saw");
        assert_eq!(crime_bounty("murder", 0), 100_000);
    }

    #[test]
    fn banks_loans_and_property() {
        let mut world = Standing::default();
        let mut bank = Bank::default();
        let mut pip = pip();
        assert!(bank.deposit("Saltmere", 10000, &mut pip).contains("balance 100 gp"));
        assert!(bank.transfer("Saltmere", "Highgate", 5000).contains("fee 1 gp"));
        assert_eq!(bank.accounts.get("saltmere"), Some(&4900));
        assert!(bank.withdraw("Highgate", 5000, &mut pip).contains("withdrew 50 gp"));
        // A loan: at most 50 gp a level, to the unknown
        assert!(bank.borrow(&world, "Saltmere", 20000, 30, 10, 1, &mut pip).contains("no more than 100 gp"));
        assert!(bank.borrow(&world, "Saltmere", 10000, 30, 10, 1, &mut pip).contains("110 gp to pay back by day 31"));
        assert!(bank.default_overdue(&mut world, 31).is_empty());
        let done = bank.default_overdue(&mut world, 32);
        assert_eq!(done.len(), 1);
        assert_eq!(world.region("saltmere").unwrap().bounty, 11000);
        assert!(Bank::loan_limit(&world, "Saltmere", &pip) == 0, "no more loans for defaulters");
        // Property
        assert!(bank.buy_property("Cottage by the harbour", "house", "Saltmere", 10000, false, 5, &mut pip).contains("bought"));
        assert!(bank.sell_property("cottage", None, &mut pip).contains("for 50 gp"));
    }

    #[test]
    fn the_calendar_and_its_festivals() {
        let calendar = Calendar::default();
        assert_eq!(Calendar::date(1), (1, 1, 1));
        assert_eq!(Calendar::date(361), (2, 1, 1));
        assert_eq!(calendar.date_text(105), "15 Seedtime, year 1");
        assert_eq!(calendar.festival_on(105).map(|festival| festival.name.as_str()), Some("Spring Market"));
        assert_eq!(calendar.festival_on(108), None);
        let (next, on) = calendar.next_festival(108).unwrap();
        assert_eq!((next.name.as_str(), on), ("Midsummer Fair", 195));
        assert!(calendar.for_prompt(&GameClock { day: 105, hour: 9 }).contains("It is Spring Market"));
    }

    #[test]
    fn a_shops_terms_and_what_it_will_buy() {
        use crate::play::{Change, Deal, StockItem};
        let mut world = Standing::default();
        let calendar = Calendar::default();
        let mut smithy = Shop {
            name: "The Iron Anvil".into(),
            seller: "Gorim".into(),
            kind: "smith".into(),
            quality: 4,
            region: "Saltmere".into(),
            faction: "Smiths' Guild".into(),
            hours: Some((8, 18)),
            stock: vec![StockItem { item: "Longsword".into(), base: 1500, ..Default::default() }],
            ..Default::default()
        };
        world.region_mut("Saltmere").price_level = 120;
        let morning = GameClock { day: 20, hour: 9 };
        set_terms(&mut smithy, &world, &calendar, &morning);
        // A fine shop (+10%) in a dear town (+20%)
        assert_eq!(smithy.price_for("Longsword"), Some(1980));
        // A guild member, rank 2: 9% off
        world.faction_mut("smiths' guild").member = true;
        world.faction_mut("smiths' guild").rank = 2;
        set_terms(&mut smithy, &world, &calendar, &morning);
        assert_eq!(smithy.price_change_text(), "9% off");
        assert!(smithy.terms.reasons.iter().any(|reason| reason.contains("member")));
        // At night it is shut; on Smiths' Day it is on sale
        set_terms(&mut smithy, &world, &calendar, &GameClock { day: 20, hour: 22 });
        assert_eq!(smithy.terms.closed.as_deref(), Some("closed until 08:00"));
        // New Year's Feast shuts the smithy, but not the inn
        set_terms(&mut smithy, &world, &calendar, &GameClock { day: 1, hour: 19 });
        assert_eq!(smithy.terms.closed.as_deref(), Some("shut for New Year's Feast"));
        let mut inn = Shop { name: "The Gilded Tankard Inn".into(), kind: "inn".into(), hours: Some((6, 24)), ..Default::default() };
        set_terms(&mut inn, &world, &calendar, &GameClock { day: 1, hour: 19 });
        assert_eq!(inn.terms.closed, None);
        assert_eq!(inn.turned_away(), None);
        let smiths_day = (11 - 1) * 30 + 10;
        set_terms(&mut smithy, &world, &calendar, &GameClock { day: smiths_day, hour: 10 });
        assert_eq!(smithy.sale_on(&smithy.stock[0]), 25);

        // Selling: not potions, not stolen goods; worn gear for less
        set_terms(&mut smithy, &world, &calendar, &morning);
        let mut pip = Character::roll(crate::tabletop::CharacterRequest { name: "Pip".into(), class: "Rogue".into(), level: 1, equipment: vec!["Potion of healing".into(), "Silver dagger".into(), "Chain mail".into()], gold: Some(10), ..Default::default() });
        let mut world_stolen = world.clone();
        world_stolen.stolen.push("Silver dagger".into());
        pip.state.worn.insert("chain mail".into(), 50);
        let (done, _) = pip.apply_at(&Change {
            sold: vec![Deal { item: "Potion of healing".into(), price: None }, Deal { item: "Silver dagger".into(), price: None }, Deal { item: "Chain mail".into(), price: None }],
            shop: Some(smithy.clone()),
            stolen: world_stolen.stolen.clone(),
            ..Default::default()
        });
        assert!(done[0].contains("does not buy Potion of healing"), "{done:?}");
        assert!(done[1].contains("it is stolen"), "{done:?}");
        assert!(done[2].starts_with("sold Chain mail for 24 gp 5 sp"), "75 gp, half, guild 9% on top, Saltmere's 120%, at half its condition: {done:?}");

        // A fence buys the stolen dagger, for less, but only from those the underworld knows
        let mut fence = Shop { name: "The Back Room".into(), kind: "fence".into(), ..Default::default() };
        set_terms(&mut fence, &world_stolen, &calendar, &morning);
        assert!(fence.terms.refuses.is_some());
        world_stolen.change_group("underworld", 1);
        set_terms(&mut fence, &world_stolen, &calendar, &morning);
        assert!(fence.terms.refuses.is_none());
        let (done, _) = pip.apply_at(&Change { sold: vec![Deal { item: "Silver dagger".into(), price: None }], shop: Some(fence), stolen: world_stolen.stolen.clone(), ..Default::default() });
        assert!(done[0].starts_with("sold Silver dagger"), "{done:?}");

        // Repairs, and investing
        pip.request.equipment.push("Longsword".into());
        pip.state.worn.insert("longsword".into(), 50);
        pip.state.coins = Some([0, 0, 0, 100, 0]);
        let (done, after) = pip.apply_at(&Change { repairs: vec!["Longsword".into()], invest: 5000, shop: Some(smithy.clone()), today: 20, ..Default::default() });
        assert!(done.iter().any(|line| line.contains("ready on day 23")), "{done:?}");
        assert!(done.iter().any(|line| line.contains("invested 50 gp")), "{done:?}");
        assert_eq!(after.unwrap().liking, 1);
        assert!(!pip.request.equipment.iter().any(|item| item == "Longsword"));
        assert!(pip.take_back_gear(22).is_empty());
        assert_eq!(pip.take_back_gear(23), vec!["Longsword back from The Iron Anvil"]);
    }

    #[test]
    fn shops_buy_their_own_kinds() {
        assert_eq!(item_kind("Longsword +1"), "magic");
        assert_eq!(item_kind("Chain mail"), "armour");
        assert_eq!(item_kind("Potion of healing"), "potion");
        assert_eq!(item_kind("Silver ring"), "jewellery");
        assert_eq!(item_kind("Hempen rope"), "gear");
        assert!(shop_buys("smith", "weapon") && !shop_buys("blacksmith", "potion"));
        assert!(shop_buys("general store", "gear") && !shop_buys("general store", "magic"));
        assert!(shop_buys("fence", "magic") && shop_buys("", "anything"));
    }
}
