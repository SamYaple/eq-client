//! The numbers the inventory shows, worked out once for each change. Each is a
//! sum over every worn item, buff and advancement, too much for every frame.
use super::{ClientWorld, Number, SkillCaps, SpellNames, maximum_ink, number};
use crate::speed::{DisplayLoad, display_load};
use bevy::{ecs::change_detection::Tick, prelude::*};
use eq_client_core::GameDialect;
use std::collections::HashMap;

/// What a sum was worked out from: the player's facts, the program played and
/// the installed spells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Revision {
    facts: (u64, u64),
    dialect: GameDialect,
    spells: Tick,
}

impl Revision {
    pub(crate) fn of(world: &ClientWorld, names: &Res<SpellNames>) -> Self {
        Self {
            facts: world.facts_revision(),
            dialect: world.generation(),
            spells: names.last_changed(),
        }
    }
}

/// A result that holds until its revision changes.
#[derive(Debug, Default)]
pub(crate) struct Held<T>(Option<(Revision, T)>);

impl<T: Copy> Held<T> {
    pub(crate) fn get(&mut self, revision: Revision, work_out: impl FnOnce() -> T) -> T {
        match self.0 {
            Some((held, value)) if held == revision => value,
            _ => self.0.insert((revision, work_out())).1,
        }
    }
}

/// The labels' numbers, each worked out when first asked for after a change.
#[derive(Debug, Default)]
pub(crate) struct Sheet {
    numbers: HashMap<u32, Held<Option<Number>>>,
    load: Held<Option<DisplayLoad>>,
    maxima: HashMap<u32, Held<Option<Color>>>,
}

/// The sheet beside what it is worked out from.
pub(crate) struct Numbers<'a> {
    pub(crate) sheet: &'a mut Sheet,
    pub(crate) world: &'a ClientWorld,
    pub(crate) names: &'a SpellNames,
    pub(crate) caps: Option<&'a SkillCaps>,
    pub(crate) revision: Revision,
}

impl Numbers<'_> {
    /// [`number`], for a label's `EQType`.
    pub(crate) fn number(&mut self, kind: u32) -> Option<Number> {
        let held = self.sheet.numbers.entry(kind).or_default();
        held.get(self.revision, || {
            number(self.world, self.names, self.caps, kind)
        })
    }

    /// The weight and its limit.
    pub(crate) fn load(&mut self) -> Option<DisplayLoad> {
        let held = &mut self.sheet.load;
        held.get(self.revision, || display_load(self.world, self.names))
    }

    /// [`maximum_ink`], for a label's `EQType`.
    pub(crate) fn maximum_ink(&mut self, kind: u32) -> Option<Color> {
        let held = self.sheet.maxima.entry(kind).or_default();
        held.get(self.revision, || maximum_ink(self.world, self.names, kind))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_is_worked_out_once_for_each_revision() {
        let revision = |update| Revision {
            facts: (update, 0),
            dialect: GameDialect::default(),
            spells: Tick::new(0),
        };
        let (mut held, mut times) = (Held::default(), 0);
        for (update, wanted) in [(1, 1), (1, 1), (2, 2), (2, 2), (1, 3)] {
            let found = held.get(revision(update), || {
                times += 1;
                times
            });
            assert_eq!(found, wanted, "update {update}");
        }
    }
}
