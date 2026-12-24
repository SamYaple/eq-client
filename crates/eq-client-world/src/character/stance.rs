//! Which stance a standing character takes, and the idle moves that relax
//! it: the older controller's rules, which every classic and Luclin model
//! goes by (eqgame.exe 0x44fa8f, 0x450c2f; read 12-24).
//!
//! The program has no fighting state. What a character did last decides how
//! it stands: ready after a swing, relaxed after an idle move. Every five
//! seconds a still one may make an idle move, but none does while the
//! player's own auto attack is on. Ours does have one: for ten seconds after
//! a swing a character stands ready (labelled departure `ready-after-swing`).
use super::STANDING_CLIP;
use std::hash::{BuildHasher, Hasher};

/// The relaxed stance, the program's animation 71. [`STANDING_CLIP`], its
/// 32, is the ready one.
pub(super) const RELAXED_CLIP: &str = "P08";

/// How often a still character may make an idle move, in seconds
/// (0x44fc26: more than 5,000 ms).
const BEAT: f32 = 5.0;

/// How long after its last swing a character stands ready whatever else it
/// does, in seconds.
const READY_AFTER_SWING: f32 = 10.0;

/// The idle moves from the ready stance and from the relaxed one, by the
/// program's animation numbers.
const IDLE_MOVES: (u16, u16) = (26, 72);

/// Whether this is the animation number of an idle move.
pub(super) fn is_idle_move(action: u16) -> bool {
    action == IDLE_MOVES.0 || action == IDLE_MOVES.1
}

/// Whether a character stands ready after this clip rather than relaxed
/// (0x45010d): after a swing, a blow, a cast, a walk and a turn in place.
fn ready_after(clip: &str) -> bool {
    matches!(
        clip,
        STANDING_CLIP | "P03" | "L01" | "T04" | "T05" | "T06" | "T07" | "T08" | "T09"
    ) || clip.starts_with(['C', 'D'])
}

/// When a character may relax.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Calm {
    /// The seconds since it last moved or last might have made an idle move.
    /// Nothing else starts them over: not a swing, a blow or a cast.
    still: f32,
    /// The seconds its last swing still keeps it ready.
    ready: f32,
}

impl Calm {
    /// Carries it on by `dt` seconds, in which the character may have `swung`.
    /// True when an idle move may come now. One `held` off, as while ducking
    /// or turning in place, waits for the end of that, as it does for the end
    /// of a swing's ten seconds.
    pub(super) fn follow(&mut self, dt: f32, moving: bool, held: bool, swung: bool) -> bool {
        self.ready = if swung {
            READY_AFTER_SWING
        } else {
            (self.ready - dt).max(0.0)
        };
        self.still = if moving { 0.0 } else { self.still + dt };
        let due = self.still > BEAT && !held && self.ready == 0.0;
        if due {
            self.still = 0.0;
        }
        due
    }

    /// The stance the character takes after the clip it showed; the ready one
    /// for a model without the other.
    pub(super) fn stance_after(
        self,
        clip: &str,
        has: impl Fn(&str) -> bool,
    ) -> (&'static str, bool) {
        let relaxed = self.ready == 0.0 && !ready_after(clip) && has(RELAXED_CLIP);
        (if relaxed { RELAXED_CLIP } else { STANDING_CLIP }, false)
    }
}

/// The idle move a character standing in `stance` makes on a roll of 1 to
/// 100, if any: a chance of one in four, and of one in a hundred for a pet.
/// A model without the relaxed stance's move makes the other.
pub(super) fn idle_move(
    stance: &str,
    pet: bool,
    roll: u64,
    has: impl Fn(&str) -> bool,
) -> Option<u16> {
    let (from_ready, from_relaxed) = IDLE_MOVES;
    if roll <= if pet { 99 } else { 75 } {
        return None;
    }
    let has = |action| super::action_clip(action).is_some_and(&has);
    match stance {
        RELAXED_CLIP if has(from_relaxed) => Some(from_relaxed),
        STANDING_CLIP | RELAXED_CLIP if has(from_ready) => Some(from_ready),
        _ => None,
    }
}

/// How fast a spawn's idle moves play, times their own speed: faster for the
/// creatures of three races (0x44fa8f).
pub(super) fn idle_speed(spawn: Option<&eq_client_core::SpawnState>) -> f32 {
    let fast = spawn.is_some_and(|spawn| {
        spawn.kind == eq_client_core::SpawnKind::Npc && matches!(spawn.race, 49 | 158 | 196)
    });
    if fast { 1.5 } else { 1.0 }
}

/// A random number from 1 to 100.
pub(super) fn roll() -> u64 {
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
        % 100
        + 1
}
