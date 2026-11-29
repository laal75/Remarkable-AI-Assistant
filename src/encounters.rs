//! Random encounters on the way from one place to another: on a road between towns, through a
//! swamp, a forest, the hills or the mountains. A d20 decides whether the party meets anything
//! (more often in wild places, and at night); then a roll on the area's table decides what, with
//! as many foes as the party can handle (the Dungeon Master's Guide's medium encounter, by the
//! party's levels). Every monster is from the SRD, so the fight tool and roll_dice know it.

use crate::rolls::{challenge, monster};
use serde::{Deserialize, Serialize};

/// Where a journey goes through
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    #[default]
    Road,
    Forest,
    Swamp,
    Hills,
    Mountains,
}

impl Area {
    /// The area a word or place name means: "swamp", "the Blackmire bog", "the high pass"
    pub fn from_name(text: &str) -> Option<Area> {
        let text = text.to_lowercase();
        let has = |words: &[&str]| text.split(|c: char| !c.is_alphanumeric()).any(|word| words.iter().any(|wanted| word == *wanted || (wanted.len() > 4 && word.contains(wanted)) || (wanted.len() == 4 && word.ends_with(wanted))));
        if has(&["swamp", "swamps", "marsh", "marshes", "bog", "bogs", "fen", "fens", "mire", "wetland", "wetlands"]) {
            Some(Area::Swamp)
        } else if has(&["mountain", "mountains", "peak", "peaks", "pass", "cliff", "cliffs", "crag", "crags"]) {
            Some(Area::Mountains)
        } else if has(&["hill", "hills", "moor", "moors", "downs", "highlands", "ridge"]) {
            Some(Area::Hills)
        } else if has(&["forest", "forests", "wood", "woods", "woodland", "jungle", "grove", "thicket"]) {
            Some(Area::Forest)
        } else if has(&["road", "roads", "path", "track", "trail", "highway", "plain", "plains", "fields", "countryside", "way"]) {
            Some(Area::Road)
        } else {
            None
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Area::Road => "road",
            Area::Forest => "forest",
            Area::Swamp => "swamp",
            Area::Hills => "hills",
            Area::Mountains => "mountains",
        }
    }

    /// "on the road", "through the swamp"
    pub fn on(self) -> String {
        match self {
            Area::Road => "on the road".to_string(),
            area => format!("through the {}", area.name()),
        }
    }

    /// A d20 roll of this or more meets something, by day
    pub fn meets_on(self) -> u32 {
        match self {
            Area::Road => 18,
            Area::Forest | Area::Hills | Area::Mountains => 16,
            Area::Swamp => 15,
        }
    }

    fn wildness(self) -> u8 {
        match self {
            Area::Road => 0,
            Area::Forest | Area::Hills => 1,
            Area::Swamp | Area::Mountains => 2,
        }
    }

    /// The wilder of the two: between the swamp and a town is the swamp
    pub fn wilder(self, other: Area) -> Area {
        if other.wildness() > self.wildness() {
            other
        } else {
            self
        }
    }

    /// What may be met there: hostile monsters (by their SRD name, and how they come), and
    /// happenings that are not a fight
    fn table(self) -> (&'static [(&'static str, &'static str)], &'static [&'static str]) {
        match self {
            Area::Road => (
                &[
                    ("Bandit", "stepping out from behind the trees with blades drawn, wanting a toll"),
                    ("Thug", "waiting at a bend in the road, wanting purses"),
                    ("Wolf", "a lean, hungry pack trailing the party"),
                    ("Goblin", "loosing arrows from the ditch"),
                    ("Hobgoblin", "marching down the road in step, looking for captives"),
                    ("Gnoll", "laughing as they come over the rise"),
                    ("Orc", "a raiding party coming the other way"),
                    ("Boar", "bursting out of the hedge"),
                    ("Dire Wolf", "loping out of the dusk"),
                    ("Bugbear", "lying in ambush by a fallen tree"),
                    ("Worg", "circling the party, closer each time"),
                    ("Ogre", "sitting in the road, eating something it should not"),
                    ("Bandit Captain", "riding out of the trees, sure the party will pay"),
                ],
                &[
                    "a merchant's cart with a broken wheel, and a merchant glad of help and of company",
                    "a patrol of guards wanting news, and names",
                    "a pilgrim going the other way, with a warning about what lies ahead",
                    "a crossroads gibbet with an old note pinned to it",
                    "a travelling tinker who trades in odds and ends, and gossip",
                ],
            ),
            Area::Swamp => (
                &[
                    ("Giant Frog", "lunging out of the black water"),
                    ("Stirge", "a cloud of them whining up out of the reeds"),
                    ("Poisonous Snake", "in the reeds underfoot"),
                    ("Giant Poisonous Snake", "coiled on a rotten log"),
                    ("Swarm of Insects", "rising off the stagnant water"),
                    ("Lizardfolk", "hunting with spears, and the party will do"),
                    ("Crocodile", "floating like a log, until it is not"),
                    ("Goblin", "a war band slogging through the mud"),
                    ("Zombie", "drowned dead dragging themselves out of the mire"),
                    ("Giant Toad", "squatting in the path, its throat swelling"),
                    ("Ghoul", "feeding on something in the shallows"),
                    ("Will-o'-Wisp", "a light bobbing over the water, leading them astray"),
                    ("Giant Constrictor Snake", "sliding out of the water around their legs"),
                    ("Green Hag", "smiling from the door of her stilt hut: all are welcome"),
                ],
                &[
                    "a hermit's hut on stilts, smoke rising from it",
                    "a sunken cart, half drowned, with something glinting in it",
                    "strange lights over the water at the edge of sight",
                    "a lost traveller up to the waist in a sucking bog, shouting for help",
                    "a ring of rotting standing stones with fresh offerings in it",
                ],
            ),
            Area::Forest => (
                &[
                    ("Wolf", "a pack, howling closer through the trees"),
                    ("Boar", "crashing out of the undergrowth"),
                    ("Giant Wolf Spider", "dropping from the branches"),
                    ("Goblin", "hiding in the bracken with short bows"),
                    ("Bandit", "waiting in the trees by the path"),
                    ("Black Bear", "guarding a kill"),
                    ("Panther", "stalking them from above"),
                    ("Dire Wolf", "the pack's leader stepping onto the path"),
                    ("Brown Bear", "rearing up, roaring, between the party and the way on"),
                    ("Giant Spider", "webs across the path, and their weaver"),
                    ("Ettercap", "tending its webs and the cocoons in them"),
                    ("Owlbear", "screeching as it charges"),
                ],
                &[
                    "a hunter's camp, its fire still warm and nobody there",
                    "a wounded deer that does not run",
                    "a grove where the trees seem to watch",
                    "a woodcutter with a tale about something in the deep woods",
                    "a shrine to a forgotten god, its offering bowl empty",
                ],
            ),
            Area::Hills => (
                &[
                    ("Goblin", "skulking along the ridge"),
                    ("Wolf", "watching from the top of the next hill"),
                    ("Axe Beak", "a flock of them, stamping and hissing"),
                    ("Giant Goat", "an angry billy defending its herd"),
                    ("Orc", "a raiding party driving stolen sheep"),
                    ("Hobgoblin", "a patrol of them, in good order"),
                    ("Gnoll", "picking over a dead traveller"),
                    ("Worg", "running down the slope towards them"),
                    ("Bugbear", "hiding behind a standing stone"),
                    ("Hippogriff", "screaming down from the sky"),
                    ("Ogre", "rolling boulders down at them, laughing"),
                    ("Griffon", "diving at their horses, or at them"),
                ],
                &[
                    "a shepherd who has lost half his flock to something",
                    "an old barrow with its stone door ajar",
                    "a dwarf prospector with a mule and a secret",
                    "a burned-out farmstead, the ashes still warm",
                ],
            ),
            Area::Mountains => (
                &[
                    ("Blood Hawk", "a flock of them, shrieking down from the crags"),
                    ("Giant Goat", "butting them towards the edge"),
                    ("Orc", "holding the pass"),
                    ("Harpy", "singing from the rocks above"),
                    ("Dire Wolf", "on the snow line, hunting"),
                    ("Hippogriff", "nesting just above the path"),
                    ("Ogre", "a toll-taker at the narrowest place"),
                    ("Griffon", "diving from its eyrie"),
                    ("Manticore", "on a ledge, tail spikes rattling"),
                    ("Winter Wolf", "white on white, until it moves"),
                ],
                &[
                    "a rockslide blocking the path",
                    "a goatherd's hut, and a warning about the pass",
                    "an abandoned mine entrance, a cold wind blowing out of it",
                    "a frozen traveller, with a map in their pack",
                ],
            ),
        }
    }
}

/// The Dungeon Master's Guide's medium encounter for one character of a level, in XP
fn medium_for_level(level: u32) -> u32 {
    const MEDIUM: [u32; 20] = [50, 100, 150, 250, 500, 600, 750, 900, 1100, 1200, 1600, 2000, 2200, 2500, 2800, 3200, 3900, 4200, 4900, 5700];
    MEDIUM[(level.clamp(1, 20) - 1) as usize]
}

/// The Dungeon Master's Guide's multiplier for that many monsters: a group is worse than its sum
fn group_multiplier(count: u32) -> f32 {
    match count {
        0 | 1 => 1.0,
        2 => 1.5,
        3..=6 => 2.0,
        7..=10 => 2.5,
        _ => 3.0,
    }
}

/// How much XP of foes the party can handle in one encounter: a medium one, by their levels.
/// Under a house rule of more hit points (`multiplier` times) they can take about three times
/// as much.
pub fn budget(levels: &[u32], hit_point_multiplier: i32) -> u32 {
    let medium: u32 = if levels.is_empty() { medium_for_level(1) } else { levels.iter().map(|&level| medium_for_level(level)).sum() };
    if hit_point_multiplier > 1 {
        medium * 3
    } else {
        medium
    }
}

/// The most of that monster (of `xp` each) that fit the budget, up to 8; none if one is too many
fn most_that_fit(xp: u32, budget: u32) -> u32 {
    (1..=8u32).take_while(|&count| xp as f32 * count as f32 * group_multiplier(count) <= budget as f32).last().unwrap_or(0)
}

/// What the party meets
#[derive(Debug, Clone, PartialEq)]
pub enum Met {
    /// Foes: their monster's name, how many, and how they come
    Foes { monster: String, count: u32, how: String },
    /// Something that is not a fight (yet)
    Happening(String),
}

/// A journey's encounter roll, and what came of it
#[derive(Debug, Clone, PartialEq)]
pub struct Rolled {
    pub area: Area,
    /// The d20
    pub chance: u32,
    /// What it had to reach
    pub needed: u32,
    pub night: bool,
    /// The roll on the area's table, and its die
    pub table: Option<(u32, u32)>,
    pub met: Option<Met>,
}

/// "Wolves", "Swarms of Insects", "Lizardfolk"
fn plural(name: &str, count: u32) -> String {
    if count == 1 {
        return name.to_string();
    }
    if let Some(rest) = name.strip_prefix("Swarm of ") {
        return format!("Swarms of {rest}");
    }
    if name.ends_with("folk") || name.ends_with("Will-o'-Wisp") {
        return name.to_string();
    }
    if let Some(stem) = name.strip_suffix('f') {
        return format!("{stem}ves");
    }
    if name.ends_with('s') || name.ends_with('x') || name.ends_with("ch") {
        return format!("{name}es");
    }
    format!("{name}s")
}

/// The roll for a journey through `area`, for a party of these levels; `die(n)` rolls a d`n`
pub fn roll(area: Area, levels: &[u32], hit_point_multiplier: i32, night: bool, die: &mut dyn FnMut(u32) -> u32) -> Rolled {
    let needed = area.meets_on().saturating_sub(if night { 2 } else { 0 });
    let chance = die(20);
    let mut rolled = Rolled { area, chance, needed, night, table: None, met: None };
    if chance < needed {
        return rolled;
    }
    let budget = budget(levels, hit_point_multiplier);
    let (foes, happenings) = area.table();
    // Foes the party can handle, and not so weak that they are no threat
    let foes: Vec<(&str, &str, u32)> = foes
        .iter()
        .filter_map(|(name, how)| {
            let xp = monster(name)?.xp.max(10);
            let most = most_that_fit(xp, budget);
            (most > 0 && (xp as f32 * most as f32 * group_multiplier(most)) * 4.0 >= budget as f32).then_some((*name, *how, most))
        })
        .collect();
    let sides = (foes.len() + happenings.len()) as u32;
    let at = die(sides);
    rolled.table = Some((at, sides));
    let index = (at.clamp(1, sides) - 1) as usize;
    rolled.met = Some(match foes.get(index) {
        Some((name, how, most)) => {
            // Between half the most and the most
            let count = die(*most).min(*most).max(most.div_ceil(2));
            Met::Foes { monster: name.to_string(), count, how: how.to_string() }
        }
        None => Met::Happening(happenings[index - foes.len()].to_string()),
    });
    rolled
}

impl Rolled {
    /// The dice, said shortly: "d20 17 (15 or more meets something); swamp table d19 4"
    pub fn dice(&self) -> String {
        let mut text = format!("d20 {} ({} or more meets something{})", self.chance, self.needed, if self.night { ", at night" } else { "" });
        if let Some((at, sides)) = self.table {
            text.push_str(&format!("; {} table d{sides} {at}", self.area.name()));
        }
        text
    }

    /// What was met, for the page: "3 Goblins", "a hermit's hut on stilts"
    pub fn met_shortly(&self) -> Option<String> {
        match self.met.as_ref()? {
            Met::Foes { monster, count, .. } => Some(format!("{count} {}", plural(monster, *count))),
            Met::Happening(what) => Some(what.clone()),
        }
    }

    /// For the game master: what the dice gave, and that it has to be played out
    pub fn for_game_master(&self, to: &str) -> String {
        match &self.met {
            None => format!("the journey to {to} {} passes without trouble ({})", self.area.on(), self.dice()),
            Some(Met::Foes { monster: name, count, how }) => {
                let stats = monster(name).map(|monster| format!(" (CR {}, {} XP each)", challenge(monster.cr), monster.xp)).unwrap_or_default();
                let enemies = vec![format!("\"{name}\""); *count as usize].join(", ");
                format!(
                    "RANDOM ENCOUNTER {} on the way to {to} ({}): {count} {}{stats}, {how}. The party has NOT reached {to}: play this out now, do not skip it. Tell how they come upon the party (what is seen and heard, how far off) and ask what they do; if it comes to blows, call fight with start and enemies [{enemies}], then roll initiative with roll_dice. When it is over and the party goes on, call travel with arrive (town {to}) to end the journey: no second encounter is rolled for it.",
                    self.area.on(),
                    self.dice(),
                    plural(name, *count)
                )
            }
            Some(Met::Happening(what)) => format!(
                "RANDOM ENCOUNTER {} on the way to {to} ({}): {what}. The party has NOT reached {to}: play this out now, do not skip it - tell what they come upon and ask what they do. When they go on, call travel with arrive (town {to}) to end the journey: no second encounter is rolled for it.",
                self.area.on(),
                self.dice()
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Area; 5] = [Area::Road, Area::Forest, Area::Swamp, Area::Hills, Area::Mountains];

    #[test]
    fn every_monster_on_the_tables_is_in_the_rules() {
        for area in ALL {
            for (name, _) in area.table().0 {
                assert!(monster(name).is_some_and(|found| found.name.eq_ignore_ascii_case(name)), "{name} ({}) is not in the SRD", area.name());
            }
        }
    }

    #[test]
    fn areas_are_known_by_their_names() {
        assert_eq!(Area::from_name("the swamp edge"), Some(Area::Swamp));
        assert_eq!(Area::from_name("Blackmire Bog"), Some(Area::Swamp));
        assert_eq!(Area::from_name("the old road"), Some(Area::Road));
        assert_eq!(Area::from_name("Whisperwood"), Some(Area::Forest));
        assert_eq!(Area::from_name("New Year's Feast town"), None);
        assert_eq!(Area::Road.wilder(Area::Swamp), Area::Swamp);
        assert_eq!(Area::Swamp.wilder(Area::Road), Area::Swamp);
    }

    #[test]
    fn a_low_roll_meets_nothing() {
        let mut die = |_: u32| 3;
        let rolled = roll(Area::Swamp, &[1], 10, false, &mut die);
        assert_eq!(rolled.met, None);
        assert!(rolled.for_game_master("town").contains("without trouble"), "{}", rolled.for_game_master("town"));
    }

    #[test]
    fn night_makes_meeting_something_likelier() {
        let mut die = |sides: u32| if sides == 20 { 16 } else { 1 };
        assert!(roll(Area::Road, &[1], 1, false, &mut die).met.is_none());
        assert!(roll(Area::Road, &[1], 1, true, &mut die).met.is_some());
    }

    #[test]
    fn foes_are_as_many_as_the_party_can_handle() {
        // A lone level 1 character: one goblin (50 XP); three under a house rule of 10 times the
        // hit points (budget 150: 3 x 50 x 2 = 300 is too many, 2 x 50 x 1.5 = 150 fits)
        assert_eq!(most_that_fit(50, budget(&[1], 1)), 1);
        assert_eq!(most_that_fit(50, budget(&[1], 10)), 2);
        assert_eq!(most_that_fit(25, budget(&[1], 10)), 3);
        // A party of four at level 5: 2000 XP
        assert_eq!(budget(&[5, 5, 5, 5], 1), 2000);
        // Too strong for the party: none
        assert_eq!(most_that_fit(1100, budget(&[1], 1)), 0);
    }

    #[test]
    fn every_roll_on_a_table_gives_something_fitting() {
        for area in ALL {
            for levels in [vec![1], vec![3, 3], vec![8, 8, 8, 8]] {
                let sides = {
                    let mut die = |sides: u32| if sides == 20 { 20 } else { 1 };
                    roll(area, &levels, 10, false, &mut die).table.unwrap().1
                };
                for at in 1..=sides {
                    let mut die = |sides_asked: u32| if sides_asked == 20 { 20 } else if sides_asked == sides { at } else { sides_asked };
                    let rolled = roll(area, &levels, 10, false, &mut die);
                    let met = rolled.met.clone().expect("a 20 meets something");
                    if let Met::Foes { monster: name, count, .. } = &met {
                        let xp = monster(name).unwrap().xp.max(10);
                        assert!(*count >= 1 && xp as f32 * *count as f32 * group_multiplier(*count) <= budget(&levels, 10) as f32, "{count} {name} is too much for {levels:?}");
                    }
                    let told = rolled.for_game_master("Oakvale");
                    assert!(told.contains("RANDOM ENCOUNTER") && told.contains("NOT reached Oakvale"), "{told}");
                }
            }
        }
    }

    #[test]
    fn swamp_foes_are_named_for_the_fight_tool() {
        let mut die = |sides: u32| if sides == 20 { 18 } else { 1 };
        let rolled = roll(Area::Swamp, &[1], 10, false, &mut die);
        let told = rolled.for_game_master("New Year's Feast town");
        assert!(told.contains("through the swamp"), "{told}");
        assert!(told.contains("call fight with start and enemies [\""), "{told}");
        assert_eq!(plural("Wolf", 3), "Wolves");
        assert_eq!(plural("Dire Wolf", 2), "Dire Wolves");
        assert_eq!(plural("Lizardfolk", 2), "Lizardfolk");
        assert_eq!(plural("Swarm of Insects", 2), "Swarms of Insects");
        assert_eq!(plural("Goblin", 2), "Goblins");
    }
}
