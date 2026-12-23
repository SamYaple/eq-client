use super::*;
use crate::login::testing as logins;
use bevy::ecs::system::RunSystemOnce;
use eq_client_assets::{MaterialMode, ZoneAsset, ZonePrimitive};
use eq_client_movement::PlayerBody;
use eq_client_state::online::testing as session;
use std::time::Duration;

const FIELD: f32 = 2000.0;
/// A spot in the middle of it.
const MIDDLE: Spot = Spot {
    zone: "field",
    at: [0.0; 3],
    bearing: 0.0,
    pitch: 0.2,
    ..SPOTS[0]
};

const LOOKS: StagedZone = StagedZone {
    sky: MIDDLE.sky,
    clip: MIDDLE.clip,
};

impl LoginScene {
    /// A scene on screen, or none, for the login screens' own tests.
    pub(crate) fn for_tests(shown: bool) -> Self {
        if !shown {
            return Self::default();
        }
        let ground = CollisionWorld::new(field().collision).unwrap();
        let size = Size {
            hunter: 6.0,
            quarry: 6.0,
            across: 3.0,
        };
        Self {
            phase: Phase::Shown(Box::new(Stage {
                chase: Chase::new(&ground, &MIDDLE, 1, size, Clear::default())
                    .expect("room to run"),
                hunter: Entity::PLACEHOLDER,
                quarry: Entity::PLACEHOLDER,
                feet: [3.0; 2],
                hunter_height: size.hunter,
                hunter_race: 1,
                creature: 0,
                zone: "field".to_owned(),
                looks: LOOKS,
                over: false,
                refused: 0,
                next: Background::default(),
                asked: false,
                ready: None,
            })),
            ..Self::default()
        }
    }
}

/// A level field with room to run.
fn field() -> ZoneAsset {
    let corners = [
        [-FIELD, 0.0, -FIELD],
        [-FIELD, 0.0, FIELD],
        [FIELD, 0.0, FIELD],
        [FIELD, 0.0, -FIELD],
    ];
    let faces = [[0, 1, 2], [0, 2, 3]];
    ZoneAsset {
        short_name: "field".to_owned(),
        primitives: vec![ZonePrimitive {
            positions: corners.to_vec(),
            normals: vec![[0.0, 1.0, 0.0]; 4],
            texture_coordinates: Vec::new(),
            indices: vec![0, 1, 2, 0, 2, 3],
            texture: None,
            material_mode: MaterialMode::Opaque,
            light: Vec::new(),
        }],
        collision: faces
            .map(|face| face.map(|corner: usize| corners[corner]))
            .to_vec(),
        ..ZoneAsset::default()
    }
}

fn actor() -> CharacterAsset {
    CharacterAsset::testing_animations(&["L01", "L02"])
}

/// A creature read as the background job reads one.
fn cast(app: &mut App, creature: usize) -> Cast {
    app.world_mut()
        .run_system_once(move |scene: Scene| {
            let mut staged = scene.stage();
            let model = character::prepare(actor(), &mut staged).unwrap();
            Cast {
                creature,
                model,
                scale: 1.0,
                across: 3.0,
                staged: Some(staged),
            }
        })
        .unwrap()
}

/// What a load brings, without an installation.
fn loaded(app: &mut App) -> Loaded {
    app.world_mut()
        .run_system_once(|scene: Scene| {
            let mut staged = scene.stage();
            let model = character::prepare(actor(), &mut staged).unwrap();
            let mut entry = zone::Entry {
                zone: field(),
                character: Some(actor()),
                placed: Transform::default(),
                body: PlayerBody {
                    feet_offset: 3.0,
                    height: 6.0,
                    size: 6.0,
                },
                native_head: None,
                native_body: None,
                scale: 1.0,
                zone_scale: eq_client_assets::scale::ZoneScale::default(),
            }
            .prepare(zone::Preparing::default(), staged);
            entry.stand(None);
            let chase = Chase::new(
                entry.collision.0.as_ref().unwrap(),
                &MIDDLE,
                1,
                Size {
                    hunter: 6.0,
                    quarry: 6.0,
                    across: 3.0,
                },
                Clear::default(),
            )
            .expect("a field has room to run");
            Loaded {
                entry,
                look: Hunter::from(stranger(1)).look,
                chase,
                cast: Cast {
                    creature: 0,
                    model,
                    scale: 1.0,
                    across: 3.0,
                    staged: None,
                },
                zone: "field".to_owned(),
                looks: LOOKS,
            }
        })
        .unwrap()
}

/// The login screen up, with the scene's own systems.
fn login() -> App {
    let mut app = crate::testing::app();
    // The stores drop what nothing holds any more, as the client's do.
    app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_asset::<Image>()
        .init_resource::<StagedSky>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>();
    app.insert_resource(OnlineState::new(true))
        .add_systems(Update, (run, play).chain());
    app.world_mut().spawn((
        crate::OrbitCamera {
            focus: Vec3::ZERO,
            radius: 40.0,
            yaw: 0.0,
            pitch: 0.0,
            pulled: None,
            view: default(),
            look: 0.0,
        },
        Projection::default(),
        Transform::default(),
    ));
    app.world_mut().resource_mut::<LoginScene>().wanted = true;
    app
}

/// A login screen whose scene is being read; the read ends when it is sent.
fn reading(app: &mut App) -> std::sync::mpsc::Sender<Result<Loaded, String>> {
    let (send, read) = std::sync::mpsc::channel();
    let mut live = app.world_mut().resource_mut::<LoginScene>();
    live.phase = Phase::Loading;
    live.job += 1;
    let job = live.job;
    live.loading.start(job, move || {
        read.recv().unwrap_or_else(|_| Err("dropped".to_owned()))
    });
    send
}

fn frame(app: &mut App, seconds: f32) {
    let step = Duration::from_secs_f32(seconds);
    app.world_mut().resource_mut::<Time>().advance_by(step);
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(step);
    app.update();
}

fn live(app: &App) -> &LoginScene {
    app.world().resource::<LoginScene>()
}

/// Frames until `done`, giving the read's thread time.
fn until(app: &mut App, what: &str, done: impl Fn(&LoginScene) -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if done(live(app)) {
            return;
        }
        frame(app, 0.01);
        std::thread::yield_now();
    }
    panic!("never {what}");
}

/// The scene on screen.
fn shown() -> App {
    let mut app = login();
    let send = reading(&mut app);
    let loaded = loaded(&mut app);
    send.send(Ok(loaded)).ok().unwrap();
    until(&mut app, "shown", LoginScene::shown);
    app
}

fn count<T: Component>(app: &mut App) -> usize {
    app.world_mut()
        .query_filtered::<Entity, With<T>>()
        .iter(app.world())
        .count()
}

#[test]
fn the_picture_stays_until_the_scenes_character_is_in_place() {
    let mut app = login();
    let send = reading(&mut app);
    for _ in 0..20 {
        frame(&mut app, 0.01);
    }
    assert!(!live(&app).shown() && !live(&app).settled());
    assert_eq!(count::<Acting>(&mut app), 0);
    let loaded = loaded(&mut app);
    send.send(Ok(loaded)).ok().unwrap();
    until(&mut app, "in place", |live| {
        matches!(live.phase, Phase::Dressing(..))
    });
    // Both are there, behind the picture, for the look to dress.
    frame(&mut app, 0.01);
    assert_eq!((count::<Acting>(&mut app), live(&app).shown()), (2, false));
    until(&mut app, "shown", LoginScene::shown);
    assert_eq!(count::<crate::Player>(&mut app), 1);
}

#[test]
fn the_picture_stays_until_every_graphics_program_is_built() {
    let mut app = login();
    let programs = Programs::default();
    app.insert_resource(programs.clone());
    programs.set(3);
    let send = reading(&mut app);
    let loaded = loaded(&mut app);
    send.send(Ok(loaded)).ok().unwrap();
    until(&mut app, "in place", |live| {
        matches!(live.phase, Phase::Dressing(..))
    });
    // The gear alone doesn't do.
    for _ in 0..2 * DRESSING_FRAMES {
        frame(&mut app, 0.01);
        assert!(!live(&app).shown() && !live(&app).settled());
    }
    // The sky's own come a moment after the others are done.
    for waiting in [0, 0, 1] {
        programs.set(waiting);
        frame(&mut app, 0.01);
    }
    programs.set(0);
    for _ in 1..BUILT_FRAMES {
        frame(&mut app, 0.01);
        assert!(!live(&app).shown());
    }
    frame(&mut app, 0.01);
    assert!(live(&app).shown());
}

#[test]
fn a_program_that_never_comes_holds_the_scene_ten_seconds_at_most() {
    let mut dressing = Dressing::default();
    let shows = (1..1000).find(|_| dressing.frame(true, 1));
    assert_eq!(shows, Some(BUILDING_FRAMES));
}

#[test]
fn the_actors_run_strike_and_fall_before_a_camera_that_stays_put() {
    let mut app = shown();
    let camera = |app: &mut App| {
        let mut cameras = app
            .world_mut()
            .query_filtered::<&Transform, With<crate::OrbitCamera>>();
        *cameras.single(app.world()).unwrap()
    };
    let runners = |app: &mut App| {
        let world = app.world_mut();
        let mut actors = world.query_filtered::<&Transform, With<Acting>>();
        let places: Vec<_> = actors.iter(world).map(|place| place.translation).collect();
        places
    };
    let (stands, before) = (camera(&mut app), runners(&mut app));
    for _ in 0..20 {
        frame(&mut app, 0.02);
    }
    for (now, before) in runners(&mut app).iter().zip(&before) {
        assert!(now.distance(*before) > 0.5);
    }
    let mut struck = false;
    for _ in 0..6000 {
        frame(&mut app, 0.02);
        assert_eq!(camera(&mut app), stands);
        let world = app.world_mut();
        let mut actors = world.query::<&Acting>();
        struck |= actors.iter(world).any(|acting| acting.motion.is_some());
        if count::<Corpse>(&mut app) == 1 {
            break;
        }
    }
    assert!(struck);
    assert_eq!(count::<Corpse>(&mut app), 1, "the creature never fell");
}

#[test]
fn each_next_creature_takes_the_last_ones_place() {
    let mut app = shown();
    let counts = |app: &mut App| {
        (
            app.world().entities().count_spawned(),
            app.world().resource::<Assets<Mesh>>().len(),
            app.world().resource::<Assets<StandardMaterial>>().len(),
            app.world().resource::<Assets<Image>>().len(),
        )
    };
    let mut seen = Vec::new();
    for round in 1..6 {
        // Read long before the last one lies still, as it would be.
        let next = cast(&mut app, round % CREATURES.len());
        app.world_mut()
            .resource_mut::<LoginScene>()
            .stage()
            .unwrap()
            .ready = Some(next);
        let quarry = |app: &mut App| {
            app.world_mut()
                .resource_mut::<LoginScene>()
                .stage()
                .unwrap()
                .quarry
        };
        let last = quarry(&mut app);
        for _ in 0..12000 {
            frame(&mut app, 0.02);
            if quarry(&mut app) != last {
                break;
            }
        }
        assert!(app.world().get_entity(last).is_err(), "round {round}");
        assert_eq!(
            (count::<Acting>(&mut app), count::<Corpse>(&mut app)),
            (2, 0)
        );
        // The stores free what the last one was drawn with.
        for _ in 0..3 {
            frame(&mut app, 0.0);
        }
        seen.push(counts(&mut app));
    }
    assert!(seen.iter().all(|counts| counts == &seen[1]), "{seen:?}");
}

#[test]
fn it_goes_with_the_login_screens_and_comes_back_with_them() {
    let mut app = shown();
    let sky = |app: &App| app.world().resource::<StagedSky>().0;
    assert_eq!(sky(&app), Some(LOOKS));
    // On to a character list, whose own scene follows.
    app.insert_resource(logins::past_login());
    app.world_mut().resource_mut::<LoginScene>().wanted = false;
    frame(&mut app, 0.01);
    assert!(matches!(live(&app).phase, Phase::Away));
    assert_eq!(sky(&app), None);
    assert_eq!(
        (count::<Acting>(&mut app), count::<SceneEntity>(&mut app)),
        (0, 0)
    );
    // Logged out again, it is read again.
    app.insert_resource(FrontEnd::default());
    app.world_mut().resource_mut::<LoginScene>().wanted = true;
    frame(&mut app, 0.01);
    assert!(matches!(live(&app).phase, Phase::Opening(_)));
}

#[test]
fn entering_a_world_drops_the_read_and_leaves_the_players_zone_alone() {
    let mut app = login();
    let send = reading(&mut app);
    frame(&mut app, 0.01);
    let stop = Arc::clone(&live(&app).stop);
    session::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        1,
        session::player(7),
    );
    let ground = app.world_mut().spawn(SceneEntity).id();
    app.world_mut().resource_mut::<LoginScene>().wanted = false;
    // The read is still going, and nothing waits for it.
    frame(&mut app, 0.01);
    assert!(matches!(live(&app).phase, Phase::Away));
    assert!(stop.load(Ordering::Relaxed));
    let late = loaded(&mut app);
    drop(send.send(Ok(late)));
    for _ in 0..50 {
        frame(&mut app, 0.01);
        std::thread::yield_now();
    }
    assert_eq!(count::<Acting>(&mut app), 0);
    assert!(app.world().get_entity(ground).is_ok());
}

#[test]
fn a_scene_shown_when_a_world_admits_leaves_that_zone_alone() {
    let mut app = shown();
    session::admit(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        1,
        session::player(7),
    );
    let ground = app.world_mut().spawn(SceneEntity).id();
    app.world_mut().resource_mut::<LoginScene>().wanted = false;
    frame(&mut app, 0.01);
    assert!(!live(&app).shown());
    assert!(app.world().get_entity(ground).is_ok());
}

#[test]
fn a_computer_that_cant_keep_up_gets_the_picture_for_the_rest_of_the_run() {
    let mut app = shown();
    for _ in 0..=UNJUDGED + JUDGED {
        frame(&mut app, 0.05);
    }
    assert!(!live(&app).shown() && live(&app).settled());
    assert_eq!(
        (count::<Acting>(&mut app), count::<SceneEntity>(&mut app)),
        (0, 0)
    );
    // Not even after the login screens went and came back.
    for wanted in [false, true] {
        app.world_mut().resource_mut::<LoginScene>().wanted = wanted;
        for _ in 0..20 {
            frame(&mut app, 0.01);
        }
    }
    assert!(!matches!(live(&app).phase, Phase::Loading));
    assert!(live(&app).settled());
}

#[test]
fn a_computer_that_keeps_up_is_held_to_the_scenes_rate() {
    let mut app = shown();
    assert_eq!(live(&app).frame_cap(), None);
    for _ in 0..=UNJUDGED + JUDGED {
        frame(&mut app, 1.0 / 60.0);
    }
    assert!(live(&app).shown());
    assert_eq!(live(&app).frame_cap(), Some(HELD_FPS));
}

#[test]
fn a_scene_that_cant_be_read_leaves_the_picture() {
    let mut app = login();
    let send = reading(&mut app);
    send.send(Err("no zone".to_owned())).ok().unwrap();
    until(&mut app, "settled", LoginScene::settled);
    assert!(live(&app).given_up && !live(&app).shown());
}

/// Turns the scene on or off for whoever has no choice of their own.
fn turn(app: &mut App, on: bool) {
    let mut options = eq_client_core::options::Options::default();
    options.qol.set(Fix::LiveLoginScene, on);
    app.insert_resource(OptionsState::new(&options));
}

#[test]
fn turned_off_nothing_is_read() {
    let mut app = login();
    app.world_mut()
        .resource_mut::<ViewerSettings>()
        .0
        .eq_directory = Some(PathBuf::from("/nowhere"));
    turn(&mut app, false);
    until(&mut app, "settled", LoginScene::settled);
    assert_eq!((live(&app).job, live(&app).given_up), (0, false));
    // Turned on again, the next login screens read it, after they have drawn.
    turn(&mut app, true);
    app.world_mut().resource_mut::<LoginScene>().wanted = false;
    frame(&mut app, 0.01);
    app.world_mut().resource_mut::<LoginScene>().wanted = true;
    for _ in 0..FIRST_FRAMES {
        frame(&mut app, 0.01);
        assert_eq!(live(&app).job, 0);
    }
    // Nothing is installed there, which leaves the picture too.
    until(&mut app, "given up", |live| live.given_up);
    assert_eq!(live(&app).job, 1);
}

#[test]
fn the_rate_is_judged_by_many_frames_against_the_players_own_cap() {
    let judged = |seconds: &dyn Fn(u32) -> f32, cap| {
        let mut pace = Pace::default();
        for index in 0..UNJUDGED + JUDGED {
            assert_eq!(pace.verdict(), None);
            pace.frame(seconds(index), cap);
        }
        pace.verdict()
    };
    assert_eq!(judged(&|_| 1.0 / 60.0, None), Some(true));
    assert_eq!(judged(&|_| 1.0 / 30.0, Some(30)), Some(true));
    assert_eq!(judged(&|_| 1.0 / 20.0, None), Some(false));
    // The driver's first work, or a stall, doesn't decide.
    assert_eq!(
        judged(
            &|frame| if frame < UNJUDGED || frame == 60 {
                1.0
            } else {
                0.02
            },
            None
        ),
        Some(true)
    );
    // Nor is a player who chose 20 frames a second slow.
    assert_eq!(judged(&|_| 1.0 / 20.0, Some(20)), Some(true));
}

#[test]
fn a_model_without_a_run_or_a_fall_is_left_out() {
    assert!(can_act(&actor()));
    assert!(can_act(&CharacterAsset::testing_animations(&["L01"])));
    assert!(!can_act(&CharacterAsset::testing()));
}

#[test]
fn a_stranger_holds_a_weapon_and_wears_nothing() {
    let chosen = stranger(1);
    let hunter = Hunter::from(chosen);
    let mut materials = hunter.look.appearance.materials;
    assert_eq!(materials[TextureSlot::Primary as usize], chosen.weapon);
    materials[TextureSlot::Primary as usize] = 0;
    assert!(materials.iter().all(|material| *material == 0));
    assert!(!hunter.played);
}

#[test]
fn a_zone_installed_only_as_its_newer_version_is_passed_over() {
    let install = std::env::temp_dir().join(format!("login-scene-zones-{}", std::process::id()));
    std::fs::create_dir_all(&install).unwrap();
    for file in ["lavastorm.eqg", "nektulos.eqg", "nektulos.s3d"] {
        std::fs::write(install.join(file), b"").unwrap();
    }
    let newer = pictured(&install, "lavastorm");
    let both = pictured(&install, "nektulos");
    std::fs::remove_dir_all(&install).unwrap();
    assert!(newer.is_err());
    assert_eq!(both, Ok(()));
}

#[test]
fn a_creature_that_finds_no_way_in_leaves_its_turn_to_another() {
    let mut app = shown();
    let ready = |app: &mut App, ready: Cast| {
        let mut live = app.world_mut().resource_mut::<LoginScene>();
        live.stage().unwrap().ready = Some(ready);
    };
    let now = |app: &mut App| {
        let mut live = app.world_mut().resource_mut::<LoginScene>();
        let stage = live.stage().unwrap();
        (stage.quarry, stage.refused, stage.creature)
    };
    let (last, ..) = now(&mut app);
    let first = cast(&mut app, 1);
    ready(&mut app, first);
    let mut turns = (0..12000).take_while(|_| {
        frame(&mut app, 0.02);
        count::<Corpse>(&mut app) == 0
    });
    assert!(turns.by_ref().count() < 12000, "the creature never fell");
    // Ground far from where the scene plays, so nothing leads into it.
    let away = [[[9e3, 0.0, 9e3], [9e3, 0.0, 9.1e3], [9.1e3, 0.0, 9e3]]];
    let away = crate::Collision(CollisionWorld::new(away.to_vec()).ok());
    let ground = app.world_mut().resource_mut::<crate::Collision>();
    let ground = std::mem::replace(ground.into_inner(), away);
    for _ in 0..500 {
        frame(&mut app, 0.02);
        if now(&mut app).1 > 0 {
            break;
        }
    }
    assert_eq!(now(&mut app), (last, 1, 1));
    assert_eq!(count::<Corpse>(&mut app), 1, "the last one lies on");
    *app.world_mut().resource_mut::<crate::Collision>() = ground;
    let next = cast(&mut app, 2);
    ready(&mut app, next);
    frame(&mut app, 0.02);
    let (quarry, refused, creature) = now(&mut app);
    assert!(quarry != last && (refused, creature) == (0, 2));
}

#[test]
fn a_place_no_creature_can_come_to_is_left_for_another_a_few_times() {
    for (spent, gives_up) in [(0, false), (TRIES - 1, true)] {
        let mut app = shown();
        app.world_mut()
            .resource_mut::<ViewerSettings>()
            .0
            .eq_directory = Some(PathBuf::from("/nowhere"));
        // Ground far from where the scene plays, so nothing leads into it.
        let away = [[[9e3, 0.0, 9e3], [9e3, 0.0, 9.1e3], [9.1e3, 0.0, 9e3]]];
        app.insert_resource(crate::Collision(CollisionWorld::new(away).ok()));
        let last = cast(&mut app, 1);
        let mut live = app.world_mut().resource_mut::<LoginScene>();
        live.spent = spent;
        let job = live.job;
        let stage = live.stage().unwrap();
        stage.ready = Some(last);
        stage.refused = CREATURES.len() - 1;
        stage.over = true;
        frame(&mut app, 0.01);
        assert_eq!(count::<Acting>(&mut app), 0);
        let live = app.world().resource::<LoginScene>();
        assert!(!live.shown());
        assert_eq!((live.given_up, live.settled()), (gives_up, gives_up));
        // Another place is read.
        frame(&mut app, 0.01);
        let live = app.world().resource::<LoginScene>();
        assert_eq!(live.job, job + u64::from(!gives_up));
    }
}

/// Plays every spot of the list on its own ground in three shapes of window.
/// One that has no room there is passed over. At the others creatures of a
/// person's width must keep coming in after the first: one that finds no way
/// in leaves its turn to another, as in the scene, but the scene must never
/// run out of them. How often one comes in is printed, a giant spider too.
#[test]
#[ignore = "requires EQ_PROBE_INSTALL with the zones of the login scene"]
fn a_next_creature_can_come_from_outside_at_every_spot() {
    let install =
        PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").expect("set EQ_PROBE_INSTALL"));
    let mut stuck = Vec::new();
    for (number, spot) in SPOTS.iter().enumerate() {
        let asset = eq_client_assets::load_zone_collision(&install, spot.zone).unwrap();
        let ground = eq_client_world::scene_collision::zone_collision(&asset).unwrap();
        for (wide, free) in [(4.0 / 3.0, 0.58), (16.0 / 9.0, 0.65), (21.0 / 9.0, 0.83)] {
            let clear = Clear::left_of(free, wide, std::f32::consts::FRAC_PI_4);
            for (quarry, across) in [(2.5, 3.0), (6.0, 4.0), (7.0, 9.0)] {
                let size = Size {
                    hunter: 6.0,
                    quarry,
                    across,
                };
                let (mut came, mut all, mut ran_out) = (0, 0, false);
                for seed in 0..4 {
                    let Some(mut chase) = Chase::new(&ground, spot, seed, size, clear) else {
                        continue;
                    };
                    let mut refused = 0;
                    for turn in 0..20_000 {
                        if chase.step(1.0 / 30.0, &ground).over {
                            all += 1;
                            if chase.next(&ground, seed + turn, size) {
                                came += 1;
                                refused = 0;
                                continue;
                            }
                            refused += 1;
                            if refused == CREATURES.len() {
                                ran_out = true;
                                break;
                            }
                        }
                    }
                }
                println!(
                    "{} {} {wide:.2} {across}: {came} of {all}",
                    number + 1,
                    spot.zone
                );
                if ran_out && across < 5.0 {
                    stuck.push((number + 1, spot.zone));
                }
            }
        }
    }
    assert!(stuck.is_empty(), "{stuck:?}");
}
