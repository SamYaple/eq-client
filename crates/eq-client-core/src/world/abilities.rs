//! The player's abilities: which they have, by the skills the server counts,
//! and the recovery timers the session started for them. [`Abilities`] owns
//! the timers and the server type's offer.
use super::{Changes, ClientWorld, Notice};
use crate::{
    abilities::{Ability, AskAnswer, AskOutcome, Recovery},
    bind_wound::BindWoundUpdate,
    money::Coin,
};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// What the world keeps of the character's abilities.
#[derive(Default)]
pub(super) struct Abilities {
    /// When each ability timer the session started runs out; servers keep
    /// them across zones.
    timers: BTreeMap<Recovery, Instant>,
    /// The local Hide button remembers the position where hiding started.
    /// World invisibility and skill reuse are independent.
    pub(super) hide_origin: Option<crate::WorldPosition>,
    /// The abilities the server type offers, once the session says.
    offered: Option<Vec<Ability>>,
}

impl Abilities {
    /// Whether the server type offers the ability. Before the session
    /// says, all are.
    fn offers(&self, ability: Ability) -> bool {
        self.offered
            .as_ref()
            .is_none_or(|offered| offered.contains(&ability))
    }

    /// The session said which abilities the server type offers.
    pub(super) fn offer(&mut self, offered: &[Ability]) {
        self.offered = Some(offered.to_vec());
    }

    /// How long until the ability's recovery timer runs out, while it runs.
    fn wait(&self, ability: Ability, now: Instant) -> Option<Duration> {
        let ready = self.timers.get(&ability.recovery()?)?;
        Some(ready.saturating_duration_since(now)).filter(|wait| !wait.is_zero())
    }

    /// The server released a recovery group.
    fn release(&mut self, recovery: Recovery) {
        self.timers.remove(&recovery);
    }

    /// The session started a recovery group's timer.
    fn start(&mut self, recovery: Recovery, ready: Instant) {
        self.timers.insert(recovery, ready);
    }

    /// The character left the world, and its timers and offer with it.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }
}

/// The compass point a heading faces, clockwise from north (0) to
/// north-west (7). EQ headings turn the other way, west at 128 of 512.
fn compass(heading: f32) -> u8 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a heading rounded to one of eight points"
    )]
    let point = (heading.rem_euclid(512.0) / 64.0).round() as u8 % 8;
    (8 - point) % 8
}

/// A kind of coin in the client's words.
const fn coin_words(coin: Coin) -> &'static str {
    match coin {
        Coin::Platinum => "platinum",
        Coin::Gold => "gold",
        Coin::Silver => "silver",
        Coin::Copper => "copper",
    }
}

/// Local Hide messages use the installed skill text and colour.
fn hide_feedback(id: u32) -> Notice {
    Notice::ServerString {
        id,
        arguments: Vec::new(),
        message_type: Some(270),
    }
}

impl ClientWorld {
    /// Whether Titanium input is waiting for an ability reply in the current zone.
    /// The session ends that wait after 10 seconds, where the program's lasts
    /// until the answer (labelled departure `skill-reply-limit`).
    #[must_use]
    pub fn ability_reply_pending(&self) -> bool {
        crate::generations::dialect(self.generation).waits_for_ability_reply
            && (self.zone.pending_asks > 0)
    }

    /// Whether the installed program displays local Hide and Sneak cancellation.
    pub(super) const fn displays_stealth(&self) -> bool {
        crate::generations::dialect(self.generation).displays_stealth
    }

    /// Selected state for a stealth skill on the Actions window, independently of reuse.
    #[must_use]
    pub fn stealth_button_down(&self, ability: Ability) -> bool {
        self.in_world()
            && self.displays_stealth()
            && match ability {
                Ability::Hide => self.abilities.hide_origin.is_some(),
                Ability::Sneak => self.player.as_ref().is_some_and(|p| p.appearance.sneaking),
                _ => false,
            }
    }

    /// Check the admitted player's accepted steps and authoritative placements.
    /// Hide compares whole coordinates with the original spot, even if the
    /// player got here in a series of small steps.
    pub(super) fn check_hide_movement(&mut self, news: &mut Changes) {
        let Some(origin) = self.abilities.hide_origin else {
            return;
        };
        if !self.in_world() || !self.displays_stealth() {
            return;
        }
        let Some(position) = news.placed.or_else(|| {
            news.moved
                .as_ref()
                .filter(|step| step.refused.is_none())
                .map(|step| step.position)
        }) else {
            return;
        };
        let Some(player) = self.player.as_ref() else {
            return;
        };
        if player.class == Some(9) && player.appearance.sneaking {
            return;
        }
        let distance = |a: f32, b: f32| (a.trunc() - b.trunc()).abs();
        if distance(position.x, origin.x) >= 1.0
            || distance(position.y, origin.y) >= 1.0
            || distance(position.z, origin.z) > 5.0
        {
            self.abilities.hide_origin = None;
            news.notices.push(hide_feedback(12682));
        }
    }

    pub(super) fn end_stealth(&mut self, news: &mut Changes) {
        use eq_network_game::appearance::AppearanceChange;
        if !self.in_world() {
            return;
        }
        // Titanium's cancel handler tests these independently, Hide before Sneak.
        for (ability, id) in [(Ability::Hide, 12337), (Ability::Sneak, 12338)] {
            if self.stealth_button_down(ability) {
                news.notices.push(Notice::ServerString {
                    id,
                    arguments: Vec::new(),
                    message_type: Some(273),
                });
            }
        }
        self.abilities.hide_origin = None;
        if let Some(player) = self.player.as_mut() {
            player
                .appearance
                .apply_update(&AppearanceChange::Sneaking(false));
            if let Some(spawn) = self.zone.spawns.get_mut(&player.spawn_id) {
                spawn
                    .state
                    .apply_appearance(&AppearanceChange::Sneaking(false));
            }
        }
    }

    /// The abilities the player has, strikes and taunt first.
    #[must_use]
    pub fn abilities(&self) -> Vec<Ability> {
        let Some(player) = self.player.as_ref() else {
            return Vec::new();
        };
        let skills = player.skills.as_deref().unwrap_or_default();
        Ability::ALL
            .into_iter()
            .filter(|ability| {
                if crate::generations::dialect(self.generation).mac_ability_table {
                    crate::abilities::eqmac::known(*ability, skills, player.race, player.class)
                } else {
                    ability.known(skills, player.race)
                }
            })
            .collect()
    }

    /// Whether the server type offers the ability; one it does not is shown
    /// greyed, and the session refuses it. Before the session says, all are.
    #[must_use]
    pub fn ability_offered(&self, ability: Ability) -> bool {
        self.abilities.offers(ability)
    }

    /// How long until the ability's recovery timer runs out, while it runs.
    #[must_use]
    pub fn ability_wait(&self, ability: Ability, now: Instant) -> Option<Duration> {
        self.abilities.wait(ability, now)
    }

    /// The server released the named skill's recovery group. Unknown skills
    /// cannot release unrelated abilities. A reset does not imply success.
    pub(super) fn skill_ready(&mut self, skill: u32) {
        if let Some(recovery) = Ability::from_skill(skill)
            .filter(|ability| {
                !crate::generations::dialect(self.generation).mac_ability_table
                    || crate::abilities::eqmac::SUPPORTED.contains(ability)
            })
            .and_then(Ability::recovery)
        {
            self.abilities.release(recovery);
        }
    }

    /// The session used an ability and started its timer, with the
    /// official client's line for it where it has one.
    pub(super) fn ability_used(
        &mut self,
        (ability, ready_in, string_id): (Ability, Duration, Option<u32>),
        now: Instant,
        changes: &mut Changes,
    ) {
        if ability == Ability::Hide && self.displays_stealth() {
            self.abilities.hide_origin = self.player.as_ref().map(|player| player.position);
            if string_id.is_none() {
                changes.notices.push(hide_feedback(12425));
            }
        }
        if let Some(recovery) = ability.recovery() {
            self.abilities.start(recovery, now + ready_in);
        }
        if let Some(string_id) = string_id {
            changes.notices.push(Notice::ProgramLine {
                string_id,
                arguments: Vec::new(),
                lines: Vec::new(),
                said: format!("{}: used", ability.name()),
            });
        }
        if ability == Ability::Tracking {
            self.tracking_pressed();
        }
        // The press lies down, turns auto attack off and feigns, in that
        // order (Titanium read R19 a); the session tells the press after
        // its request has gone.
        changes.attack_ended |=
            ability == Ability::FeignDeath && self.generation.lying().press_ends_attack;
        // The client says where the player faces; servers say nothing.
        if ability == Ability::SenseHeading
            && let Some(player) = self.player.as_ref()
        {
            changes
                .notices
                .push(Notice::Heading(compass(player.position.heading)));
        }
    }

    /// The answer to a beg or a pick, in the official client's line; the
    /// session tells the coins it brought separately.
    pub(super) fn ask_answered(answer: &AskAnswer, changes: &mut Changes) {
        let (string_id, arguments) = answer.line();
        let ability = answer.ability.name();
        let said = match &answer.outcome {
            AskOutcome::Failed => format!("{ability}: nothing"),
            AskOutcome::Coins { coin, amount } => {
                format!("{ability}: {amount} {}", coin_words(*coin))
            }
            AskOutcome::Item(name) => format!("{ability}: {name}"),
        };
        changes.notices.push(Notice::ProgramLine {
            string_id,
            arguments,
            lines: Vec::new(),
            said,
        });
    }

    /// Bandaging outcomes leave the session's button recovery running.
    pub(super) fn bind_wound(update: &BindWoundUpdate, changes: &mut Changes) {
        if !matches!(update, BindWoundUpdate::Unlocked) {
            changes.notices.push(Notice::BindWound(update.clone()));
        }
    }
}
