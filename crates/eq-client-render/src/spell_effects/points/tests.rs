use super::*;
use crate::online::{OnlineState, testing};

fn fixture() -> (OnlineState, Actor, Actor) {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    let mut target = testing::pet(9, 7);
    target.position.x = 40.0;
    testing::spawns(&mut online, vec![target]);
    let first = Actor::of(online.world(), 7, true).unwrap();
    let second = Actor::of(online.world(), 9, false).unwrap();
    (online, first, second)
}

fn slot(origin: u32, point: u32) -> Slot {
    Slot {
        emitter: 1,
        from_level: 0,
        origin,
        point,
        placement: Placement::from_number(point),
    }
}

#[test]
fn selected_point_follows_current_translation_without_height_or_item_hand_estimates() {
    let (online, first, second) = fixture();
    let mut scene = Scene::default();
    let at = Vec3::new(3.0, 17.0, -9.0);
    scene.bodies.insert(
        second,
        Body {
            origin: Vec3::Y * 99.0,
            points: [Some(at); 10],
        },
    );
    let (owner, anchor) = scene
        .attach(online.world(), &slot(3, 2), Some(first), Some(second), None)
        .unwrap();
    assert_eq!(owner, second);
    assert_eq!(anchor.position(&scene), Some(at));
    scene.bodies.get_mut(&second).unwrap().points[1] = Some(Vec3::new(8.0, 2.0, 11.0));
    assert_eq!(anchor.position(&scene), Some(Vec3::new(8.0, 2.0, 11.0)));
    scene.bodies.remove(&second);
    assert_eq!(anchor.position(&scene), None);
}

#[test]
fn point_zero_is_fixed_supplied_position_and_missing_eye_or_unknown_row_is_skipped() {
    let (online, first, second) = fixture();
    let mut scene = Scene::default();
    scene.bodies.insert(
        second,
        Body {
            origin: Vec3::Y * 99.0,
            points: [None; 10],
        },
    );
    let (_, anchor) = scene
        .attach(online.world(), &slot(3, 0), Some(first), Some(second), None)
        .unwrap();
    assert_eq!(anchor.position(&scene), position(online.world(), second));
    for point in [9, 10, 13, u32::MAX] {
        assert!(
            scene
                .attach(
                    online.world(),
                    &slot(3, point),
                    Some(first),
                    Some(second),
                    None
                )
                .is_none()
        );
    }
    let (_, mouth) = scene
        .attach(
            online.world(),
            &slot(3, 11),
            Some(first),
            Some(second),
            None,
        )
        .unwrap();
    assert_eq!(mouth.position(&scene), Some(Vec3::Y * 99.0));
    assert!(
        scene
            .attach(online.world(), &slot(2, 8), Some(first), Some(second), None)
            .is_none()
    );
    assert!(
        scene
            .attach(online.world(), &slot(0, 0), Some(first), Some(second), None)
            .is_none()
    );
    let explicit = Vec3::new(6.0, 2.0, 19.0);
    let (_, fixed) = scene
        .attach(
            online.world(),
            &slot(0, 13),
            Some(first),
            Some(second),
            Some(explicit),
        )
        .unwrap();
    assert_eq!(fixed.position(&scene), Some(explicit));
}

#[test]
fn nondrawable_actor_has_only_its_supplied_origin_and_ground_miss_stays_unknown() {
    let (online, first, second) = fixture();
    let mut scene = Scene::default();
    let (_, anchor) = scene
        .attach(online.world(), &slot(3, 9), Some(first), Some(second), None)
        .unwrap();
    assert_eq!(anchor.position(&scene), position(online.world(), second));
    scene.bodies.insert(
        second,
        Body {
            origin: Vec3::Y * 99.0,
            points: [None; 10],
        },
    );
    assert!(
        scene
            .attach(
                online.world(),
                &slot(3, 12),
                Some(first),
                Some(second),
                None
            )
            .is_none()
    );
    assert!(
        scene
            .attach(online.world(), &slot(1, 8), None, Some(second), None)
            .is_none()
    );
}

#[test]
fn first_actor_level_requires_player_kind_and_never_substitutes_the_second_actor() {
    let (mut online, first, second) = fixture();
    assert_eq!(source_level(online.world(), None), 1);
    let mut remote = testing::pet(9, 7);
    remote.kind = eq_client_core::SpawnKind::Player;
    remote.level = 99;
    testing::spawns(&mut online, vec![remote]);
    let second = Actor::of(online.world(), second.id, false).unwrap();
    assert_eq!(source_level(online.world(), Some(first)), 1);
    assert_eq!(source_level(online.world(), Some(second)), 99);
    let mut remote = testing::pet(9, 7);
    remote.level = 80;
    testing::spawns(&mut online, vec![remote]);
    let npc = Actor::of(online.world(), 9, false).unwrap();
    assert_eq!(source_level(online.world(), Some(npc)), 1);
    testing::admit(&mut online, 2, testing::player(7));
    assert_eq!(source_level(online.world(), Some(second)), 1);
}
