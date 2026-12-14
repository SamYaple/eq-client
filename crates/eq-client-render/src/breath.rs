//! Samples local air from the player's head, independently of camera and HP.
#[cfg(test)]
mod aa_tests;
pub(super) mod head;
mod lava;
mod modifiers;
#[cfg(test)]
mod motion_tests;

use crate::{
    Player,
    motion::LiquidBasis,
    online::OnlineState,
    options::OptionsState,
    outbox::Outbox,
    spellbook::SpellNames,
    windows::{Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_assets::regions::Medium;
use eq_client_core::hazards::HazardCommand;
use eq_client_core::{
    Capability, ClientCommand, PlayerState,
    breath::{Air, Breath, Sample, titanium_capacity, water_breathing_race},
    hazards::{LiquidHazard, LiquidObservation},
    qol::Fix,
};
use std::time::Instant;

/// Admission-scoped adapter around the typed air counter.
#[derive(Resource, Default)]
pub(super) struct State {
    air: AirState,
    heat: lava::Heat,
}

/// Why the current frame could not supply an air observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Unavailable {
    OutsideAdmission,
    Gills,
    OutOfWorld,
    MovementPending,
    MovementUnconfirmed,
    SceneLoading,
    MissingHeadBasis,
    ModelChanged,
    ModelMismatch,
    MissingZoneScale,
    InvalidHeadOffset,
    UnresolvedMedium,
    MissingProfile,
    AlternateAdvancement,
    Equipment,
    Food,
    BuffSlots,
    Effects,
    UnslottedModifier,
    Capacity,
}

impl Unavailable {
    /// A short name for the gap log.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::OutsideAdmission => "outside admission",
            Self::Gills => "gills",
            Self::OutOfWorld => "out of world",
            Self::MovementPending => "movement pending",
            Self::MovementUnconfirmed => "movement unconfirmed",
            Self::SceneLoading => "scene loading",
            Self::MissingHeadBasis => "missing head basis",
            Self::ModelChanged => "model changed",
            Self::ModelMismatch => "model mismatch",
            Self::MissingZoneScale => "missing zone scale",
            Self::InvalidHeadOffset => "invalid head offset",
            Self::UnresolvedMedium => "unresolved medium",
            Self::MissingProfile => "missing profile",
            Self::AlternateAdvancement => "alternate advancement",
            Self::Equipment => "equipment",
            Self::Food => "food",
            Self::BuffSlots => "buff slots",
            Self::Effects => "effects",
            Self::UnslottedModifier => "unslotted modifier",
            Self::Capacity => "capacity",
        }
    }
}

type Probe = (Option<Medium>, Result<Sample, Unavailable>);
type Observation = (Option<Medium>, Result<(Sample, Option<u32>), Unavailable>);

impl State {
    pub(super) const fn air(&self) -> Option<Air> {
        self.air.breath.air()
    }

    pub(super) const fn probe(&self) -> Option<Probe> {
        self.air.probe
    }
}

#[derive(Default)]
struct AirState {
    admission: Option<(u64, u16)>,
    placement: u64,
    breath: Breath,
    probe: Option<Probe>,
    /// The world's drowning records count as last seen
    /// ([`eq_client_core::world::ClientWorld::drowning_records`]).
    drowning_records: Option<u32>,
}

impl AirState {
    /// Runs only in an eligible admission. Reporting policy gates damage
    /// amounts independently of the air counter.
    fn advance(
        &mut self,
        now: Instant,
        world: &eq_client_core::world::ClientWorld,
        qol: &eq_client_core::qol::Settings,
        placement: u64,
        movement: LiquidBasis,
        sample: impl FnOnce(&PlayerState) -> Observation,
    ) -> Option<u32> {
        let scope = world.session_id().zip(world.player()).filter(|_| {
            !world.ended()
                && !world.is_dead()
                && crate::generations::dialect(world.generation()).breath_read
        });
        // Skipping the counter withholds the drowning reports every Titanium
        // session takes, so the departure gate applies as it does elsewhere.
        let gills = qol.on(Fix::GillsForDays) && world.can(Capability::GameplayDepartures);
        let Some((admission, player)) = scope.filter(|_| !gills) else {
            *self = Self {
                probe: Some((
                    None,
                    Err(if scope.is_some() {
                        Unavailable::Gills
                    } else {
                        Unavailable::OutsideAdmission
                    }),
                )),
                ..Self::default()
            };
            return None;
        };
        if !world.in_world() {
            self.breath.interrupt();
            self.probe = Some((None, Err(Unavailable::OutOfWorld)));
            return None;
        }
        let can_report = qol.on(Fix::TakeEnvironmentalDamage) && world.can(Capability::Drowning);
        let scope = (admission, player.spawn_id);
        if movement == LiquidBasis::Unconfirmed {
            self.set_scope(scope, placement);
            self.breath.hide_air();
            self.probe = Some((None, Err(Unavailable::MovementUnconfirmed)));
            return None;
        }
        if movement == LiquidBasis::Pending {
            // The worker may already have moved while its result is in flight.
            // Keep the tick due so it can use the next observed position.
            self.set_scope(scope, placement);
            self.probe = Some((None, Err(Unavailable::MovementPending)));
            return None;
        }
        self.set_scope(scope, placement);
        let records = world.drowning_records();
        if self
            .drowning_records
            .replace(records)
            .is_some_and(|seen| seen != records)
        {
            // A drowning record the server sent empties the counter while
            // the head is under, as the program's does (read R49-3b).
            self.breath.empty();
        }
        let (medium, result) = sample(player);
        let (sample, maximum) = result.unwrap_or((Sample::Unknown, None));
        let amount = self.observe(
            now,
            scope,
            placement,
            sample,
            maximum.filter(|_| can_report),
        );
        self.probe = Some((medium, result.map(|(sample, _)| sample)));
        amount
    }

    fn observe(
        &mut self,
        now: Instant,
        admission: (u64, u16),
        placement: u64,
        sample: Sample,
        maximum_hp: Option<u32>,
    ) -> Option<u32> {
        self.set_scope(admission, placement);
        self.breath.sample(now, sample, maximum_hp)
    }

    fn set_scope(&mut self, admission: (u64, u16), placement: u64) {
        if self.admission != Some(admission) {
            *self = Self {
                admission: Some(admission),
                placement,
                ..default()
            };
        } else if self.placement != placement {
            self.placement = placement;
            self.breath.interrupt();
        }
    }
}

fn head_medium(
    online: &OnlineState,
    basis: Option<head::Basis>,
    player: &PlayerState,
) -> Result<Medium, Unavailable> {
    if online.scene_loading() {
        return Err(Unavailable::SceneLoading);
    }
    let basis = basis.ok_or(Unavailable::MissingHeadBasis)?;
    let mut head = eq_client_core::render_position(player.position);
    head[1] += basis.for_player(online.world(), player)?;
    online
        .regions
        .medium_at(head)
        .ok_or(Unavailable::UnresolvedMedium)
}

fn observe_head(
    online: &OnlineState,
    basis: Option<head::Basis>,
    spells: &SpellNames,
    player: &PlayerState,
) -> Observation {
    let medium = match head_medium(online, basis, player) {
        Ok(medium) => medium,
        Err(reason) => return (None, Err(reason)),
    };
    // In a zone with no breathable air a head out of water doesn't breathe
    // either: only a water-breathing race or effect 14 does (0x41a753 /
    // 0x5f6c40, zone flag 0x4000; read R41 d).
    let airless = online
        .world()
        .generation()
        .water()
        .zip(online.world().zone_number())
        .is_some_and(|(water, zone)| water.airless(zone));
    let sample = match medium {
        Medium::Air if !airless => Ok((Sample::CanBreathe, None)),
        Medium::Air | Medium::Water | Medium::Lava | Medium::OtherSubmerging => {
            submerged(online.world(), spells, player)
        }
    };
    (Some(medium), sample)
}

#[allow(clippy::needless_pass_by_value)]
pub(super) fn update(
    (online, motion, real): (
        Res<OnlineState>,
        Res<crate::motion::Controls>,
        crate::real_clock::RealClock,
    ),
    options: Res<OptionsState>,
    spells: Res<SpellNames>,
    body: Query<&head::Basis, With<Player>>,
    outbox: ResMut<Outbox>,
    mut state: ResMut<State>,
    mut shown: ResMut<Shown>,
) {
    let world = online.world();
    let now = real.now();
    let qol = &options.options.qol;
    let movement = motion.liquid_basis(world.session_id(), now);
    let report = |hazard, amount| {
        let Some((revision, player)) = world.liquid_hazard_revision().zip(world.player()) else {
            return;
        };
        let _ = outbox.post(world, |stamp| {
            ClientCommand::Hazard(stamp.on(HazardCommand::Liquid {
                hazard,
                amount,
                observation: LiquidObservation {
                    revision,
                    position: player.position,
                    sampled_at: now,
                },
            }))
        });
    };
    if let Some(amount) = state.air.advance(
        now,
        world,
        qol,
        online.placement_revision(),
        movement,
        |player| observe_head(&online, body.single().ok().copied(), &spells, player),
    ) {
        report(LiquidHazard::Drowning, amount);
    }
    if let Some((hazard, amount)) = state.heat.advance(now, &online, qol, &spells, movement) {
        report(hazard, amount);
    }
    match (state.air().is_some(), shown.is_open(WindowId::Breath)) {
        (true, false) => shown.open(WindowId::Breath),
        (false, true) => shown.close(WindowId::Breath),
        _ => (),
    }
}

/// Only resolved inventory, spell and HP inputs can produce damage.
fn submerged(
    world: &eq_client_core::world::ClientWorld,
    spells: &SpellNames,
    player: &PlayerState,
) -> Result<(Sample, Option<u32>), Unavailable> {
    let race = world
        .spawn(player.spawn_id)
        .map_or(player.race, |spawn| spawn.state.race);
    if water_breathing_race(race) {
        return Ok((Sample::CanBreathe, None));
    }
    if world.can(Capability::Drowning)
        && modifiers::read(world, spells, player, modifiers::Need::Breathing)?.water_breathing
    {
        return Ok((Sample::CanBreathe, None));
    }
    let inputs = modifiers::read(world, spells, player, modifiers::Need::Air)?;
    if inputs.water_breathing {
        return Ok((Sample::CanBreathe, None));
    }
    let capacity = titanium_capacity(race, inputs.stamina, inputs.breath_level)
        .ok_or(Unavailable::Capacity)?;
    let maximum_hp = if inputs.invulnerable {
        None
    } else {
        inputs.maximum_hp(world)
    };
    Ok((Sample::Submerged(capacity), maximum_hp))
}

/// A small meter for skins without a usable `BreathWindow`.
#[derive(Component)]
pub(super) struct Fallback;

/// The installed skin supplied an air gauge for this frame.
#[derive(Component)]
pub(super) struct NativeGauge;

#[allow(clippy::needless_pass_by_value)]
pub(super) fn fallback(
    mut commands: Commands,
    state: Res<State>,
    native: Query<(), With<NativeGauge>>,
    panel: Query<Entity, With<Fallback>>,
) {
    let visible = state.air().is_some() && native.is_empty();
    let mut panels = panel.iter();
    if visible && panels.next().is_none() {
        commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    top: px(70),
                    left: px(0),
                    right: px(0),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                GlobalZIndex(12),
                Fallback,
            ))
            .with_children(|root| {
                root.spawn((
                    Node {
                        width: px(160),
                        padding: UiRect::all(px(4)),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(4),
                        ..default()
                    },
                    crate::theme::surface(),
                ))
                .with_children(|panel| {
                    panel.spawn((
                        Text::new("Air Remaining"),
                        crate::theme::font(crate::theme::Size::Label),
                        TextColor(crate::theme::INK),
                    ));
                    panel
                        .spawn((
                            Node {
                                height: px(6),
                                width: percent(100),
                                ..default()
                            },
                            BackgroundColor(crate::theme::WELL),
                        ))
                        .with_child((
                            Node {
                                height: percent(100),
                                width: percent(0),
                                ..default()
                            },
                            BackgroundColor(crate::theme::CAST),
                            crate::skinned::Shows::Fill(8),
                        ));
                });
            });
    }
    // Keep the first existing fallback when it is needed, and remove the
    // rest even if a previous frame somehow supplied more than one.
    for panel in panels {
        commands.entity(panel).despawn();
    }
}

#[cfg(test)]
mod tests;
