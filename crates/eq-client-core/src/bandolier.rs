//! The player's bandolier sets, as the session tells them.
//!
//! A set is a name and the items it puts in the primary, secondary, range
//! and ammo slots. The server says them once, in the profile of each
//! admission, and answers no save, clear or swap; after one it sent, the
//! session tells its own copy of all four. So the newest telling is the whole
//! truth here, and nothing in the client changes a set on its own word.

pub use eq_network_game::bandolier::{
    BandolierAnswer, BandolierCommand, BandolierSet, BeltItem, MOST_NAME, SET_ITEMS, SETS,
    WEAPON_SLOTS,
};

/// What is known of the sets at this admission.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Bandolier {
    /// The server has not said, or keeps none.
    #[default]
    Untold,
    /// The profile's sets could not be read; the next zone says them again.
    Unknown,
    /// The four sets, each `None` where it is empty.
    Told(Box<[Option<BandolierSet>; SETS]>),
}

impl Bandolier {
    /// The four sets, once told.
    #[must_use]
    pub fn sets(&self) -> Option<&[Option<BandolierSet>; SETS]> {
        match self {
            Self::Told(sets) => Some(sets),
            Self::Untold | Self::Unknown => None,
        }
    }

    /// The set at this place, 0 to 3, where it is told and has a name: the
    /// program takes one without a name for empty, whatever items it holds.
    #[must_use]
    pub fn set(&self, place: u8) -> Option<&BandolierSet> {
        self.sets()?
            .get(usize::from(place))?
            .as_ref()
            .filter(|set| !set.name.is_empty())
    }

    /// Every set with a name, with its place.
    pub fn named(&self) -> impl Iterator<Item = (u8, &BandolierSet)> {
        (0_u8..)
            .take(SETS)
            .filter_map(|place| Some((place, self.set(place)?)))
    }

    /// The first place without a set, where the sets are told.
    #[must_use]
    pub fn vacant(&self) -> Option<u8> {
        self.sets()?;
        (0_u8..).take(SETS).find(|place| self.set(*place).is_none())
    }
}
