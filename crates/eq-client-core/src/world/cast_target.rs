//! Whom a gem, a song or a clicked item is cast at, by the target rules of
//! the Titanium program's one cast start (0x411f3d; program read of
//! 2026-12-23, "casting with no target", and read R48b a).
//!
//! The program sends the current target's spawn, or 0 with nothing targeted
//! (0x413605), after its own checks by the spell's target type (0x412b54).
use super::ClientWorld;

/// What the rules read of a spell, from the installed client's spell data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpellAim {
    /// Field 98, the target type (spell +0x180).
    pub target_type: u32,
    /// Field 168, the discipline flag (+0x1c4): it only picks which line
    /// says that a target is needed.
    pub discipline: bool,
    /// Whether field 150 (+0x194) is set, which the program refuses to cast
    /// on the caster.
    pub never_on_caster: bool,
    /// Whether any slot holds effect 152 (`EQEmu`'s temporary pets).
    pub calls_pets: bool,
}

/// Why the program refuses a cast for its target, sending nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetRefusal {
    /// The spell needs a target, and has none it may take.
    SpellNeedsOne,
    /// The same for a spell with the discipline flag.
    AbilityNeedsOne,
    /// The spell can't be cast on the caster, who is the target.
    NotOnCaster,
}

impl TargetRefusal {
    /// The colour of all three lines.
    pub const COLOUR: u32 = 0x121;

    /// The program's line, and this client's words where the installation
    /// lacks it.
    #[must_use]
    pub const fn line(self) -> (u32, &'static str) {
        match self {
            Self::SpellNeedsOne => (0xd6, "That spell needs a target."),
            Self::AbilityNeedsOne => (0x16c1, "That ability needs a target."),
            Self::NotOnCaster => (0xd2, "You can't cast that on yourself."),
        }
    }
}

/// Where a cast moves the player's target: to a spawn, or to no one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetMove(pub Option<u16>);

impl ClientWorld {
    /// The spawn a cast of this spell names with this target chosen, 0 for
    /// none, or why it isn't sent. `potion` is whether it comes from a
    /// clicked potion (item type 21).
    ///
    /// Where the client's program is unread, a cast with no target goes at
    /// the player, as this client has always sent it.
    ///
    /// # Errors
    /// Refuses a spell that needs a target without one, and one that can't
    /// be cast on the player with the player as its target.
    pub fn cast_target(
        &self,
        spell: Option<SpellAim>,
        chosen: Option<u16>,
        potion: bool,
    ) -> Result<u16, TargetRefusal> {
        let own = self.player().map_or(0, |player| player.spawn_id);
        if !self.cast_target_rules_read() {
            return Ok(chosen.unwrap_or(own));
        }
        // One the installed table lacks meets no rule here: the request
        // carries the target as it stands, as the program's does.
        let Some(spell) = spell else {
            return Ok(chosen.unwrap_or(0));
        };
        let needs_one = if spell.discipline {
            TargetRefusal::AbilityNeedsOne
        } else {
            TargetRefusal::SpellNeedsOne
        };
        let target = match spell.target_type {
            // A pet's spell takes the player's own pet, whatever is chosen
            // (0x41287a).
            _ if spell.for_own_pet() => self.pet().map(|pet| pet.state.spawn_id),
            _ => chosen,
        };
        // 0x41280c, ahead of the checks by type.
        if target == Some(own) && spell.calls_pets && spell.target_type != 6 {
            return Err(needs_one);
        }
        // A potion goes to its drinker, whatever is chosen (0x412e0b).
        let target = if potion && spell.needs_target() {
            Some(own)
        } else {
            target
        };
        match (target, spell.target_type) {
            // 0x4132d5, which a self spell meets too. Types 0, 1 and 7 reach
            // it only under facts this client does not read, so they stay
            // allowed.
            (Some(id), kind)
                if id == own && spell.never_on_caster && !matches!(kind, 0 | 1 | 7) =>
            {
                Err(TargetRefusal::NotOnCaster)
            }
            (Some(id), _) => Ok(id),
            // 0x412b72: one line only, and no potion.
            (None, 8 | 21..=23 | 28) => Err(TargetRefusal::SpellNeedsOne),
            (None, _) if spell.needs_target() => Err(needs_one),
            // The program sends 0 for these too. `EQEmu` centres 33 and 42
            // on the caster, and 32, 36 and 37 where the spell has no range,
            // but refuses them all without a target. They go on naming the
            // player: labelled departure `area-spell-names-caster`. Type 7's
            // own path is unread, so it stays as it was.
            (None, 7 | 32 | 33 | 36 | 37 | 42) => Ok(own),
            // The program sends 0 for every other type. `EQEmu` takes the
            // caster for the self, group and caster-centred ones, and
            // refuses the rest rather than hit the player.
            (None, _) => Ok(0),
        }
    }

    /// The target a cast leaves chosen once it came to its target, sent or
    /// refused: the drinker for a potion whose spell needs one (0x412e11),
    /// the own pet for a pet's spell, and no one without a pet (0x41287a).
    /// None leaves the player's choice alone.
    #[must_use]
    pub fn target_after_cast(&self, spell: Option<SpellAim>, potion: bool) -> Option<TargetMove> {
        let spell = spell.filter(|_| self.cast_target_rules_read())?;
        if potion && spell.needs_target() {
            return Some(TargetMove(self.player().map(|player| player.spawn_id)));
        }
        spell
            .for_own_pet()
            .then(|| TargetMove(self.pet().map(|pet| pet.state.spawn_id)))
    }

    /// Whether this client's program's target rules are read.
    fn cast_target_rules_read(&self) -> bool {
        crate::generations::dialect(self.generation()).cast_target_rules_read
    }
}

impl SpellAim {
    /// Whether the spell is always cast at the player's own pet.
    const fn for_own_pet(self) -> bool {
        matches!(self.target_type, 14 | 38)
    }

    /// Whether the spell is of the kinds that need one target (0x412db6).
    const fn needs_target(self) -> bool {
        matches!(
            self.target_type,
            5 | 9..=18 | 20 | 27 | 34 | 35 | 38 | 39 | 43
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::tests::admitted;

    const PET: u16 = 5;
    const FOE: u16 = 40;

    fn spell(target_type: u32) -> SpellAim {
        SpellAim {
            target_type,
            ..SpellAim::default()
        }
    }

    fn own(world: &ClientWorld) -> u16 {
        world.player().unwrap().spawn_id
    }

    /// A player in the zone, with a pet of their own or none.
    fn caster(pet: bool) -> ClientWorld {
        let mut world = admitted();
        if pet {
            // The admitted zone's own creature, now the player's.
            let pet_owner = Some(own(&world));
            world.zone.spawns.get_mut(&PET).unwrap().state.pet_owner = pet_owner;
        }
        world
    }

    #[test]
    fn with_nothing_targeted_each_type_is_refused_or_names_no_one_or_the_caster() {
        let world = caster(false);
        let own = own(&world);
        for kind in 0..=50 {
            let expected = match kind {
                5 | 8..=18 | 20..=23 | 27 | 28 | 34 | 35 | 38 | 39 | 43 => {
                    Err(TargetRefusal::SpellNeedsOne)
                }
                7 | 32 | 33 | 36 | 37 | 42 => Ok(own),
                _ => Ok(0),
            };
            assert_eq!(
                world.cast_target(Some(spell(kind)), None, false),
                expected,
                "type {kind}"
            );
        }
    }

    #[test]
    fn a_chosen_target_is_named_whatever_the_type() {
        let world = caster(false);
        for kind in (0..=50).filter(|kind| !matches!(kind, 14 | 38)) {
            for target in [FOE, own(&world)] {
                assert_eq!(
                    world.cast_target(Some(spell(kind)), Some(target), false),
                    Ok(target),
                    "type {kind}"
                );
            }
        }
    }

    #[test]
    fn a_pets_spell_takes_the_own_pet_whatever_is_chosen() {
        for kind in [14, 38] {
            for chosen in [None, Some(FOE)] {
                assert_eq!(
                    caster(true).cast_target(Some(spell(kind)), chosen, false),
                    Ok(PET)
                );
                assert_eq!(
                    caster(false).cast_target(Some(spell(kind)), chosen, false),
                    Err(TargetRefusal::SpellNeedsOne)
                );
            }
            // The pet stays chosen, and without one no one does.
            let aim = Some(spell(kind));
            assert_eq!(
                caster(true).target_after_cast(aim, false),
                Some(TargetMove(Some(PET)))
            );
            assert_eq!(
                caster(false).target_after_cast(aim, false),
                Some(TargetMove(None))
            );
        }
        for aim in [None, Some(spell(5)), Some(spell(6))] {
            assert_eq!(caster(true).target_after_cast(aim, false), None);
        }
    }

    #[test]
    fn a_spell_the_program_keeps_off_the_caster_is_refused_on_them_alone() {
        let world = caster(false);
        let own = own(&world);
        for kind in [2, 3, 4, 5, 6, 8, 13, 24, 40, 41] {
            let kept_off = SpellAim {
                never_on_caster: true,
                ..spell(kind)
            };
            assert_eq!(
                world.cast_target(Some(kept_off), Some(own), false),
                Err(TargetRefusal::NotOnCaster),
                "type {kind}"
            );
            assert_eq!(world.cast_target(Some(kept_off), Some(FOE), false), Ok(FOE));
        }
        // With nothing targeted a self spell isn't cast on a target at all.
        let own_spell = SpellAim {
            never_on_caster: true,
            ..spell(6)
        };
        assert_eq!(world.cast_target(Some(own_spell), None, false), Ok(0));
        for kind in [0, 1, 7] {
            let kept_off = SpellAim {
                never_on_caster: true,
                ..spell(kind)
            };
            assert_eq!(world.cast_target(Some(kept_off), Some(own), false), Ok(own));
        }
        let swarm = |kind| SpellAim {
            calls_pets: true,
            ..spell(kind)
        };
        assert_eq!(
            world.cast_target(Some(swarm(5)), Some(own), false),
            Err(TargetRefusal::SpellNeedsOne)
        );
        assert_eq!(world.cast_target(Some(swarm(5)), Some(FOE), false), Ok(FOE));
        assert_eq!(world.cast_target(Some(swarm(6)), Some(own), false), Ok(own));
    }

    #[test]
    fn the_discipline_flag_picks_the_line_where_the_program_reads_it() {
        let world = caster(false);
        let flagged = |kind| SpellAim {
            discipline: true,
            ..spell(kind)
        };
        assert_eq!(
            world.cast_target(Some(flagged(5)), None, false),
            Err(TargetRefusal::AbilityNeedsOne)
        );
        assert_eq!(
            world.cast_target(Some(flagged(8)), None, false),
            Err(TargetRefusal::SpellNeedsOne)
        );
        assert_eq!(TargetRefusal::SpellNeedsOne.line().0, 214);
        assert_eq!(TargetRefusal::NotOnCaster.line().0, 210);
        assert_eq!(TargetRefusal::AbilityNeedsOne.line().0, 0x16c1);
    }

    #[test]
    fn a_potion_goes_to_its_drinker_where_its_spell_needs_a_target() {
        let world = caster(true);
        let own = own(&world);
        for kind in [
            5, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 20, 27, 34, 35, 38, 39, 43,
        ] {
            for chosen in [None, Some(FOE), Some(own)] {
                assert_eq!(
                    world.cast_target(Some(spell(kind)), chosen, true),
                    Ok(own),
                    "type {kind}"
                );
            }
            // The drinker stays chosen, of a pet's spell too.
            assert_eq!(
                world.target_after_cast(Some(spell(kind)), true),
                Some(TargetMove(Some(own))),
                "type {kind}"
            );
        }
        // Any other kind goes where it would without the potion.
        for kind in [0, 4, 6, 8, 21, 24, 41] {
            assert_eq!(world.target_after_cast(Some(spell(kind)), true), None);
            for chosen in [None, Some(FOE)] {
                assert_eq!(
                    world.cast_target(Some(spell(kind)), chosen, true),
                    world.cast_target(Some(spell(kind)), chosen, false),
                    "type {kind}"
                );
            }
        }
        // It then is on the caster, but meets the test for effect 152 before.
        let kept_off = SpellAim {
            never_on_caster: true,
            ..spell(5)
        };
        assert_eq!(
            world.cast_target(Some(kept_off), Some(FOE), true),
            Err(TargetRefusal::NotOnCaster)
        );
        let swarm = SpellAim {
            calls_pets: true,
            ..spell(5)
        };
        assert_eq!(world.cast_target(Some(swarm), Some(FOE), true), Ok(own));
        assert_eq!(
            world.cast_target(Some(spell(8)), None, true),
            Err(TargetRefusal::SpellNeedsOne)
        );
    }

    #[test]
    fn an_unread_spell_names_no_one_and_an_unread_program_the_caster() {
        let world = caster(false);
        assert_eq!(world.cast_target(None, None, false), Ok(0));
        assert_eq!(world.cast_target(None, Some(FOE), false), Ok(FOE));
        let mut mac = caster(true);
        mac.carry_as(crate::GameDialect::EqMac);
        assert_eq!(mac.cast_target(Some(spell(5)), None, false), Ok(own(&mac)));
        assert_eq!(mac.cast_target(None, None, false), Ok(own(&mac)));
        assert_eq!(mac.cast_target(Some(spell(14)), Some(FOE), false), Ok(FOE));
        assert_eq!(mac.target_after_cast(Some(spell(14)), false), None);
    }
}
