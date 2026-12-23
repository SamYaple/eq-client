//! Walking the offline viewer's body. A session's player moves in `motion`.
use crate::camera::{self, OrbitCamera, camera_relative_direction};
use crate::motion::PlayerBody;
use crate::{keys, online, scene_collision};
use bevy::prelude::*;
use eq_client_world::scene::Player;

pub(crate) fn move_player(
    keys: keys::Keys,
    online: Res<online::OnlineState>,
    time: Res<Time>,
    collision: scene_collision::PlayerCollision,
    mut airborne: Local<eq_client_core::movement::AirborneController>,
    mut players: Query<(&mut Transform, &PlayerBody), With<Player>>,
    mut cameras: Query<(&mut OrbitCamera, Has<camera::FreeCamera>)>,
) {
    // A selection preview is placed by its spot, including on passable
    // drawn surfaces. The offline free viewer must not walk or drop it.
    if online.enabled || online.selection.is_some() {
        airborne.reset();
        return;
    }
    let Ok((mut player, body)) = players.single_mut() else {
        return;
    };
    let Ok((mut camera, free)) = cameras.single_mut() else {
        return;
    };
    let accepts_input = keys.has_keyboard() && !free;
    let (horizontal, vertical) = if accepts_input {
        (
            keys.map
                .axis(&keys.input, keys::Act::CameraLeft, keys::Act::CameraRight),
            keys.map
                .axis(&keys.input, keys::Act::CameraBack, keys::Act::CameraForward),
        )
    } else {
        (0.0, 0.0)
    };
    let direction = camera_relative_direction(horizontal, vertical, camera.yaw);
    if direction != Vec3::ZERO {
        player.rotation = Quat::from_rotation_y(direction.x.atan2(direction.z));
    }
    let view = collision.view(&online);
    let Some(world) = view.as_deref() else {
        return;
    };
    let feet = player.translation - Vec3::Y * body.feet_offset;
    let delta = eq_client_core::movement::displacement(direction, 6.0, time.delta_secs());
    // Preview tuning only: not a claim about EQ gravity, jump impulse or wire velocity.
    let physics = eq_client_core::movement::VerticalPhysics {
        gravity: 32.0,
        terminal_speed: 40.0,
        jump_speed: 10.0,
        air_factor: 1.0,
        frames_per_step: 1,
        ground_tolerance: eq_client_core::movement::MAX_GROUNDED_STEP,
        climb: eq_client_core::movement::MAX_GROUNDED_STEP,
        edge_climb: None,
        most_rise: None,
        airborne_clear: 0.0,
        steers_in_air: true,
    };
    player.translation = airborne.step(
        world,
        feet,
        physics,
        eq_client_core::movement::MotionStep {
            horizontal: delta,
            jump: accepts_input && keys.pressed(keys::Act::Jump),
            seconds: time.delta_secs(),
            height: body.height,
        },
    ) + Vec3::Y * body.feet_offset;
    if let Some(landing) = airborne.take_landing() {
        debug!(
            fall_distance = landing.fall_distance,
            impact_speed = landing.impact_speed,
            damage =
                world.landing_damage(player.translation - Vec3::Y * body.feet_offset, landing, 0),
            "Offline landing; nothing is sent"
        );
    }
    camera.focus = player.translation;
}
