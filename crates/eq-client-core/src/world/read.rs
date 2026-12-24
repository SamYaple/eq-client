//! What the world knows, for any front end to read; only the session's news
//! and the player's own choices change it.
use super::{
    Camp, CastDone, Casting, CharacterList, ClientWorld, Exchange, Landing, Loot, Merchant, Motion,
    MotionGrant, ServerList, Spawn, Target, Vitals,
};
use crate::{
    BookActionStatus, Coins, Death, PlayerState, PostureState, SpellBook, ZoneOffer,
    buffs::BuffTracker,
    combat::ConColor,
    confirmations::{ConsentClosure, ConsentId, ConsentOffer, TranslocateOffer},
    doors::DoorTable,
    ground::Objects,
    inventory::Inventory,
    resurrection::ResurrectionOffer,
};
use std::collections::BTreeMap;

impl ClientWorld {
    /// The kind shown for a received spawn, recognizing the player's own
    /// named corpse even when the session reports it as an NPC corpse.
    #[must_use]
    pub fn displayed_spawn_kind(&self, spawn: &crate::SpawnState) -> crate::SpawnKind {
        if spawn.kind == crate::SpawnKind::NpcCorpse
            && self
                .player()
                .is_some_and(|player| crate::entities::owns_corpse(&player.name, spawn))
        {
            crate::SpawnKind::PlayerCorpse
        } else {
            spawn.kind
        }
    }

    /// The current received server dialog, if still open at this time.
    #[must_use]
    pub fn popup(&self, now: std::time::Instant) -> Option<&crate::popups::PopupOffer> {
        self.popup.open().filter(|offer| {
            self.accepts_reply(offer.session_id)
                && offer.expires_at.is_none_or(|until| now <= until)
        })
    }

    /// The latest received player equipment view for this admission.
    #[must_use]
    pub const fn player_inspection(&self) -> Option<&crate::inspection::PlayerInspection> {
        self.player_inspection.as_ref()
    }

    /// Revision of the inputs delivered by the worker for liquid proposals.
    #[must_use]
    pub const fn liquid_hazard_revision(&self) -> Option<u64> {
        self.liquid_hazards.revision
    }

    /// Whether an own size or illusion change invalidated the admitted model.
    #[must_use]
    pub const fn own_model_changed(&self) -> bool {
        self.liquid_hazards.own_model_changed
    }

    /// Latest session request for host-owned movement inputs; reset on admission.
    #[must_use]
    pub const fn speed_input_revision(&self) -> Option<u64> {
        self.moving.speed_input_revision()
    }

    /// The local session's receipt for ready inputs in this admission/revision.
    /// It does not grant movement. Frontends must match the exact posted report
    /// identity and inputs; requirements, withdrawal and resets invalidate it.
    #[must_use]
    pub const fn accepted_speed_inputs(&self) -> Option<crate::SpeedInputAcceptance> {
        self.moving.accepted_speed_inputs()
    }

    /// Movement load in tenths from one worker replica. Unknown inventory/coins
    /// never become zero. A proven cursor-arrival history can conservatively
    /// overstate carried mass without confirming predicted placement.
    ///
    /// # Errors
    /// Returns the input category requiring authoritative state.
    pub fn movement_weight(&self) -> Result<u64, eq_network_game::movement::SpeedInputUnavailable> {
        use eq_network_game::{
            inventory::WeightUnavailable, movement::SpeedInputUnavailable as Missing,
        };
        if !self.inventory.received() || self.inventory.stale() {
            return Err(Missing::Inventory);
        }
        let coins = self.carried_coin_count().ok_or(Missing::Coins)?;
        self.inventory
            .carried_weight_tenths(self.generation(), coins)
            .map_err(|reason| match reason {
                WeightUnavailable::Prediction => Missing::Prediction,
                // An augment's weight is not summed yet (eq-network 6.570):
                // unknown, exactly as an unreadable container is.
                WeightUnavailable::Inventory
                | WeightUnavailable::Container
                | WeightUnavailable::Augments => Missing::Inventory,
            })
    }

    /// Inventory presentation only. Where a move the server has yet to answer
    /// changes the weight, it counts as done and sets `forecasted`: the
    /// program adds up the items it holds (0x41bb06). Never use this result
    /// for movement or custody.
    /// `lightened` is what the player's effects take off a load, in percent
    /// (effect 221), which Titanium's own sum counts.
    ///
    /// # Errors
    /// Keeps admission, missing coins, stale inventory and unread items
    /// unavailable instead of guessing their load.
    pub fn display_weight(
        &self,
        lightened: i64,
    ) -> Result<crate::inventory::DisplayWeight, eq_network_game::movement::SpeedInputUnavailable>
    {
        use eq_network_game::{
            inventory::WeightUnavailable, movement::SpeedInputUnavailable as Missing,
        };
        if !self.in_world() || !self.inventory.received() || self.inventory.stale() {
            return Err(Missing::Inventory);
        }
        if crate::generations::dialect(self.generation()).display_weight_read {
            let coins = self.carried_coin_count().ok_or(Missing::Coins)?;
            let shown = self.inventory();
            shown
                .titanium_display_weight(coins, lightened)
                .or_else(|reason| match reason {
                    WeightUnavailable::Prediction => {
                        let mut done = crate::inventory::Inventory::default();
                        done.apply(crate::inventory::InventoryUpdate::Snapshot(
                            shown.items().values().cloned().collect(),
                        ));
                        let weight = done.titanium_display_weight(coins, lightened)?;
                        Ok(crate::inventory::DisplayWeight {
                            forecasted: true,
                            ..weight
                        })
                    }
                    reason => Err(reason),
                })
                .map_err(|reason| match reason {
                    WeightUnavailable::Prediction => Missing::Prediction,
                    WeightUnavailable::Inventory
                    | WeightUnavailable::Container
                    | WeightUnavailable::Augments => Missing::Inventory,
                })
        } else {
            self.movement_weight()
                .map(|tenths| crate::inventory::DisplayWeight {
                    whole: u16::try_from(tenths / 10)
                        .unwrap_or(u16::MAX)
                        .min(eq_network_game::inventory::MAX_CARRIED_WEIGHT),
                    tenths,
                    forecasted: false,
                })
        }
    }

    /// Whether the server said the player, a warrior, is berserk.
    #[must_use]
    pub const fn berserk(&self) -> bool {
        self.berserk
    }

    pub(super) fn carried_coin_count(&self) -> Option<u64> {
        let purse = self.wallet.purse?;
        // CoinsElsewhere establishes the cursor. Its bank balance is irrelevant
        // to carried weight and can become unknown independently.
        let cursor = self.known_cursor_coins?;
        Some(
            [purse, cursor]
                .iter()
                .map(|c| {
                    [c.platinum, c.gold, c.silver, c.copper]
                        .into_iter()
                        .map(u64::from)
                        .sum::<u64>()
                })
                .sum(),
        )
    }

    /// The weight a landing's cost takes, in the program's units: the
    /// programs' sum ([`Self::movement_weight`]; their fall cost reads the
    /// same weight as their speeds, Titanium's from the field the stat
    /// recompute 0x4212b3 fills with 0x41bb06 and `EQMac`'s fall 0x4bfe16
    /// calling 0x4bbb78) where it can be established, else this client's
    /// own estimate ([`Self::carried_weight`]). For a locally projected drop, use the
    /// retained fall-only bound. An ambiguous cursor update can leave this
    /// bound usable even while movement and inventory actions are held.
    /// Returns `None` if a projected drop has no defensible bound.
    #[must_use]
    pub fn fall_weight(&self) -> Option<f32> {
        #[allow(clippy::cast_precision_loss)]
        let weight = |tenths: u64| tenths as f32 / 10.0;
        if self.inventory.ground_drop_projected() {
            return self
                .inventory
                .ground_drop_weight_tenths(self.carried_coin_count()?)
                .map(weight);
        }
        if self.inventory.destroyed_items_pending() {
            return self.movement_weight().ok().map(weight);
        }
        Some(
            self.movement_weight()
                .map_or_else(|_| self.carried_weight(), weight),
        )
    }

    /// Changes when the player's skills, languages, level or admission change.
    /// Unrelated movement, chat and resource updates leave it unchanged.
    #[must_use]
    pub const fn skills_revision(&self) -> u64 {
        self.skills_revision
    }

    /// Changes when training offers open, change or end, or the world resets.
    /// Skill values are tracked separately by [`Self::skills_revision`].
    #[must_use]
    pub const fn training_revision(&self) -> u64 {
        self.training_revision
    }

    /// Changes when merchant stock opens, changes or closes, or the world resets.
    #[must_use]
    pub const fn merchant_revision(&self) -> u64 {
        self.merchant_revision
    }

    /// Whether the session has admitted the player and is connected.
    #[must_use]
    pub const fn connected(&self) -> bool {
        self.connected
    }

    /// Whether the session is over and will not reconnect.
    #[must_use]
    pub const fn ended(&self) -> bool {
        self.ended
    }

    /// The time in Norrath now, once the server has given it: the time it
    /// gave, run on by the real time since.
    #[must_use]
    pub fn game_time(&self, now: std::time::Instant) -> Option<crate::clock::GameTime> {
        self.time
            .map(|(time, given)| time.after(now.saturating_duration_since(given).as_secs()))
    }

    /// How the zone's sky and fog look, once the zone has said.
    #[must_use]
    pub const fn sky(&self) -> Option<crate::clock::ZoneSky> {
        self.zone.sky
    }

    /// The server's last weather report for this admission. Silence is distinct
    /// from explicit clear weather and from an unrecognized weather kind.
    #[must_use]
    pub const fn weather(&self) -> Option<crate::clock::Weather> {
        self.zone.weather
    }

    /// Accepted weather-report count within the current zone, including equal
    /// reports. Consumers scope this to their admission/zone lifecycle.
    #[must_use]
    pub const fn weather_revision(&self) -> u64 {
        self.zone.weather_revision
    }

    /// The world server's short name.
    #[must_use]
    pub fn world_name(&self) -> Option<&str> {
        self.world_name.as_deref()
    }

    /// The worlds the login server listed, until the chosen world lists
    /// characters.
    #[must_use]
    pub const fn servers(&self) -> Option<&ServerList> {
        self.login.servers()
    }

    /// The characters the world server offered, until one enters the world.
    #[must_use]
    pub const fn characters(&self) -> Option<&CharacterList> {
        self.login.characters()
    }

    /// Expansions the world lets this account use; unknown until reported.
    pub const fn expansions(&self) -> Option<crate::rules::Expansions> {
        self.rules.expansions()
    }

    /// Last name suggestion, scoped to a frontend request.
    pub const fn name_suggestion(&self) -> Option<&super::NameSuggestion> {
        self.login.name_suggestion()
    }

    /// How the generation's program takes `/petition` in this world: as
    /// a window or as text (read R49-23).
    #[must_use]
    pub fn petition_form(&self) -> eq_network_game::reports::PetitionForm {
        let rules = eq_network_game::rules::WorldRules {
            petition_window: self.rules.petition_window(),
            ..eq_network_game::rules::WorldRules::default()
        };
        eq_network_game::reports::petition_form(self.generation(), Some(&rules))
    }

    /// The native utility's received world and active-profile checks.
    /// Unknown inputs stay unknown; this does not predict server acceptance.
    #[must_use]
    pub fn spell_scribe_eligibility(&self) -> Option<bool> {
        let rules = eq_network_game::rules::WorldRules {
            spell_scribe_selector: self.rules.spell_scribe_selector(),
            ..eq_network_game::rules::WorldRules::default()
        };
        eq_network_game::spell_scribe::eligibility(
            self.generation(),
            Some(&rules),
            self.player()
                .and_then(|player| player.titanium_profile_type),
        )
    }

    /// Whether the world enables its generation UI (unknown means allowed).
    pub const fn name_generator(&self) -> bool {
        self.rules.name_generator()
    }

    /// The world's last answer to a character the player asked for.
    #[must_use]
    pub const fn creation(&self) -> Option<&super::Creation> {
        self.login.creation()
    }

    /// What the admission lets the player do: a front end greys out or hides
    /// the rest.
    #[must_use]
    pub fn capabilities(&self) -> &[crate::Capability] {
        &self.capabilities
    }

    /// Whether the admission lets the player do this: what it offers, and
    /// what it leaves to the player once they turn it on.
    #[must_use]
    pub fn can(&self, capability: crate::Capability) -> bool {
        self.capabilities.contains(&capability)
            || (self.leaves(capability) && self.chosen.contains(&capability))
    }

    /// What the admission leaves to the player, whether or not they turned
    /// it on.
    #[must_use]
    pub fn choices(&self) -> &[crate::Capability] {
        &self.choices
    }

    /// Whether the admission leaves this to the player: the server's own
    /// client keeps it off, so the player has it only once they turn it on.
    #[must_use]
    pub fn leaves(&self, capability: crate::Capability) -> bool {
        self.choices.contains(&capability)
    }

    /// The current admission, which commands must name.
    #[must_use]
    pub const fn session_id(&self) -> Option<u64> {
        self.session_id
    }

    /// Current admission's received destination zone IDs by authored boundary
    /// reference. These are not local source coordinates or transfer permission.
    #[must_use]
    pub fn zone_line_zones(&self) -> &std::collections::BTreeMap<u32, u16> {
        &self.zone.line_zones.destinations
    }

    /// Where the lines of the current admission's own zone that lead within it
    /// land, for a line the player's own crossing takes.
    #[must_use]
    pub const fn zone_pads(&self) -> &crate::PadLines {
        &self.zone.line_zones.pads
    }

    /// Changes when the current admission's destination mapping or pads change.
    #[must_use]
    pub const fn zone_line_zones_revision(&self) -> u64 {
        self.zone.line_zones.revision
    }

    /// The admission's interpreted own-player stun state. None preserves
    /// unknown/unconfigured semantics; charm, roots and death are separate.
    #[must_use]
    pub const fn stun_state(&self) -> Option<crate::control::StunState> {
        self.control.stun_state()
    }

    /// The latest stun transition revision, including expiry. Consumers can
    /// withdraw queued intent even when a complete stun crossed one frame.
    #[must_use]
    pub const fn stun_revision(&self) -> Option<u64> {
        self.control.stun_revision()
    }

    /// Whether a verified own stun is active. False is not proof of known
    /// clear state: inspect [`Self::stun_state`] when that distinction matters.
    #[must_use]
    pub fn is_stunned(&self) -> bool {
        self.stun_state() == Some(crate::control::StunState::Stunned)
    }

    /// Whether Titanium's own-player HP control holds voluntary input. A
    /// newly received complete count holds immediately, before the posture
    /// owner answers. Its established hold persists until it accepts waking.
    /// Death remains separate and cannot be cleared by an HP count.
    #[must_use]
    pub fn is_unconscious(&self) -> bool {
        !self.is_dead()
            && (self.control.unconscious()
                || self
                    .hit_point_basis()
                    .and_then(crate::control::HitPointBasis::current)
                    .is_some_and(|current| current < 1))
    }

    /// The posture owner's last accepted HP basis, for synchronizing a new
    /// report or equipment count. It does not acknowledge any server action.
    #[must_use]
    pub fn accepted_hit_point_basis(&self) -> Option<crate::control::HitPointBasis> {
        self.control.accepted_basis()
    }

    /// A full received HP count ready for Titanium's posture owner. Missing
    /// equipment facts withhold the count; displayed zero is not a substitute.
    #[must_use]
    pub fn hit_point_basis(&self) -> Option<crate::control::HitPointBasis> {
        if !self.generation.models_unconscious() || !self.in_world() || self.is_dead() {
            return None;
        }
        let report = self.vitals.reported_hp?;
        // The native getter caps current at maximum. A nonpositive
        // reconstructed maximum supplies no usable cap for this model.
        if self.hit_points()?.1 == 0 {
            return None;
        }
        Some(crate::control::HitPointBasis {
            reported_current: report.current,
            reported_maximum: report.maximum,
            item_hit_points: self.counted_hit_points()? - i64::from(report.current),
            inventory_revision: self.inventory.revision(),
            local_damage: self.vitals.local_hp_damage,
            local_base: self.vitals.local_hp_base,
            damage_floor: None,
        })
    }

    /// The zone's short name, as the server gave it.
    #[must_use]
    pub fn zone(&self) -> &str {
        self.place.name()
    }

    /// The primary bind point's zone number, as this admission's profile
    /// said it; None before it did, or where it couldn't be read. A bind
    /// that lands mid-session shows from the next zone-in (inferred,
    /// checklist 6.524, pending R49-6m).
    #[must_use]
    pub const fn bound_in(&self) -> Option<u16> {
        self.bound_in
    }

    /// The zone's number, as the server gave it at entry; None before the
    /// first entry.
    #[must_use]
    pub const fn zone_number(&self) -> Option<u16> {
        self.place.number()
    }

    /// The zone's long name, from the zone list, or its short name for a
    /// zone the list lacks. Inferred: the official client names the zone as
    /// the server's zone header does, which the session doesn't read, and
    /// the list is taken to agree with it.
    #[must_use]
    pub fn zone_long_name(&self) -> &str {
        self.place.long_name()
    }

    /// How strongly the zone pulls the player down, as its header gives it
    /// (`OP_NewZone` +420): the fall speed added each 50 ms step. None until
    /// this admission's header comes.
    #[must_use]
    pub const fn zone_gravity(&self) -> Option<f32> {
        self.place.gravity()
    }

    /// The zone's top and lowest heights, as its header gives them (Titanium
    /// `OP_NewZone` +504 and +508, `EQMac` +500 and +504). None until this
    /// admission's header comes.
    #[must_use]
    pub const fn zone_heights(&self) -> Option<crate::ZoneHeights> {
        self.place.heights()
    }

    /// The Titanium zone header's classic model scale flag (`OP_NewZone`
    /// +592), as it came: while it is not zero, the Titanium program draws
    /// the classic character models at 1/1.3 of their usual scale. None
    /// until this admission's header comes, and on a generation without it.
    #[must_use]
    pub const fn classic_model_scale_flag(&self) -> Option<u32> {
        self.place.classic_model_scale_flag()
    }

    /// The zone's far clip distance, when the server gave one.
    #[must_use]
    pub const fn far_clip(&self) -> Option<f32> {
        self.place.far_clip()
    }

    /// The world's player-versus-player ruleset, by the server's number: 0
    /// for none, and until the world's rules say.
    #[must_use]
    pub const fn pvp_rule(&self) -> u32 {
        self.rules.pvp()
    }

    /// The world's received language-zero name selector. None means no
    /// selector has been established in this session; received zero stays
    /// Some, separately from `PvP`. A new session's restart clears this fact.
    #[must_use]
    pub const fn language_zero_selector(&self) -> Option<crate::rules::LanguageZeroSelector> {
        self.rules.language_zero_selector()
    }

    /// Whether the world turns on the program's listener garble (Titanium's
    /// log-server word at 16, `EQMac`'s `gibberish`); false until it says.
    #[must_use]
    pub fn listener_garble(&self) -> bool {
        self.rules.listener_garble()
    }

    /// The zone header's minimum clip, the nearest its far plane comes;
    /// None until this admission's header comes.
    #[must_use]
    pub const fn min_clip(&self) -> Option<f32> {
        self.place.min_clip()
    }

    /// Details supplied by an existing death event, until the next admission.
    /// A death-only bind transfer supplies lifecycle knowledge without details.
    #[must_use]
    pub const fn death(&self) -> Option<&Death> {
        self.dying.details()
    }

    /// Whether the session established death from a death event or a death-only
    /// bind transfer. This never implies any killer or corpse details.
    #[must_use]
    pub const fn is_dead(&self) -> bool {
        self.dying.dead()
    }

    /// Latest admission-scoped feedback from the local movement worker. Success
    /// establishes its installed policy, not server acceptance or a speed grant.
    #[must_use]
    pub const fn movement_options_result(
        &self,
    ) -> Option<&(u64, Result<crate::movement::MovementOptions, String>)> {
        self.moving.options_result()
    }

    /// Latest matched feedback about the admission's local casting policy.
    /// Queue admission does not establish installation or server acceptance.
    #[must_use]
    pub const fn casting_options_result(
        &self,
    ) -> Option<&(u64, Result<crate::CastingOptions, String>)> {
        self.casting.options_result()
    }

    /// When this admission first established own death, for the avatar's
    /// death animation. This does not establish a corpse in the entity map.
    #[must_use]
    pub const fn death_since(&self) -> Option<std::time::Instant> {
        self.dying.since()
    }

    /// The player's HP, with what their items add, when the server's last
    /// report said they bled out and no front end has reported it yet.
    #[must_use]
    pub const fn bled_out(&self) -> Option<i64> {
        self.dying.bled_out()
    }

    /// The transfer the server offered, until it is answered.
    #[must_use]
    pub const fn pending_transfer(&self) -> Option<&ZoneOffer> {
        self.transfers.offer()
    }

    /// The admitted player.
    #[must_use]
    pub const fn player(&self) -> Option<&PlayerState> {
        self.player.as_ref()
    }

    /// The own spawn's displayed level. On `EQMac` an appearance may lower
    /// this without lowering `player().level`, the character level for gates
    /// (Mac 0x4df52a, spawn +0xad versus character +0x90).
    #[must_use]
    pub fn displayed_level(&self) -> Option<u8> {
        self.player.as_ref().map(|player| {
            if super::character::separate_spawn_level(self.generation) {
                self.displayed_level.unwrap_or(player.level)
            } else {
                player.level
            }
        })
    }

    /// The spells memorized in the player's eight gems; none before admission.
    #[must_use]
    pub fn gems(&self) -> [Option<u32>; 8] {
        self.player
            .as_ref()
            .map_or([None; 8], |player| player.memorized_spells)
    }

    /// The spell memorized in this gem, counted from 0, if any.
    #[must_use]
    pub fn gem(&self, gem: usize) -> Option<u32> {
        self.gems().get(gem).copied().flatten()
    }

    /// The player's pet: the spawn the player owns.
    #[must_use]
    pub fn pet(&self) -> Option<&Spawn> {
        if !self.in_world() {
            return None;
        }
        self.pet_of(self.player.as_ref()?.spawn_id)
    }

    /// The owned pet identity the session expects on a queued order.
    #[must_use]
    pub fn pet_intent(&self) -> Option<crate::pets::PetIdentity> {
        let id = self.pet()?.state.spawn_id;
        self.zone.own_pet.filter(|pet| pet.spawn_id == id)
    }

    /// The pet a spawn owns, while it is in view.
    #[must_use]
    pub fn pet_of(&self, owner: u16) -> Option<&Spawn> {
        let id =
            crate::pets::owned_pet(owner, self.zone.spawns.values().map(|spawn| &spawn.state))?;
        self.zone.spawns.get(&id)
    }

    /// The translocate offered and not yet answered.
    #[must_use]
    pub const fn translocate(&self) -> Option<&ConsentOffer<TranslocateOffer>> {
        self.consents.translocate()
    }

    /// The session-owned sacrifice question, never a raw wire observation.
    #[must_use]
    pub const fn sacrifice(&self) -> Option<&ConsentOffer<crate::confirmations::SacrificeOffer>> {
        self.consents.sacrifice()
    }

    /// The Sacrifice caster's name as observed when the question arrived.
    /// Unknown then remains unknown across later spawn ID reuse.
    #[must_use]
    pub fn sacrifice_caster(&self) -> Option<&str> {
        self.consents.sacrifice_caster()
    }

    /// The challenge to a duel waiting for the player's answer.
    #[must_use]
    pub const fn duel(&self) -> Option<&crate::socials::DuelQuestion> {
        self.consents.duel()
    }

    /// The resurrection offered and not yet answered.
    #[must_use]
    pub const fn resurrection(&self) -> Option<&ConsentOffer<ResurrectionOffer>> {
        self.consents.resurrection()
    }

    /// The last session disposition, including its original admission.
    #[must_use]
    pub const fn last_consent_close(&self) -> Option<(ConsentId, ConsentClosure)> {
        self.consents.last_close()
    }

    /// The offer ID from the last refusal received in the current admission.
    #[must_use]
    pub const fn last_consent_refusal(&self) -> Option<ConsentId> {
        self.consents.last_refusal()
    }

    /// The book or note open to read.
    #[must_use]
    pub fn reading(&self) -> Option<&crate::books::BookText> {
        self.reading.as_ref()
    }

    /// The tasks an NPC offers in this admission, until the player answers.
    #[must_use]
    pub fn task_offer(&self) -> Option<&crate::tasks::TaskOffer> {
        self.task_offer
            .as_ref()
            .filter(|offer| self.in_world() && self.accepts_reply(offer.session_id))
    }

    /// The tasks and quests the player holds and has finished, as this
    /// admission's server told them.
    #[must_use]
    pub const fn task_journal(&self) -> &crate::tasks::TaskJournal {
        &self.task_journal
    }

    /// The player's bandolier sets, as the session last told them.
    #[must_use]
    pub const fn bandolier(&self) -> &crate::bandolier::Bandolier {
        &self.bandolier
    }

    /// The supported window for the current reading text.
    #[must_use]
    pub fn reading_window(&self) -> Option<crate::books::ReadingWindow> {
        self.reading()?.window(self.generation())
    }

    /// The world container open for the player, such as a forge.
    #[must_use]
    pub fn container(&self) -> Option<&crate::ground::ContainerView> {
        self.zone.container.as_ref()
    }

    /// The tradeskill container whose combine waits for the server.
    #[must_use]
    pub const fn combining(&self) -> Option<crate::inventory::InventorySlot> {
        self.combining
    }

    /// The guildmaster the player is training with, and how far they train
    /// each skill.
    #[must_use]
    pub fn training(&self) -> Option<&crate::training::TrainingOffer> {
        self.zone.training.as_ref()
    }

    /// The point balance shown for training, with its source kept explicit.
    #[must_use]
    pub fn training_points(&self) -> crate::training::PracticePoints {
        use crate::training::PracticePoints;
        if self.zone.training_points_uncertain {
            return PracticePoints::Unknown;
        }
        self.player()
            .and_then(|player| player.practice_points)
            .map_or(PracticePoints::Unknown, PracticePoints::Balance)
    }

    /// The pet's buffs, in their slots, once the server has said.
    #[must_use]
    pub fn pet_buffs(&self) -> Option<&crate::pets::PetBuffs> {
        let pet = self.pet()?.state.spawn_id;
        self.zone.pet_buffs.for_pet(pet)
    }

    /// The zone's spawns, by spawn ID.
    #[must_use]
    pub const fn spawns(&self) -> &BTreeMap<u16, Spawn> {
        &self.zone.spawns
    }

    /// One spawn.
    #[must_use]
    pub fn spawn(&self, id: u16) -> Option<&Spawn> {
        self.zone.spawns.get(&id)
    }

    /// Whether the current observer can see a known actor through its
    /// received invisibility appearance. Range, kind and line of sight are
    /// checked separately by the consumer.
    #[must_use]
    pub fn can_see(&self, spawn: &crate::SpawnState) -> bool {
        crate::vision::can_see(spawn, self.zone.sees_invisible && self.in_world())
    }

    /// Whether this generation's program refuses a spawn as a new target by
    /// its body type: the target setter puts the previous target back,
    /// silently and with nothing sent (program read R44). A target the
    /// server sets is kept whatever its body type.
    #[must_use]
    pub fn refuses_target(&self, spawn: &crate::SpawnState) -> bool {
        self.generation()
            .targeting()
            .is_some_and(|rules| rules.refuses(spawn.body_type))
    }

    /// Whether this generation's program interacts with a spawn of its body
    /// type at all (program read R44, 0x4a7356).
    #[must_use]
    pub fn interacts_with(&self, spawn: &crate::SpawnState) -> bool {
        self.generation()
            .targeting()
            .is_none_or(|rules| rules.interacts(spawn.body_type))
    }

    /// Whether this generation's program hides a spawn by its body type, so
    /// it is neither drawn nor named (program read R44, 0x480409; whether
    /// the model is drawn is inferred, recording checklist 6.486). Apart
    /// from invisibility: no See Invisible reveals it.
    #[must_use]
    pub fn hides_by_body(&self, spawn: &crate::SpawnState) -> bool {
        self.generation()
            .targeting()
            .is_some_and(|rules| rules.hides(spawn.body_type))
    }

    /// Reported health of the living actor the server named as the
    /// target's target. This display never selects or authorizes a target.
    #[must_use]
    pub fn target_of_target_health(&self) -> Option<u8> {
        let id = self.zone.target_of_target?;
        if !self.in_world()
            || self.target_stale()
            || self.spawn(id).is_some_and(|actor| {
                !matches!(
                    actor.state.kind,
                    crate::SpawnKind::Player | crate::SpawnKind::Npc
                )
            })
        {
            return None;
        }
        self.health(id)
    }

    /// The player's target.
    #[must_use]
    pub const fn target(&self) -> &Target {
        &self.target
    }

    /// Correlation ID for the next explicit local target choice.
    ///
    /// # Panics
    /// Panics if all 64-bit selection IDs have been used in this process.
    #[must_use]
    pub fn next_target_request(&self) -> u64 {
        self.target_sequence
            .checked_add(1)
            .expect("target sequence exhausted")
    }

    /// Current target identity for a queued action. A pending local choice,
    /// unresolved server ID or lost incarnation has no usable identity.
    #[must_use]
    pub fn target_intent(&self) -> Option<eq_network_game::targets::TargetState> {
        self.target.authority.filter(|state| {
            self.in_world()
                && self.target.sent
                && state.available
                && state.spawn_id == self.target.selected
                && !self.target_stale()
        })
    }

    /// Whether the target is gone: its spawn despawned, was replaced or
    /// turned invisible. The player choosing themselves never goes stale.
    #[must_use]
    pub fn target_stale(&self) -> bool {
        if self.target.server_selected
            && self.target.authority.is_some_and(|state| !state.available)
        {
            return self.target.selected.is_some();
        }
        self.target.selected.is_some_and(|id| {
            !self.is_player(id)
                && self.zone.spawns.get(&id).is_none_or(|spawn| {
                    !self.can_see(&spawn.state) || Some(spawn.revision) != self.target.revision
                })
        })
    }

    /// The level color the server gave when the player last considered a
    /// spawn.
    #[must_use]
    pub fn considered(&self, id: u16) -> Option<ConColor> {
        self.zone.considered.get(&id).copied()
    }

    /// The display color of a considered spawn. Where the server's rules say
    /// so, it is an NPC's difficulty by level when both levels are known. Otherwise use
    /// the received color, which stays available through [`Self::considered`].
    #[must_use]
    pub fn consider_color(&self, id: u16) -> Option<ConColor> {
        let reported = self.considered(id)?;
        if self
            .rules()
            .is_some_and(|rules| rules.considers_by_level.value)
            && let Some((player, spawn)) = self.player().zip(self.spawn(id))
            && spawn.state.kind == crate::SpawnKind::Npc
            && let Some(estimate) = crate::maps::level_con(player.level, spawn.state.level, false)
        {
            return Some(estimate);
        }
        (!matches!(reported, ConColor::Other(_))).then_some(reported)
    }

    /// Whether a spawn ID is the player's.
    #[must_use]
    pub fn is_player(&self, id: u16) -> bool {
        self.player
            .as_ref()
            .is_some_and(|player| player.spawn_id == id)
    }

    /// A spawn's latest one-shot motion, such as a swing, the player's own
    /// included, while it is in view.
    #[must_use]
    pub fn motion_of(&self, id: u16) -> Option<Motion> {
        self.motions_of(id).last().copied()
    }

    /// A spawn's latest one-shot motions, oldest first: more than one can
    /// come between two frames, such as the swings of a double attack.
    #[must_use]
    pub fn motions_of(&self, id: u16) -> &[Motion] {
        self.zone.motions.get(&id).map_or(&[], Vec::as_slice)
    }

    /// When a corpse in view died, for one the player saw die rather than
    /// one that arrived dead.
    #[must_use]
    pub fn died_at(&self, id: u16) -> Option<std::time::Instant> {
        self.zone.deaths.get(&id).copied()
    }

    /// The latest cast a spawn completed, the player's own included, while
    /// it is in view: its spell landed while the cast was under way.
    #[must_use]
    pub fn completed_cast_of(&self, id: u16) -> Option<CastDone> {
        self.zone.completions.get(&id).copied()
    }

    /// The spell a spawn is casting, the player's own included, while the
    /// cast is under way and the spawn in view.
    #[must_use]
    pub fn casting_of(&self, id: u16) -> Option<u16> {
        self.zone.casts.get(&id).map(|cast| cast.spell_id)
    }

    /// The latest spell that landed on a spawn, the player included, while
    /// it is in view.
    #[must_use]
    pub fn landing_on(&self, id: u16) -> Option<Landing> {
        self.zone.landings.get(&id).copied()
    }

    /// How many times the player's reported posture has changed, wrapping.
    /// A first standing, as at zone entry, doesn't count; a first other
    /// posture and every change of a known one do, so a reader that looks
    /// once a frame still sees a change and its undoing in the same frame.
    #[must_use]
    pub const fn player_posture_changes(&self) -> u32 {
        self.player_posture_changes
    }

    /// How many drowning records aimed at the player the server has sent,
    /// wrapping. The Titanium program empties the air counter for each
    /// while the player's head is under (read R49-3b); a reader that looks
    /// once a frame sees each new one.
    #[must_use]
    pub const fn drowning_records(&self) -> u32 {
        self.drowning_records
    }

    /// Whether the player holds a Feign Death standing (Move While Feigned,
    /// 6.454), as the session last said: a jump then goes without its
    /// crouch's posture reports, which would end the feign (6.600).
    #[must_use]
    pub const fn feign_held(&self) -> bool {
        self.zone.feign_held
    }

    /// The posture last reported for the player or a spawn.
    #[must_use]
    pub fn posture(&self, id: u16) -> Option<PostureState> {
        if self.is_player(id) {
            return self.zone.player_posture;
        }
        self.zone.spawns.get(&id).and_then(|spawn| spawn.posture)
    }

    /// The health last reported for the player or a spawn, in percent.
    #[must_use]
    pub fn health(&self, id: u16) -> Option<u8> {
        match self.player.as_ref() {
            Some(player) if player.spawn_id == id => player.hp_percent,
            _ => self.zone.spawns.get(&id).and_then(|spawn| spawn.health),
        }
    }

    /// Own health in percent once explicitly observed in this admission.
    /// The zone-entry spawn can give a placeholder (`EQEmu` sends 1), so
    /// its display value is not evidence of low health. A reported death
    /// remains zero until the world admits the player again.
    #[must_use]
    pub fn observed_player_health(&self) -> Option<u8> {
        let player = self.player.as_ref()?;
        self.session_id?;
        if self.is_dead() {
            return Some(0);
        }
        match self.zone.player_health_source {
            super::zone::PlayerHealthSource::ZoneEntry => None,
            super::zone::PlayerHealthSource::Update => player.hp_percent,
        }
    }

    /// The zone's doors.
    #[must_use]
    pub const fn doors(&self) -> &DoorTable {
        &self.zone.doors
    }

    /// The zone's items on the ground and world containers.
    #[must_use]
    pub const fn objects(&self) -> &Objects {
        &self.zone.objects
    }

    /// The player's mana, endurance and experience.
    #[must_use]
    pub const fn vitals(&self) -> &Vitals {
        &self.vitals
    }

    /// The player's HP to show, current and maximum, once reported: what the
    /// server reported, with what equipped items add when it leaves that out.
    #[must_use]
    pub fn hit_points(&self) -> Option<(u32, u32)> {
        self.vitals.hit_points(self.dying.dead())
    }

    /// Whether [`Self::hit_points`] has all it is worked out from: false while
    /// the inventory is out of date or a worn item can't be read.
    #[must_use]
    pub const fn hit_points_settled(&self) -> bool {
        self.vitals.item_hp_settled
    }

    /// Signed HP and maximum for Titanium's current HP text. Other
    /// generations keep the existing display projection.
    #[must_use]
    pub fn titanium_hit_points(&self) -> Option<(i64, i64)> {
        self.generation
            .models_unconscious()
            .then(|| self.vitals.signed_hit_points(self.is_dead()))
            .flatten()
    }

    /// Titanium's signed own-HP gauge. Its purple fill scale is separate
    /// from HP counts, health percentages and unconscious/death state.
    #[must_use]
    pub fn hit_point_gauge(&self) -> Option<super::HpGauge> {
        self.generation
            .models_unconscious()
            .then(|| self.vitals.gauge(self.is_dead()))
            .flatten()
    }

    /// The last signed HP report with equipped item HP counted from the
    /// current worker inventory. None means the report, player or equipment
    /// facts needed for that count are missing. This retains negative values
    /// and is independent of the display clamp and established death state;
    /// it does not by itself establish unconsciousness or death.
    #[must_use]
    pub fn counted_hit_points(&self) -> Option<i64> {
        self.vitals
            .counted_hp(self.player.as_ref()?, &self.inventory)
    }

    /// The player's inventory, bank and cursor as the server reported them,
    /// with the ordered local projection of successfully queued moves.
    #[must_use]
    pub fn inventory(&self) -> &Inventory {
        self.inventory_moves
            .projected
            .as_ref()
            .unwrap_or(&self.inventory)
    }

    /// The ordered worker replica, including only locally submitted predictions
    /// and received server updates. Movement weight, equipment and food must use
    /// this same view. It does not imply server acceptance of submitted moves.
    #[must_use]
    pub const fn worker_inventory(&self) -> &Inventory {
        &self.inventory
    }

    /// The corpse the player is looting.
    #[must_use]
    pub const fn loot(&self) -> Option<&Loot> {
        self.zone.trade.loot.as_ref()
    }

    /// The generation's reply boundary for automatic loot continuation.
    #[must_use]
    pub const fn loot_continuation(&self) -> super::LootContinuation {
        super::LootContinuation::of(self.generation)
    }

    /// Cursor coins reported during this admission. A fresh wallet may show
    /// zero before the first report has arrived.
    #[must_use]
    pub const fn known_cursor_coins(&self) -> Option<Coins> {
        self.known_cursor_coins
    }

    /// The coins in a place, where the client knows them: a trade window's
    /// only while it is open.
    #[must_use]
    pub fn coins_in(&self, place: crate::money::CoinPlace) -> Option<Coins> {
        use crate::money::CoinPlace;
        match place {
            CoinPlace::Trade => self
                .zone
                .trade
                .exchange
                .as_ref()
                .filter(|exchange| exchange.open)
                .map(|_| self.wallet.given),
            place => self.wallet.get(place),
        }
    }

    /// The give or trade window the player asked for or has open.
    #[must_use]
    pub const fn exchange(&self) -> Option<&Exchange> {
        self.zone.trade.exchange.as_ref()
    }

    /// The coins the other player put in the open trade window.
    #[must_use]
    pub fn offered_coins(&self) -> Option<Coins> {
        self.zone
            .trade
            .exchange
            .as_ref()
            .filter(|exchange| exchange.open)
            .map(|_| self.wallet.offered)
    }

    /// How fed and watered the player is, as the server last said.
    #[must_use]
    pub const fn nourishment(&self) -> Option<crate::food::Nourishment> {
        self.nourishment
    }

    /// The merchant the player is trading with.
    #[must_use]
    pub const fn merchant(&self) -> Option<&Merchant> {
        self.zone.trade.merchant.as_ref()
    }

    /// A stamp for the current received stock entry, scoped to this world
    /// admission. An unchanged replay preserves it; changing, removing or
    /// reopening the entry invalidates it. Removed keys are not retained.
    /// This identifies a displayed selection, not permission to purchase.
    #[must_use]
    pub fn merchant_slot_revision(&self, slot: u32) -> Option<u64> {
        self.merchant()?.stock.get(&slot)?;
        self.zone.trade.merchant_slots.get(&slot).copied()
    }

    /// An item's definition, when the server sent it this admission.
    #[must_use]
    pub fn item(&self, id: u32) -> Option<&crate::ItemDetails> {
        self.items.get(id)
    }

    /// A received item definition and its observation revision in this admission.
    #[must_use]
    pub fn item_observation(&self, id: u32) -> Option<(u64, &crate::ItemDetails)> {
        self.items.observation(id)
    }

    /// How the session lets the player move, once it says.
    #[must_use]
    pub const fn motion(&self) -> Option<MotionGrant> {
        self.moving.grant()
    }

    /// Camping under way.
    #[must_use]
    pub const fn camp(&self) -> Option<Camp> {
        self.camping.under_way()
    }

    /// Whether the player's seat holds their facing
    /// ([`crate::movement::frame::seat_holds_facing`]).
    #[must_use]
    pub fn seat_holds_facing(&self) -> bool {
        crate::movement::frame::seat_holds_facing(
            self.player()
                .and_then(|player| self.posture(player.spawn_id))
                == Some(crate::PostureState::Sitting),
        )
    }

    /// The coins the player carries, as last reported.
    #[must_use]
    pub const fn coins(&self) -> Option<&Coins> {
        self.wallet.purse.as_ref()
    }

    /// An estimate from the displayed inventory, in the weight units used for
    /// landing costs (TAKP Batch 1 R3, recording checklist item 6.161):
    /// a tenth of each item's weight and a fortieth of each coin. The
    /// program lessens a bag's contents by the bag's reduction, which the
    /// item data the sessions decode lacks, so they count in full; a stack
    /// counts each of its units; and worn items, the carried packs and
    /// bags, the cursor and the coins in the purse and on the cursor count
    /// (this client's reading).
    #[must_use]
    pub fn carried_weight(&self) -> f32 {
        let items: u64 = self
            .inventory
            .items()
            .iter()
            .filter(|(slot, _)| {
                slot.is_equipment()
                    || slot.is_carried()
                    || **slot == crate::inventory::InventorySlot::CURSOR
                    || slot.is_in_cursor_bag()
            })
            .map(|(_, item)| {
                u64::from(item.details.weight_tenths)
                    * u64::from(item.stack_count.unwrap_or(1).max(1))
            })
            .sum();
        let coins: u64 = [self.wallet.purse.unwrap_or_default(), self.wallet.cursor]
            .iter()
            .map(|coins| {
                [coins.platinum, coins.gold, coins.silver, coins.copper]
                    .into_iter()
                    .map(u64::from)
                    .sum::<u64>()
            })
            .sum();
        // Weights past 2^24 tenths lose only fractions of a unit.
        #[allow(clippy::cast_precision_loss)]
        let weight = items as f32 / 10.0 + coins as f32 * 0.025;
        weight
    }

    /// Last received same-zone repositioning with a revision within its admission.
    #[must_use]
    pub const fn last_same_zone_relocation(&self) -> Option<(u64, crate::SameZoneRelocation)> {
        self.transfers.relocation()
    }

    /// Last local WLD pad snap in the current admission.
    #[must_use]
    pub const fn last_local_pad(&self) -> Option<crate::LocalPadCrossing> {
        self.transfers.last_pad()
    }

    /// The player's own casting and gem timers.
    #[must_use]
    pub const fn casting(&self) -> &Casting {
        &self.casting
    }

    /// The player's buffs and the lasting effects not yet slotted.
    #[must_use]
    pub const fn buffs(&self) -> &BuffTracker {
        &self.buffs
    }

    /// The player's spellbook.
    #[must_use]
    pub const fn spell_book(&self) -> Option<&SpellBook> {
        self.spellbook.book()
    }

    /// The spellbook change in flight, until confirmed.
    #[must_use]
    pub const fn book_action(&self) -> Option<&BookActionStatus> {
        match self.book_action_status() {
            Some(BookActionStatus::Confirmed) => None,
            status => status,
        }
    }

    /// The last worker status, including explicit confirmation when received.
    /// An absent status supplies no evidence that a request succeeded.
    #[must_use]
    pub const fn book_action_status(&self) -> Option<&BookActionStatus> {
        self.spellbook.action()
    }

    /// A book request already sent whose matching result has not arrived.
    /// Preparing a spell is interruptible and has not sent that request yet.
    #[must_use]
    pub const fn book_request_pending(&self) -> bool {
        matches!(
            self.spellbook.action(),
            Some(
                BookActionStatus::Submitted
                    | BookActionStatus::AwaitingReply
                    | BookActionStatus::Unconfirmed
            )
        )
    }

    /// The worker's actual memorization gauge, not an elapsed-time prediction.
    #[must_use]
    pub const fn memorization_progress(
        &self,
    ) -> Option<&eq_network_game::spells::MemorizationProgress> {
        self.spellbook.memorization()
    }

    /// Counts the session's spellbook replies, so that two alike still differ.
    #[must_use]
    pub const fn book_action_revision(&self) -> u64 {
        self.spellbook.action_revision()
    }

    /// Whether the player can act now: admitted, connected, alive and not
    /// zoning.
    #[must_use]
    pub const fn in_world(&self) -> bool {
        self.connected
            && self.session_id.is_some()
            && !self.dying.dead()
            && !self.transfers.pending()
    }

    /// Whether a reply that names this admission still applies: it is the
    /// current one and connected.
    #[must_use]
    pub fn accepts_reply(&self, session_id: u64) -> bool {
        self.connected && self.session_id == Some(session_id)
    }
}

impl super::ClientWorld {
    /// Session-clock carrier reports, shared with the movement validator.
    #[must_use]
    pub const fn carriers(&self) -> &eq_network_game::movement::Carriers {
        &self.zone.carriers
    }
}

impl super::ClientWorld {
    /// Correlated current-admission acquire/release knowledge. This does not
    /// enable steering or turn an echoed release into proof of prior ownership.
    #[must_use]
    pub const fn boat_control(&self) -> crate::boats::ControlState {
        self.zone.boat_control
    }

    /// Latest raw received packet, separate from the correlated state.
    #[must_use]
    pub const fn boat_control_notice(&self) -> Option<crate::boats::ControlBoat> {
        self.zone.boat_notice
    }

    /// How the player is arriving aboard a boat, as the session last said.
    #[must_use]
    pub const fn arrival(&self) -> Option<&crate::boats::riders::Arrival> {
        self.zone.arrival.as_ref()
    }

    /// Whether the session holds the player's movement for an arrival
    /// aboard: it awaits the host's placement on the boat, or the server's
    /// transfer.
    #[must_use]
    pub const fn arrival_held(&self) -> bool {
        matches!(
            self.zone.arrival,
            Some(
                crate::boats::riders::Arrival::Aboard { .. }
                    | crate::boats::riders::Arrival::Waiting { .. }
            )
        )
    }
}
