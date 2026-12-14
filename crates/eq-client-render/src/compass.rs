//! The two authored compass strips follow the player's body, independently of the camera.
use crate::{map::MapMotion, online::OnlineState};
use bevy::prelude::*;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Strip {
    First,
    Second,
}

impl Strip {
    pub(crate) fn for_id(id: Option<&str>) -> Option<Self> {
        match id? {
            "CompassStrip1" => Some(Self::First),
            "CompassStrip2" => Some(Self::Second),
            _ => None,
        }
    }

    fn left(self, heading: f32) -> f32 {
        // Titanium's two 180-pixel strips and fixed pointer (eqgame.exe 0x4f9f9a).
        // The client intentionally omits the Sense Heading error added at 0x4f9fa7.
        const WIDTH: f32 = 180.0;
        let facing = heading.trunc().rem_euclid(512.0);
        let offset = (facing * (WIDTH / 512.0) - 145.0).trunc() + 47.0;
        let first = if offset > 0.0 { offset - WIDTH } else { offset };
        match self {
            Self::First => first,
            Self::Second => first + WIDTH,
        }
    }
}

#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
pub(crate) fn draw(
    online: Res<OnlineState>,
    motion: Res<MapMotion>,
    mut strips: Query<(&Strip, &mut Node, &mut Visibility)>,
) {
    let world = online.world();
    let heading = motion
        .player(world)
        .map(|position| position.heading)
        .filter(|heading| world.connected() && heading.is_finite());
    for (strip, mut node, mut visibility) in &mut strips {
        if let Some(heading) = heading {
            let left = px(strip.left(heading));
            if node.left != left {
                node.left = left;
            }
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

/// How the compass binds its skin: each strip of its picture shows only
/// while the player faces its way.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn picture(&self, id: Option<&str>, picture: &mut bevy::ecs::system::EntityCommands<'_>) {
        if let Some(strip) = Strip::for_id(id) {
            picture.insert((strip, Visibility::Hidden));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::testing as session;

    #[test]
    fn compass_strip_positions_match_the_cardinals_and_wrap() {
        for (heading, first) in [
            (0.0, -98.0),
            (128.0, -53.0),
            (256.0, -8.0),
            (384.0, -143.0),
            (-128.0, -143.0),
            (512.0, -98.0),
        ] {
            assert_eq!(px(Strip::First.left(heading)), px(first));
            assert_eq!(px(Strip::Second.left(heading)), px(first + 180.0));
        }
    }

    #[test]
    fn compass_tracks_the_rendered_body_between_session_positions() {
        let mut app = crate::testing::app();
        session::admit(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            1,
            session::player(1),
        );
        app.insert_resource(crate::SceneInfo {
            zone_name: "qeytoqrg".into(),
        })
        .add_systems(Update, (crate::map::sample_movement, draw).chain());
        let strip = app.world_mut().spawn((Strip::First, Node::default())).id();
        let body = app
            .world_mut()
            .spawn((crate::Player, Transform::default()))
            .id();
        for (heading, left) in [(256.0, -8.0), (0.0, -98.0)] {
            *app.world_mut().get_mut::<Transform>(body).unwrap() =
                crate::zone::placement(eq_client_core::WorldPosition {
                    heading,
                    ..default()
                });
            app.update();
            assert_eq!(app.world().get::<Node>(strip).unwrap().left, px(left));
        }
    }

    #[test]
    fn compass_tracks_the_player_keeps_the_overlay_fixed_and_hides_without_a_player() {
        let mut app = App::new();
        app.insert_resource(OnlineState::new(true))
            .init_resource::<MapMotion>()
            .add_systems(Update, draw);
        let strip = app.world_mut().spawn((Strip::First, Node::default())).id();
        let camera = app
            .world_mut()
            .spawn((Camera::default(), Transform::default()))
            .id();
        assert_eq!(Strip::for_id(Some("CompassOverlay")), None);
        assert_eq!(Strip::for_id(Some("CompassStrip2")), Some(Strip::Second));
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(strip),
            Some(&Visibility::Hidden)
        );
        let mut player = session::player(1);
        player.position.heading = 128.0;
        session::admit(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            1,
            player,
        );
        for yaw in [0.0, 1.23, -2.1] {
            app.world_mut()
                .get_mut::<Transform>(camera)
                .unwrap()
                .rotation = Quat::from_rotation_y(yaw);
            app.update();
            assert_eq!(app.world().get::<Node>(strip).unwrap().left, px(-53));
            assert_eq!(
                app.world().get::<Visibility>(strip),
                Some(&Visibility::Inherited)
            );
        }
    }
}
