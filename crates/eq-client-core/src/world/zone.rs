//! What a zone holds around the player: its spawns and what is known about
//! them, its doors and ground objects, and the corpse or merchant the player
//! is dealing with. All of it is the zone's, so leaving the zone forgets it
//! in one step.
use super::{Ignored, Notice, Spawn, trade::Trade};
use crate::{
    PostureState, SpawnKind, SpawnState, WorldPosition,
    combat::ConColor,
    control::Charm,
    doors::DoorTable,
    ground::Objects,
    outfit::{Features, WearChange},
};
use std::{collections::BTreeMap, time::Instant};

/// One admission's received exit mapping and pads, and their publication state.
#[derive(Default)]
pub(super) struct LineZones {
    pub(super) destinations: BTreeMap<u32, u16>,
    pub(super) pads: crate::PadLines,
    pub(super) revision: u64,
}

/// Whether the player's visible health still comes from the own-spawn packet.
#[derive(Default)]
pub(super) enum PlayerHealthSource {
    /// Initial snapshot, which can contain a placeholder rather than health.
    #[default]
    ZoneEntry,
    /// An explicit health update or death in this admission.
    Update,
}

/// Whether ordered admission facts may arrive before the connection event.
#[derive(Default, PartialEq, Eq)]
pub(super) enum EntryStage {
    #[default]
    Closed,
    Receiving,
}

struct ObjectClick {
    admission: u64,
    actor: u16,
    object: crate::ground::GroundObject,
    sent: Instant,
}
struct ObjectClickGrant {
    admission: u64,
    actor: u16,
    object: crate::ground::GroundObject,
    closing: bool,
}

/// Tracks generic clicks for one admission. An ambiguous or exhausted
/// history cannot authorize another container view.
#[derive(Default)]
pub(super) struct ObjectClicks {
    pending: BTreeMap<u32, Option<ObjectClick>>,
    exhausted: bool,
    grant: Option<ObjectClickGrant>,
}

impl ObjectClicks {
    fn invalidate_pending(&mut self) {
        for click in self.pending.values_mut() {
            *click = None;
        }
    }

    pub(super) fn supersede(&mut self) {
        self.invalidate_pending();
        self.grant = None;
    }

    pub(super) fn close(&mut self, closing: Option<u32>) {
        if let Some(grant) = &mut self.grant
            && closing == Some(grant.object.drop_id)
        {
            grant.closing = true;
        }
        self.invalidate_pending();
    }
}

/// The zone's contents, as the server described them.
#[derive(Default)]
pub(super) struct Zone {
    /// Outstanding Begging and Pick Pockets replies reported by this admission.
    pub(super) pending_asks: u32,
    /// Received form of the local model. The profile retains the player's character race.
    pub(super) player_form: Option<(u32, u32, f32)>,
    pub(super) entry_stage: EntryStage,
    pub(super) player_health_source: PlayerHealthSource,
    /// The titles and suffixes the latest list in this zone offered.
    pub(super) titles: Option<Vec<eq_network_game::names::TitleChoice>>,
    pub(super) spawns: BTreeMap<u16, Spawn>,
    /// Resolved on receipt. Replacing or removing that actor clears it.
    pub(super) target_of_target: Option<u16>,
    pub(super) boat_control: crate::boats::ControlState,
    pub(super) boat_notice: Option<crate::boats::ControlBoat>,
    /// How the player is arriving aboard, as the session last said: held
    /// while aboard or waiting, settled once placed or at the safe point.
    pub(super) arrival: Option<crate::boats::riders::Arrival>,
    pub(super) carriers: eq_network_game::movement::Carriers,
    pub(super) sees_invisible: bool,
    /// Level colors the server reported for spawns the player considered.
    pub(super) considered: BTreeMap<u16, ConColor>,
    /// The player's own posture, which the zone's spawns do not carry.
    pub(super) player_posture: Option<PostureState>,
    /// The player holds a Feign Death standing (Move While Feigned, 6.454),
    /// as the session last said; a new admission starts with none.
    pub(super) feign_held: bool,
    pub(super) doors: DoorTable,
    /// Received destination zones by authored reference and their admission state.
    pub(super) line_zones: LineZones,
    pub(super) objects: Objects,
    /// The corpse and the merchant are the zone's.
    pub(super) trade: Trade,
    /// How the zone's sky and fog look, once the zone says.
    pub(super) sky: Option<crate::clock::ZoneSky>,
    /// The last weather report in this admission.
    pub(super) weather: Option<crate::clock::Weather>,
    /// Accepted weather reports, including repeated equal values, in this zone.
    pub(super) weather_revision: u64,
    /// The player's pet's buffs, as the server last said.
    pub(super) pet_buffs: super::pet_buffs::PetWindow,
    /// The session's identity for this admission's currently owned pet.
    pub(super) own_pet: Option<crate::pets::PetIdentity>,
    /// The track window and the spawn followed.
    pub(super) tracking: super::tracking::TrackWindow,
    /// The guildmaster the player is training with, and what they teach.
    pub(super) training: Option<crate::training::TrainingOffer>,
    /// A submitted practice or level change invalidated the admitted point count.
    pub(super) training_points_uncertain: bool,
    /// Native practiced subjects: received updates print independently of
    /// the locally held value. Reset with the admission, not as a receipt.
    pub(super) native_practice_skills: std::collections::BTreeSet<u32>,
    /// The world container the player asked to open, until the server
    /// answers.
    pub(super) asked_container: Option<super::waits::AskedContainer>,
    /// Generic object requests and their alternate container grant.
    pub(super) object_clicks: ObjectClicks,
    /// The world container open for the player, such as a forge.
    pub(super) container: Option<crate::ground::ContainerView>,
    /// Each spawn's latest one-shot motions, oldest first, the player's own
    /// included.
    pub(super) motions: BTreeMap<u16, Vec<super::Motion>>,
    /// The cast each spawn is under, the player's own included.
    pub(super) casts: BTreeMap<u16, super::motions::Cast>,
    /// The latest cast each spawn completed, the player's own included.
    pub(super) completions: BTreeMap<u16, super::CastDone>,
    /// The latest spell that landed on each spawn, the player included.
    pub(super) landings: BTreeMap<u16, super::Landing>,
    /// When each corpse in view died, for one seen dying rather than
    /// arriving dead.
    pub(super) deaths: BTreeMap<u16, Instant>,
}

impl Zone {
    /// Spawns appear, or replace what had their IDs; each is drawn anew.
    pub(super) fn appear(&mut self, spawns: &[SpawnState], revision: &mut u64, now: Instant) {
        for spawn in spawns {
            // A new incarnation cannot inherit the previous actor's motions,
            // casts, landings or assessment; an arriving corpse was not seen
            // dying either. The same cleanup applies without a Despawn first.
            if self.spawns.contains_key(&spawn.spawn_id)
                || self
                    .own_pet
                    .is_some_and(|pet| pet.spawn_id == spawn.spawn_id)
            {
                self.forget_pet(spawn.spawn_id);
            }
            self.clear_spawn(spawn.spawn_id);
            *revision = revision.wrapping_add(1);
            self.spawns.insert(
                spawn.spawn_id,
                Spawn {
                    state: {
                        let mut state = spawn.clone();
                        still_if_corpse(&mut state);
                        state
                    },
                    health: spawn.hp_percent,
                    posture: None,
                    revision: *revision,
                    incarnation: *revision,
                    reported: now,
                    helm: spawn.appearance.show_helm,
                },
            );
        }
    }

    /// A spawn leaves the zone, and its motion and casts with it.
    pub(super) fn vanish(&mut self, id: u16) {
        self.forget_pet(id);
        self.clear_spawn(id);
    }

    fn clear_spawn(&mut self, id: u16) {
        use crate::boats::ControlState;
        let vessel = match self.boat_control {
            ControlState::Acquiring { vessel, .. }
            | ControlState::Acquired(vessel)
            | ControlState::Releasing(vessel)
            | ControlState::Released(vessel)
            | ControlState::Unconfirmed(vessel) => Some(vessel),
            ControlState::Unknown => None,
        };
        if let Some(vessel) = vessel.filter(|vessel| vessel.spawn_id == id) {
            self.boat_control = ControlState::Unconfirmed(vessel);
        }
        self.carriers
            .apply(eq_network_game::movement::CarrierUpdate::Removed(id));
        if self.target_of_target == Some(id) {
            self.target_of_target = None;
        }
        self.spawns.remove(&id);
        self.considered.remove(&id);
        self.motions.remove(&id);
        self.casts.remove(&id);
        self.completions.remove(&id);
        self.landings.remove(&id);
        self.deaths.remove(&id);
    }

    /// Apply an explicit owner report. An unchanged unowned record only
    /// retires an ID when the report invalidates local pet data.
    pub(super) fn pet_owner(&mut self, id: u16, owner: Option<u16>, player: Option<u16>) {
        let Some(spawn) = self.spawns.get_mut(&id) else {
            if owner.is_none() || owner != player {
                self.forget_pet(id);
            }
            return;
        };
        if spawn.state.pet_owner == owner {
            if owner.is_none()
                && (self.own_pet.is_some_and(|pet| pet.spawn_id == id)
                    || self.pet_buffs.has_snapshot(id))
            {
                self.forget_pet(id);
            }
            return;
        }
        let had_owner = spawn.state.pet_owner.is_some();
        spawn.state.pet_owner = owner;
        if had_owner || owner.is_none() || owner != player {
            self.forget_pet(id);
        }
    }

    pub(super) fn pet_charm(&mut self, charm: Charm, player: Option<u16>) {
        let previous = self
            .spawns
            .get(&charm.pet_id)
            .and_then(|spawn| spawn.state.pet_owner);
        let owner = charm.pet_owner(previous);
        if owner != previous {
            self.pet_owner(charm.pet_id, owner, player);
        } else if previous.is_none()
            && !charm.charmed
            && player.is_some()
            && charm.owner_id == player
        {
            // A named release can invalidate early data even if the owner
            // never resolved. Ownerless control returns do not name a pet.
            self.forget_pet(charm.pet_id);
        }
    }

    fn forget_pet(&mut self, id: u16) {
        if self.own_pet.is_some_and(|pet| pet.spawn_id == id) {
            self.own_pet = None;
        }
        self.pet_buffs.retire(id);
    }

    /// The worker's projection changes after the spawn or ownership record.
    pub(super) fn set_own_pet(&mut self, pet: Option<crate::pets::PetIdentity>) {
        if self.own_pet == pet {
            return;
        }
        if let Some(old) = self.own_pet {
            self.pet_buffs.retire(old.spawn_id);
        }
        if let Some(pet) = pet {
            self.pet_buffs.keep_only(pet.spawn_id);
        }
        self.own_pet = pet;
    }

    /// A spawn shows or hides.
    pub(super) fn visibility(&mut self, id: u16, state: crate::vision::Invisibility) {
        if let Some(spawn) = self.spawns.get_mut(&id) {
            state.apply(&mut spawn.state);
        }
    }

    /// A spawn, or the player, sits, stands or ducks.
    pub(super) fn posture(&mut self, id: u16, posture: PostureState, player: bool) {
        if player {
            self.player_posture = Some(posture);
        }
        if let Some(spawn) = self.spawns.get_mut(&id) {
            spawn.posture = Some(posture);
        }
    }

    /// A spawn's health, in percent.
    pub(super) fn health(&mut self, id: u16, percent: u8) {
        if let Some(spawn) = self.spawns.get_mut(&id) {
            spawn.health = Some(percent);
        }
    }

    /// A spawn moved, as of `now`.
    pub(super) fn moved(
        &mut self,
        id: u16,
        (position, velocity, forward): (WorldPosition, [f32; 3], f32),
        now: Instant,
    ) {
        if let Some(spawn) = self.spawns.get_mut(&id) {
            spawn.state.position = position;
            spawn.state.velocity = velocity;
            spawn.state.forward = forward;
            still_if_corpse(&mut spawn.state);
            spawn.reported = now;
        }
    }

    /// A spawn put on or took off something visible.
    pub(super) fn wear(&mut self, change: &WearChange) {
        if let Some(spawn) = self.spawns.get_mut(&change.spawn_id) {
            spawn.state.appearance.apply(change);
            // Every head wear change counts, one that names the helm the
            // spawn already wears too: that is how a player who turns Show
            // My Helm on is told of.
            if change.slot == crate::outfit::TextureSlot::Head {
                spawn.build_head();
            }
        }
    }

    /// A named spawn's face or hair changed.
    pub(super) fn features(&mut self, id: Option<u16>, features: Features) {
        if let Some(spawn) = id.and_then(|id| self.spawns.get_mut(&id)) {
            spawn.state.appearance.set_features(features);
        }
    }

    /// A spawn the session named took a new name.
    pub(super) fn rename(&mut self, id: Option<u16>, name: &str) {
        if let Some(spawn) = id.and_then(|id| self.spawns.get_mut(&id)) {
            name.clone_into(&mut spawn.state.name);
        }
    }

    /// A corpse lies somewhere new, facing as it did.
    pub(super) fn corpse_moved(&mut self, id: u16, [x, y, z]: [f32; 3]) {
        if let Some(spawn) = self.spawns.get_mut(&id) {
            let position = &mut spawn.state.position;
            (position.x, position.y, position.z) = (x, y, z);
        }
    }

    /// The server placed the actor at death. This can arrive on either
    /// side of the death event, which owns the change to corpse kind.
    pub(super) fn corpse_placed(&mut self, id: u16, [x, y, z]: [f32; 3], now: Instant) {
        if let Some(spawn) = self.spawns.get_mut(&id) {
            let position = &mut spawn.state.position;
            (position.x, position.y, position.z) = (x, y, z);
            spawn.state.velocity = [0.0; 3];
            spawn.state.forward = 0.0;
            spawn.reported = now;
        }
    }

    /// A spawn died: it becomes a corpse, drawn anew, under the name the
    /// death gives it (the session's, by the client generation's rule) or
    /// its living name where the death gives none. Titanium corpses keep the
    /// spawn ID. A living spawn's death is when it fell; a repeated death
    /// changes nothing of that. The death says nothing of where, so the
    /// corpse lies where the client had carried the spawn to when the death
    /// came, and moves no more on its own. Inferred; recording item 6.275.
    pub(super) fn corpse(
        &mut self,
        id: u16,
        name: Option<&str>,
        (dialect, now): (crate::GameDialect, Instant),
        revision: &mut u64,
    ) {
        self.forget_pet(id);
        if let Some(spawn) = self.spawns.get_mut(&id) {
            *revision = revision.wrapping_add(1);
            spawn.health = Some(0);
            let kind = spawn.state.kind.corpse();
            if kind != spawn.state.kind {
                self.deaths.insert(id, now);
                if let Some(name) = name {
                    spawn.state.name = name.into();
                }
                spawn.state.position = spawn.carried(dialect, now);
                spawn.reported = now;
                if crate::generations::dialect(dialect).corpse_conversion_clears_flight {
                    spawn.state.appearance.fly_mode = crate::outfit::FlyMode::Off;
                }
            }
            spawn.state.kind = kind;
            spawn.state.pet_owner = None;
            still_if_corpse(&mut spawn.state);
            spawn.build_head();
            spawn.revision = *revision;
        }
    }

    /// A spawn's server name, when it is known.
    pub(super) fn name(&self, id: u16) -> Option<String> {
        self.spawns.get(&id).map(|spawn| spawn.state.name.clone())
    }
}

/// Stills a corpse, which never moves on its own: no velocity and no
/// forward input; a drag places it anew. Inferred; recording item 6.275.
fn still_if_corpse(state: &mut SpawnState) {
    if matches!(state.kind, SpawnKind::PlayerCorpse | SpawnKind::NpcCorpse) {
        state.velocity = [0.0; 3];
        state.forward = 0.0;
    }
}

impl super::ClientWorld {
    /// Records damage and projects the chat visible to this player.
    pub(super) fn damage(
        &mut self,
        damage: &crate::combat::Damage,
        now: Instant,
        spells: &dyn super::SpellCatalog,
        changes: &mut super::Changes,
    ) {
        changes.damage.push(*damage);
        self.flinch(damage, spells);
        let describes_spell_impacts =
            crate::generations::dialect(self.generation()).describes_spell_impacts;
        if describes_spell_impacts && damage.kind == crate::combat::SPELL_DAMAGE_KIND {
            if let Some(notice) = self.spell_impact(damage, now, spells) {
                changes.notices.push(notice);
            }
            return;
        }
        if let Some(record) = self.environmental_record(damage) {
            changes.notices.push(Notice::EnvironmentalDamage {
                reported: None,
                record: Some(record),
            });
            return;
        }
        match self.player.as_ref() {
            Some(player)
                if player.spawn_id == damage.source_id || player.spawn_id == damage.target_id =>
            {
                changes.notices.push(Notice::Damage {
                    generation: self.generation(),
                    damage: *damage,
                    own_id: player.spawn_id,
                    own_pet: false,
                    reflexive: None,
                    source: self.zone.name(damage.source_id),
                    target: self.zone.name(damage.target_id),
                });
            }
            Some(player) if describes_spell_impacts => {
                if let Some(notice) = self.bystander_damage(damage, player.spawn_id, now) {
                    changes.notices.push(notice);
                } else {
                    changes.ignore(Ignored::ByDesign);
                }
            }
            _ => changes.ignore(Ignored::ByDesign),
        }
    }

    fn bystander_damage(
        &self,
        damage: &crate::combat::Damage,
        own_id: u16,
        now: Instant,
    ) -> Option<Notice> {
        let target = self.zone.spawns.get(&damage.target_id)?;
        let position = target.carried(self.generation(), now);
        if !super::spell_impact::within_impact_range(self.player.as_ref()?.position, position) {
            return None;
        }
        let source = self.zone.spawns.get(&damage.source_id);
        if damage.source_id != 0 && source.is_none() {
            return None;
        }
        if let Some((line, color)) =
            crate::environment::other_record_line(damage.kind, self.zone.doors.zone_id())
        {
            // The other-target buffer is printed only when the reported amount is nonzero.
            return matches!(damage.outcome, crate::combat::DamageOutcome::Hit(amount) if amount > 0)
                .then(|| Notice::OtherHazard {
                    kind: damage.kind,
                    line,
                    color,
                    target: target.state.name.clone(),
                });
        }
        let source = source?;
        if damage.kind >= crate::combat::SPELL_DAMAGE_KIND
            || (damage.source_id == damage.target_id && target.state.kind == SpawnKind::Npc)
        {
            return None;
        }
        let own_pet = source.state.pet_owner == Some(own_id)
            || self
                .zone
                .own_pet
                .is_some_and(|pet| pet.spawn_id == damage.source_id);
        if target.state.class == Some(62)
            && matches!(damage.outcome, crate::combat::DamageOutcome::Hit(amount) if amount > 1_000_000)
        {
            return None;
        }
        let reflexive =
            (damage.source_id == damage.target_id).then_some(match source.state.gender {
                0 => 12188,
                1 => 12189,
                _ => 12190,
            });
        Some(Notice::Damage {
            generation: self.generation(),
            damage: *damage,
            own_id,
            own_pet,
            reflexive,
            source: Some(source.state.name.clone()),
            target: Some(target.state.name.clone()),
        })
    }

    /// The line of an environmental record aimed at the player from
    /// someone else, as the Titanium program's 0x4a56e3 prints it (read
    /// R49-3b): an environmental record has source 0, and `EQEmu` sends
    /// the player's own non-fall record back to them. A drowning record
    /// also counts toward [`Self::drowning_records`]. Labelled departure
    /// `environment-hp-once` (recording checklist 6.491f): the program also takes the amount off
    /// its local HP a second time; this client keeps HP the server's, so it
    /// does not. A record whose source is the player keeps the combat line,
    /// where the program prints the type line too: inferred unreached, as
    /// neither server sends the player such a record (6.491f).
    fn environmental_record(&mut self, damage: &crate::combat::Damage) -> Option<(u32, u32)> {
        let player = self.player.as_ref()?.spawn_id;
        if !prints_hazard_lines(self.generation)
            || damage.target_id != player
            || damage.source_id == player
        {
            return None;
        }
        let line = crate::environment::record_line(
            damage.kind,
            damage.spell_id,
            self.zone.doors.zone_id(),
        )?;
        if damage.kind == 251 {
            self.drowning_records = self.drowning_records.wrapping_add(1);
        }
        Some(line)
    }

    /// The player's own report went: the Titanium program prints the
    /// amount line, then the record's line where a record went with it
    /// (`eqgame.exe` 0x41c905, reads R49-3 e and R49-3b). The Mac-era
    /// program's fall lines are the motion's own; its other lines are
    /// unread, so nothing more prints there.
    pub(super) fn hazard_reported(
        &mut self,
        hazard: crate::hazards::Hazard,
        amount: u32,
        record: bool,
        changes: &mut super::Changes,
    ) {
        if !prints_hazard_lines(self.generation) {
            changes.ignore(Ignored::ByDesign);
            return;
        }
        // The native reporter sends first and subtracts locally afterward
        // (0x41c905). A transport submission is not a server HP receipt;
        // retain that report unchanged, and let the next report replace this.
        if amount != 0 && !self.is_dead() && !self.transfers.pending() {
            self.vitals.local_hp_base = self
                .vitals
                .local_hp_base
                .or_else(|| self.vitals.reported_hp.map(|report| report.current))
                .map(|base| crate::control::subtract_local_hit_points(base, amount));
            self.vitals.local_hp_damage = self
                .vitals
                .local_hp_damage
                .saturating_add(u64::from(amount));
            self.show_hp();
        }
        changes.notices.push(Notice::EnvironmentalDamage {
            reported: Some(amount),
            record: record
                .then(|| {
                    crate::environment::record_line(
                        crate::environment::hazard_kind(hazard),
                        None,
                        self.zone.doors.zone_id(),
                    )
                })
                .flatten(),
        });
    }

    /// Session authority, scoped to this admission and ordered independently
    /// of a newer local choice still waiting in the command queue.
    pub(super) fn target_updated(
        &mut self,
        request_id: u64,
        state: eq_network_game::targets::TargetState,
        server_selected: bool,
        changes: &mut super::Changes,
    ) {
        if !self.target.accepts_updates || self.is_dead() || self.transfers.pending() {
            changes.ignore(self.out_of_phase().unwrap_or(Ignored::NotAdmitted));
            return;
        }
        // Overtaken by a newer choice or a newer word.
        if request_id > self.target_sequence
            || request_id < self.target.reported_request
            || self.target.authority.is_some_and(|old| {
                state.revision < old.revision
                    || (state.revision == old.revision
                        && request_id == self.target.reported_request)
            })
        {
            changes.ignore(Ignored::ByDesign);
            return;
        }
        let stale_local_choice = !server_selected
            && !self.target.sent
            && request_id == self.target.request_id
            && state.spawn_id == self.target.selected
            && self.target_stale();
        self.target.authority = Some(state);
        self.target.reported_request = request_id;
        if request_id < self.target.request_id {
            // Record the authority, but do not acknowledge a newer pending
            // local choice or give it this different target's action token.
            return;
        }
        self.target.request_id = request_id;
        if stale_local_choice {
            // A same-ID replacement while this choice waited cannot turn
            // its receipt into a selection of the replacement incarnation.
            // Keep the original local revision stale; input can clear it,
            // and no ability may acquire an action token from this receipt.
            self.target.sent = true;
            return;
        }
        self.project_target(state, server_selected);
    }

    fn project_target(
        &mut self,
        state: eq_network_game::targets::TargetState,
        server_selected: bool,
    ) {
        self.replace_target(super::Target {
            selected: state.spawn_id,
            sent: true,
            server_selected,
            revision: state
                .available
                .then_some(state.spawn_id)
                .flatten()
                .and_then(|id| self.zone.spawns.get(&id))
                .map(|spawn| spawn.revision),
            ..self.target
        });
    }

    /// Local refusal restores the session's target instead of leaving a
    /// cleared display against a still-selected session recipient.
    pub(super) fn target_refused(
        &mut self,
        (request_id, spawn_id): (u64, Option<u16>),
        state: Option<eq_network_game::targets::TargetState>,
        reason: &str,
        changes: &mut super::Changes,
    ) {
        if !self.connected || self.is_dead() || self.transfers.pending() {
            changes.ignore(self.out_of_phase().unwrap_or(Ignored::NotConnected));
            return;
        }
        // A newer choice took this one's place.
        if self.target.request_id != request_id
            || self.target.selected != spawn_id
            || self.target.sent
        {
            changes.ignore(Ignored::ByDesign);
            return;
        }
        if let Some(state) = state {
            self.target_updated(request_id, state, true, changes);
        } else if let Some(state) = self.target.authority {
            // A shared gate refused before the target owner processed this
            // choice. Do not invent an advanced session request watermark.
            self.target.request_id = self.target.reported_request;
            self.project_target(state, true);
        } else {
            self.replace_target(super::Target {
                accepts_updates: self.target.accepts_updates,
                ..super::Target::default()
            });
        }
        if !changes.ignored() {
            changes
                .notices
                .push(Notice::TargetRefused(reason.to_owned()));
        }
    }

    /// A spawn's health; the player's own too, when it is theirs.
    pub(super) fn health_percent(&mut self, spawn_id: u16, percent: u8) {
        // The player's health follows their HP report once there is one:
        // `EQMac`'s percent for the player leaves out what items add.
        if self.is_player(spawn_id) && self.vitals.reported_hp.is_none() {
            self.own_health(percent);
        }
        self.zone.health(spawn_id, percent);
    }

    /// A spawn moved; when it is the player, the server put them here.
    pub(super) fn position(
        &mut self,
        spawn_id: u16,
        (position, velocity, forward): (WorldPosition, [f32; 3], f32),
        now: Instant,
        changes: &mut super::Changes,
    ) {
        self.zone
            .moved(spawn_id, (position, velocity, forward), now);
        if let Some(player) = self
            .player
            .as_mut()
            .filter(|player| player.spawn_id == spawn_id)
        {
            player.position = position;
            self.transfers.pad_settled();
            changes.placed = Some(position);
        }
    }

    /// Current visible race, gender and size, including a received illusion or size change.
    #[must_use]
    pub fn player_form(&self) -> Option<(u32, u32, f32)> {
        self.player
            .as_ref()
            .map(|p| self.zone.player_form.unwrap_or((p.race, p.gender, p.size)))
    }

    pub(super) fn apply_appearance(
        &mut self,
        id: u16,
        change: &eq_network_game::appearance::AppearanceChange,
    ) {
        use eq_network_game::appearance::AppearanceChange;
        // The Titanium illusion record leaves the actor's current gender intact at 0xff.
        let keep_gender = crate::generations::dialect(self.generation()).illusion_keeps_gender
            && (matches!(change, AppearanceChange::Illusion(look) if look.gender == u8::MAX));
        if let Some(spawn) = self.zone.spawns.get_mut(&id) {
            let gender = spawn.state.gender;
            spawn.state.apply_appearance(change);
            if keep_gender {
                spawn.state.gender = gender;
            }
            if matches!(change, AppearanceChange::Illusion(_)) {
                spawn.build_head();
            }
        }
        let Some(player) = self.player.as_mut().filter(|p| p.spawn_id == id) else {
            return;
        };
        player.appearance.apply_update(change);
        let old = self
            .zone
            .player_form
            .unwrap_or((player.race, player.gender, player.size));
        let form = match change {
            AppearanceChange::Size(size) => (old.0, old.1, *size),
            AppearanceChange::Illusion(look) => (
                look.race,
                if keep_gender {
                    old.1
                } else {
                    u32::from(look.gender)
                },
                look.size,
            ),
            _ => return,
        };
        self.liquid_hazards.own_model_changed |= form != old;
        self.zone.player_form = Some(form);
    }

    /// A spawn, or the player, put on or took off something visible.
    pub(super) fn wear(&mut self, change: &WearChange) {
        self.zone.wear(change);
        if let Some(player) = self
            .player
            .as_mut()
            .filter(|player| player.spawn_id == change.spawn_id)
        {
            player.appearance.apply(change);
        }
    }

    /// The server's word on a door the player used.
    pub(super) fn door_used(
        &self,
        door_id: u8,
        (error, string_id): (Option<&String>, Option<u32>),
        changes: &mut super::Changes,
    ) {
        if self.connected {
            changes.notices.push(Notice::Door {
                door_id,
                error: error.cloned(),
                string_id,
            });
        } else {
            changes.ignore(self.unlinked().unwrap_or(Ignored::Unexpected));
        }
    }

    pub(super) fn remember_object_click(&mut self, id: u32) {
        if let Some(click) = self.zone.object_clicks.pending.get_mut(&id) {
            *click = None;
            if self
                .zone
                .object_clicks
                .grant
                .as_ref()
                .is_some_and(|grant| grant.object.drop_id == id)
            {
                self.zone.object_clicks.grant = None;
            }
            return;
        }
        if self.zone.object_clicks.pending.len() >= 64 {
            self.zone.object_clicks.exhausted = true;
            return;
        }
        let click = self
            .session_id
            .zip(self.player.as_ref())
            .zip(self.zone.objects.entries().get(&id))
            .filter(|_| self.pending_container_open().is_none() && self.zone.container.is_none())
            .map(|((admission, player), object)| ObjectClick {
                admission,
                actor: player.spawn_id,
                object: object.clone(),
                sent: Instant::now(),
            });
        self.zone.object_clicks.pending.insert(id, click);
    }

    fn solicited_object_view(&mut self, view: &crate::ground::ContainerView) -> bool {
        let Some(click) = self
            .zone
            .object_clicks
            .pending
            .get_mut(&view.drop_id)
            .and_then(Option::take)
        else {
            return false;
        };
        let accepted = !self.zone.object_clicks.exhausted
            && self.pending_container_open().is_none()
            && self.zone.container.is_none()
            && matches!(view.object_type, 15 | 17 | 19 | 21 | 22)
            && self.session_id == Some(click.admission)
            && u32::from(click.actor) == view.player_id
            && self
                .player
                .as_ref()
                .is_some_and(|player| player.spawn_id == click.actor)
            && self.zone.objects.entries().get(&view.drop_id) == Some(&click.object)
            && click.sent.elapsed() < std::time::Duration::from_secs(8);
        if accepted && view.open {
            self.zone.object_clicks.grant = Some(ObjectClickGrant {
                admission: click.admission,
                actor: click.actor,
                object: click.object,
                closing: false,
            });
        }
        accepted
    }

    pub(super) fn object_click_inventory(&mut self, update: &crate::inventory::InventoryUpdate) {
        use crate::inventory::InventoryUpdate;
        if matches!(update, InventoryUpdate::WorldDetached) {
            self.zone.object_clicks.grant = None;
            return;
        }
        if !matches!(update, InventoryUpdate::WorldEmptied) {
            return;
        }
        let Some(grant) = self.zone.object_clicks.grant.take() else {
            return;
        };
        if grant.closing
            && !self.zone.object_clicks.exhausted
            && self.session_id == Some(grant.admission)
            && self
                .player
                .as_ref()
                .is_some_and(|player| player.spawn_id == grant.actor)
            && self.zone.objects.entries().get(&grant.object.drop_id) == Some(&grant.object)
        {
            self.zone
                .object_clicks
                .pending
                .remove(&grant.object.drop_id);
        } else if !grant.closing {
            self.zone.object_clicks.grant = Some(grant);
        }
    }

    /// The server's word on the zone's objects: a container the player asked
    /// for opens, or is in use by someone else; one opened unasked the
    /// session closes again, and it never shows. One the session closed
    /// because the player went out of reach closes its window.
    pub(super) fn objects_news(
        &mut self,
        update: &crate::ground::ObjectUpdate,
        changes: &mut super::Changes,
    ) {
        if self
            .zone
            .object_clicks
            .grant
            .as_ref()
            .is_some_and(|grant| match update {
                crate::ground::ObjectUpdate::Snapshot(_) => true,
                crate::ground::ObjectUpdate::Spawn(placed) => {
                    placed.drop_id == grant.object.drop_id
                }
                crate::ground::ObjectUpdate::Remove { drop_id, .. } => {
                    *drop_id == grant.object.drop_id
                }
                _ => false,
            })
        {
            self.zone.object_clicks.grant = None;
        }
        match update {
            crate::ground::ObjectUpdate::Snapshot(_) => {
                self.zone.object_clicks.invalidate_pending();
            }
            crate::ground::ObjectUpdate::Spawn(object) => {
                if let Some(click) = self.zone.object_clicks.pending.get_mut(&object.drop_id) {
                    *click = None;
                }
            }
            crate::ground::ObjectUpdate::Remove { drop_id, .. }
            | crate::ground::ObjectUpdate::Closed { drop_id } => {
                if let Some(click) = self.zone.object_clicks.pending.get_mut(drop_id) {
                    *click = None;
                }
            }
            _ => (),
        }
        self.zone.objects.apply(update);
        if let crate::ground::ObjectUpdate::Closed { drop_id } = update {
            if self
                .zone
                .container
                .as_ref()
                .is_some_and(|view| view.drop_id == *drop_id)
                && let Some(grant) = &mut self.zone.object_clicks.grant
                && grant.object.drop_id == *drop_id
            {
                grant.closing = true;
            }
            self.container_refused(*drop_id);
            if self
                .zone
                .container
                .as_ref()
                .is_some_and(|view| view.drop_id == *drop_id)
            {
                self.zone.container = None;
            }
            return;
        }
        let own = self.player.as_ref().map(|player| player.spawn_id);
        if let crate::ground::ObjectUpdate::Container(view) = update
            && own.is_none_or(|actor| u32::from(actor) != view.player_id)
            && let Some(click) = self.zone.object_clicks.pending.get_mut(&view.drop_id)
        {
            *click = None;
        }
        if let crate::ground::ObjectUpdate::Container(view) = update
            && own.is_some_and(|own| u32::from(own) == view.player_id)
            && (self.asked_container(view.drop_id) || self.solicited_object_view(view))
        {
            self.zone.asked_container = None;
            if view.open {
                self.zone.container = Some(view.clone());
            } else {
                changes.notices.push(Notice::ContainerInUse);
            }
        }
    }

    /// The server refused to hand over a ground object; one handed over
    /// shows by leaving the ground.
    pub(super) fn object_refused(
        &mut self,
        drop_id: u32,
        error: Option<&String>,
        changes: &mut super::Changes,
    ) {
        match error {
            Some(error) if self.connected => {
                if let Some(click) = self.zone.object_clicks.pending.get_mut(&drop_id) {
                    *click = None;
                }
                self.container_refused(drop_id);
                changes.notices.push(Notice::GroundRefused(error.clone()));
            }
            _ => changes.ignore(self.unlinked().unwrap_or(Ignored::ByDesign)),
        }
    }
}

/// Whether a generation's program prints the environmental damage lines
/// this client follows: the Titanium program's (reads R49-3 e and R49-3b).
/// The Mac-era and `RoF2` programs' are unread.
const fn prints_hazard_lines(dialect: crate::GameDialect) -> bool {
    crate::generations::dialect(dialect).prints_hazard_lines
}
