use super::*;
use crate::online::testing as session;
use eq_client_core::{WorldEvent, maps::Watches};

fn lens() -> PerspectiveProjection {
    PerspectiveProjection {
        far: 250.0,
        ..default()
    }
}

#[test]
fn far_watch_survives_the_actor_cutoff_for_living_and_dead_spawns() {
    for kind in [
        SpawnKind::Npc,
        SpawnKind::Player,
        SpawnKind::NpcCorpse,
        SpawnKind::PlayerCorpse,
    ] {
        let mut online = OnlineState::new(true);
        session::admit(&mut online, 3, session::player(1));
        let mut record = session::pet(2, 1);
        record.race = 1;
        record.pet_owner = None;
        record.kind = kind;
        record.position.x = 2_000.0;
        session::spawns(&mut online, vec![record]);
        let world = online.world();
        let spawn = world.spawn(2).unwrap();
        // The ordinary scene really would have evicted this body.
        let visible = eq_client_core::entities::nearby(
            [&spawn.state],
            1,
            eq_client_core::WorldPosition::default(),
            &std::collections::BTreeSet::from([2]),
            lens().far,
            32,
        );
        assert_eq!(visible, [] as [u16; 0]);
        let mut names = Watches::default();
        names.add("Gabober");
        let watched = |names: &Watches, on| {
            candidate(
                world,
                spawn,
                false,
                None,
                on && names.contains(&spawn.state.name),
            )
        };
        assert!(watched(&names, true));
        assert!(needs_copy(2_000.0, &lens(), false));
        assert!(needs_copy(2_000.0, &lens(), true));
        assert!(!watched(&names, false));
        names.remove("Gabober");
        assert!(!watched(&names, true));
    }
}

#[test]
fn watching_a_spawn_does_not_grant_see_invisible_or_reveal_an_unknown_body() {
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 3, session::player(1));
    let mut hidden = session::pet(2, 1);
    hidden.race = 1;
    hidden.invisible = true;
    session::spawns(&mut online, vec![hidden]);
    let world = online.world();
    let spawn = world.spawn(2).unwrap();
    assert!(!candidate(world, spawn, false, None, true));
    assert!(candidate(world, spawn, true, None, true));
    assert!(!candidate(world, spawn, true, None, false));
    let mut unknown = spawn.clone();
    unknown.state.kind = SpawnKind::Unknown(99);
    assert!(!candidate(world, &unknown, true, None, true));
}

#[test]
fn visible_near_models_stay_on_their_normal_path_and_radially_clipped_ones_get_a_mask() {
    let lens = lens();
    assert!(!needs_copy(120.0, &lens, true));
    assert!(!needs_copy(lens.far, &lens, true));
    assert!(needs_copy(120.0, &lens, false));
    for depth in [-4.0, 0.0, lens.near, f32::NAN, f32::INFINITY] {
        assert!(!needs_copy(depth, &lens, false));
    }
}

fn example(spawn: &Spawn, world: &ClientWorld) -> Distant {
    Distant {
        id: spawn.state.spawn_id,
        source: DrawnSpawn::of(spawn),
        session: world.session_id(),
        zone_scale: world.classic_model_scale_flag(),
        scale: 1.0,
        height: 6.0,
    }
}

#[test]
fn distant_mask_does_not_follow_a_reused_id_or_another_admission() {
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 3, session::player(1));
    session::spawns(&mut online, vec![session::pet(2, 1)]);
    let model = example(online.world().spawn(2).unwrap(), online.world());
    let current = |world: &ClientWorld| world.spawn(2).is_some_and(|s| model.current(world, s));
    assert!(current(online.world()));
    session::news(&mut online, [WorldEvent::Despawn(2)]);
    assert!(!current(online.world()));
    session::spawns(&mut online, vec![session::pet(2, 1)]);
    assert!(!current(online.world()));
    session::admit(&mut online, 4, session::player(1));
    session::spawns(&mut online, vec![session::pet(2, 1)]);
    assert!(!current(online.world()));
}

#[test]
fn only_the_silhouette_lens_reaches_a_distant_body_and_its_edge_is_sampled() {
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 3, session::player(1));
    session::spawns(&mut online, vec![session::pet(2, 1)]);
    let model = example(online.world().spawn(2).unwrap(), online.world());
    let lens = lens();
    let eye = Transform::IDENTITY;
    let view = View {
        eye: &eye,
        lens: &lens,
        pixels: 720.0,
    };
    let scene = Projection::Perspective(lens.clone());
    let mut mask = Mask::default();
    let point = Vec3::new(120.0, 3.0, -2_000.0);
    let pose = view.place(&model, Transform::from_translation(point), &mut mask);
    assert_eq!(pose.translation, point);
    let height = model.height * pose.scale.y * view.pixels
        / (2.0 * view.depth(point) * (lens.fov / 2.0).tan());
    assert!((height - 8.0).abs() < 0.001);
    assert!(crate::camera::past_far(&scene, &eye, point));
    assert!(!crate::camera::past_far(
        &projection(&scene, mask.reach),
        &eye,
        point
    ));
    assert!(crate::camera::past_far(
        &projection(&scene, 0.0),
        &eye,
        point
    ));
}
