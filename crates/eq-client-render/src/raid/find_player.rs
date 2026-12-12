//! Measured inputs for the received route. The local map guide has separate custody.
use crate::{
    Player, PlayerBody, breath::head::Basis, character::AnimatedCharacter,
    find_path::PlayerSnapshot, online::OnlineState,
};
use bevy::prelude::*;
use eq_client_core::{Capability, GameDialect, axes, world::ClientWorld};

type DrawnPlayer<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        &'static PlayerBody,
        Option<&'static Basis>,
        Option<&'static AnimatedCharacter>,
    ),
    With<Player>,
>;

/// The raw triple is ordered Y, X, Z. Apply the measured soles offset before
/// leaving render space, where Y is vertical.
fn feet(origin: Vec3, offset: f32) -> Option<[f32; 3]> {
    let point = axes::to_world(origin - Vec3::Y * offset);
    point.is_finite().then_some([point.y, point.x, point.z])
}

fn floor_bypass(world: &ClientWorld) -> Option<bool> {
    let player = world.player()?;
    // The spawn appearance establishes provenance. The listing follows later
    // GM updates, including a received off after a true admission flag.
    player
        .appearance
        .titanium_gm
        .map(|_| player.listing.game_master)
}

pub(super) fn admission(world: &ClientWorld) -> Option<u64> {
    match world.generation() {
        GameDialect::Titanium if world.in_world() && world.can(Capability::Raiding) => {
            world.session_id()
        }
        GameDialect::Titanium | GameDialect::EqMac | GameDialect::Rof2 => None,
    }
}

#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
pub(super) fn snapshot(
    online: Res<OnlineState>,
    player: DrawnPlayer,
    mut snapshot: ResMut<PlayerSnapshot>,
) {
    let world = online.world();
    let admission = admission(world);
    *snapshot = PlayerSnapshot {
        admission,
        ..default()
    };
    if admission.is_none() || online.scene_loading() {
        return;
    }
    let Ok((pose, body, basis, actor)) = player.single() else {
        return;
    };
    snapshot.feet_raw = feet(pose.translation, body.feet_offset);
    snapshot.skip_floor = floor_bypass(world);
    if !world.own_model_changed()
        && let Some((basis, actor)) = basis.zip(actor)
    {
        snapshot.scaled_roffset = basis.scaled(actor.draw_scale());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::testing;
    use eq_client_core::{WorldEvent, listing::ListingChange};

    #[test]
    fn received_find_uses_measured_soles_and_preserves_raw_axis_order() {
        let [north, west, up] = feet(Vec3::new(24.0, -7.0, 31.0), 3.5).unwrap();
        assert!((north - 24.0).abs() < f32::EPSILON);
        assert!((west + 31.0).abs() < f32::EPSILON);
        assert!((up + 10.5).abs() < f32::EPSILON);
        assert!(feet(Vec3::NAN, 1.0).is_none());
        assert!(feet(Vec3::ZERO, f32::INFINITY).is_none());
    }

    #[test]
    fn received_find_floor_bypass_tracks_own_listing_changes_and_new_admission() {
        let mut online = OnlineState::new(true);
        let mut player = testing::player(7);
        player.appearance.titanium_gm = Some(1);
        player.listing.game_master = true;
        testing::admit(&mut online, 1, player);
        assert_eq!(floor_bypass(online.world()), Some(true));
        for (spawn_id, value, expected) in [(8, false, true), (7, false, false), (7, true, true)] {
            testing::news(
                &mut online,
                [WorldEvent::Listing {
                    spawn_id,
                    change: ListingChange::GameMaster(value),
                }],
            );
            assert_eq!(floor_bypass(online.world()), Some(expected));
        }
        let mut next = testing::player(7);
        next.appearance.titanium_gm = None;
        testing::enter_with(&mut online, 2, next, None, Vec::new());
        assert_eq!(floor_bypass(online.world()), None);
        assert_eq!(admission(online.world()), None);
    }
}
