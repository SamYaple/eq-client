use crate::{
    ViewerSettings,
    online::OnlineState,
    outbox::Outbox,
    trade::loot_range::{Model, OriginHeight},
};
use bevy::prelude::*;
use eq_client_core::{ClientCommand, WorldPosition};
use std::time::{Duration, Instant};

// Titanium `eqgame.exe` trade update 0x569dcc adds 500 ms to its clock at
// 0x569df2 before the next active-trade check.
const PERIOD: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(crate) struct Range {
    partner: Option<(u64, u16, u64)>,
    height: OriginHeight,
    next: Option<Instant>,
}

impl Range {
    fn due(&mut self, partner: Option<(u64, u16, u64)>, now: Instant) -> bool {
        if self.partner != partner {
            *self = Self {
                partner,
                ..Self::default()
            };
        }
        if partner.is_none() || self.next.is_some_and(|next| now < next) {
            return false;
        }
        self.next = Some(now + PERIOD);
        true
    }
}

// Titanium's trade update calls 0x439d16 for 3D spawn-origin distance.
// At 0x569e03–0x569e38 it closes above the partner's scaled origin height
// (spawn +0x238) plus the 20.0 stored at 0x644368.
fn beyond(own: WorldPosition, partner: WorldPosition, height: f32) -> bool {
    let distance = (own.x - partner.x)
        .hypot(own.y - partner.y)
        .hypot(own.z - partner.z);
    distance.is_finite() && distance > height + 20.0
}

/// Titanium polls both spawn origins during an open exchange. Only the
/// session can return the contents of the trade slots.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
pub(crate) fn close_distant(
    mut online: ResMut<OnlineState>,
    outbox: ResMut<Outbox>,
    settings: Res<ViewerSettings>,
    models: Query<&Model>,
    mut range: Local<Range>,
) {
    let world = online.world();
    let partner = if crate::generations::installed(settings.0.installed_client).closes_distant_trade
    {
        world.exchange().filter(|exchange| exchange.open)
    } else {
        None
    };
    let pair = partner.and_then(|exchange| {
        let spawn = world.spawn(exchange.with)?;
        Some((world.session_id()?, exchange.with, spawn.incarnation))
    });
    if !range.due(pair, Instant::now()) {
        return;
    }
    let Some((_, id, _)) = pair else { return };
    let (Some(own), Some(partner)) = (world.player(), world.spawn(id)) else {
        return;
    };
    let model = models.iter().find(|model| model.current(world, id));
    if let Some(height) = range.height.get(world, &settings.0, id, model)
        && beyond(own.position, partner.state.position, height)
        && outbox
            .try_post(world, |stamp| {
                ClientCommand::Trade(stamp.on(super::TradeCommand::Cancel))
            })
            .is_ok()
    {
        online.close_trade();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_spawn_can_cross_the_three_dimensional_give_boundary() {
        let origin = WorldPosition::default();
        for (distance, closes) in [(23.749, false), (23.75, false), (23.751, true)] {
            let across = WorldPosition {
                x: distance,
                ..origin
            };
            let above = WorldPosition {
                z: distance,
                ..origin
            };
            for moving in [across, above] {
                assert_eq!(beyond(moving, origin, 3.75), closes);
                assert_eq!(beyond(origin, moving, 3.75), closes);
            }
        }
    }

    #[test]
    fn range_checks_follow_the_open_session_and_partner_clock() {
        let start = Instant::now();
        let mut range = Range::default();
        let partner = Some((3, 42, 7));
        assert!(range.due(partner, start));
        assert!(!range.due(partner, start + Duration::from_millis(499)));
        assert!(range.due(partner, start + PERIOD));
        assert!(range.due(Some((3, 42, 8)), start + PERIOD));
        assert!(!range.due(None, start + PERIOD));
        assert!(range.due(Some((4, 42, 8)), start + PERIOD));
    }
}
