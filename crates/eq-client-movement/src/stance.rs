//! The standing height, the headroom probe and the ducked collision height
//! a move is tested with, and whether a jump stands a ducked player up.
use super::PlayerBody;
use eq_client_assets::ui::InstalledClient;
use eq_client_core::{
    Posture, PostureState,
    movement::{CollisionWorld, Ducked},
    world::ClientWorld,
};

/// One decision at launch for every host jump source. Both programs attempt
/// a tested stand while ducked, then launch even if it fails (read 2026-11-24).
/// The worker executes this answer without making a geometry decision of its
/// own. Passive motion and ordinary ducked moves never call this function.
pub fn jump_posture(
    world: &ClientWorld,
    outbox: &dyn eq_client_core::outbox::Sender,
) -> eq_client_core::JumpPosture {
    let ducked = world
        .player()
        .is_some_and(|player| world.posture(player.spawn_id) == Some(PostureState::Ducking));
    if ducked
        && world.generation().ducking().jump_attempts_stand
        && outbox.posture_allowed(world, Posture::Standing)
    {
        eq_client_core::JumpPosture::StandIfDucked
    } else {
        eq_client_core::JumpPosture::Keep
    }
}

/// The headroom test's S uses the same model scale as the held gate work:
/// default player `ROffset` 3.125 times the drawn scale, including the zone's
/// classic-scale flag. Posture never changes the origin or this value.
pub fn stand_height(client: InstalledClient, world: &ClientWorld, body: &PlayerBody) -> f32 {
    let Some((player, flag)) = world.player().zip(world.classic_model_scale_flag()) else {
        return body.feet_offset;
    };
    let scale = client.model_scale().drawn_scale(
        player.race,
        player.gender,
        player.size,
        eq_client_assets::scale::ZoneScale {
            classic_reduced: flag != 0,
        },
    );
    eq_client_core::drawn_feet_offset(scale)
}

/// Read probe terms; the Titanium model radius remains the existing estimate.
/// Its engine's actor radius factor is not yet available to this host.
pub fn headroom_probe(
    client: InstalledClient,
    world: &ClientWorld,
    stand: f32,
) -> eq_client_core::movement::HeadroomProbe {
    let mut probe = headroom_dimensions(client, stand);
    probe.permits_missing_floor = crate::generations::installed(client).missing_floor_zones
        && (matches!(world.zone_number(), Some(0x47 | 0x4b | 0x96)));
    probe
}

/// The headroom probe for a body of this stand height in this client.
pub fn headroom_dimensions(
    client: InstalledClient,
    stand: f32,
) -> eq_client_core::movement::HeadroomProbe {
    let mac = crate::generations::installed(client).mac_headroom_radius;
    let radius = if mac { 0.25 * stand } else { 0.1 * stand };
    eq_client_core::movement::HeadroomProbe {
        // Both native floor helpers use .1 only for an exactly zero product.
        floor_radius: if radius == 0.0 { 0.1 } else { radius },
        ceiling_radius: if mac {
            0.5
        } else {
            eq_client_assets::falls::sphere_radius(stand)
        },
        floor_bias: 0.001,
        // Mac 0x504554's -.5 is cancelled by 0x4b3aa2's +.5.
        floor_offset: 0.0,
        retreat: if mac { 0.0 } else { 0.001 },
        permits_missing_floor: false,
        permits_missing_ceiling: !mac,
    }
}

/// Need and zero ducked lift are read on Titanium and Mac; the capsule
/// conversion is ours. Its additional native-radius bound uses the standing
/// sweep's one estimate; on Mac that bound is inferred, not a read actor shape.
/// `RoF2` follows Titanium provisionally, still unread.
pub fn movement_height(
    client: InstalledClient,
    world: &ClientWorld,
    body: &PlayerBody,
    posture: Option<PostureState>,
) -> f32 {
    if posture != Some(PostureState::Ducking) {
        return body.height;
    }
    ducked(client, world, body).map_or(body.height, |ducked| ducked.height)
}

/// The world a ducked body meets; None for any other posture.
pub(crate) fn ducked_world(
    base: &CollisionWorld,
    client: InstalledClient,
    world: &ClientWorld,
    body: &PlayerBody,
    posture: Option<PostureState>,
) -> Option<CollisionWorld> {
    (posture == Some(PostureState::Ducking)).then(|| {
        base.clone()
            .with_body_posture(true)
            .with_collision_height(movement_height(client, world, body, posture))
    })
}

/// What the player's body is ducked, and the room it stands upright in, where
/// the program ducks it; None where it tests no headroom.
pub fn ducked(client: InstalledClient, world: &ClientWorld, body: &PlayerBody) -> Option<Ducked> {
    let rule = client.headroom()?;
    let stand = stand_height(client, world, body);
    Some(Ducked {
        height: eq_client_core::movement::ducked_height(
            stand,
            rule.room(stand, true, false),
            eq_client_assets::falls::sphere_radius(stand),
            body.height,
        ),
        room: rule.room(stand, false, false),
    })
}
