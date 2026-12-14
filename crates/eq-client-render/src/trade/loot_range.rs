//! Titanium's shown loot window asks once to close, then awaits the server.
use super::{Panel, Rows, TradeState};
use crate::{
    ViewerConfig, ViewerSettings, breath::head::Basis, online::OnlineState, outbox::Outbox,
};
use bevy::prelude::*;
use eq_client_core::{ClientCommand, world::ClientWorld};
use eq_client_core::{loot::LootCommand, stamp::Stamp};
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_millis(500);

/// The actual prepared actor's model and scale, including a Human stand-in.
/// A marker, pending model or stale incarnation cannot supply native S.
#[derive(Component, Clone)]
pub(crate) struct Model {
    spawn_id: u16,
    revision: u64,
    zone_flag: Option<u32>,
    code: String,
    scale: f32,
}

impl Model {
    pub(crate) fn new(
        spawn_id: u16,
        revision: u64,
        zone_flag: Option<u32>,
        code: &str,
        scale: f32,
    ) -> Self {
        Self {
            spawn_id,
            revision,
            zone_flag,
            code: code.into(),
            scale,
        }
    }

    pub(crate) fn current(&self, world: &ClientWorld, spawn_id: u16) -> bool {
        self.spawn_id == spawn_id
            && world
                .spawn(spawn_id)
                .is_some_and(|spawn| spawn.revision == self.revision)
            && self.zone_flag.is_some()
            && self.zone_flag == world.classic_model_scale_flag()
            && self.scale.is_finite()
            && self.scale > 0.0
    }
}

/// Scaled origin height from the actual prepared model. A cached model
/// still has to match the spawn revision and the zone's model scale.
#[derive(Default)]
pub(crate) struct OriginHeight {
    model: Option<Model>,
    reference: Option<Basis>,
    reference_for: Option<String>,
}

impl OriginHeight {
    pub(crate) fn get(
        &mut self,
        world: &ClientWorld,
        settings: &ViewerConfig,
        id: u16,
        visible: Option<&Model>,
    ) -> Option<f32> {
        if let Some(model) = visible.filter(|model| model.current(world, id)) {
            self.model = Some(model.clone());
        }
        let model = self
            .model
            .as_ref()
            .filter(|model| model.current(world, id))?;
        if self.reference_for.as_deref() != Some(model.code.as_str()) {
            self.reference_for = Some(model.code.clone());
            self.reference = settings
                .eq_directory
                .as_deref()
                .and_then(|directory| Basis::load_model(directory, &model.code));
        }
        self.reference?.scaled(model.scale)
    }
}

#[derive(Default)]
pub(super) struct RangeClose {
    identity: Option<(u64, u16)>,
    height: OriginHeight,
    next: Option<Instant>,
    queued: bool,
}

impl RangeClose {
    pub(super) fn closing(&self, world: &ClientWorld) -> bool {
        self.queued && self.identity == identity(world)
    }

    pub(super) fn check(
        &mut self,
        world: &ClientWorld,
        settings: &ViewerConfig,
        outbox: &Outbox,
        view: (bool, Option<&Model>),
        now: Instant,
    ) {
        if !crate::generations::installed(settings.installed_client).loot_range {
            *self = Self::default();
            return;
        }
        let current = identity(world);
        if self.identity != current {
            *self = Self {
                identity: current,
                ..Self::default()
            };
        }
        if !view.0 || self.queued {
            return;
        }
        if self.next.is_some_and(|next| now < next) {
            return;
        }
        self.next = Some(now + PERIOD);
        let Some((session_id, corpse_id)) = current else {
            return;
        };
        let Some(corpse) = world.spawn(corpse_id).map(|spawn| &spawn.state) else {
            return;
        };
        let Some(player) = world.player() else {
            return;
        };
        let Some(offset) = self.height.get(world, settings, corpse_id, view.1) else {
            return;
        };
        if !beyond(player.position, corpse.position, offset) {
            return;
        }
        // Queue acceptance is not a server reply. Retain the frame, all
        // rows and pending item custody; never resend an uncertain close.
        if outbox
            .send(
                world,
                ClientCommand::Looting(Stamp::now(session_id).on(LootCommand::End { corpse_id })),
            )
            .is_ok()
        {
            self.queued = true;
        }
    }
}

fn identity(world: &ClientWorld) -> Option<(u64, u16)> {
    Some((
        world.session_id()?,
        world.loot().filter(|loot| loot.granted)?.corpse_id,
    ))
}

fn beyond(
    own: eq_client_core::WorldPosition,
    corpse: eq_client_core::WorldPosition,
    offset: f32,
) -> bool {
    let distance = (own.x - corpse.x).hypot(own.y - corpse.y);
    distance.is_finite() && offset.is_finite() && offset > 0.0 && distance > offset * 1.5 + 20.0
}

#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
pub(crate) fn input(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    settings: Res<ViewerSettings>,
    mut trade: ResMut<TradeState>,
    panels: Query<(&Panel, &Node, Option<&InheritedVisibility>)>,
    models: Query<&Model>,
    real: crate::real_clock::RealClock,
) {
    let shown = panels.iter().any(|(panel, node, visible)| {
        panel.0 == Rows::Loot
            && node.display != Display::None
            && visible.is_none_or(|visible| visible.get())
    });
    let model = online.world().loot().and_then(|loot| {
        models
            .iter()
            .find(|model| model.current(online.world(), loot.corpse_id))
    });
    trade.range.check(
        online.world(),
        &settings.0,
        &outbox,
        (shown, model),
        real.now(),
    );
}

#[cfg(test)]
mod tests;
