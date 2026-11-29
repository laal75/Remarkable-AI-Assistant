//! A character in play (Dungeons & Dragons 5th edition): hit points taken and healed, rests,
//! experience and going up a level, money and gear, and what things cost in a shop.
//!
//! The model says what happens; the sums are done here, and the dice rolled for real.

use crate::tabletop::{ability, hit_die, modifier, roll_die, Character, CharacterRequest, ABILITIES};
use serde::{Deserialize, Serialize};

/// What changes as a character plays, kept with them
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayState {
    /// Hit points now; none means at their maximum
    pub hit_points: Option<i32>,
    pub temporary_hit_points: i32,
    pub experience: u32,
    /// Copper, silver, electrum, gold and platinum pieces; none means only the starting gold
    pub coins: Option<[u32; 5]>,
    /// Hit dice spent on short rests, got back on a long one
    pub hit_dice_spent: u32,
    /// Boxes of the character sheet that have changed since it was last written, to be
    /// rewritten when the sheet is next on the screen
    pub sheet_out_of_date: Vec<String>,
    /// Gear that is worn or damaged, by name: its condition in percent (100 is as new)
    pub worn: std::collections::BTreeMap<String, u32>,
    /// Gear left with someone (for repair), and the day it is back
    pub away: Vec<Away>,
    /// At 0 hit points: the death saving throws made so far
    pub death_saves: DeathSaves,
    /// At 0 hit points but no longer dying (three successes, or helped): unconscious
    pub stable: bool,
    /// Dead: three failed death saves, or damage at least their most hit points beyond 0
    pub dead: bool,
    /// Spell slots spent, of levels 1 to 9, back on a long rest (a warlock's on a short one too)
    pub spell_slots_spent: [u32; 9],
    /// Conditions on them now (prone, frightened, poisoned...), as the rules name them
    pub conditions: Vec<String>,
    /// Levels of exhaustion, 0 to 6 (a long rest takes one away)
    pub exhaustion: u32,
    /// Uses of their class's limited features spent (Lay on Hands' hit points, Divine Sense...),
    /// back on a short or long rest as each feature has it
    pub used: std::collections::BTreeMap<String, u32>,
    /// The spell they are concentrating on, if any
    pub concentrating: Option<String>,
    /// The hit points the hit die gave at their last level up: for a re-roll
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level_hit_points: Option<LevelHitPoints>,
}

/// The hit points the hit die gave at a level up (the die and Constitution, times any house
/// rule), and whether it has been re-rolled
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LevelHitPoints {
    pub level: u32,
    pub from_die: i32,
    /// "rolled 1 on a d10", "average"
    pub how: String,
    pub rerolled: bool,
}

/// The death saving throws of a character at 0 hit points
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeathSaves {
    pub successes: u32,
    pub failures: u32,
}

/// Gear left somewhere for a while
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Away {
    pub item: String,
    pub at: String,
    pub back_on: u32,
}

/// The coins, smallest first, and what each is worth in copper
pub const COINS: [(&str, u32); 5] = [("cp", 1), ("sp", 10), ("ep", 50), ("gp", 100), ("pp", 1000)];

/// The experience a character needs for each level, 1 to 20
const EXPERIENCE_FOR_LEVEL: [u32; 20] = [0, 300, 900, 2700, 6500, 14000, 23000, 34000, 48000, 64000, 85000, 100000, 120000, 140000, 165000, 195000, 225000, 265000, 305000, 355000];

/// The level this much experience is enough for
pub fn level_for_experience(experience: u32) -> u32 {
    EXPERIENCE_FOR_LEVEL.iter().filter(|&&needed| experience >= needed).count() as u32
}

/// Whether a class gets an ability score improvement (or a feat) at this level
pub fn improves_abilities_at(class: &str, level: u32) -> bool {
    let class = class.to_ascii_lowercase();
    [4, 8, 12, 16, 19].contains(&level) || (class.contains("fighter") && [6, 14].contains(&level)) || (class.contains("rogue") && level == 10)
}

/// The level a class chooses its subclass at
fn subclass_level(class: &str) -> u32 {
    let class = class.to_ascii_lowercase();
    if ["cleric", "sorcerer", "warlock"].iter().any(|name| class.contains(name)) {
        1
    } else if ["druid", "wizard"].iter().any(|name| class.contains(name)) {
        2
    } else {
        3
    }
}

/// A price in copper, as it is written: "15 gp", "5 sp", "2 gp 5 sp"
pub fn price_text(copper: u32) -> String {
    if copper == 0 {
        return "free".to_string();
    }
    let mut parts = Vec::new();
    let mut left = copper;
    for &(name, worth) in [COINS[3], COINS[1], COINS[0]].iter() {
        if left >= worth {
            parts.push(format!("{} {name}", left / worth));
            left %= worth;
        }
    }
    parts.join(" ")
}

/// A price as written ("15 gp", "5sp", "2 gp 5 sp", "3"), in copper; a bare number is gold
pub fn parse_price(text: &str) -> Option<u32> {
    let text = text.to_ascii_lowercase().replace(',', "");
    let mut copper = 0u32;
    let mut found = false;
    let mut number: Option<f32> = None;
    let mut word = String::new();
    let flush = |number: &mut Option<f32>, word: &mut String, copper: &mut u32, found: &mut bool| {
        if let Some(value) = number.take() {
            let worth = COINS.iter().find(|(name, _)| word.starts_with(name)).map(|(_, worth)| *worth).unwrap_or(100);
            *copper += (value * worth as f32).round() as u32;
            *found = true;
        }
        word.clear();
    };
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if c.is_ascii_digit() || (c == '.' && number.is_none()) {
            if number.is_some() {
                flush(&mut number, &mut word, &mut copper, &mut found);
            }
            let start = index;
            while index < chars.len() && (chars[index].is_ascii_digit() || chars[index] == '.') {
                index += 1;
            }
            number = chars[start..index].iter().collect::<String>().parse().ok();
            continue;
        }
        if c.is_ascii_alphabetic() && number.is_some() {
            word.push(c);
        } else if !word.is_empty() || (c.is_whitespace() && number.is_some() && !word.is_empty()) {
            flush(&mut number, &mut word, &mut copper, &mut found);
        }
        index += 1;
    }
    flush(&mut number, &mut word, &mut copper, &mut found);
    found.then_some(copper)
}

/// What things cost, from the game's rules (the 5th edition System Reference Document), in
/// copper. "armour" is looked for as "armor".
const PRICES: &[(&str, u32)] = &[
    // Simple weapons
    ("club", 10), ("dagger", 200), ("greatclub", 20), ("handaxe", 500), ("javelin", 50), ("light hammer", 200), ("mace", 500), ("quarterstaff", 20),
    ("sickle", 100), ("spear", 100), ("light crossbow", 2500), ("dart", 5), ("shortbow", 2500), ("sling", 10),
    // Martial weapons
    ("battleaxe", 1000), ("flail", 1000), ("glaive", 2000), ("greataxe", 3000), ("greatsword", 5000), ("halberd", 2000), ("lance", 1000),
    ("longsword", 1500), ("maul", 1000), ("morningstar", 1500), ("pike", 500), ("rapier", 2500), ("scimitar", 2500), ("shortsword", 1000),
    ("trident", 500), ("war pick", 500), ("warhammer", 1500), ("whip", 200), ("blowgun", 1000), ("hand crossbow", 7500), ("heavy crossbow", 5000),
    ("longbow", 5000), ("net", 100),
    // Armour
    ("padded armor", 500), ("leather armor", 1000), ("studded leather armor", 4500), ("hide armor", 1000), ("chain shirt", 5000), ("scale mail", 5000),
    ("breastplate", 40000), ("half plate", 75000), ("ring mail", 3000), ("chain mail", 7500), ("splint armor", 20000), ("plate armor", 150000), ("shield", 1000),
    // Ammunition
    ("arrows", 100), ("crossbow bolts", 100), ("sling bullets", 4), ("blowgun needles", 100),
    // Adventuring gear
    ("acid", 2500), ("alchemist's fire", 5000), ("antitoxin", 5000), ("backpack", 200), ("ball bearings", 100), ("bedroll", 100), ("bell", 100),
    ("blanket", 50), ("block and tackle", 100), ("bucket", 5), ("caltrops", 100), ("candle", 1), ("chain", 500), ("chalk", 1), ("chest", 500),
    ("climber's kit", 2500), ("common clothes", 50), ("fine clothes", 1500), ("traveler's clothes", 200), ("costume", 500), ("component pouch", 2500),
    ("crowbar", 200), ("fishing tackle", 100), ("flask", 2), ("grappling hook", 200), ("hammer", 100), ("healer's kit", 500), ("holy water", 2500),
    ("holy symbol", 500), ("hourglass", 2500), ("hunting trap", 500), ("ink", 1000), ("ink pen", 2), ("jug", 2), ("ladder", 10), ("lamp", 50),
    ("bullseye lantern", 1000), ("hooded lantern", 500), ("lock", 1000), ("magnifying glass", 10000), ("manacles", 200), ("mess kit", 20),
    ("steel mirror", 500), ("oil", 10), ("paper", 20), ("parchment", 10), ("perfume", 500), ("miner's pick", 200), ("piton", 5), ("poison", 10000),
    ("pole", 5), ("iron pot", 200), ("potion of healing", 5000), ("pouch", 50), ("quiver", 100), ("portable ram", 400), ("rations", 50), ("robes", 100),
    ("rope", 100), ("hempen rope", 100), ("silk rope", 1000), ("sack", 1), ("scale", 500), ("sealing wax", 50), ("shovel", 200), ("signal whistle", 5),
    ("signet ring", 500), ("soap", 2), ("spellbook", 5000), ("iron spikes", 100), ("spyglass", 100000), ("tent", 200), ("tinderbox", 50),
    ("torch", 1), ("vial", 100), ("waterskin", 20), ("whetstone", 1), ("arcane focus", 1000), ("druidic focus", 100),
    // Packs
    ("burglar's pack", 1600), ("diplomat's pack", 3900), ("dungeoneer's pack", 1200), ("entertainer's pack", 4000), ("explorer's pack", 1000),
    ("priest's pack", 1900), ("scholar's pack", 4000),
    // Tools and instruments
    ("thieves' tools", 2500), ("herbalism kit", 500), ("disguise kit", 2500), ("forgery kit", 1500), ("poisoner's kit", 5000), ("navigator's tools", 2500),
    ("smith's tools", 2000), ("carpenter's tools", 800), ("cook's utensils", 100), ("tinker's tools", 5000), ("dice set", 10), ("playing card set", 50),
    ("bagpipes", 3000), ("drum", 600), ("flute", 200), ("horn", 300), ("lute", 3500), ("lyre", 3000), ("pan flute", 1200), ("viol", 3000),
    // Mounts, food, drink and lodging
    ("riding horse", 7500), ("warhorse", 40000), ("pony", 3000), ("mule", 800), ("donkey", 800), ("riding saddle", 1000), ("cart", 1500), ("wagon", 3500),
    ("ale", 4), ("wine", 20), ("bread", 2), ("cheese", 10), ("meat", 30), ("comfortable meal", 50), ("modest meal", 30), ("wealthy meal", 80),
    ("comfortable inn stay", 80), ("modest inn stay", 50), ("wealthy inn stay", 200),
];

/// What an item costs by the rules, in copper, if it is one the rules price: the longest
/// name of the price list that is in the item's name
pub fn rules_price(item: &str) -> Option<u32> {
    let count = quantity(item);
    let (name, price) = rules_price_of_one(item)?;
    // Ammunition is priced by the 20
    let ammunition = ["arrows", "crossbow bolts", "sling bullets", "blowgun needles"].contains(&name);
    let units = match (ammunition, count) {
        (true, Some(count)) => count.div_ceil(20),
        (_, Some(count)) => count,
        (_, None) => 1,
    };
    Some(price * units.max(1))
}

/// How many of a thing a name says: "5 javelins", "Dagger x2", "Rations (10 days)", "Torches (5)"
pub fn quantity(item: &str) -> Option<u32> {
    let text = item.to_lowercase().replace('×', "x");
    let number = |text: &str| text.trim().parse::<u32>().ok().filter(|count| (1..=1000).contains(count));
    // Leading: "5 javelins"
    if let Some(count) = text.split_whitespace().next().and_then(number) {
        return Some(count);
    }
    // "x2", "x 2", "2x"
    for (index, _) in text.match_indices('x') {
        let after = text[index + 1..].trim_start();
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        let before_ok = text[..index].chars().last().is_none_or(|c| c.is_whitespace() || c.is_ascii_digit());
        if before_ok && !digits.is_empty() {
            if let Some(count) = number(&digits) {
                return Some(count);
            }
        }
        let digits_before: String = text[..index].chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect();
        let after_ok = text[index + 1..].chars().next().is_none_or(|c| c.is_whitespace());
        if after_ok && !digits_before.is_empty() {
            if let Some(count) = number(&digits_before) {
                return Some(count);
            }
        }
    }
    // In brackets: "(10 days)", "(5)"
    if let (Some(open), Some(close)) = (text.find('('), text.find(')')) {
        if open < close {
            let inside = text[open + 1..close].trim();
            let mut words = inside.split_whitespace();
            if let Some(count) = words.next().and_then(number) {
                if words.next().is_none_or(|unit| unit.starts_with("day") || unit.starts_with("piece") || unit.starts_with("flask") || unit.starts_with("pint")) {
                    return Some(count);
                }
            }
        }
    }
    None
}

/// What one of a thing costs by the rules, and the name it is priced under
fn rules_price_of_one(item: &str) -> Option<(&'static str, u32)> {
    let item = simple_name(item);
    // Magic and special things are not the plain thing's price
    let special = item.contains("+1") || item.contains("+2") || item.contains("+3") || ["magic", "enchanted", "silvered", "adamantine", "mithral", "elven", "dwarven"].iter().any(|word| contains_words(&item, word));
    if special {
        return None;
    }
    PRICES.iter().filter(|(name, _)| contains_words(&item, name)).max_by_key(|(name, _)| name.len()).map(|(name, price)| (*name, *price))
}

/// A name lowercased, with British spellings as the price list has them
pub(crate) fn simple_name(text: &str) -> String {
    text.to_lowercase().replace("armour", "armor").replace("travelling", "traveler's").replace("traveller's", "traveler's").replace('’', "'")
}

/// Whether `text` has `words` in it, at word boundaries ("ale" is not in "scale mail")
pub(crate) fn contains_words(text: &str, words: &str) -> bool {
    let words = simple_name(words);
    text.match_indices(&words).any(|(at, _)| {
        let before = text[..at].chars().last().is_none_or(|c| !c.is_alphanumeric());
        // Its plural too: "torches", "daggers"
        let rest = &text[at + words.len()..];
        let rest = rest.strip_prefix("es").or_else(|| rest.strip_prefix('s')).unwrap_or(rest);
        let after = rest.chars().next().is_none_or(|c| !c.is_alphanumeric());
        before && after
    })
}

/// The time in the game world: the day of the campaign, from 1, and the hour
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameClock {
    pub day: u32,
    pub hour: u32,
}

impl Default for GameClock {
    /// The first morning
    fn default() -> Self {
        GameClock { day: 1, hour: 8 }
    }
}

impl GameClock {
    pub fn advance(&mut self, hours: u32) {
        let total = self.hour + hours;
        self.day += total / 24;
        self.hour = total % 24;
    }

    /// The part of the day, in a word
    pub fn part_of_day(&self) -> &'static str {
        match self.hour {
            5..=7 => "dawn",
            8..=11 => "morning",
            12..=13 => "midday",
            14..=17 => "afternoon",
            18..=20 => "evening",
            _ => "night",
        }
    }

    pub fn text(&self) -> String {
        format!("day {}, {:02}:00 ({})", self.day, self.hour, self.part_of_day())
    }
}

/// A shop or trader the party has met: who sells, what they stock, and how they stand with
/// the party, which sets their prices
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shop {
    pub name: String,
    pub seller: String,
    /// What the seller has heard of the party, from their deeds: -5 (hated) to +5 (heroes)
    pub reputation: i32,
    /// How much the seller likes them, from how they have been treated: -5 to +5
    pub liking: i32,
    pub stock: Vec<StockItem>,
    /// How many days between deliveries of new stock (and the seller's money topped up)
    pub restock_days: u32,
    /// The day of the campaign it was last restocked
    pub restocked_on: u32,
    /// The money the seller has to buy things with, in copper; none for as much as need be
    pub purse: Option<u32>,
    /// What the purse is topped up to on restocking
    pub purse_full: Option<u32>,
    /// What it sells and buys: general, smith, armourer, weaponsmith, alchemist, magic, temple,
    /// tailor, jeweller, inn, bookseller, fence (anything, if not said)
    pub kind: String,
    /// 1 (shabby) to 5 (the finest); 3 if not said
    pub quality: u32,
    /// The town or region it is in
    pub region: String,
    /// The social group its seller is of (merchants, or the underworld for a fence, if not said)
    pub group: String,
    /// The faction (guild, temple) it belongs to
    pub faction: String,
    /// Opening hours, from and to (24-hour clock); open at all hours if none
    pub hours: Option<(u32, u32)>,
    /// Gold the party has put into it, in copper
    pub invested: u32,
    /// Today's terms with the party (from the world's standing, the calendar and the time): not kept
    #[serde(skip)]
    pub terms: Terms,
}

/// A shop's terms with the party today, beyond its own standing with them
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Terms {
    /// Percent off (or, if less than nothing, on) for the party's standing in the world
    pub percent: i32,
    /// Why, in a few words each
    pub reasons: Vec<String>,
    /// It will not trade with them, and why
    pub refuses: Option<String>,
    /// Shut now, and why ("closed until 08:00")
    pub closed: Option<String>,
    /// The region's prices, in percent (100 as usual; 0 for not set)
    pub price_level: u32,
    /// A festival today: its name, percent off, and the kinds of shop (all, if none)
    pub festival: Option<(String, u32, Vec<String>)>,
}

/// A thing a shop stocks, at its base price (before the shop's standing with the party)
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StockItem {
    pub item: String,
    /// Copper pieces
    pub base: u32,
    pub note: String,
    /// On sale: this much off, in percent (0 when not)
    pub sale: u32,
    /// How many are left; none for plenty
    pub count: Option<u32>,
    /// How many there are when restocked
    pub full: Option<u32>,
    /// A service (training, a spell cast, passage, a room), not a thing to carry away
    pub service: bool,
}

/// How far either standing goes, each way
pub const MOST_STANDING: i32 = 5;
/// How much each point of standing takes off (or puts on) a price
const PER_POINT: f32 = 0.05;

impl Shop {
    /// Both standings together: -10 to +10
    fn standing(&self) -> i32 {
        self.reputation.clamp(-MOST_STANDING, MOST_STANDING) + self.liking.clamp(-MOST_STANDING, MOST_STANDING)
    }

    /// Percent off for the party, all told: the shop's own standing with them and the world's,
    /// from half price to double
    fn percent_off(&self) -> i32 {
        ((PER_POINT * 100.0) as i32 * self.standing() + self.terms.percent).clamp(-100, 50)
    }

    /// Prices for the shop's quality and its region, as a factor
    fn price_level(&self) -> f32 {
        let quality = [0.8, 0.9, 1.0, 1.1, 1.2][(if self.quality == 0 { 3 } else { self.quality.clamp(1, 5) } - 1) as usize];
        let region = if self.terms.price_level == 0 { 100 } else { self.terms.price_level };
        quality * region as f32 / 100.0
    }

    /// What the party pays for something of this base price here
    pub fn buy_price(&self, base: u32) -> u32 {
        let factor = (1.0 - self.percent_off() as f32 / 100.0).clamp(0.5, 2.0) * self.price_level();
        ((base as f32 * factor).round() as u32).max(if base > 0 { 1 } else { 0 })
    }

    /// What the party is paid for selling something of this base price here: half, more or
    /// less as they stand (a fence pays less)
    pub fn sell_price(&self, base: u32) -> u32 {
        let factor = (1.0 + self.percent_off() as f32 / 100.0).clamp(0.5, 1.5);
        let region = if self.terms.price_level == 0 { 100 } else { self.terms.price_level };
        let fence = if self.is_fence() { 0.6 } else { 1.0 };
        (base as f32 / 2.0 * factor * fence * region as f32 / 100.0).round() as u32
    }

    /// The price difference as it is said: "10% off", "20% dearer", "usual prices"
    pub fn price_change_text(&self) -> String {
        match self.percent_off() {
            0 => "usual prices".to_string(),
            off if off > 0 => format!("{off}% off"),
            dearer => format!("{}% dearer", -dearer),
        }
    }

    /// Whether it buys stolen goods (and only deals with those the underworld knows)
    pub fn is_fence(&self) -> bool {
        self.kind.to_lowercase().contains("fence")
    }

    /// The shop's quality in a word
    pub fn quality_word(&self) -> &'static str {
        ["shabby", "plain", "decent", "fine", "finest"][(if self.quality == 0 { 3 } else { self.quality.clamp(1, 5) } - 1) as usize]
    }

    /// Whether it is open at this hour
    pub fn open_at(&self, hour: u32) -> bool {
        match self.hours {
            None => true,
            Some((from, to)) if from <= to => hour >= from && hour < to,
            // Open through midnight
            Some((from, to)) => hour >= from || hour < to,
        }
    }

    /// How the seller is with the party, in a word
    pub fn mood(&self) -> &'static str {
        match self.standing() + self.terms.percent / 5 {
            standing if standing >= 6 => "delighted to see you",
            standing if standing >= 2 => "friendly",
            standing if standing >= -1 => "businesslike",
            standing if standing >= -5 => "wary",
            _ => "hostile",
        }
    }

    /// Days between restocking: a week, unless said
    pub fn restock_every(&self) -> u32 {
        if self.restock_days == 0 { 7 } else { self.restock_days }
    }

    /// The day of the campaign the next stock comes in
    pub fn next_restock(&self) -> u32 {
        self.restocked_on.max(1) + self.restock_every()
    }

    /// If its restocking day has come by `today`: everything back to its full count, the
    /// seller's money topped up. Whether it was.
    pub fn restock_if_due(&mut self, today: u32) -> bool {
        if self.restocked_on == 0 {
            // Met today: stocked today
            self.restocked_on = today.max(1);
            return false;
        }
        if today < self.next_restock() {
            return false;
        }
        for stocked in &mut self.stock {
            if stocked.full.is_some() {
                stocked.count = stocked.full;
            }
        }
        if self.purse_full.is_some() {
            self.purse = self.purse_full;
        }
        // On the latest restocking day, so that the next is counted from it
        let every = self.restock_every();
        self.restocked_on += (today - self.restocked_on) / every * every;
        true
    }

    /// Raise or lower the standings (by however much, each kept within its range)
    pub fn change_standing(&mut self, reputation: i32, liking: i32) {
        self.reputation = (self.reputation + reputation).clamp(-MOST_STANDING, MOST_STANDING);
        self.liking = (self.liking + liking).clamp(-MOST_STANDING, MOST_STANDING);
    }

    /// The thing of this name in the shop's stock
    pub fn stocked(&self, item: &str) -> Option<&StockItem> {
        let wanted = simple_name(item);
        self.stock.iter().find(|stocked| {
            let stocked = simple_name(&stocked.item);
            !wanted.is_empty() && (stocked == wanted || contains_words(&stocked, &wanted) || contains_words(&wanted, &stocked))
        })
    }

    pub fn stocked_mut(&mut self, item: &str) -> Option<&mut StockItem> {
        let wanted = simple_name(item);
        self.stock.iter_mut().find(|stocked| {
            let stocked = simple_name(&stocked.item);
            !wanted.is_empty() && (stocked == wanted || contains_words(&stocked, &wanted) || contains_words(&wanted, &stocked))
        })
    }

    /// The base price of something here: what the shop stocks it at, the rules' price, or none
    pub fn base_price(&self, item: &str) -> Option<u32> {
        self.stocked(item).map(|stocked| stocked.base).or_else(|| rules_price(item))
    }

    /// The sale on a thing in stock today: its own, or a festival's, whichever is more
    pub fn sale_on(&self, stocked: &StockItem) -> u32 {
        let festival = match &self.terms.festival {
            Some((_, percent, kinds)) if kinds.is_empty() || kinds.iter().any(|kind| self.kind.to_lowercase().contains(&kind.to_lowercase())) => *percent,
            _ => 0,
        };
        stocked.sale.max(festival).min(90)
    }

    /// What a thing in stock costs the party today: as the shop stands with them, less any sale
    pub fn price_of(&self, stocked: &StockItem) -> u32 {
        let price = self.buy_price(stocked.base);
        let sale = self.sale_on(stocked);
        if sale == 0 { price } else { ((price as f32 * (100 - sale) as f32 / 100.0).round() as u32).max(1) }
    }

    /// What something costs the party here today, if it has a price: from the stock (with any
    /// sale), or else the rules' price as the shop stands with them
    pub fn price_for(&self, item: &str) -> Option<u32> {
        match self.stocked(item) {
            Some(stocked) => Some(self.price_of(stocked)),
            None => rules_price(item).map(|base| self.buy_price(base)),
        }
    }

    /// Its stock, the first time it is seen: once it has some, it keeps it (things run out and
    /// come back as it restocks, and new things come in with update_shop), so a shop shown again
    /// is the same shop. Whether `stock` was taken.
    pub fn stock_first_time(&mut self, stock: &[StockItem]) -> bool {
        if !self.stock.is_empty() || stock.is_empty() {
            return false;
        }
        self.stock = stock.to_vec();
        true
    }

    /// Why the party cannot go in and trade today, said plainly, if they cannot: it is shut (a
    /// festival, outside its hours) or will not trade with them. Then its stock is not shown.
    pub fn turned_away(&self) -> Option<String> {
        if let Some(why) = &self.terms.closed {
            return Some(format!("{} is {why}. The door is barred: you can't go in or buy anything until it opens again.", self.name));
        }
        let why = self.terms.refuses.as_ref()?;
        Some(format!("{} won't let you in to trade: {}.", self.name, why.trim_end_matches('.')))
    }

    /// The shop, for the model: who, how they stand, and the stock at today's prices
    pub fn for_prompt(&self) -> String {
        let stock: Vec<String> = self
            .stock
            .iter()
            .map(|stocked| {
                let sale = self.sale_on(stocked);
                let sale = if sale > 0 { format!(", on sale {sale}% off") } else { String::new() };
                let sale = if stocked.service { format!("{sale}, a service") } else { sale };
                let left = match stocked.count {
                    Some(0) => ", SOLD OUT".to_string(),
                    Some(count) => format!(", {count} left"),
                    None => String::new(),
                };
                format!("{} {}{sale}{left}", stocked.item, price_text(self.price_of(stocked)))
            })
            .collect();
        let purse = match (self.purse, self.purse_full) {
            (Some(purse), Some(full)) => format!("; has {} of {} to buy with", price_text(purse), price_text(full)),
            (Some(purse), None) => format!("; has {} to buy with", price_text(purse)),
            _ => String::new(),
        };
        let mut about = Vec::new();
        if !self.kind.is_empty() {
            about.push(format!("{} {}", self.quality_word(), self.kind));
        }
        for (label, value) in [("in", &self.region), ("of", &self.faction)] {
            if !value.is_empty() {
                about.push(format!("{label} {value}"));
            }
        }
        if let Some((from, to)) = self.hours {
            about.push(format!("open {from:02}:00-{to:02}:00"));
        }
        if self.invested > 0 {
            about.push(format!("the party has invested {}", price_text(self.invested)));
        }
        let mut status = String::new();
        if let Some(why) = &self.terms.closed {
            status.push_str(&format!("; CLOSED ({why})"));
        }
        if let Some(why) = &self.terms.refuses {
            status.push_str(&format!("; REFUSES TO TRADE ({why})"));
        }
        if let Some((festival, percent, _)) = &self.terms.festival {
            if *percent > 0 {
                status.push_str(&format!("; {festival} sale"));
            }
        }
        let reasons = if self.terms.reasons.is_empty() { String::new() } else { format!(" for {}", self.terms.reasons.join(", ")) };
        format!(
            "{}{}{}: reputation {:+}, liking {:+} ({}, {}{reasons}){status}; restocks every {} days, next on day {}{purse}; stock: {}",
            self.name,
            if self.seller.is_empty() { String::new() } else { format!(" (seller {})", self.seller) },
            if about.is_empty() { String::new() } else { format!(" [{}]", about.join(", ")) },
            self.reputation,
            self.liking,
            self.mood(),
            self.price_change_text(),
            self.restock_every(),
            self.next_restock(),
            if stock.is_empty() { "not seen yet".to_string() } else { stock.join("; ") }
        )
    }
}

/// The shop of this name among them (or whose seller it is)
pub fn find_shop<'a>(shops: &'a mut [Shop], name: &str) -> Option<&'a mut Shop> {
    let wanted = simple_name(name.trim());
    if wanted.is_empty() {
        return None;
    }
    shops.iter_mut().find(|shop| {
        let (shop_name, seller) = (simple_name(&shop.name), simple_name(&shop.seller));
        shop_name == wanted || (!seller.is_empty() && seller == wanted) || contains_words(&shop_name, &wanted) || contains_words(&wanted, &shop_name)
    })
}

/// Which of these is the shop the model means, by its name or else by its seller's ("Brenna's
/// Forge", or "the smithy" sold by "Brenna Ironhand"): so that a shop met before is not made
/// again, with new stock, under another name
pub fn known_shop(shops: &[Shop], name: &str, seller: &str) -> Option<usize> {
    let mut shops = shops.to_vec();
    if let Some(found) = find_shop(&mut shops, name) {
        let found = found.name.clone();
        return shops.iter().position(|shop| shop.name == found);
    }
    // The seller's name only, not how they are described ("Brenna Ironhand, a dwarf smith")
    let name_of = |seller: &str| simple_name(seller.split([',', '(', ';']).next().unwrap_or("").trim());
    let wanted = name_of(seller);
    if wanted.chars().filter(|c| c.is_alphabetic()).count() < 3 {
        return None;
    }
    shops.iter().position(|shop| {
        let theirs = name_of(&shop.seller);
        !theirs.is_empty() && (theirs == wanted || contains_words(&theirs, &wanted) || contains_words(&wanted, &theirs))
    })
}

/// One thing bought or sold: what, and the price the model gave (used if the rules have none)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Deal {
    pub item: String,
    pub price: Option<u32>,
}

/// What has happened to a character, as the model tells it
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    pub damage: i32,
    pub healing: i32,
    pub temporary_hit_points: Option<i32>,
    pub experience: u32,
    /// Coins got (or, if less than nothing, spent): cp, sp, ep, gp, pp
    pub coins: [i32; 5],
    pub bought: Vec<Deal>,
    pub sold: Vec<Deal>,
    pub items_gained: Vec<String>,
    pub items_lost: Vec<String>,
    pub rest: Option<Rest>,
    /// Hit dice spent to heal on a short rest
    pub hit_dice_spent: u32,
    /// The shop bought from or sold to, whose prices go by how they stand with the party
    pub shop: Option<Shop>,
    /// Gear the party stole (only fences buy it)
    pub stolen: Vec<String>,
    /// The day of the campaign it happens on
    pub today: u32,
    /// Gold put into the shop, in copper
    pub invest: u32,
    /// Gear left with the shop to be repaired
    pub repairs: Vec<String>,
    /// Gear damaged or worn: its condition now, in percent (0 broken, 100 as new)
    pub damaged: Vec<(String, u32)>,
    /// The damage was from a critical hit (at 0 hit points: two failed death saves)
    pub critical: bool,
    /// Someone stabilises the character at 0 hit points (a Medicine check of 10, a healer's kit)
    pub stabilised: bool,
    /// A spell slot of this level spent (a spell cast without a roll: Shield, Bless)
    pub spell_slot: Option<u32>,
    /// The spell they were concentrating on ends (its time is up, or they let it go)
    pub ends_concentration: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rest {
    Short,
    Long,
}

/// What going up a level brings, as the player chose it
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelUp {
    /// Ability score increases: +2 to one, or +1 to two (at the levels that have them)
    pub increases: Vec<(String, u32)>,
    /// A feat taken in place of the increases
    pub feat: String,
    /// The new level's features, a few words each
    pub features: Vec<String>,
    pub subclass: String,
    /// Take the hit die's average rather than rolling it
    pub average_hit_points: bool,
}

/// What the model wrote for a level up, without the sentences that tell of the hit die's roll or
/// the hit points it gives: it wrote them before the die was rolled ("The d10 stops on a 7")
pub fn without_hit_point_guesses(text: &str) -> String {
    let guesses = |sentence: &str| {
        let lower = sentence.to_lowercase();
        let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
        let die = words.iter().any(|word| word.len() > 1 && word.starts_with('d') && word[1..].chars().all(|c| c.is_ascii_digit()));
        die || lower.contains("hit point") || words.iter().any(|word| matches!(*word, "hp" | "roll" | "rolls" | "rolled" | "rolling" | "clatters" | "die" | "dice"))
    };
    let mut kept = String::new();
    let mut sentence = String::new();
    for c in text.chars() {
        sentence.push(c);
        if matches!(c, '.' | '!' | '?' | '\n') {
            if !guesses(&sentence) {
                kept.push_str(&sentence);
            }
            sentence.clear();
        }
    }
    if !sentence.trim().is_empty() && !guesses(&sentence) {
        kept.push_str(&sentence);
    }
    kept.trim().to_string()
}

impl Character {
    /// Whether they wear armour (not only a shield)
    pub fn wears_armour(&self) -> bool {
        const ARMOUR: [&str; 12] = ["padded", "leather", "hide", "chain shirt", "scale mail", "breastplate", "half plate", "ring mail", "chain mail", "splint", "plate", "armor"];
        self.request.equipment.iter().any(|item| {
            let item = item.to_lowercase().replace("armour", "armor");
            !item.contains("shield") && ARMOUR.iter().any(|armour| item.contains(armour))
        })
    }

    pub fn hit_points_now(&self) -> i32 {
        if self.state.dead {
            return 0;
        }
        self.state.hit_points.unwrap_or(self.hit_points).min(self.hit_points)
    }

    /// Their class's table of the rules, if it is one of the rules' classes
    pub fn class_table(&self) -> Option<&'static crate::srd::ClassTable> {
        crate::srd::class(&self.request.class)
    }

    /// Spell slots they have, of levels 1 to 9, by their class and level
    pub fn spell_slots(&self) -> [u32; 9] {
        self.class_table().and_then(|class| class.at(self.request.level)).map(|row| row.slots).unwrap_or([0; 9])
    }

    /// Spell slots of this level left
    pub fn spell_slots_left(&self, level: u32) -> u32 {
        let index = (level.clamp(1, 9) - 1) as usize;
        self.spell_slots()[index].saturating_sub(self.state.spell_slots_spent[index])
    }

    /// A spell slot of this level spent: what was done, or why it cannot be
    pub fn spend_spell_slot(&mut self, level: u32) -> Result<String, String> {
        let level = level.clamp(1, 9);
        let has = self.spell_slots()[(level - 1) as usize];
        if has == 0 {
            return Err(format!("{} has no level {level} spell slots (a level {} {})", self.request.name, self.request.level, self.request.class));
        }
        if self.spell_slots_left(level) == 0 {
            return Err(format!("{} has no level {level} spell slots left (all {has} spent; back on a long rest)", self.request.name));
        }
        self.state.spell_slots_spent[(level - 1) as usize] += 1;
        Ok(format!("spent a level {level} spell slot ({} of {has} left)", self.spell_slots_left(level)))
    }

    /// The modifier of the ability their class casts spells with, and their proficiency bonus
    pub fn spellcasting(&self) -> Option<(i32, i32)> {
        let class = self.class_table()?;
        let ability = ability(&class.spellcasting)?;
        Some((modifier(self.scores[ability]), self.proficiency))
    }

    /// Their spell slots, for the model: "level 1: 2 of 2 left"
    fn spell_slots_text(&self) -> Option<String> {
        let slots = self.spell_slots();
        let rows: Vec<String> = slots.iter().enumerate().filter(|(_, &has)| has > 0).map(|(index, &has)| format!("level {}: {} of {has} left", index + 1, self.spell_slots_left(index as u32 + 1))).collect();
        (!rows.is_empty()).then(|| rows.join(", "))
    }

    /// Class features they have by the rules at their level, and features they were given
    /// that the rules give only at a higher level
    pub fn features_by_the_rules(&self) -> Option<(Vec<String>, Vec<(String, u32)>)> {
        let class = self.class_table()?;
        let have: Vec<String> = class.features_up_to(self.request.level).into_iter().map(|(_, feature)| feature).collect();
        let early: Vec<(String, u32)> = self.request.features.iter().filter_map(|feature| class.level_of(feature).filter(|&at| at > self.request.level).map(|at| (feature.clone(), at))).collect();
        Some((have, early))
    }

    /// At 0 hit points and not stable or dead: making death saving throws
    pub fn is_dying(&self) -> bool {
        !self.state.dead && !self.state.stable && self.hit_points_now() == 0
    }

    /// At 0 hit points: unconscious (dying or stable), or dead
    pub fn is_down(&self) -> bool {
        self.state.dead || self.hit_points_now() == 0
    }

    /// A death saving throw rolled (the d20, as it came up): 10 or more a success, a 1 two
    /// failures, a 20 back up with 1 hit point; three successes stable, three failures dead.
    /// What came of it.
    pub fn death_save(&mut self, die: u32) -> String {
        if !self.is_dying() {
            return format!("{} is not dying: no death save to make", self.request.name);
        }
        if die == 20 {
            self.state.hit_points = Some(self.hit_point_multiplier.max(1));
            self.state.death_saves = DeathSaves::default();
            return format!("a natural 20: {} wakes with {} hit point{}!", self.request.name, self.hit_point_multiplier.max(1), if self.hit_point_multiplier > 1 { "s" } else { "" });
        }
        if die == 1 {
            return format!("a natural 1: two failures - {}", self.fail_death_saves(2, false));
        }
        if die >= 10 {
            self.state.death_saves.successes += 1;
            if self.state.death_saves.successes >= 3 {
                self.state.stable = true;
                self.state.death_saves = DeathSaves::default();
                return format!("a SUCCESS - the third: {} is STABLE (unconscious, no longer dying)", self.request.name);
            }
            return format!("a SUCCESS ({})", self.death_saves_text());
        }
        format!("a FAILURE - {}", self.fail_death_saves(1, false))
    }

    /// Death saves failed (hurt while down, or a failed roll): dead at three
    fn fail_death_saves(&mut self, failures: u32, massive: bool) -> String {
        self.state.stable = false;
        self.state.death_saves.failures += failures;
        if massive || self.state.death_saves.failures >= 3 {
            self.state.dead = true;
            return format!("{} is DEAD", self.request.name);
        }
        self.death_saves_text()
    }

    fn death_saves_text(&self) -> String {
        let DeathSaves { successes, failures } = self.state.death_saves;
        format!("death saves: {successes} success{}, {failures} failure{}", if successes == 1 { "" } else { "es" }, if failures == 1 { "" } else { "s" })
    }

    /// For the model: whether they are up, and if not, how they are
    pub fn condition_text(&self) -> Option<String> {
        if self.state.dead {
            return Some("DEAD".to_string());
        }
        if self.hit_points_now() > 0 {
            return None;
        }
        if self.state.stable {
            return Some("UNCONSCIOUS but STABLE at 0 HP (cannot act; wakes with 1 HP after 1d4 hours, or when healed)".to_string());
        }
        Some(format!("UNCONSCIOUS and DYING at 0 HP (cannot act, move or speak; on each of their turns roll a death saving throw; {})", self.death_saves_text()))
    }

    pub fn coins(&self) -> [u32; 5] {
        self.state.coins.unwrap_or([0, 0, 0, self.request.gold.unwrap_or(0), 0])
    }

    pub fn worth(&self) -> u32 {
        self.coins().iter().zip(COINS).map(|(count, (_, worth))| count * worth).sum()
    }

    /// The coins, as they are written: "45 gp, 3 sp"
    pub fn coins_text(&self) -> String {
        let coins: Vec<String> = self.coins().iter().zip(COINS).rev().filter(|(count, _)| **count > 0).map(|(count, (name, _))| format!("{count} {name}")).collect();
        if coins.is_empty() { "no money".to_string() } else { coins.join(", ") }
    }

    /// Pay this much, in copper: from the smallest coins up, breaking a bigger coin for change
    /// when need be. False, and nothing paid, if there is not enough.
    pub fn pay(&mut self, copper: u32) -> bool {
        if copper > self.worth() {
            return false;
        }
        let mut coins = self.coins();
        let mut owed = copper;
        for (index, (_, worth)) in COINS.iter().enumerate() {
            let used = coins[index].min(owed / worth);
            coins[index] -= used;
            owed -= used * worth;
        }
        if owed > 0 {
            // A coin worth more than what is still owed, with the change in smaller coins
            if let Some(index) = (0..COINS.len()).find(|&index| coins[index] > 0 && COINS[index].1 > owed) {
                coins[index] -= 1;
                let mut change = COINS[index].1 - owed;
                // Change is given in gold, silver and copper, not electrum
                for smaller in (0..index).rev().filter(|&smaller| COINS[smaller].0 != "ep") {
                    coins[smaller] += change / COINS[smaller].1;
                    change %= COINS[smaller].1;
                }
            }
        }
        self.state.coins = Some(coins);
        true
    }

    pub fn gain_coins(&mut self, got: [i32; 5]) {
        let mut coins = self.coins();
        for (index, amount) in got.iter().enumerate() {
            coins[index] = (coins[index] as i32 + amount).max(0) as u32;
        }
        self.state.coins = Some(coins);
    }

    /// Take an item off the gear list: the first that names it. Whether there was one.
    pub fn lose_item(&mut self, item: &str) -> bool {
        let wanted = simple_name(item.trim());
        let equipment = &mut self.request.equipment;
        let found = equipment.iter().position(|kept| {
            let kept = simple_name(kept);
            !wanted.is_empty() && (kept == wanted || contains_words(&kept, &wanted) || contains_words(&wanted, &kept))
        });
        found.map(|index| equipment.remove(index)).is_some()
    }

    /// Do what has happened to the character. What was done, a line each, for the log and
    /// for the page.
    pub fn apply(&mut self, change: &Change) -> Vec<String> {
        self.apply_at(change).0
    }

    /// The same, and the shop as it is after (its stock and money), if it was at one
    pub fn apply_at(&mut self, change: &Change) -> (Vec<String>, Option<Shop>) {
        let mut shop = change.shop.clone();
        let mut done = Vec::new();
        let most = self.hit_points;
        let constitution = modifier(self.scores[2]);

        if self.state.dead {
            if change.damage > 0 || change.healing > 0 || change.stabilised {
                done.push(format!("{} is dead: no damage or healing reaches them now", self.request.name));
            }
        } else {
            let concentrating = self.state.concentrating.clone();
            if change.damage > 0 {
                let mut damage = change.damage;
                let temporary = self.state.temporary_hit_points.min(damage);
                self.state.temporary_hit_points -= temporary;
                damage -= temporary;
                let before = self.hit_points_now();
                done.push(format!("took {} damage", change.damage));
                if before == 0 {
                    // Hurt while down: a failed death save, two from a critical hit
                    if damage > 0 {
                        done.push(self.fail_death_saves(if change.critical { 2 } else { 1 }, damage >= most));
                    }
                } else if damage > 0 {
                    let now = (before - damage).max(0);
                    self.state.hit_points = Some(now);
                    if now == 0 {
                        if damage - before >= most {
                            self.state.dead = true;
                            done.push(format!("{} is KILLED outright: the damage beyond 0 hit points is at least their most hit points", self.request.name));
                        } else {
                            self.state.death_saves = DeathSaves::default();
                            self.state.stable = false;
                            done.push(format!("{} drops to 0 hit points: UNCONSCIOUS and dying, making death saving throws", self.request.name));
                        }
                    }
                }
            }
            // Hurt while concentrating on a spell: a Constitution save to keep it
            if let (Some(spell), true) = (concentrating, change.damage > 0) {
                if self.hit_points_now() == 0 {
                    self.state.concentrating = None;
                    done.push(format!("concentration on {spell} ends: they are down"));
                } else {
                    let dc = (change.damage / 2).max(10);
                    let bonus = self.save_bonus(2).0;
                    let die = roll_die(20) as i32;
                    let total = die + bonus;
                    let save = format!("CON save d20: {die}, {bonus:+} = {total} against DC {dc}");
                    if total >= dc {
                        done.push(format!("concentration on {spell} kept ({save})"));
                    } else {
                        self.state.concentrating = None;
                        done.push(format!("concentration on {spell} LOST ({save})"));
                    }
                }
            }
            if change.healing > 0 {
                let was_down = self.hit_points_now() == 0;
                // Under a house rule of more hit points, healing is that many times as much
                let healing = change.healing * self.hit_point_multiplier.max(1);
                self.state.hit_points = Some((self.hit_points_now() + healing).min(most));
                if healing == change.healing {
                    done.push(format!("healed {healing}"));
                } else {
                    done.push(format!("healed {healing} ({} x{}, house rule)", change.healing, self.hit_point_multiplier));
                }
                if was_down {
                    self.state.death_saves = DeathSaves::default();
                    self.state.stable = false;
                    done.push(format!("{} is conscious again", self.request.name));
                }
            }
            if change.stabilised && self.is_dying() {
                self.state.stable = true;
                self.state.death_saves = DeathSaves::default();
                done.push(format!("{} is stabilised: unconscious, no longer dying", self.request.name));
            }
        }
        if let Some(temporary) = change.temporary_hit_points {
            // Temporary hit points do not add up: the higher is kept
            self.state.temporary_hit_points = self.state.temporary_hit_points.max(temporary.max(0));
        }
        match change.rest {
            Some(Rest::Short) => {
                if self.request.class.to_lowercase().contains("warlock") && self.state.spell_slots_spent.iter().any(|&spent| spent > 0) {
                    self.state.spell_slots_spent = [0; 9];
                    done.push("pact magic: spell slots back".to_string());
                }
                let die = hit_die(&self.request.class);
                let left = self.request.level.saturating_sub(self.state.hit_dice_spent);
                let spent = change.hit_dice_spent.min(left);
                if spent > 0 {
                    let rolls: Vec<u32> = (0..spent).map(|_| roll_die(die)).collect();
                    let healed: i32 = rolls.iter().map(|&roll| (roll as i32 + constitution).max(0)).sum::<i32>() * self.hit_point_multiplier.max(1);
                    self.state.hit_dice_spent += spent;
                    self.state.hit_points = Some((self.hit_points_now() + healed).min(most));
                    done.push(format!("short rest: spent {spent} hit dice (rolled {:?}), healed {healed}", rolls));
                } else {
                    done.push("short rest".to_string());
                }
                if let Some(back) = self.refill_resources(false) {
                    done.push(back);
                }
            }
            Some(Rest::Long) if self.state.dead => {}
            Some(Rest::Long) => {
                self.state.spell_slots_spent = [0; 9];
                self.state.death_saves = DeathSaves::default();
                self.state.stable = false;
                self.state.hit_points = None;
                self.state.temporary_hit_points = 0;
                self.state.hit_dice_spent = self.state.hit_dice_spent.saturating_sub((self.request.level / 2).max(1));
                done.push("long rest: hit points back to full".to_string());
                if self.state.exhaustion > 0 {
                    self.state.exhaustion -= 1;
                    done.push(format!("exhaustion down to {}", self.state.exhaustion));
                }
                self.state.conditions.retain(|condition| condition == "petrified");
                self.state.concentrating = None;
                if let Some(back) = self.refill_resources(true) {
                    done.push(back);
                }
            }
            None => {}
        }
        if change.ends_concentration {
            if let Some(spell) = self.state.concentrating.take() {
                done.push(format!("{spell} ends: no longer concentrating"));
            }
        }
        if let Some(level) = change.spell_slot {
            match self.spend_spell_slot(level) {
                Ok(spent) => done.push(spent),
                Err(why) => done.push(why),
            }
        }
        if change.experience > 0 {
            self.state.experience += change.experience;
            done.push(format!("gained {} XP", change.experience));
        }
        if change.coins.iter().any(|&amount| amount > 0) {
            self.gain_coins(change.coins.map(|amount| amount.max(0)));
        }
        let spent: u32 = change.coins.iter().zip(COINS).map(|(&amount, (_, worth))| (-amount).max(0) as u32 * worth).sum();
        if spent > 0 {
            if self.pay(spent) {
                done.push(format!("spent {}", price_text(spent)));
            } else {
                done.push(format!("could not pay {}: only has {}", price_text(spent), self.coins_text()));
            }
        }
        for deal in &change.bought {
            let price = match &shop {
                Some(shop) => shop.price_for(&deal.item).or(deal.price.map(|base| shop.buy_price(base))),
                None => rules_price(&deal.item).or(deal.price),
            };
            let Some(price) = price else {
                done.push(format!("no price for {}: not bought", deal.item));
                continue;
            };
            if let Some(shop) = &shop {
                if let Some(why) = shop.terms.refuses.as_ref().or(shop.terms.closed.as_ref()) {
                    done.push(format!("{} cannot buy {} there: {why}", self.request.name, deal.item.trim()));
                    continue;
                }
                if shop.stocked(&deal.item).is_some_and(|stocked| stocked.count == Some(0)) {
                    done.push(format!("{} is sold out until day {}", deal.item.trim(), shop.next_restock()));
                    continue;
                }
            }
            if self.pay(price) {
                let service = shop.as_ref().and_then(|shop| shop.stocked(&deal.item)).is_some_and(|stocked| stocked.service);
                if !service {
                    self.request.equipment.push(deal.item.trim().to_string());
                }
                done.push(format!("{} {} for {}", if service { "paid for" } else { "bought" }, deal.item.trim(), price_text(price)));
                if let Some(shop) = &mut shop {
                    if let Some(count) = shop.stocked_mut(&deal.item).and_then(|stocked| stocked.count.as_mut()) {
                        *count -= 1;
                    }
                    if let Some(purse) = &mut shop.purse {
                        *purse += price;
                    }
                }
            } else {
                done.push(format!("cannot afford {} ({}): has {}", deal.item.trim(), price_text(price), self.coins_text()));
            }
        }
        for deal in &change.sold {
            let stolen = change.stolen.iter().any(|stolen| {
                let (stolen, item) = (simple_name(stolen), simple_name(&deal.item));
                stolen == item || contains_words(&stolen, &item) || contains_words(&item, &stolen)
            });
            if let Some(shop) = &shop {
                if let Some(why) = shop.terms.refuses.as_ref().or(shop.terms.closed.as_ref()) {
                    done.push(format!("cannot sell {} there: {why}", deal.item.trim()));
                    continue;
                }
                if stolen && !shop.is_fence() {
                    done.push(format!("{} will not buy {}: it is stolen (only a fence will)", if shop.seller.is_empty() { &shop.name } else { &shop.seller }, deal.item.trim()));
                    continue;
                }
                let kind = crate::world::item_kind(&deal.item);
                if !crate::world::shop_buys(&shop.kind, kind) {
                    done.push(format!("{} does not buy {} ({}): it is a {}", shop.name, deal.item.trim(), kind, shop.kind));
                    continue;
                }
            }
            // Worn or damaged gear fetches less
            let condition = self.condition_of(&deal.item);
            // Gear sells for half its price (more or less as the shop stands with them), unless
            // the model says what it fetched
            let price = match &shop {
                Some(shop) => deal.price.or_else(|| shop.base_price(&deal.item).map(|base| shop.sell_price(base))),
                None => deal.price.or_else(|| rules_price(&deal.item).map(|price| price / 2)),
            };
            let Some(price) = price else {
                done.push(format!("no price for {}: not sold", deal.item.trim()));
                continue;
            };
            let price = if deal.price.is_none() && condition < 100 { (price * condition.max(10)) / 100 } else { price };
            if let Some(purse) = shop.as_ref().and_then(|shop| shop.purse) {
                if price > purse {
                    done.push(format!("the seller has only {} to pay for {} ({})", price_text(purse), deal.item.trim(), price_text(price)));
                    continue;
                }
            }
            if !self.lose_item(&deal.item) {
                done.push(format!("has no {} to sell", deal.item.trim()));
                continue;
            }
            if let Some(purse) = shop.as_mut().and_then(|shop| shop.purse.as_mut()) {
                *purse -= price;
            }
            self.gain_coins([price as i32 % 10, (price as i32 / 10) % 10, 0, price as i32 / 100, 0]);
            done.push(format!("sold {} for {}", deal.item.trim(), price_text(price)));
        }
        for (item, condition) in &change.damaged {
            let condition = (*condition).min(100);
            if condition == 100 {
                self.state.worn.remove(&simple_name(item));
            } else {
                self.state.worn.insert(simple_name(item), condition);
            }
            done.push(if condition == 0 { format!("{} is broken", item.trim()) } else { format!("{} is at {condition}%", item.trim()) });
        }
        if change.invest > 0 {
            match &mut shop {
                Some(shop) if self.pay(change.invest) => {
                    shop.invested += change.invest;
                    shop.purse_full = Some(shop.purse_full.unwrap_or(0) + change.invest);
                    shop.purse = Some(shop.purse.unwrap_or(0) + change.invest);
                    for stocked in &mut shop.stock {
                        if let Some(full) = &mut stocked.full {
                            *full += 1;
                        }
                    }
                    let liking = if change.invest >= 50000 { 2 } else { 1 };
                    shop.change_standing(0, liking);
                    done.push(format!("invested {} in {}: more money and stock for good, and liking {:+}", price_text(change.invest), shop.name, liking));
                }
                Some(_) => done.push(format!("cannot invest {}: has {}", price_text(change.invest), self.coins_text())),
                None => done.push("no shop to invest in".to_string()),
            }
        }
        for item in &change.repairs {
            let condition = self.condition_of(item);
            if condition >= 100 {
                done.push(format!("{} needs no repair", item.trim()));
                continue;
            }
            let Some(shop) = &shop else {
                done.push(format!("no one to repair {}", item.trim()));
                continue;
            };
            let base = shop.base_price(item).or_else(|| rules_price(item)).unwrap_or(1000);
            let cost = shop.buy_price((base * (100 - condition) / 200).max(10));
            let days = 1 + (100 - condition) / 25;
            if !self.request.equipment.iter().any(|kept| simple_name(kept).contains(&simple_name(item)) || simple_name(item).contains(&simple_name(kept))) {
                done.push(format!("has no {} to repair", item.trim()));
                continue;
            }
            if !self.pay(cost) {
                done.push(format!("cannot pay {} to repair {}: has {}", price_text(cost), item.trim(), self.coins_text()));
                continue;
            }
            self.lose_item(item);
            self.state.worn.remove(&simple_name(item));
            let back_on = change.today.max(1) + days;
            self.state.away.push(Away { item: item.trim().to_string(), at: shop.name.clone(), back_on });
            done.push(format!("left {} with {} to be repaired for {}: ready on day {back_on}", item.trim(), shop.name, price_text(cost)));
        }
        for item in &change.items_gained {
            if !item.trim().is_empty() {
                self.request.equipment.push(item.trim().to_string());
                done.push(format!("got {}", item.trim()));
            }
        }
        for item in &change.items_lost {
            if self.lose_item(item) {
                done.push(format!("lost {}", item.trim()));
            }
        }
        (done, shop)
    }

    /// The levels the character has the experience for but has not gone up to
    pub fn levels_due(&self) -> u32 {
        level_for_experience(self.state.experience).saturating_sub(self.request.level)
    }

    /// What the next level brings, for the model to tell the player and ask their choices
    pub fn next_level_brings(&self) -> String {
        let next = self.request.level + 1;
        let die = hit_die(&self.request.class);
        let times = self.hit_point_multiplier.max(1);
        let mut brings = vec![if times > 1 {
            format!(
                "hit points: roll a d{die} or take {} (plus Constitution modifier), times {times} under the house rule - {} to {} rolled, or {} for the average",
                die / 2 + 1,
                times,
                die as i32 * times,
                (die / 2 + 1) as i32 * times
            )
        } else {
            format!("hit points: roll a d{die} or take {} (plus Constitution modifier)", die / 2 + 1)
        }];
        if improves_abilities_at(&self.request.class, next) {
            brings.push("an ability score improvement: +2 to one ability or +1 to two (none above 20), or a feat".to_string());
        }
        if next == subclass_level(&self.request.class) {
            brings.push(format!("their {} subclass", self.request.class));
        }
        if [5, 9, 13, 17].contains(&next) {
            brings.push("proficiency bonus goes up by 1".to_string());
        }
        brings.push("the class's features for that level".to_string());
        format!("level {next} brings {}", brings.join("; "))
    }

    /// Go up a level, as the player chose. What was done.
    /// The hit die of the level just gained rolled again (when the game master allows it, once):
    /// what it gave is taken off, and the new roll's given instead
    pub fn reroll_level_hit_points(&mut self) -> Result<String, String> {
        let name = self.request.name.clone();
        let Some(last) = self.state.level_hit_points.clone().filter(|last| last.level == self.request.level) else {
            return Err(format!("{name} has no level-up hit die to roll again (only the last level's, right after it)"));
        };
        if last.rerolled {
            return Err(format!("{name}'s level {} hit die has been rolled again already ({})", last.level, last.how));
        }
        let die = hit_die(&self.request.class);
        let times = self.hit_point_multiplier.max(1);
        let roll = roll_die(die);
        let from_die = (roll as i32 + modifier(self.scores[2])).max(1) * times;
        let change = from_die - last.from_die;
        self.hit_points += change;
        if let Some(now) = self.state.hit_points {
            self.state.hit_points = Some((now + change).clamp(1, self.hit_points));
        }
        let how = format!("rolled {roll} on a d{die}, re-rolled");
        self.state.level_hit_points = Some(LevelHitPoints { level: last.level, from_die, how: how.clone(), rerolled: true });
        let house = if times > 1 { format!(", x{times} house rule") } else { String::new() };
        Ok(format!(
            "{name}'s level {} hit die rolled again: {roll} on a d{die} (was {}): {} hit points from it instead of {} - hit points {}{change} to {} ({how}{house})",
            last.level,
            last.how,
            from_die,
            last.from_die,
            if change >= 0 { "+" } else { "" },
            self.hit_points
        ))
    }

    pub fn level_up(&mut self, choices: &LevelUp) -> Result<String, String> {
        if self.request.level >= 20 {
            return Err(format!("{} is level 20 already", self.request.name));
        }
        let level = self.request.level + 1;
        let mut done = vec![format!("{} is level {level}", self.request.name)];
        let mut scores = self.scores;
        let old_constitution = modifier(scores[2]);

        if improves_abilities_at(&self.request.class, level) {
            if !choices.feat.trim().is_empty() {
                self.request.features.push(format!("Feat: {}", choices.feat.trim()));
                done.push(format!("feat: {}", choices.feat.trim()));
            } else {
                let mut total = 0;
                for (name, amount) in &choices.increases {
                    let Some(index) = ability(name) else { continue };
                    let amount = (*amount).min(2 - total.min(2));
                    if amount == 0 {
                        continue;
                    }
                    let before = scores[index];
                    scores[index] = (scores[index] + amount).min(20);
                    total += amount;
                    done.push(format!("{} {} to {}", ABILITIES[index], before, scores[index]));
                }
            }
        } else if !choices.increases.is_empty() {
            log::info!("No ability score improvement at level {level} for a {}: leaving the scores", self.request.class);
        }
        if !choices.subclass.trim().is_empty() {
            self.request.features.push(format!("Subclass: {}", choices.subclass.trim()));
            done.push(format!("subclass: {}", choices.subclass.trim()));
        }
        for feature in &choices.features {
            if !feature.trim().is_empty() {
                self.request.features.push(feature.trim().to_string());
                // The Defense fighting style: +1 AC while wearing armour
                let named = feature.to_lowercase();
                if named.contains("fighting style") && (named.contains("defense") || named.contains("defence")) && self.wears_armour() {
                    self.armor_class += 1;
                    self.request.armor_class = Some(self.armor_class);
                    done.push(format!("AC +1 to {} (Defense fighting style)", self.armor_class));
                }
            }
        }

        // Hit points: the die (or its average) and Constitution, and if Constitution went up,
        // a point more for every level before
        let die = hit_die(&self.request.class);
        let constitution = modifier(scores[2]);
        let (rolled, how) = if choices.average_hit_points { (die / 2 + 1, "average".to_string()) } else {
            let roll = roll_die(die);
            (roll, format!("rolled {roll} on a d{die}"))
        };
        // Under a house rule of more hit points, that many times as many
        let from_die = (rolled as i32 + constitution).max(1) * self.hit_point_multiplier.max(1);
        let gained = from_die + (constitution - old_constitution) * self.request.level as i32 * self.hit_point_multiplier.max(1);
        let was_full = self.state.hit_points.is_none();
        let hit_points = self.hit_points + gained;
        let times = if self.hit_point_multiplier > 1 { format!(", x{} house rule", self.hit_point_multiplier) } else { String::new() };
        done.push(format!("hit points +{gained} to {hit_points} ({how}{times})"));

        let request = CharacterRequest {
            level,
            ability_order: ABILITIES.iter().map(|ability| ability.to_string()).collect(),
            bonuses: Vec::new(),
            scores: Some(scores),
            ..self.request.clone()
        };
        let mut next = Character::from_scores(request, &scores);
        next.rolled = self.rolled.clone();
        next.hit_points = hit_points;
        next.hit_point_multiplier = self.hit_point_multiplier;
        next.state = self.state.clone();
        next.state.level_hit_points = Some(LevelHitPoints { level, from_die, how: how.clone(), rerolled: false });
        if !was_full {
            next.state.hit_points = Some(self.hit_points_now() + gained);
        }
        if next.proficiency != self.proficiency {
            done.push(format!("proficiency bonus {}", crate::tabletop::signed(next.proficiency)));
        }
        *self = next;
        Ok(done.join("; "))
    }

    /// The condition of a piece of gear, in percent
    pub fn condition_of(&self, item: &str) -> u32 {
        let wanted = simple_name(item);
        self.state
            .worn
            .iter()
            .find(|(name, _)| **name == wanted || contains_words(name, &wanted) || contains_words(&wanted, name))
            .map(|(_, condition)| *condition)
            .unwrap_or(100)
    }

    /// Gear back from where it was left, its day come. What came back.
    pub fn take_back_gear(&mut self, today: u32) -> Vec<String> {
        let (back, still): (Vec<Away>, Vec<Away>) = std::mem::take(&mut self.state.away).into_iter().partition(|away| today >= away.back_on);
        self.state.away = still;
        back.into_iter()
            .map(|away| {
                self.request.equipment.push(away.item.clone());
                format!("{} back from {}", away.item, away.at)
            })
            .collect()
    }

    /// How they are doing now, for the model: hit points, experience, money
    pub fn play_summary(&self) -> String {
        let mut text = format!("HP now {}/{}", self.hit_points_now(), self.hit_points);
        if let Some(condition) = self.condition_text() {
            text.push_str(&format!(" - {condition}"));
        }
        if self.state.temporary_hit_points > 0 {
            text.push_str(&format!(" (+{} temporary)", self.state.temporary_hit_points));
        }
        if self.state.hit_dice_spent > 0 {
            text.push_str(&format!(", {} of {} hit dice spent", self.state.hit_dice_spent, self.request.level));
        }
        if let Some(slots) = self.spell_slots_text() {
            text.push_str(&format!(", spell slots {slots}"));
        } else if self.class_table().is_some_and(|class| !class.spellcasting.is_empty()) {
            text.push_str(", no spell slots yet at this level");
        }
        if let Some((have, early)) = self.features_by_the_rules() {
            text.push_str(&format!(", class features by the rules at level {}: {}", self.request.level, have.join(", ")));
            if !early.is_empty() {
                let early: Vec<String> = early.iter().map(|(feature, at)| format!("{feature} (level {at})")).collect();
                text.push_str(&format!(" - NOT THEIRS YET, though on their sheet: {}", early.join(", ")));
            }
        }
        if let Some(spell) = &self.state.concentrating {
            text.push_str(&format!(", CONCENTRATING on {spell}"));
        }
        if let Some(resources) = self.resources_text() {
            text.push_str(&format!(", limited features left: {resources}"));
        }
        text.push_str(&format!(", XP {}", self.state.experience));
        if self.levels_due() > 0 {
            text.push_str(&format!(" - READY TO LEVEL UP ({})", self.next_level_brings()));
        }
        text.push_str(&format!(", money: {}", self.coins_text()));
        if !self.state.worn.is_empty() {
            let worn: Vec<String> = self.state.worn.iter().map(|(item, condition)| if *condition == 0 { format!("{item} broken") } else { format!("{item} {condition}%") }).collect();
            text.push_str(&format!(", worn gear: {}", worn.join(", ")));
        }
        for away in &self.state.away {
            text.push_str(&format!(", {} at {} until day {}", away.item, away.at, away.back_on));
        }
        text
    }
}

/// A class feature with limited uses, back on a rest
#[derive(Debug, Clone, PartialEq)]
pub struct Resource {
    pub name: &'static str,
    /// How many uses (or points, or hit points) a full one has
    pub most: u32,
    /// Back on a short rest too (else only on a long one)
    pub short_rest: bool,
    /// What is counted: "uses", "points", "hit points"
    pub unit: &'static str,
}

impl Character {
    /// Their class's features with limited uses, at their level, as the rules have them
    pub fn resources(&self) -> Vec<Resource> {
        let class = self.request.class.to_lowercase();
        let level = self.request.level.max(1);
        let charisma = modifier(self.scores[5]).max(1) as u32;
        let resource = |name, most, short_rest, unit| Resource { name, most, short_rest, unit };
        let mut all = Vec::new();
        if class.contains("paladin") {
            all.push(resource("Lay on Hands", 5 * level, false, "hit points"));
            all.push(resource("Divine Sense", 1 + modifier(self.scores[5]).max(0) as u32, false, "uses"));
            if level >= 3 {
                all.push(resource("Channel Divinity", 1, true, "uses"));
            }
        }
        if class.contains("fighter") {
            all.push(resource("Second Wind", 1, true, "uses"));
            if level >= 2 {
                all.push(resource("Action Surge", if level >= 17 { 2 } else { 1 }, true, "uses"));
            }
            if level >= 9 {
                all.push(resource("Indomitable", if level >= 17 { 3 } else if level >= 13 { 2 } else { 1 }, false, "uses"));
            }
        }
        if class.contains("barbarian") {
            let rages = match level { 1..=2 => 2, 3..=5 => 3, 6..=11 => 4, 12..=16 => 5, 17..=19 => 6, _ => 99 };
            all.push(resource("Rage", rages, false, "uses"));
        }
        if class.contains("monk") && level >= 2 {
            all.push(resource("Ki", level, true, "points"));
        }
        if class.contains("sorcerer") && level >= 2 {
            all.push(resource("Sorcery Points", level, false, "points"));
        }
        if class.contains("bard") {
            all.push(resource("Bardic Inspiration", charisma, level >= 5, "uses"));
        }
        if class.contains("druid") && level >= 2 {
            all.push(resource("Wild Shape", 2, true, "uses"));
        }
        if class.contains("cleric") && level >= 2 {
            all.push(resource("Channel Divinity", if level >= 18 { 3 } else if level >= 6 { 2 } else { 1 }, true, "uses"));
        }
        if class.contains("wizard") {
            all.push(resource("Arcane Recovery", 1, false, "uses"));
        }
        all
    }

    /// How much of a feature is left, and the feature
    pub fn resource_left(&self, name: &str) -> Option<(Resource, u32)> {
        let wanted = name.trim().to_lowercase();
        let found = self.resources().into_iter().find(|resource| {
            let known = resource.name.to_lowercase();
            !wanted.is_empty() && (wanted.contains(&known) || known.contains(&wanted) || (known == "lay on hands" && wanted.contains("healing hands")))
        })?;
        let used = self.state.used.get(found.name).copied().unwrap_or(0);
        let left = found.most.saturating_sub(used);
        Some((found, left))
    }

    /// Use a feature: `amount` of it (a pool's hit points or points; else one use). What is
    /// left, or why it cannot be used.
    pub fn use_resource(&mut self, name: &str, amount: u32) -> Result<(String, u32), String> {
        let Some((resource, left)) = self.resource_left(name) else {
            let theirs: Vec<&str> = self.resources().iter().map(|resource| resource.name).collect();
            return Err(format!("{} has no {name} by the rules at level {} ({})", self.request.name, self.request.level, if theirs.is_empty() { "no limited features".to_string() } else { format!("theirs: {}", theirs.join(", ")) }));
        };
        let amount = if resource.unit == "uses" { 1 } else { amount.max(1) };
        if left == 0 {
            return Err(format!("{} has no {} left until a {} rest", self.request.name, resource.name, if resource.short_rest { "short or long" } else { "long" }));
        }
        let amount = amount.min(left);
        *self.state.used.entry(resource.name.to_string()).or_insert(0) += amount;
        let spent = if resource.unit == "uses" { "used".to_string() } else { format!("{amount} {} spent", resource.unit) };
        Ok((format!("{}: {spent}, {}/{} left", resource.name, left - amount, resource.most), amount))
    }

    /// Features back on a rest: those back on a short one, or all on a long one
    fn refill_resources(&mut self, long: bool) -> Option<String> {
        let back: Vec<&'static str> = self.resources().into_iter().filter(|resource| (long || resource.short_rest) && self.state.used.get(resource.name).is_some_and(|&used| used > 0)).map(|resource| resource.name).collect();
        for name in &back {
            self.state.used.remove(*name);
        }
        (!back.is_empty()).then(|| format!("back: {}", back.join(", ")))
    }

    /// Their limited features, as they are now
    pub fn resources_text(&self) -> Option<String> {
        let all: Vec<String> = self
            .resources()
            .iter()
            .map(|resource| {
                let left = resource.most.saturating_sub(self.state.used.get(resource.name).copied().unwrap_or(0));
                let unit = if resource.unit == "uses" { String::new() } else { format!(" {}", resource.unit) };
                format!("{} {left}/{}{unit} ({} rest)", resource.name, resource.most, if resource.short_rest { "short" } else { "long" })
            })
            .collect();
        (!all.is_empty()).then(|| all.join(", "))
    }

    /// A barbarian's Rage damage bonus at their level, while raging
    pub fn rage_damage(&self) -> i32 {
        if !self.request.class.to_lowercase().contains("barbarian") || !self.state.conditions.iter().any(|condition| condition == "raging") {
            return 0;
        }
        match self.request.level {
            1..=8 => 2,
            9..=15 => 3,
            _ => 4,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabletop::Weapon;

    fn paladin() -> Character {
        Character::roll(CharacterRequest {
            name: "Zextres".into(),
            race: "Human".into(),
            class: "Paladin".into(),
            level: 3,
            scores: Some([16, 10, 13, 10, 8, 15]),
            weapons: vec![Weapon { name: "Longsword".into(), ability: "STR".into(), damage: "1d8 slashing".into() }],
            equipment: vec!["Chain mail".into(), "Shield".into(), "Longsword".into(), "Rope".into()],
            gold: Some(20),
            armor_class: Some(18),
            ..Default::default()
        })
    }

    #[test]
    fn damage_takes_temporary_hit_points_first_and_rests_heal() {
        let mut zextres = paladin();
        let most = zextres.hit_points;
        zextres.apply(&Change { temporary_hit_points: Some(5), ..Default::default() });
        zextres.apply(&Change { damage: 8, ..Default::default() });
        assert_eq!(zextres.state.temporary_hit_points, 0);
        assert_eq!(zextres.hit_points_now(), most - 3);
        zextres.apply(&Change { damage: most, ..Default::default() });
        assert_eq!(zextres.hit_points_now(), 0, "not below nothing");
        assert!(zextres.is_dying(), "down, not killed: the damage beyond 0 is less than their most");
        zextres.apply(&Change { healing: 4, ..Default::default() });
        assert_eq!(zextres.hit_points_now(), 4);
        zextres.apply(&Change { rest: Some(Rest::Short), hit_dice_spent: 2, ..Default::default() });
        assert!(zextres.hit_points_now() >= 4 && zextres.state.hit_dice_spent == 2);
        zextres.apply(&Change { rest: Some(Rest::Long), ..Default::default() });
        assert_eq!(zextres.hit_points_now(), most);
        assert_eq!(zextres.state.hit_dice_spent, 1, "half their hit dice back");
    }

    #[test]
    fn buying_pays_the_rules_price_with_change() {
        let mut zextres = paladin();
        let done = zextres.apply(&Change { bought: vec![Deal { item: "Potion of healing".into(), price: Some(10) }], ..Default::default() });
        assert!(done[0].contains("cannot afford"), "50 gp by the rules, not the 10 said: {done:?}");
        let done = zextres.apply(&Change { bought: vec![Deal { item: "Torch".into(), price: None }, Deal { item: "Hempen rope (50 ft)".into(), price: None }], ..Default::default() });
        assert_eq!(done, vec!["bought Torch for 1 cp", "bought Hempen rope (50 ft) for 1 gp"]);
        assert_eq!(zextres.coins(), [9, 9, 0, 18, 0], "20 gp less 1 gp 1 cp, the change in silver and copper");
        assert!(zextres.request.equipment.contains(&"Torch".to_string()));

        // Selling: half the rules price
        let done = zextres.apply(&Change { sold: vec![Deal { item: "shield".into(), price: None }], ..Default::default() });
        assert_eq!(done, vec!["sold shield for 5 gp"]);
        assert!(!zextres.request.equipment.iter().any(|item| item == "Shield"));
        assert_eq!(zextres.coins()[3], 23);
        // Spending coins
        zextres.apply(&Change { coins: [0, -5, 0, -1, 0], ..Default::default() });
        assert_eq!(zextres.coins_text(), "22 gp, 4 sp, 9 cp");
    }

    #[test]
    fn prices_are_read_and_found() {
        assert_eq!(parse_price("15 gp"), Some(1500));
        assert_eq!(parse_price("5sp"), Some(50));
        assert_eq!(parse_price("2 gp 5 sp"), Some(250));
        assert_eq!(parse_price("3"), Some(300));
        assert_eq!(parse_price("free"), None);
        assert_eq!(rules_price("Studded leather armour"), Some(4500));
        assert_eq!(rules_price("Leather Armour"), Some(1000));
        assert_eq!(rules_price("Scale mail"), Some(5000), "not ale");
        assert_eq!(rules_price("Dragon's egg"), None);
        assert_eq!(rules_price("Longsword +1"), None, "a magic sword is not a longsword's price");
        assert_eq!(rules_price("Elven chain"), None);
        assert_eq!(price_text(250), "2 gp 5 sp");
        // Quantities
        assert_eq!(rules_price("Rations (10 days)"), Some(500));
        assert_eq!(rules_price("Dagger x2"), Some(400));
        assert_eq!(rules_price("5 javelins"), Some(250));
        assert_eq!(rules_price("Arrows (20)"), Some(100));
        assert_eq!(rules_price("40 arrows"), Some(200));
        assert_eq!(rules_price("Arrows"), Some(100), "a quiver's worth, 20");
        assert_eq!(rules_price("Hempen rope (50 ft)"), Some(100), "feet are not a number of ropes");
        assert_eq!(rules_price("Torches (5)"), Some(5));
    }

    #[test]
    fn a_shop_keeps_its_stock_once_seen() {
        let longsword = StockItem { item: "Longsword".into(), base: 1500, note: String::new(), sale: 0, count: None, full: None, service: false };
        let rope = StockItem { item: "Hempen rope (50 ft)".into(), base: 100, note: String::new(), sale: 0, count: None, full: None, service: false };
        let mut smithy = Shop { name: "Brenna's Forge".into(), ..Default::default() };
        assert!(smithy.stock_first_time(&[longsword.clone()]));
        assert!(!smithy.stock_first_time(&[rope.clone()]), "made up again on the next visit");
        assert_eq!(smithy.stock, vec![longsword]);
    }

    #[test]
    fn a_shop_is_known_again_by_its_seller() {
        let shops = vec![
            Shop { name: "Brenna's Forge".into(), seller: "Brenna Ironhand, a dwarf smith with soot-stained arms".into(), ..Default::default() },
            Shop { name: "The Gilded Goose".into(), seller: "Old Marta".into(), ..Default::default() },
        ];
        assert_eq!(known_shop(&shops, "Brenna's Forge", ""), Some(0));
        assert_eq!(known_shop(&shops, "The Blacksmith's", "Brenna Ironhand"), Some(0));
        assert_eq!(known_shop(&shops, "Brenna's smithy", "Brenna"), Some(0));
        assert_eq!(known_shop(&shops, "Goose Inn", "Marta, the innkeeper"), Some(1));
        assert_eq!(known_shop(&shops, "The Rusty Nail", "Tom Cobb, a carpenter"), None);
        assert_eq!(known_shop(&shops, "The Rusty Nail", ""), None);
    }

    #[test]
    fn damage_tests_concentration_and_going_down_ends_it() {
        let mut caster = paladin();
        caster.state.concentrating = Some("Bless".into());
        let done = caster.apply(&Change { damage: 1, ..Default::default() });
        assert!(done.iter().any(|line| line.contains("concentration on Bless") && line.contains("DC 10")), "{done:?}");
        caster.state.concentrating = Some("Bless".into());
        let done = caster.apply(&Change { ends_concentration: true, ..Default::default() });
        assert!(caster.state.concentrating.is_none() && done.iter().any(|line| line.contains("Bless ends")));
        caster.state.concentrating = Some("Bless".into());
        let most = caster.hit_points;
        let done = caster.apply(&Change { damage: most, ..Default::default() });
        assert!(caster.state.concentrating.is_none() && done.iter().any(|line| line.contains("they are down")), "{done:?}");
    }

    #[test]
    fn class_features_are_used_up_and_come_back_on_rests() {
        let mut zextres = paladin();
        zextres.request.level = 1;
        let (said, spent) = zextres.use_resource("Lay on Hands", 3).unwrap();
        assert_eq!((said.as_str(), spent), ("Lay on Hands: 3 hit points spent, 2/5 left", 3));
        assert_eq!(zextres.use_resource("healing hands", 9).unwrap().1, 2, "only what is left");
        assert!(zextres.use_resource("lay on hands", 1).unwrap_err().contains("long rest"));
        assert!(zextres.use_resource("Action Surge", 1).unwrap_err().contains("no Action Surge"));
        assert!(zextres.use_resource("Channel Divinity", 1).is_err(), "a paladin's comes at level 3");
        zextres.use_resource("Divine Sense", 1).unwrap();
        zextres.apply(&Change { rest: Some(Rest::Short), ..Default::default() });
        assert!(zextres.resource_left("Lay on Hands").unwrap().1 == 0, "not on a short rest");
        let done = zextres.apply(&Change { rest: Some(Rest::Long), ..Default::default() });
        assert!(done.iter().any(|line| line.contains("Lay on Hands")), "{done:?}");
        assert_eq!(zextres.resource_left("Lay on Hands").unwrap().1, 5);
        assert!(zextres.play_summary().contains("Lay on Hands 5/5 hit points (long rest)"));

        let mut fighter = Character::roll(CharacterRequest { name: "Brakka".into(), class: "Fighter".into(), level: 2, scores: Some([16, 12, 14, 10, 10, 8]), ..Default::default() });
        fighter.use_resource("Second Wind", 1).unwrap();
        fighter.use_resource("Action Surge", 1).unwrap();
        let done = fighter.apply(&Change { rest: Some(Rest::Short), ..Default::default() });
        assert!(done.iter().any(|line| line.contains("Second Wind") && line.contains("Action Surge")), "{done:?}");
    }

    #[test]
    fn the_defense_fighting_style_adds_to_armour_class() {
        let mut zextres = paladin();
        zextres.request.equipment = vec!["Scale mail".into(), "Shield".into()];
        zextres.armor_class = 16;
        zextres.request.armor_class = Some(16);
        zextres.request.level = 1;
        let done = zextres.level_up(&LevelUp { features: vec!["Fighting Style: Defense".into()], average_hit_points: true, ..Default::default() }).unwrap();
        assert_eq!(zextres.armor_class, 17, "{done}");
        let mut unarmoured = paladin();
        unarmoured.request.equipment = vec!["Shield".into()];
        unarmoured.armor_class = 12;
        unarmoured.request.armor_class = Some(12);
        unarmoured.level_up(&LevelUp { features: vec!["Fighting Style: Defense".into()], average_hit_points: true, ..Default::default() }).unwrap();
        assert_eq!(unarmoured.armor_class, 12, "only in armour");
    }

    #[test]
    fn a_shut_shop_turns_the_party_away() {
        let mut smithy = Shop { name: "Brenna's Forge".into(), seller: "Brenna Ironhand".into(), stock: vec![StockItem { item: "Longsword".into(), base: 1500, note: String::new(), sale: 0, count: None, full: None, service: false }], ..Default::default() };
        assert_eq!(smithy.turned_away(), None, "open as usual");
        smithy.terms.closed = Some("shut for New Year's Feast".into());
        let said = smithy.turned_away().unwrap();
        assert!(said.starts_with("Brenna's Forge is shut for New Year's Feast.") && !said.contains("Longsword"), "{said}");
        smithy.terms.closed = None;
        smithy.terms.refuses = Some("Brenna Ironhand is hostile and will not trade".into());
        assert_eq!(smithy.turned_away().unwrap(), "Brenna's Forge won't let you in to trade: Brenna Ironhand is hostile and will not trade.");
    }

    #[test]
    fn a_shop_prices_by_how_it_stands_with_the_party() {
        let mut smithy = Shop { name: "The Iron Anvil".into(), seller: "Brenna".into(), stock: vec![StockItem { item: "Longsword".into(), base: 1500, note: String::new(), sale: 0, count: None, full: None, service: false }, StockItem { item: "Dwarven axe".into(), base: 4000, note: String::new(), sale: 0, count: None, full: None, service: false }], ..Default::default() };
        assert_eq!((smithy.buy_price(1500), smithy.sell_price(1500), smithy.price_change_text()), (1500, 750, "usual prices".to_string()));
        smithy.change_standing(1, 1);
        assert_eq!((smithy.buy_price(1500), smithy.sell_price(1500), smithy.price_change_text().as_str(), smithy.mood()), (1350, 825, "10% off", "friendly"));
        smithy.change_standing(-9, -3);
        assert_eq!((smithy.reputation, smithy.liking), (-5, -2), "kept within -5 to +5");
        assert_eq!((smithy.buy_price(1500), smithy.price_change_text().as_str(), smithy.mood()), (2025, "35% dearer", "hostile"));
        smithy.change_standing(20, 20);
        assert_eq!(smithy.buy_price(1500), 750, "never below half");

        // Buying there: the shop's own stock price for what the rules do not price, as it stands
        let mut zextres = paladin();
        zextres.apply(&Change { coins: [0, 0, 0, 30, 0], ..Default::default() });
        smithy.reputation = 0;
        smithy.liking = 2;
        let done = zextres.apply(&Change { bought: vec![Deal { item: "Dwarven axe".into(), price: Some(100) }], shop: Some(smithy.clone()), ..Default::default() });
        assert_eq!(done, vec!["bought Dwarven axe for 36 gp"], "40 gp less 10%");
        let done = zextres.apply(&Change { sold: vec![Deal { item: "Rope".into(), price: None }], shop: Some(smithy.clone()), ..Default::default() });
        assert_eq!(done, vec!["sold Rope for 5 sp 5 cp"], "half of 1 gp, 10% more");
        // On sale: a quarter off, after the shop's own 10%
        smithy.stocked_mut("longsword").unwrap().sale = 25;
        assert_eq!(smithy.price_for("Longsword"), Some(1013), "15 gp, less 10%, less 25%");
        assert!(smithy.for_prompt().contains("Longsword 10 gp 1 sp 3 cp, on sale 25% off"), "{}", smithy.for_prompt());
        let mut shops = vec![smithy];
        assert!(find_shop(&mut shops, "brenna").is_some() && find_shop(&mut shops, "iron anvil").is_some() && find_shop(&mut shops, "Bakery").is_none());
    }

    #[test]
    fn shops_restock_as_the_days_pass_and_run_out_between() {
        let mut clock = GameClock::default();
        clock.advance(20);
        assert_eq!(clock.text(), "day 2, 04:00 (night)");
        let mut stall = Shop {
            name: "Market stall".into(),
            restock_days: 3,
            stock: vec![StockItem { item: "Potion of healing".into(), base: 5000, count: Some(1), full: Some(1), ..Default::default() }],
            purse: Some(1000),
            purse_full: Some(1000),
            ..Default::default()
        };
        assert!(!stall.restock_if_due(2), "met today");
        assert_eq!(stall.next_restock(), 5);

        let mut zextres = paladin();
        zextres.apply(&Change { coins: [0, 0, 0, 100, 0], ..Default::default() });
        let potion = |stall: &Shop| Change { bought: vec![Deal { item: "Potion of healing".into(), price: None }], shop: Some(stall.clone()), ..Default::default() };
        let (done, after) = zextres.apply_at(&potion(&stall));
        assert_eq!(done, vec!["bought Potion of healing for 50 gp"]);
        stall = after.unwrap();
        assert_eq!((stall.stock[0].count, stall.purse), (Some(0), Some(6000)), "one fewer; the seller has the money");
        let (done, _) = zextres.apply_at(&potion(&stall));
        assert_eq!(done, vec!["Potion of healing is sold out until day 5"]);

        // The seller cannot pay more than they have
        stall.purse = Some(200);
        let (done, _) = zextres.apply_at(&Change { sold: vec![Deal { item: "Chain mail".into(), price: None }], shop: Some(stall.clone()), ..Default::default() });
        assert!(done[0].starts_with("the seller has only 2 gp"), "{done:?}");

        assert!(!stall.restock_if_due(4));
        assert!(stall.restock_if_due(9), "two deliveries since");
        assert_eq!((stall.stock[0].count, stall.purse, stall.restocked_on, stall.next_restock()), (Some(1), Some(1000), 8, 11));
        assert!(stall.for_prompt().contains("restocks every 3 days, next on day 11"), "{}", stall.for_prompt());
    }

    #[test]
    fn going_up_a_level() {
        let mut zextres = paladin();
        zextres.apply(&Change { experience: 2700, ..Default::default() });
        assert_eq!(zextres.levels_due(), 1);
        assert!(zextres.play_summary().contains("READY TO LEVEL UP"));
        assert!(zextres.next_level_brings().contains("ability score improvement"), "level 4");
        let before = zextres.hit_points;
        let done = zextres.level_up(&LevelUp { increases: vec![("STR".into(), 1), ("CON".into(), 1)], average_hit_points: true, ..Default::default() }).unwrap();
        assert_eq!(zextres.request.level, 4);
        assert_eq!(zextres.scores[0], 17);
        assert_eq!(zextres.scores[2], 14);
        // 6 for the d10's average, +2 for Constitution 14, and +1 for each of the 3 levels
        // before, as Constitution went from +1 to +2
        assert_eq!(zextres.hit_points, before + 8 + 3, "{done}");
        assert_eq!(zextres.levels_due(), 0);
        assert_eq!(zextres.state.experience, 2700);

        // No improvement at level 5: the scores stay; the proficiency bonus goes up
        let done = zextres.level_up(&LevelUp { increases: vec![("STR".into(), 2)], features: vec!["Extra Attack".into()], ..Default::default() }).unwrap();
        assert_eq!(zextres.scores[0], 17);
        assert_eq!(zextres.proficiency, 3);
        assert!(done.contains("proficiency bonus +3") && zextres.request.features.contains(&"Extra Attack".to_string()), "{done}");
    }

    #[test]
    fn an_increase_is_two_at_most_and_never_above_twenty() {
        let mut zextres = paladin();
        zextres.request.level = 3;
        zextres.level_up(&LevelUp { increases: vec![("STR".into(), 2), ("CHA".into(), 2)], average_hit_points: true, ..Default::default() }).unwrap();
        assert_eq!((zextres.scores[0], zextres.scores[5]), (18, 15));
    }
}

/// A campaign's house rules, changing the rules' numbers
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HouseRules {
    /// The characters have this many times the rules' hit points (1: as the rules have it).
    /// Damage, healing and the monsters' hit points stay as the rules have them.
    #[serde(default = "one_times")]
    pub hit_point_multiplier: i32,
}

fn one_times() -> i32 {
    1
}

impl Default for HouseRules {
    fn default() -> Self {
        HouseRules { hit_point_multiplier: 1 }
    }
}

impl HouseRules {
    /// For the game master, or nothing when the rules are as written
    pub fn for_prompt(&self) -> String {
        if self.hit_point_multiplier <= 1 {
            return String::new();
        }
        format!(
            "The characters have {0}x the rules' hit points (already on their sheet and in CHARACTERS), and all their healing is {0}x as much too: potions, spells, Lay on Hands, hit dice. Give update_character the healing as the rules have it (as rolled): it is multiplied for you. Damage and the monsters' hit points are as the rules have them: roll damage as usual, and keep monsters at their MONSTERS hit points.",
            self.hit_point_multiplier
        )
    }
}

#[cfg(test)]
mod death_save_tests {
    use super::*;
    use crate::tabletop::CharacterRequest;

    fn zextres() -> Character {
        Character::roll(CharacterRequest { name: "Zextres".into(), class: "Paladin".into(), scores: Some([16, 10, 11, 10, 8, 13]), ..Default::default() })
    }

    #[test]
    fn dropping_to_0_is_unconscious_and_dying() {
        let mut zextres = zextres();
        let done = zextres.apply(&Change { damage: zextres.hit_points, ..Default::default() });
        assert!(zextres.is_dying(), "{done:?}");
        assert!(zextres.play_summary().contains("UNCONSCIOUS and DYING"));
        assert!(done.iter().any(|line| line.contains("UNCONSCIOUS")));
    }

    #[test]
    fn three_successes_stabilise_and_three_failures_kill() {
        let mut zextres = zextres();
        zextres.apply(&Change { damage: zextres.hit_points, ..Default::default() });
        zextres.death_save(12);
        zextres.death_save(3);
        zextres.death_save(15);
        assert!(zextres.death_save(10).contains("STABLE"));
        assert!(zextres.state.stable && !zextres.is_dying());

        let mut zextres = self::zextres();
        zextres.apply(&Change { damage: zextres.hit_points, ..Default::default() });
        zextres.death_save(1);
        assert!(zextres.death_save(5).contains("DEAD"));
        assert!(zextres.state.dead);
        assert!(zextres.apply(&Change { healing: 5, ..Default::default() })[0].contains("dead"));
    }

    #[test]
    fn a_natural_20_wakes_and_healing_wakes() {
        let mut zextres = zextres();
        zextres.apply(&Change { damage: zextres.hit_points, ..Default::default() });
        zextres.death_save(20);
        assert_eq!(zextres.hit_points_now(), 1);
        zextres.apply(&Change { damage: 5, ..Default::default() });
        zextres.apply(&Change { healing: 3, ..Default::default() });
        assert_eq!(zextres.hit_points_now(), 3);
        assert_eq!(zextres.state.death_saves, DeathSaves::default());
    }

    #[test]
    fn hurt_while_down_fails_saves_and_massive_damage_kills() {
        let mut zextres = zextres();
        let most = zextres.hit_points;
        zextres.apply(&Change { damage: most, ..Default::default() });
        zextres.apply(&Change { damage: 2, critical: true, ..Default::default() });
        assert_eq!(zextres.state.death_saves.failures, 2);
        zextres.apply(&Change { damage: 1, ..Default::default() });
        assert!(zextres.state.dead);

        let mut zextres = self::zextres();
        zextres.apply(&Change { damage: most * 2, ..Default::default() });
        assert!(zextres.state.dead, "killed outright");
    }
}

#[cfg(test)]
mod spell_slot_tests {
    use super::*;
    use crate::tabletop::CharacterRequest;

    #[test]
    fn spell_slots_come_with_the_level_and_come_back_on_a_rest() {
        let mut paladin = Character::roll(CharacterRequest { name: "Zextres".into(), class: "Paladin".into(), scores: Some([16, 10, 11, 10, 8, 13]), features: vec!["Divine Smite".into(), "Lay on Hands".into()], ..Default::default() });
        assert!(paladin.spend_spell_slot(1).is_err(), "no slots at level 1");
        let (have, early) = paladin.features_by_the_rules().unwrap();
        assert!(have.contains(&"Lay on Hands".to_string()));
        assert_eq!(early, vec![("Divine Smite".to_string(), 2)]);
        assert!(paladin.play_summary().contains("NOT THEIRS YET"));

        paladin.request.level = 2;
        assert!(paladin.spend_spell_slot(1).is_ok());
        assert!(paladin.spend_spell_slot(1).is_ok());
        assert!(paladin.spend_spell_slot(1).unwrap_err().contains("left"));
        paladin.apply(&Change { rest: Some(Rest::Short), ..Default::default() });
        assert_eq!(paladin.spell_slots_left(1), 0, "a paladin's slots come back on a long rest only");
        paladin.apply(&Change { rest: Some(Rest::Long), ..Default::default() });
        assert_eq!(paladin.spell_slots_left(1), 2);
        assert_eq!(paladin.spellcasting(), Some((1, 2)));
    }
}

#[cfg(test)]
mod house_rule_healing_tests {
    use super::*;
    use crate::tabletop::CharacterRequest;

    #[test]
    fn healing_is_multiplied_with_the_hit_points() {
        let mut zextres = Character::roll(CharacterRequest { name: "Zextres".into(), class: "Paladin".into(), scores: Some([16, 10, 11, 10, 8, 13]), ..Default::default() });
        zextres.with_hit_point_multiplier(10);
        zextres.apply(&Change { damage: 40, ..Default::default() });
        assert_eq!(zextres.hit_points_now(), 60);
        let done = zextres.apply(&Change { healing: 7, ..Default::default() });
        assert_eq!(zextres.hit_points_now(), 100, "70 healed, up to the most: {done:?}");
        zextres.apply(&Change { damage: 30, ..Default::default() });
        let done = zextres.apply(&Change { healing: 2, ..Default::default() });
        assert_eq!(zextres.hit_points_now(), 90);
        assert!(done.iter().any(|line| line.contains("2 x10")), "{done:?}");
    }

    #[test]
    fn a_level_up_story_drops_the_guessed_roll() {
        let text = "The d10 clatters across the table and stops on a 7. With your Constitution modifier of +0, that's 7 hit points added to your maximum - you're now at 107 HP. Your Fighting Style is Defence: while wearing armour, your AC rises by 1 (to 17).";
        assert_eq!(without_hit_point_guesses(text), "Your Fighting Style is Defence: while wearing armour, your AC rises by 1 (to 17).");
        assert_eq!(without_hit_point_guesses("You feel stronger. Divine Smite is yours!"), "You feel stronger. Divine Smite is yours!");
    }

    #[test]
    fn level_up_hit_points_say_the_house_rule() {
        let mut zextres = Character::roll(CharacterRequest { name: "Zextres".into(), class: "Paladin".into(), scores: Some([16, 10, 11, 10, 8, 13]), ..Default::default() });
        zextres.with_hit_point_multiplier(10);
        assert!(zextres.next_level_brings().contains("times 10 under the house rule - 10 to 100 rolled, or 60 for the average"), "{}", zextres.next_level_brings());
        let done = zextres.level_up(&LevelUp { average_hit_points: true, ..Default::default() }).unwrap();
        assert!(done.contains("hit points +60 to 160 (average, x10 house rule)"), "{done}");
    }

    #[test]
    fn a_level_up_hit_die_can_be_rolled_again_once() {
        let mut zextres = Character::roll(CharacterRequest { name: "Zextres".into(), class: "Paladin".into(), scores: Some([16, 10, 11, 10, 8, 13]), ..Default::default() });
        zextres.with_hit_point_multiplier(10);
        assert!(zextres.reroll_level_hit_points().is_err(), "no level up yet");
        zextres.level_up(&LevelUp::default()).unwrap();
        let first = zextres.state.level_hit_points.clone().unwrap();
        let before = zextres.hit_points;
        let done = zextres.reroll_level_hit_points().unwrap();
        let again = zextres.state.level_hit_points.clone().unwrap();
        assert_eq!(zextres.hit_points, before - first.from_die + again.from_die, "{done}");
        assert!(again.from_die >= 10 && again.from_die <= 100 && again.from_die % 10 == 0, "{done}");
        assert!(done.contains("x10 house rule"), "{done}");
        assert!(zextres.reroll_level_hit_points().is_err(), "once only");
    }
}
