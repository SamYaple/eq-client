//! The player's auto attack, as this client asked for it.
//!
//! The session follows only the toggles it is sent, and answers none. So the
//! client itself says whether auto attack is on, from what left for the
//! session and from what ends an attack here. Nothing in it says the server
//! accepted a toggle.
use super::{ClientWorld, Reset};
use crate::{
    PostureState,
    inventory::{Inventory, InventorySlot},
};
use std::time::{Duration, Instant};

/// How long an assist answer waits for its target to take before Attack
/// On Assist lets it go: the program starts the attack in the same step it
/// sets the target (0x45f40a, read R49-8 d), and a front end sets the target
/// within a frame or two.
const ASSIST_ATTACK_WAIT: Duration = Duration::from_secs(1);

/// The player's auto attack.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AutoAttack {
    /// Whether this client last asked the server to auto-attack.
    on: bool,
    /// How far each hand is through its swing while auto attack is on with
    /// no one to swing at.
    idle: IdleSwings,
    /// The zone session auto attack was asked of.
    session_id: Option<u64>,
    /// Auto attack the client turned off on its own, as the player stopped
    /// standing or died, whose off has not left yet: the session follows
    /// only a toggle it was sent, so the off goes again until it leaves.
    off_unsent: bool,
    /// The unsent off says nothing when it leaves: the Feign Death press
    /// turns auto attack off without a line (read R19b 3; the 0x117 line of
    /// its second call is not modelled, recording checklist 6.455).
    off_quiet: bool,
    /// The last auto attack toggle that left for a session. The Titanium
    /// program's character tick (0x422198) sends `OP_AutoAttack` whenever
    /// its flag differs from the last value it sent (\[0x79db92\], which
    /// only the tick writes), so a zone change that turned the flag off
    /// sends the off on the first tick in play (read R49-32). Nothing else
    /// writes it, so it outlasts a camp and a new login in the same run.
    /// None until a toggle has left.
    last_sent: Option<bool>,
    /// The assist answers seen ([`ClientWorld::assist_answer`]).
    seen_assists: u32,
    /// Explicit attack-on intent, independent of duplicate packet suppression.
    intent: u64,
    /// The spawn an assist answer named while Attack On Assist was on, and
    /// when: auto attack starts once the target is that spawn.
    assisted: Option<(u16, Instant)>,
}

impl AutoAttack {
    /// Whether auto attack is on.
    #[must_use]
    pub const fn on(&self) -> bool {
        self.on
    }

    /// Whether it is on and was asked for in this admission: only then may
    /// it drive positioning or music.
    #[must_use]
    pub fn requested_in(&self, session: Option<u64>) -> bool {
        self.on && session.is_some() && self.session_id == session
    }

    /// Counts the player's own asks to attack, so a repeated one is told
    /// from the attack going on.
    #[must_use]
    pub const fn intent(&self) -> u64 {
        self.intent
    }

    /// Forgets the admission's requests, keeping only the tick's comparison.
    /// From the Titanium program (0x422198, read R49-32), only its character
    /// tick writes \[0x79db92\], so it outlasts a camp and a new login in the
    /// same run. A fresh client still starts with no toggle sent.
    fn reset(&mut self) {
        *self = Self {
            last_sent: self.last_sent,
            ..Self::default()
        };
    }

    /// Turns auto attack off without a line, as the Titanium Feign Death
    /// press does. The off still goes to the session, which follows only a
    /// toggle it was sent; whatever the program's own sender does is unread
    /// (recording checklist 6.455).
    const fn end_quietly(&mut self) {
        if self.on {
            self.on = false;
            self.off_unsent = true;
            self.off_quiet = true;
        }
    }

    /// Follows a reset of the world and news that ended the attack.
    pub(super) fn news(&mut self, reset: Option<Reset>, ended: bool) {
        if ended {
            self.end_quietly();
        }
        if matches!(
            reset,
            Some(Reset::Entered | Reset::Camped | Reset::Lost { ended: true, .. })
        ) {
            self.reset();
        }
    }

    /// A new zone session starts with auto attack off. The Titanium
    /// program's zone change turns it off without a word or a send
    /// (0x4a7cd3 and 0x4a861d call 0x4a2f7a(0)), and its tick then sends
    /// the off, quietly, once the player is in play in the new zone, if the
    /// last value sent was on (read R49-32). `tick_sends` says the installed
    /// client's tick does that. The Mac-era and `RoF2` programs' ticks are
    /// unread, so they send nothing, as before (checklist 6.625).
    fn follow_session(&mut self, session_id: Option<u64>, tick_sends: bool) {
        if self.session_id != session_id {
            self.session_id = session_id;
            self.on = false;
            self.off_unsent = tick_sends && self.last_sent == Some(true);
            self.off_quiet = self.off_unsent;
            self.idle = IdleSwings::default();
        }
    }
}

impl ClientWorld {
    /// The player's auto attack.
    #[must_use]
    pub const fn attack(&self) -> &AutoAttack {
        &self.attack
    }

    /// Follows the zone session and the server's assist answers, before the
    /// player's own asks this frame. `tick_sends` says the installed client's
    /// tick sends an off left over from the last zone.
    ///
    /// A new assist answer that names a target arms Attack On Assist when
    /// `assist` says that option is on: the answer that sets the target
    /// starts auto attack. The program's attack block \[0x92384c\] is unread;
    /// the attack press's own refusals stand in for it (checklist 6.490).
    pub fn follow_attack(&mut self, tick_sends: bool, assist: bool, now: Instant) {
        self.attack.follow_session(self.session_id, tick_sends);
        let (answers, named) = self.assist_answer();
        if self.attack.seen_assists != answers {
            self.attack.seen_assists = answers;
            self.attack.assisted = named.filter(|_| assist).map(|id| (id, now));
        }
    }

    /// Ends an attack the player can no longer make: dead, out of the world,
    /// or, where the generation's program ends it so, not standing.
    ///
    /// Titanium keeps attacking through a sit, a duck or a lie, the server
    /// deciding the swings (read R19cd 3); its Feign Death press turns auto
    /// attack off on its own. The Mac-era client's program is unread, so it
    /// keeps the earlier rule and stops attacking when the player stops
    /// standing (checklist 6.455). Received target death or despawn ends the
    /// attack as the news is applied. Plain target changes have a separate
    /// native tick rule.
    pub fn end_attack(&mut self) {
        let live = self.connected && !self.is_dead();
        let sits = self.generation.posture_ends_attack()
            && self.player().is_some_and(|player| {
                self.posture(player.spawn_id)
                    .is_some_and(|posture| posture != PostureState::Standing)
            });
        if self.attack.on && (!live || sits) {
            self.attack.on = false;
            self.attack.off_unsent = self.connected;
        }
    }

    /// Whether an off waits to be sent. Only in play: the program's tick runs
    /// there (read R49-32).
    #[must_use]
    pub const fn attack_off_waits(&self) -> bool {
        self.attack.off_unsent && self.connected
    }

    /// The off that waited left. Whether the player is told of it.
    pub fn attack_off_left(&mut self) -> bool {
        self.attack.off_unsent = false;
        self.attack.last_sent = Some(false);
        !std::mem::take(&mut self.attack.off_quiet)
    }

    /// The session cannot be attacking on this connection, so no off waits.
    pub const fn attack_off_void(&mut self) {
        self.attack.off_unsent = false;
        self.attack.off_quiet = false;
    }

    /// Whether the assist answer's target, armed under Attack On Assist, has
    /// just taken, so the attack starts now: not on the player, not already
    /// attacking. The arm ends when it takes or after a second.
    pub fn take_assisted_attack(&mut self, now: Instant) -> bool {
        let Some((id, since)) = self.attack.assisted else {
            return false;
        };
        if now.saturating_duration_since(since) > ASSIST_ATTACK_WAIT {
            self.attack.assisted = None;
            return false;
        }
        if self.target().selected != Some(id) {
            return false;
        }
        self.attack.assisted = None;
        !self.attack.on && self.player().is_some_and(|player| player.spawn_id != id)
    }

    /// The player's toggle left for the session.
    pub fn attack_sent(&mut self, on: bool) {
        self.attack.on = on;
        self.attack.last_sent = Some(on);
        self.attack.idle = IdleSwings::default();
    }

    /// The player themselves asked to attack, whether or not a toggle left.
    pub const fn attack_meant(&mut self) {
        self.attack.intent = self.attack.intent.saturating_add(1);
    }

    /// Moves the hands `seconds` on through swings at no one, and says how
    /// many came due: at most one a hand. A bare hand swings in this many
    /// tenths of a second.
    pub fn idle_swings(&mut self, seconds: f32, bare_hand_tenths: u32) -> usize {
        let delays = swing_delays(&self.inventory, bare_hand_tenths);
        self.attack.idle.advance(seconds, delays)
    }

    /// The hands swing at someone, or not at all.
    pub fn rest_hands(&mut self) {
        self.attack.idle = IdleSwings::default();
    }
}

/// How far the primary and secondary hands are through their swings, in
/// seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct IdleSwings([f32; 2]);

impl IdleSwings {
    /// Moves each hand `seconds` on through a swing of its delay, if it
    /// swings, and says how many swings came due: at most one a hand.
    fn advance(&mut self, seconds: f32, delays: [Option<f32>; 2]) -> usize {
        let mut due = 0;
        for (elapsed, delay) in self.0.iter_mut().zip(delays) {
            let Some(delay) = delay.filter(|delay| delay.is_finite() && *delay > 0.0) else {
                *elapsed = 0.0;
                continue;
            };
            *elapsed += seconds.max(0.0);
            if *elapsed >= delay {
                *elapsed = (*elapsed - delay) % delay;
                due += 1;
            }
        }
        due
    }
}

/// How long each hand's swing takes, in seconds: the primary's weapon's
/// delay, or the bare hand's with none; the secondary's weapon's, with no
/// swing there without one. An item's delay is in tenths of a second, as
/// the program's strike timer takes it; haste is not applied (recording
/// checklist 6.356).
fn swing_delays(inventory: &Inventory, bare_hand_tenths: u32) -> [Option<f32>; 2] {
    let delay = |slot: i32| {
        let item = inventory.items().get(&InventorySlot(slot))?;
        let stat = item
            .details
            .stats
            .iter()
            .find(|stat| stat.label == "Delay")?;
        u16::try_from(stat.value)
            .ok()
            .filter(|tenths| *tenths > 0)
            .map(|tenths| f32::from(tenths) / 10.0)
    };
    #[allow(clippy::cast_precision_loss)] // A few hundred at most.
    let bare = bare_hand_tenths as f32 / 10.0;
    [Some(delay(13).unwrap_or(bare)), delay(14)]
}

#[cfg(test)]
mod tests;
