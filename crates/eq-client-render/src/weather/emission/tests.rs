use super::*;
use eq_client_assets::precipitation::{Appearance, Falling, Kind, Splash};
fn definitions() -> Definitions {
    let appearance = Appearance {
        width: 1.0,
        height: 1.0,
        rate: 2.0,
        frames: 4,
        orientation: 0,
        texture: None,
    };
    let kind = Kind {
        falling: vec![Falling {
            appearance: appearance.clone(),
            max_speed: 1.0,
            acceleration: 0.0,
        }],
        splashing: vec![Splash {
            appearance,
            life: 1.0,
            chance: 0.0,
        }],
    };
    Definitions {
        source: "synthetic.ini".into(),
        // Rain and snow alike; the other types have no variants.
        kinds: std::array::from_fn(|at| {
            if at < 2 {
                kind.clone()
            } else {
                Kind::default()
            }
        }),
        textures: Vec::new(),
        diagnostics: Vec::new(),
    }
}
fn request(kind: Option<u8>, target: f32, revision: u64) -> Request {
    Request {
        kind,
        target,
        revision,
    }
}
fn drop_at(position: Vec3) -> Drop {
    Drop {
        kind: 0,
        variant: 0,
        position,
        stop: Vec3::new(position.x, 0.0, position.z),
        speed: 1.0,
        initial_speed: 1.0,
        age: 0.0,
        contact: None,
        splashing: false,
        dirty: false,
    }
}
fn tick(particles: &mut Particles, definitions: &Definitions, request: Request, dt: f32) {
    particles.step(definitions, request, Vec3::ZERO, 0.0, None, dt);
}
#[test]
fn density_takes_four_seconds_to_one_and_preserves_unclamped_targets() {
    let definitions = definitions();
    let mut particles = Particles::default();
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 1.0);
    assert!((particles.density - 0.25).abs() < f32::EPSILON);
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 3.0);
    assert!((particles.density - 1.0).abs() < f32::EPSILON);
    tick(&mut particles, &definitions, request(Some(0), 2.0, 2), 4.0);
    assert!((particles.density - 2.0).abs() < f32::EPSILON);
    // Equal value, new received report: the setter clamps current, not target.
    tick(&mut particles, &definitions, request(Some(0), 2.0, 3), 1.0);
    assert!((particles.density - 1.25).abs() < f32::EPSILON);
    tick(&mut particles, &definitions, request(Some(0), -1.0, 4), 8.0);
    assert!((particles.density + 1.0).abs() < f32::EPSILON);
    assert_eq!(budget(Some(0), particles.density, 1.0), 0);
}
#[test]
fn clear_ramps_emission_without_fading_or_deleting_existing_drops() {
    let definitions = definitions();
    let mut particles = Particles {
        kind: Some(0),
        density: 1.0,
        report: Some(1),
        ..Default::default()
    };
    particles
        .active
        .push_back(drop_at(Vec3::new(0.0, 1000.0, -20.0)));
    tick(&mut particles, &definitions, request(None, 0.0, 2), 2.0);
    assert!((particles.density - 0.5).abs() < f32::EPSILON);
    let existing = particles.active.len();
    tick(&mut particles, &definitions, request(None, 0.0, 2), 2.0);
    assert!(particles.density.abs() < f32::EPSILON);
    assert_eq!(particles.active.len(), existing);
    assert!(particles.active.front().unwrap().position.y > 990.0);
}
#[test]
fn type_change_clears_old_lists_and_255_never_emits() {
    let definitions = definitions();
    let mut particles = Particles::default();
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 1.0);
    assert!(particles.active.iter().all(|drop| drop.kind == 0));
    tick(&mut particles, &definitions, request(Some(1), 1.0, 2), 1.0);
    assert_eq!(particles.active.len(), 10);
    assert!(particles.active.iter().all(|drop| drop.kind == 1));
    tick(
        &mut particles,
        &definitions,
        request(Some(255), 1.0, 3),
        10.0,
    );
    assert!(particles.active.is_empty() && particles.cached.is_empty());
    assert_eq!(budget(Some(255), 1.0, 10.0), 0);
}
#[test]
fn rounded_budget_allocates_only_ten_then_uses_available_inactive_records() {
    assert_eq!(budget(Some(0), 1.0, 0.001), 8);
    assert_eq!(budget(None, 1.0, 1.0), 0);
    // Hail to fire emit like rain and snow; nothing past them does.
    for kind in 2..=6 {
        assert_eq!(budget(Some(kind), 1.0, 0.001), 8);
    }
    assert_eq!(budget(Some(7), 1.0, 1.0), 0);
    let definitions = definitions();
    let mut particles = Particles::default();
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 1.0);
    assert_eq!(
        particles.active.len(),
        10,
        "budget is not a visible-count promise"
    );
    for _ in 0..3 {
        particles.free_ages.pop_front();
        particles.cached.push_back(drop_at(Vec3::ZERO));
    }
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 1.0);
    assert_eq!(particles.active.len(), 23);
    assert!(particles.cached.is_empty());
}
#[test]
fn shared_pool_never_steals_active_records_at_capacity() {
    let definitions = definitions();
    let mut particles = Particles {
        kind: Some(0),
        density: 1.0,
        report: Some(1),
        ..Default::default()
    };
    particles
        .active
        .extend((0..POOL).map(|_| drop_at(Vec3::new(0.0, 1000.0, -20.0))));
    particles.free_ages.clear();
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 1.0);
    assert_eq!(particles.active.len(), POOL);
    assert!(
        particles
            .active
            .iter()
            .all(|drop| (drop.position.y - 999.0).abs() < f32::EPSILON)
    );
}
#[test]
fn cached_restart_reuses_stop_and_initial_speed_without_recasting_or_resampling_xy() {
    let definitions = definitions();
    let mut particles = Particles {
        kind: Some(0),
        report: Some(1),
        ..Default::default()
    };
    let mut drop = drop_at(Vec3::new(12.0, 0.0, -19.0));
    drop.stop.y = 7.0;
    drop.speed = 0.25;
    drop.initial_speed = 0.75;
    assert!(particles.restart(&mut drop, &definitions));
    assert_eq!((drop.position.x, drop.position.z), (12.0, -19.0));
    assert!((47.0..=147.0).contains(&drop.position.y));
    assert!((drop.speed - 0.75).abs() < f32::EPSILON);
    assert!((drop.stop.y - 7.0).abs() < f32::EPSILON);
}
#[test]
fn fresh_report_invalidates_cached_paths_even_when_a_render_tick_has_zero_dt() {
    let definitions = definitions();
    let mut particles = Particles::default();
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 0.0);
    assert!(particles.invalidated);
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 1.0);
    assert!(particles.active.iter().all(|drop| drop.dirty));
    assert!(!particles.invalidated);
    particles.free_ages.pop_front();
    particles.cached.push_back(drop_at(Vec3::ZERO));
    tick(&mut particles, &definitions, request(Some(0), 1.0, 2), 0.0);
    assert!(particles.cached.is_empty());
}
#[test]
fn spawn_uses_angular_radius_and_height_with_piecewise_boundary_and_turn_wrap() {
    let origin = Vec3::new(10.0, 20.0, 30.0);
    assert_eq!(spawn(origin, 0.0, [0.0, 0.5, 1.0]), origin + Vec3::Y * 40.0);
    assert_eq!(
        spawn(origin, 0.0, [1.0, 0.5, 1.0]),
        origin + Vec3::new(0.0, 140.0, -200.0)
    );
    assert_eq!(
        spawn(origin, 512.0, [1.0, 0.5, 1.0]),
        spawn(origin, 0.0, [1.0, 0.5, 1.0])
    );
    for (t, expected) in [(-1.0, -2.0), (-0.75, -0.75), (0.75, 0.75), (1.0, 2.0)] {
        assert!((spread(t) - expected).abs() < f32::EPSILON);
    }
    assert!(spread(0.7501) > 1.0 && spread(-0.7501) < -1.0);
}
fn roof(height: f32) -> CollisionWorld {
    CollisionWorld::new([
        [
            [-10.0, height, -10.0],
            [10.0, height, -10.0],
            [10.0, height, 10.0],
        ],
        [
            [-10.0, height, -10.0],
            [10.0, height, 10.0],
            [-10.0, height, 10.0],
        ],
    ])
    .unwrap()
}
#[test]
fn shelter_queries_each_spawn_and_preserves_the_native_backoff_and_stop_offset() {
    let roof = roof(700.0);
    let high = stop(Vec3::new(0.0, 300.0, 0.0), Some(&roof));
    assert!((high.y - 700.051).abs() < 0.001);
    let low = stop(Vec3::new(0.0, 100.0, 0.0), Some(&roof));
    assert!(
        (low.y - (-399.949)).abs() < 0.001,
        "roof outside this spawn's ray"
    );
    let mut drop = drop_at(Vec3::new(0.0, 300.0, 0.0));
    drop.stop = high;
    assert!(!drop.advance(&definitions(), 0.1));
    assert_eq!(drop.position, high);
    assert!(drop.age.abs() < f32::EPSILON);
}
#[test]
fn crt_stream_has_fifteen_bit_inclusive_normalization_without_claiming_a_native_seed() {
    let mut random = Random::default();
    assert_eq!(random.next(), 38);
    assert_eq!(random.next(), 7719);
    assert_eq!(random.next(), 21238);
    for _ in 0..1000 {
        assert!((0.0..=1.0).contains(&random.unit()));
    }
}

#[test]
fn ordinary_allocator_and_retirement_preserve_pool_record_accounting_and_age() {
    let definitions = definitions();
    let mut particles = Particles::default();
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 1.0);
    assert_eq!(
        particles.active.len() + particles.cached.len() + particles.free_ages.len(),
        POOL
    );
    particles.active.front_mut().unwrap().position.y = -1000.0;
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 1.0);
    assert_eq!(
        particles.active.len() + particles.cached.len() + particles.free_ages.len(),
        POOL
    );
    // Reusing a record does not manufacture a new animation phase.
    particles.free_ages.clear();
    particles.cached.clear();
    particles.active.clear();
    particles.free_ages.push_back(0.75);
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 0.1);
    assert!((particles.active.front().unwrap().age - 0.85).abs() < 1e-6);
}

#[test]
fn a_small_roof_stops_its_own_drop_while_an_exposed_drop_keeps_falling() {
    let mut definitions = definitions();
    definitions.kinds[0].falling[0].max_speed = 60.0;
    let world = roof(10.0);
    let inside = Vec3::new(0.0, 40.0, 0.0);
    let outside = Vec3::new(30.0, 40.0, 0.0);
    let mut covered = drop_at(inside);
    covered.speed = 60.0;
    covered.stop = stop(inside, Some(&world));
    let mut exposed = drop_at(outside);
    exposed.speed = 60.0;
    exposed.stop = stop(outside, Some(&world));
    assert!(!covered.advance(&definitions, 1.0));
    assert!(exposed.advance(&definitions, 1.0));
    assert!((covered.position.y - 10.051).abs() < 0.001);
    assert!((exposed.position.y + 20.0).abs() < f32::EPSILON);
}
#[test]
fn ordinary_allocator_can_reemit_an_inactive_record_when_the_free_list_is_empty() {
    let definitions = definitions();
    let mut particles = Particles {
        kind: Some(0),
        density: 1.0,
        report: Some(1),
        ..Default::default()
    };
    particles.free_ages.clear();
    particles
        .active
        .extend((0..POOL - 1).map(|_| drop_at(Vec3::new(500.0, 1000.0, -20.0))));
    particles
        .cached
        .push_back(drop_at(Vec3::new(17.0, 0.0, -19.0)));
    tick(&mut particles, &definitions, request(Some(0), 1.0, 1), 0.1);
    assert_eq!(particles.active.len(), POOL);
    assert_eq!(
        particles
            .active
            .iter()
            .filter(|drop| (drop.position.x - 500.0).abs() < f32::EPSILON)
            .count(),
        POOL - 1
    );
    assert!(particles.cached.is_empty() && particles.free_ages.is_empty());
}
