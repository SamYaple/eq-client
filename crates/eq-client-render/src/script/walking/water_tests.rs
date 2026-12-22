//! Walks through a zone's water.
use super::tests::{authored_camera, place_walk};
use super::*;
use crate::online::testing;
use crate::script::{Phase, tests::frame_at};
use bevy::prelude::*;
use eq_client_assets::regions::Liquid;
use eq_client_core::movement::{SwimCalibration, navmesh::Settings, water};
use std::time::{Duration, Instant};

const HEIGHT: f32 = 6.0;

/// Two banks at 0 with a lake between them, 40 across and 20 deep, whose top
/// is at -1.
fn lake() -> (CollisionWorld, Arc<NavMesh>) {
    let strip = |a: [f32; 2], b: [f32; 2]| {
        let ([a, ay], [b, by]) = (a, b);
        [
            [[a, ay, -30.0], [a, ay, 30.0], [b, by, 30.0]],
            [[a, ay, -30.0], [b, by, 30.0], [b, by, -30.0]],
        ]
    };
    let ground = [
        strip([-60.0, 0.0], [-40.0, 0.0]),
        strip([-40.0, 0.0], [-10.0, -20.0]),
        strip([-10.0, -20.0], [10.0, -20.0]),
        strip([10.0, -20.0], [40.0, 0.0]),
        strip([40.0, 0.0], [60.0, 0.0]),
    ]
    .concat();
    let world = CollisionWorld::new(ground.clone()).unwrap().with_liquids(
        crate::scene_collision::ZoneLiquids(
            ZoneRegions::test_liquid_surface(-1.0, Liquid::Water).with_titanium_liquids(),
        ),
    );
    let mesh = NavMesh::build_in(
        &ground,
        Some(&world),
        &Settings::walker(HEIGHT),
        1,
        &AtomicBool::new(false),
    )
    .unwrap()
    .0;
    (world, Arc::new(mesh))
}

#[test]
fn a_spot_across_or_on_the_water_is_a_swimmers_to_walk_to() {
    let (world, mesh) = lake();
    let (bank, across, middle) = (
        Vec3::new(-50.0, 0.0, 0.0),
        Vec3::new(50.0, 0.0, 0.0),
        Vec3::ZERO,
    );
    let ways = Ways::default();
    let swimmer = Some((&world, HEIGHT));
    for goal in [across, middle] {
        assert!(same_floor(&mesh, bank, goal, &ways, None).is_err());
    }
    let far = same_floor(&mesh, bank, across, &ways, swimmer).unwrap();
    assert!(far.distance(across) < 0.5, "{far}");
    let afloat = same_floor(&mesh, bank, middle, &ways, swimmer).unwrap();
    assert!((-5.0..-1.0).contains(&afloat.y), "{afloat}");
    assert!(world.in_swimmable_water(afloat, HEIGHT));
    // And from the water, where no floor is underfoot.
    let home = same_floor(&mesh, afloat, bank, &ways, swimmer).unwrap();
    assert!(home.distance(bank) < 0.5, "{home}");
}

#[test]
fn a_zone_line_under_water_is_swum_to_at_its_highest() {
    let (world, mesh) = lake();
    let line = ZoneLine::Reference(3);
    let regions = ZoneRegions::test_zone_line_slab(-5.0, 5.0, line);
    let body = PlayerBody {
        size: 6.0,
        height: HEIGHT,
        feet_offset: 3.0,
    };
    let bed = [0.0, -20.0, 0.0];
    let top = shallowest(&world, &regions, body, bed, |at| at == line);
    assert!(top[1] > -8.0 && top[1] < -1.0, "{top:?}");
    let choose = |swims| {
        choose_exit(
            vec![top],
            &world,
            Some(Arc::clone(&mesh)),
            Vec3::new(-50.0, 0.0, 0.0),
            (HEIGHT, None),
            1.0,
            &[],
            &Ways::default(),
            Ledges::default(),
            swims,
            &AtomicBool::new(false),
        )
    };
    assert_eq!(choose(Some(100.0)), Ok(Vec3::from_array(top)));
    assert!(choose(None).is_err());
}

#[test]
fn a_walk_down_through_water_looks_down_and_leaves_the_camera_alone() {
    let mut app = place_walk(true);
    let camera = authored_camera(&mut app);
    let look = |app: &App| {
        app.world()
            .get::<crate::OrbitCamera>(camera)
            .unwrap()
            .look_pitch()
    };
    let before = look(&app);
    let (world, mesh) = lake();
    app.insert_resource(crate::Collision(Some(world)));
    app.init_resource::<crate::spellbook::SpellNames>();
    app.world_mut()
        .resource_mut::<crate::motion::Controls>()
        .granted
        .swim = Some(SwimCalibration {
        forward: 1.7,
        walk: 1.46,
        strafe: 0.7,
        backward: 0.0,
        set: water::LIQUID_5,
        slower: water::LIQUID_6_TO_8,
    });
    let goal = eq_client_core::world_position([0.0, -18.0, 0.0], 0.0);
    app.insert_resource(
        Script::new(vec![Step::WalkPlace {
            destination: PlaceDestination::Coordinates([goal.x, goal.y, goal.z]),
            range: 1.0,
            duration: Duration::from_secs(20),
        }])
        .offline_preview(true),
    );
    testing::place(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        eq_client_core::world_position([0.0, -1.0, 0.0], 0.0),
    );
    frame_at(&mut app, 0);
    app.world_mut()
        .resource_mut::<ZoneNavMesh>()
        .complete_for_test(Some(Arc::into_inner(mesh).unwrap()));
    let deadline = Instant::now() + Duration::from_secs(30);
    for ms in 50.. {
        frame_at(&mut app, ms);
        let script = app.world().resource::<Script>();
        assert_eq!(script.status().phase(), Phase::Running);
        if script.guidance.is_some() {
            break;
        }
        assert!(Instant::now() < deadline, "no way was planned");
        std::thread::yield_now();
    }
    let stroke = app.world().resource::<Script>().stroke().unwrap();
    assert!(stroke < -0.3, "{stroke}");
    assert!((look(&app) - before).abs() < 1e-6);
}
