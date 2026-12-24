//! News about the session's course: the worlds and characters on offer,
//! admissions, the motion the session allows, transfers between zones, and
//! camping.
use super::{Changes, ClientWorld, Ignored, MotionGrant, Moved, Notice, Reset, Vitals};
use crate::{
    CampStatus, Capability, CharacterChoice, PlayerState, WorldPosition, ZoneOffer, ZoneRejection,
    servers::{ServerChoice, ServerRefusal},
    zones::ZoneDescription,
};
use std::time::Instant;

impl ClientWorld {
    /// The login server listed these worlds for the player to choose from.
    pub(super) fn servers_offered(
        &mut self,
        selection_id: u64,
        servers: &[ServerChoice],
        changes: &mut Changes,
    ) {
        self.login.servers_offered(selection_id, servers);
        changes.servers = true;
    }

    /// The login server refused the world chosen from its list, which stays
    /// up for another choice. A refusal for an older list changes nothing.
    pub(super) fn server_refused(
        &mut self,
        selection_id: u64,
        refusal: &ServerRefusal,
        changes: &mut Changes,
    ) {
        if self.login.server_refused(selection_id, refusal) {
            changes.servers = true;
        } else {
            changes.ignore(Ignored::Earlier);
        }
    }

    /// The world server offered these characters to play: the login
    /// server's list is done with.
    pub(super) fn offered(
        &mut self,
        offer: (u64, u64),
        characters: &[CharacterChoice],
        rules: (
            Option<crate::creation::Rules>,
            Option<crate::deletion::Rules>,
        ),
        changes: &mut Changes,
    ) {
        if !self.login.characters_offered(offer, characters, rules) {
            changes.ignore(Ignored::Earlier);
            return;
        }
        // A character list is a fresh character-selection boundary, including
        // one reached without a camp-completion event.
        self.guild.forget();
        changes.characters = true;
    }

    /// The world answered a character the player asked for: a refusal is
    /// news for the player, and a creation comes with the new list.
    pub(super) fn created(
        &mut self,
        name: &str,
        outcome: crate::creation::CreationOutcome,
        changes: &mut Changes,
    ) {
        self.login.created(name, outcome);
        if outcome != crate::creation::CreationOutcome::Created {
            changes.notices.push(Notice::CreationRefused {
                name: name.to_owned(),
                outcome,
            });
        }
    }

    /// A zone header, at entry or sent again mid-zone, sets the far clip to
    /// its maximum clip when it gives one, and keeps its minimum clip.
    pub(super) fn described(&mut self, description: &ZoneDescription) {
        self.place.described(description);
    }

    /// A new admission replaces the old one and its zone.
    pub(super) fn entered(
        &mut self,
        (capabilities, choices, session_id): (&[Capability], &[Capability], u64),
        (zone, zone_id, far_clip): (&str, u16, Option<f32>),
        player: &PlayerState,
        now: Instant,
    ) -> Changes {
        let roster = if self.guild_follows_transfer(player, zone_id, session_id) {
            self.guild.take_roster()
        } else {
            None
        };
        let mut changes = self.reset(Reset::Entered);
        if let Some(roster) = roster {
            self.guild.restore_roster(roster);
        }
        changes.entered = true;
        self.capabilities = capabilities.to_vec();
        self.choices = choices.to_vec();
        self.session_id = Some(session_id);
        self.zone.entry_stage = crate::world::zone::EntryStage::Receiving;
        self.target.accepts_updates = true;
        self.zone.pet_buffs.accepts_staged_entry = true;
        self.place.entered(zone, zone_id, far_clip);
        self.zone.doors.set_zone(zone_id);
        changes
            .notices
            .push(Notice::Arrived(self.zone_long_name().to_owned()));
        self.vitals = Vitals {
            mana: Some(player.mana),
            endurance: player.endurance,
            ..Vitals::default()
        };
        let titanium = crate::generations::dialect(self.generation).keeps_gem_clocks;
        let early = self
            .server_rules
            .is_some_and(|rules| rules.gem_press.value.within_cast_time());
        let rule = match (early, titanium) {
            (true, _) => super::gems::Rule::EarlyStart,
            (false, true) => super::gems::Rule::Program,
            (false, false) => super::gems::Rule::Spell,
        };
        self.casting.gems = super::gems::Gems::restore(
            rule,
            &player.memorized_spells,
            player.spell_refresh_ms,
            now,
        );
        // Titanium Bards use the program's recovery rule. Other dialects
        // retain the existing session capability policy.
        self.casting.bard_refresh = player.class == Some(super::casting::BARD)
            && (titanium || self.can(crate::Capability::BardRefreshTimers));
        self.displayed_level = Some(player.level);
        self.player = Some(player.clone());
        changes
    }

    /// The session granted calibrated motion, or withdrew it, for this
    /// admission.
    pub(super) fn grant_motion(&mut self, grant: MotionGrant, changes: &mut Changes) {
        self.moving.granted(grant);
        changes.motion = true;
    }

    /// The session sent the player's own move, or refused it.
    pub(super) fn motion_sent(
        &mut self,
        created: Instant,
        position: WorldPosition,
        refused: Option<&String>,
        changes: &mut Changes,
    ) {
        match self.player.as_mut() {
            Some(player) if self.connected && !self.dying.dead() => {
                player.position = position;
                changes.moved = Some(Moved {
                    created,
                    position,
                    refused: refused.cloned(),
                });
            }
            _ => changes.ignore(self.out_of_phase().unwrap_or(Ignored::NotAdmitted)),
        }
    }

    /// The server offered a transfer: the zone stays until the next
    /// admission.
    pub(super) fn transfer(&mut self, offer: &ZoneOffer) -> Changes {
        self.transfers.offered(offer);
        self.connected = false;
        self.reset(Reset::Zoning {
            to_bind: offer.to_bind,
        })
    }

    /// The server refused the transfer the player asked for.
    pub(super) fn transfer_refused(&mut self, reason: ZoneRejection, changes: &mut Changes) {
        self.transfers.withdraw_offer();
        self.connected = !self.dying.dead();
        // The admission goes on, so the session's word on targets counts again.
        self.target.accepts_updates = self.connected;
        changes.notices.push(Notice::TransferRefused(reason));
    }

    /// Apply the received placement to the same admitted character only.
    pub(super) fn same_zone_relocated(
        &mut self,
        relocation: crate::SameZoneRelocation,
        now: Instant,
        changes: &mut Changes,
    ) {
        if self.session_id != Some(relocation.session_id)
            || !self.in_world()
            || !self.is_player(relocation.spawn_id)
        {
            changes.ignore(
                self.out_of_admission(relocation.session_id)
                    .unwrap_or(Ignored::AboutAnother),
            );
            return;
        }
        self.position(
            relocation.spawn_id,
            (relocation.position, [0.0; 3], 0.0),
            now,
            changes,
        );
        changes.same_zone_relocation = true;
        // The server placed the player, so the session holds no arrival
        // aboard any longer (it forgets the boat on a zone command).
        self.zone.arrival = None;
        self.transfers.relocated(relocation);
    }

    /// Apply the movement worker's local safe placement in the same admission.
    pub(super) fn underworld_return(
        &mut self,
        spawn_id: u16,
        from: crate::WorldPosition,
        landing: crate::WorldPosition,
        now: Instant,
        changes: &mut Changes,
    ) {
        if !self.in_world() {
            changes.ignore(self.out_of_phase().unwrap_or(Ignored::Unexpected));
            return;
        }
        let Some(player) = self
            .player
            .as_mut()
            .filter(|player| player.spawn_id == spawn_id && player.position == from)
        else {
            changes.ignore(Ignored::Unexpected);
            return;
        };
        player.position = landing;
        self.zone.moved(spawn_id, (landing, [0.; 3], 0.), now);
        self.zone.arrival = None;
        changes.underworld_return = Some(landing);
        changes.notices.push(Notice::ProgramLine {
            string_id: 1279,
            arguments: vec![
                self.zone_long_name().into(),
                format!("{:.3}", from.x),
                format!("{:.3}", from.y),
                format!("{:.3}", from.z),
            ],
            lines: Vec::new(),
            said: "Moved to the zone safe point.".into(),
        });
    }

    /// Apply a pad landing to the current motion owner without recording a
    /// received server placement.
    pub(super) fn local_pad_crossed(
        &mut self,
        crossing: crate::LocalPadCrossing,
        now: Instant,
        changes: &mut Changes,
    ) {
        if self.session_id != Some(crossing.session_id) || !self.in_world() {
            changes.ignore(
                self.out_of_admission(crossing.session_id)
                    .unwrap_or(Ignored::Unexpected),
            );
            return;
        }
        if self.transfers.pad_is_stale(crossing) {
            changes.ignore(Ignored::ByDesign);
            return;
        }
        let Some(player) = self.player.as_mut().filter(|player| {
            player.spawn_id == crossing.spawn_id && player.position == crossing.entry
        }) else {
            changes.ignore(Ignored::Unexpected);
            return;
        };
        player.position = crossing.landing;
        self.zone
            .moved(crossing.spawn_id, (crossing.landing, [0.0; 3], 0.0), now);
        self.transfers.pad_crossed(crossing);
        changes.local_pad = Some(crossing);
    }

    /// Completes only the exact locally pending pad, never a server placement.
    pub(super) fn local_pad_completed(
        &mut self,
        completed: crate::LocalPadCompletion,
        now: Instant,
        changes: &mut Changes,
    ) {
        let crossing = completed.crossing;
        if self.session_id != Some(crossing.session_id)
            || !self.in_world()
            || !self.transfers.pad_awaits(crossing)
        {
            changes.ignore(
                self.out_of_admission(crossing.session_id)
                    .unwrap_or(Ignored::Unexpected),
            );
            return;
        }
        let Some(player) = self.player.as_mut().filter(|player| {
            player.spawn_id == crossing.spawn_id && player.position == crossing.landing
        }) else {
            changes.ignore(Ignored::Unexpected);
            return;
        };
        player.position = completed.position;
        self.zone
            .moved(crossing.spawn_id, (completed.position, [0.0; 3], 0.0), now);
        self.transfers.pad_settled();
        changes.local_pad_completed = Some(completed);
    }

    /// Camping began, went on, or stopped; once camped, the character is
    /// gone.
    pub(super) fn camp_news(&mut self, status: &CampStatus, now: Instant) -> Changes {
        let to = self.camping.destination();
        let outcome = match status {
            CampStatus::Camped => Some(crate::camp::CampOutcome::LogoutReply),
            CampStatus::ClosedWithoutReply => Some(crate::camp::CampOutcome::LocalDeadline),
            CampStatus::ServerClosedWithoutReply => {
                Some(crate::camp::CampOutcome::ServerClosedWithoutReply)
            }
            _ => None,
        };
        if let Some(outcome) = outcome {
            let completion = crate::camp::Completion {
                admission_id: self.session_id,
                destination: to,
                outcome,
            };
            let mut changes = self.reset(Reset::Camped);
            self.camping.completed(completion);
            if outcome != crate::camp::CampOutcome::LogoutReply {
                changes.notices.push(Notice::Camp(status.clone()));
            }
            return changes;
        }
        self.camping.apply(status, now);
        Changes {
            notices: vec![Notice::Camp(status.clone())],
            ..Changes::default()
        }
    }
}
