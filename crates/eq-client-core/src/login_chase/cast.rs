//! Who is in the chase and where it runs, picked by a seed.

/// A creature to run down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Creature {
    /// Its race number, as [`crate::races::model`] takes it.
    pub race: u32,
    /// Its gender: 0 male, 1 female, 2 neuter.
    pub gender: u32,
    /// What it is called.
    pub name: &'static str,
}

const fn beast(race: u32, name: &'static str) -> Creature {
    Creature {
        race,
        gender: 2,
        name,
    }
}

/// The creatures the scene draws from. One whose model or running clip the
/// installation lacks is the scene's to skip.
pub const CREATURES: &[Creature] = &[
    beast(39, "gnoll"),
    beast(54, "orc"),
    beast(60, "skeleton"),
    beast(40, "goblin"),
    beast(48, "kobold"),
    beast(26, "froglok"),
    beast(36, "giant rat"),
    beast(42, "wolf"),
    beast(43, "bear"),
    Creature {
        gender: 0,
        ..beast(50, "lion")
    },
    beast(38, "giant spider"),
    beast(22, "beetle"),
    beast(37, "giant snake"),
    Creature {
        gender: 0,
        ..beast(70, "zombie")
    },
    beast(28, "fungusman"),
    beast(41, "gorilla"),
];

/// The black snake can't be told from Lavastorm's black ground.
const SNAKE: u32 = 37;
/// The giant spider hides a dwarf, halfling or gnome who runs behind it.
const SPIDER: u32 = 38;
const SMALL: [u32; 3] = [8, 11, 12];

/// Whether a creature shows well in this zone and beside a hunter of this race.
#[must_use]
pub fn shows(creature: &Creature, zone: &str, hunter: u32) -> bool {
    match creature.race {
        SNAKE => zone != "lavastorm",
        SPIDER => !SMALL.contains(&hunter),
        _ => true,
    }
}

/// The place in [`CREATURES`] of the next to run down, never the `last` one.
#[must_use]
pub fn creature(seed: u64, last: Option<usize>) -> usize {
    let mut dice = Dice::new(seed);
    match last.filter(|last| *last < CREATURES.len()) {
        None => dice.below(CREATURES.len()),
        Some(last) => {
            let picked = dice.below(CREATURES.len() - 1);
            picked + usize::from(picked >= last)
        }
    }
}

/// The playable races of the classic game.
const PEOPLE: [u32; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/// The basic one-handed weapons a stranger may hold, by item model number: the
/// models of the plain items of these names (`EQEmu`'s item table, 12-23), and
/// `IT1`, the sword this client's offline warrior holds. All are in both
/// installations looked at; one that lacks some has others ([`weapons_from`]).
/// The plain axes' model, `IT10728`, was in neither.
pub const WEAPONS: &[(u32, &str)] = &[
    (1, "sword"),
    (7, "mace"),
    (18, "club"),
    (10_650, "dagger"),
    (10_653, "short sword"),
];

/// Every weapon's model, this one first: the first an installation has is the
/// one to hold.
pub fn weapons_from(weapon: u32) -> impl Iterator<Item = u32> {
    let first = WEAPONS.iter().position(|(model, _)| *model == weapon);
    (0..WEAPONS.len()).map(move |step| WEAPONS[(first.unwrap_or(0) + step) % WEAPONS.len()].0)
}

/// Someone to hunt where no character has played yet: no armour, and a basic
/// weapon in the right hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stranger {
    /// Their race number.
    pub race: u32,
    /// Their gender: 0 male, 1 female.
    pub gender: u32,
    /// Their face, from 0.
    pub face: u8,
    /// The weapon's item model number, as [`WEAPONS`] lists it.
    pub weapon: u32,
}

/// Picks a stranger.
#[must_use]
pub fn stranger(seed: u64) -> Stranger {
    let mut dice = Dice::new(seed);
    Stranger {
        race: PEOPLE[dice.below(PEOPLE.len())],
        gender: u32::from(dice.below(2) == 1),
        // The classic models have eight faces.
        face: u8::try_from(dice.below(8)).unwrap_or_default(),
        weapon: WEAPONS[dice.below(WEAPONS.len())].0,
    }
}

/// Numbers that look random and are the same for the same seed (`SplitMix64`).
#[derive(Clone, Copy, Debug)]
pub(super) struct Dice(u64);

impl Dice {
    pub(super) const fn new(seed: u64) -> Self {
        Self(seed)
    }

    const fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    /// One of `count` numbers from 0.
    pub(super) fn below(&mut self, count: usize) -> usize {
        let count = u64::try_from(count.max(1)).unwrap_or(1);
        usize::try_from(self.roll() % count).unwrap_or_default()
    }

    /// Between -1 and 1.
    pub(super) fn swing(&mut self) -> f32 {
        let steps = u16::try_from(self.roll() >> 48).unwrap_or_default();
        f32::from(steps) / 32_767.5 - 1.0
    }

    /// Within a circle one wide to each side.
    pub(super) fn within(&mut self) -> glam::Vec2 {
        let (round, out) = (self.swing() * std::f32::consts::PI, self.swing().abs());
        glam::Vec2::from_angle(round) * out.sqrt()
    }
}
