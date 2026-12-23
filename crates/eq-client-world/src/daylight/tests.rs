use super::*;

#[test]
fn no_sky_background_matches_fog_without_replacing_the_sky() {
    let mut app = App::new();
    app.insert_resource(crate::online::OnlineState::new(true))
        .init_resource::<eq_client_state::options::OptionsState>()
        .init_resource::<Time>()
        .insert_resource(launch_ambient())
        .init_resource::<ClearColor>()
        .insert_resource(eq_client_state::ViewerSettings(
            eq_client_state::ViewerConfig::default(),
        ))
        .add_systems(Update, update);
    let camera = app
        .world_mut()
        .spawn(OrbitCamera {
            focus: Vec3::ZERO,
            radius: 120.0,
            yaw: 0.0,
            pitch: -0.5,
            pulled: None,
            view: default(),
            look: 0.0,
        })
        .id();
    // A no-sky forest header with pale green fog, seen through foliage.
    let forest = ZoneSky {
        fog: [Fog {
            color: [230, 255, 200],
            near: 10.0,
            far: 1600.0,
        }; 4],
        ..zone(0, [230, 255, 200])
    };
    for installed in eq_client_assets::ui::InstalledClient::ALL {
        app.world_mut()
            .resource_mut::<eq_client_state::ViewerSettings>()
            .0
            .installed_client = installed;
        eq_client_state::online::testing::news(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            [eq_client_core::WorldEvent::Sky(forest)],
        );
        app.update();
        let fog = app.world().get::<DistanceFog>(camera).unwrap();
        assert_eq!(fog.color, color([230.0 / 255.0, 1.0, 200.0 / 255.0]));
        let expected = if installed == eq_client_assets::ui::InstalledClient::Titanium {
            fog.color
        } else {
            color([0.0; 3])
        };
        assert_eq!(app.world().resource::<ClearColor>().0, expected);
    }
    app.world_mut()
        .resource_mut::<eq_client_state::ViewerSettings>()
        .0
        .installed_client = eq_client_assets::ui::InstalledClient::Titanium;
    // A sky advertised by the zone still owns the background by day/night.
    let outdoors = ZoneSky { sky: 1, ..forest };
    for hour in [0, 12] {
        eq_client_state::online::testing::news(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            [
                eq_client_core::WorldEvent::Sky(outdoors),
                eq_client_core::WorldEvent::TimeOfDay(at(hour)),
            ],
        );
        app.update();
        let clock = eq_client_assets::clock::TITANIUM;
        let expected = lighting(
            &outdoors,
            sky_minute(clock, None, Some(at(hour))),
            &day_night(clock),
        );
        assert_eq!(app.world().resource::<ClearColor>().0, color(expected.sky));
    }
    // Disabled fog and Clear View do not introduce a new background tint.
    for clearly in [false, true] {
        let mut sky = forest;
        if !clearly {
            sky.fog[0].far = 0.0;
        }
        app.world_mut()
            .resource_mut::<eq_client_state::options::OptionsState>()
            .options
            .qol
            .set(eq_client_core::qol::Fix::ClearView, clearly);
        eq_client_state::online::testing::news(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            [eq_client_core::WorldEvent::Sky(sky)],
        );
        app.update();
        assert!(app.world().get::<DistanceFog>(camera).is_none());
        assert_eq!(app.world().resource::<ClearColor>().0, color([0.0; 3]));
    }
}

/// The engine would cool a plain view at night with its glow on, and not with
/// it off, so the two would differ.
#[test]
fn only_a_view_with_a_tone_curve_takes_the_nights_blue_cast() {
    let mut app = App::new();
    app.insert_resource(crate::online::OnlineState::new(true))
        .init_resource::<eq_client_state::options::OptionsState>()
        .init_resource::<Time>()
        .insert_resource(launch_ambient())
        .insert_resource(eq_client_state::ViewerSettings(
            eq_client_state::ViewerConfig::default(),
        ))
        .add_systems(Update, update);
    let [plain, curved] = [Tonemapping::Linear, Tonemapping::TonyMcMapface].map(|tone| {
        let camera = OrbitCamera {
            focus: Vec3::ZERO,
            radius: 120.0,
            yaw: 0.0,
            pitch: -0.5,
            pulled: None,
            view: default(),
            look: 0.0,
        };
        app.world_mut().spawn((camera, tone)).id()
    });
    eq_client_state::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [
            eq_client_core::WorldEvent::Sky(zone(1, [120, 140, 160])),
            eq_client_core::WorldEvent::TimeOfDay(at(0)),
        ],
    );
    // Once as the view gets its grading, once as it keeps it.
    for _ in 0..2 {
        app.update();
        let [plain, curved] =
            [plain, curved].map(|view| &app.world().get::<ColorGrading>(view).unwrap().global);
        assert!(plain.temperature.abs() < f32::EPSILON);
        assert!(curved.temperature < 0.0);
        assert!(plain.exposure < 0.0, "the night still darkens it");
        assert!((plain.exposure - curved.exposure).abs() < f32::EPSILON);
    }
}

#[test]
fn leaving_the_world_puts_back_the_launch_lighting() {
    let mut app = App::new();
    app.insert_resource(crate::online::OnlineState::new(true))
        .init_resource::<eq_client_state::options::OptionsState>()
        .init_resource::<Time>()
        .insert_resource(launch_ambient())
        .init_resource::<ClearColor>()
        .insert_resource(eq_client_state::ViewerSettings(
            eq_client_state::ViewerConfig::default(),
        ))
        .add_systems(Update, update);
    let sun = app
        .world_mut()
        .spawn((
            Sun,
            DirectionalLight {
                illuminance: DAY_SUN,
                ..default()
            },
        ))
        .id();
    let camera = app
        .world_mut()
        .spawn(OrbitCamera {
            focus: Vec3::ZERO,
            radius: 120.0,
            yaw: 0.0,
            pitch: -0.5,
            pulled: None,
            view: default(),
            look: 0.0,
        })
        .id();
    eq_client_state::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [
            eq_client_core::WorldEvent::Sky(zone(1, [120, 140, 160])),
            eq_client_core::WorldEvent::TimeOfDay(at(0)),
        ],
    );
    app.update();
    // A zone at midnight: its night sky, fog and moonlight.
    assert_ne!(
        app.world().resource::<ClearColor>().0,
        ClearColor::default().0
    );
    assert!(app.world().get::<DistanceFog>(camera).is_some());
    assert!((app.world().resource::<GlobalAmbientLight>().brightness - DAY_AMBIENT).abs() > 1.0);
    let midnight = app.world().resource::<GlobalAmbientLight>().brightness;
    app.world_mut()
        .resource_mut::<eq_client_state::options::OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::ClearView, true);
    app.update();
    assert!(app.world().get::<DistanceFog>(camera).is_none());
    assert!((app.world().resource::<GlobalAmbientLight>().brightness - DAY_AMBIENT).abs() < 0.001);
    app.world_mut()
        .resource_mut::<eq_client_state::options::OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::ClearView, false);
    app.update();
    assert!(app.world().get::<DistanceFog>(camera).is_some());
    assert!((app.world().resource::<GlobalAmbientLight>().brightness - midnight).abs() < 0.001);
    // A camp forgets the zone's sky.
    eq_client_state::online::testing::set_world(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        eq_client_core::world::ClientWorld::default(),
    );
    app.update();
    assert_eq!(
        app.world().resource::<ClearColor>().0,
        ClearColor::default().0
    );
    assert!(app.world().get::<DistanceFog>(camera).is_none());
    assert_eq!(
        app.world()
            .get::<ColorGrading>(camera)
            .map(|grading| grading.global.exposure),
        Some(ColorGrading::default().global.exposure)
    );
    let ambient = app.world().resource::<GlobalAmbientLight>();
    assert_eq!(
        (ambient.color, ambient.brightness),
        (launch_ambient().color, launch_ambient().brightness)
    );
    let light = app.world().get::<DirectionalLight>(sun).unwrap();
    assert_eq!(
        (light.illuminance, light.color),
        (DAY_SUN, DirectionalLight::default().color)
    );
}

#[test]
fn the_fog_closes_in_with_the_clip_plane() {
    let zone_fog = Some(([0.5; 3], 300.0, 900.0));
    // At the zone's own clip, its fog stays as it is.
    assert_eq!(
        closed_in(zone_fog, Some(2400.0), Some(2400.0), [0.0; 3]),
        zone_fog
    );
    // Nearer, it ends at the clip.
    assert_eq!(
        closed_in(zone_fog, Some(600.0), Some(2400.0), [0.0; 3]),
        Some(([0.5; 3], 300.0, 600.0))
    );
    // A zone without fog gets the sky's once the clip comes in.
    assert_eq!(closed_in(None, Some(2400.0), Some(2400.0), [0.2; 3]), None);
    assert_eq!(
        closed_in(None, Some(1000.0), Some(2400.0), [0.2; 3]),
        Some(([0.2; 3], 800.0, 1000.0))
    );
    // Without a clip, nothing changes.
    assert_eq!(closed_in(zone_fog, None, None, [0.0; 3]), zone_fog);
}
use eq_client_core::clock::Fog;

fn zone(sky: u8, fog: [u8; 3]) -> ZoneSky {
    ZoneSky {
        sky,
        time_type: 2,
        fog: [Fog {
            color: fog,
            near: 50.0,
            far: 600.0,
        }; 4],
    }
}

/// A minute after the sky hour's 12 AM, on the hour.
#[allow(clippy::unnecessary_wraps)] // Stands for a time that is given.
fn shown(hour: u16) -> Option<u16> {
    Some(hour * 60)
}

#[test]
fn the_sky_follows_the_wire_hour_and_keeps_the_zones_hours() {
    use eq_client_assets::clock::{EQMAC, TITANIUM};
    // Wire hour 13, the calendar's 12: both skies are at 1 PM.
    let time = Some(GameTime {
        minute: 30,
        ..at(12)
    });
    for clock in [EQMAC, TITANIUM] {
        assert_eq!(sky_minute(clock, Some(1), time), Some(13 * 60 + 30));
        // Zone 71 (`airplane`) keeps 6 PM, given a time or not.
        assert_eq!(sky_minute(clock, Some(71), time), Some(18 * 60));
        assert_eq!(sky_minute(clock, Some(71), None), Some(18 * 60));
        assert_eq!(sky_minute(clock, None, None), None);
    }
    // Both clients' dawn runs 3:00 to 9:00 and dusk 15:00 to 21:00.
    assert_eq!(day_night(TITANIUM), day_night(EQMAC));
    let mac = day_night(EQMAC);
    assert!(mac.daylight(2 * 60 + 59).abs() < f32::EPSILON);
    assert!((mac.daylight(6 * 60) - 0.5).abs() < f32::EPSILON);
    assert!((mac.daylight(9 * 60) - 1.0).abs() < f32::EPSILON);
    assert!((mac.daylight(18 * 60) - 0.5).abs() < f32::EPSILON);
    assert!(mac.daylight(21 * 60).abs() < f32::EPSILON);
    assert!((mac.night_exposure - PROVISIONAL_DAY_NIGHT.night_exposure).abs() < f32::EPSILON);
}

fn at(hour: u8) -> GameTime {
    GameTime {
        hour,
        minute: 0,
        day: 1,
        month: 1,
        year: 3100,
    }
}

#[test]
fn noon_is_bright_midnight_dark_and_dungeons_keep_their_light() {
    let outside = zone(1, [120, 140, 160]);
    let noon = lighting(&outside, shown(12), &PROVISIONAL_DAY_NIGHT);
    let midnight = lighting(&outside, shown(0), &PROVISIONAL_DAY_NIGHT);
    assert!((noon.sun.0 - DAY_SUN).abs() < f32::EPSILON);
    assert!(noon.exposure.abs() < f32::EPSILON);
    assert!((midnight.exposure - PROVISIONAL_DAY_NIGHT.night_exposure).abs() < f32::EPSILON);
    assert!(midnight.saturation < noon.saturation);
    assert!(midnight.sun.0 < noon.sun.0 / 10.0);
    assert!(midnight.ambient.0 < noon.ambient.0);
    assert!(midnight.sky.iter().sum::<f32>() < noon.sky.iter().sum::<f32>() / 5.0);
    // The zone's fog by day, the night sky's by night.
    let (day_fog, start, end) = noon.fog.unwrap();
    assert!((day_fog[0] - 120.0 / 255.0).abs() < 1e-6);
    assert_eq!((start, end), (50.0, 600.0));
    let night_fog = midnight.fog.unwrap().0;
    assert!(
        night_fog
            .iter()
            .zip(midnight.sky)
            .all(|(fog, sky)| (fog - sky).abs() < 1e-6)
    );
    // No time yet counts as noon; below ground, every hour is the same.
    assert_eq!(lighting(&outside, None, &PROVISIONAL_DAY_NIGHT), noon);
    let below = ZoneSky {
        time_type: 0,
        ..zone(0, [0, 0, 0])
    };
    assert_eq!(
        lighting(&below, shown(0), &PROVISIONAL_DAY_NIGHT),
        lighting(&below, shown(12), &PROVISIONAL_DAY_NIGHT)
    );
    assert_eq!(
        lighting(&below, shown(0), &PROVISIONAL_DAY_NIGHT).sky,
        [0.0; 3]
    );
    // No fog distances, no fog.
    let mut clear = outside;
    clear.fog[0].far = 0.0;
    assert_eq!(
        lighting(&clear, shown(12), &PROVISIONAL_DAY_NIGHT).fog,
        None
    );
}

#[test]
fn only_a_sky_with_a_day_takes_the_outdoor_look() {
    // Everfrost as EQEmu sends it: open snow, a day cycle and no sky.
    let snow = zone(0, [200, 230, 255]);
    assert!(follows_day(&snow) && !outdoors(&snow));
    // Its vertices darken with the sun, so the picture isn't graded too, and
    // the fog keeps the header's colour.
    assert_eq!(
        lighting(&snow, shown(0), &PROVISIONAL_DAY_NIGHT),
        lighting(&snow, shown(12), &PROVISIONAL_DAY_NIGHT)
    );
    // A sky over a zone the day doesn't light brings no sun and no night.
    let palace = ZoneSky {
        time_type: 4,
        ..zone(1, [120, 140, 160])
    };
    assert!(!follows_day(&palace) && !outdoors(&palace));
    assert_eq!(
        lighting(&palace, shown(0), &PROVISIONAL_DAY_NIGHT),
        lighting(&palace, shown(12), &PROVISIONAL_DAY_NIGHT)
    );
}

#[test]
fn the_program_s_fog_ends_at_the_clip_and_keeps_the_header_s_depth() {
    let range = |time_type, (near, far), clip| {
        let mut zone = ZoneSky {
            time_type,
            ..zone(1, [0; 3])
        };
        (zone.fog[0].near, zone.fog[0].far) = (near, far);
        program_fog_range(&zone, clip)
    };
    // Where the day lights the zone, nearer than 30 counts as 30: 1,970 deep.
    assert_eq!(range(2, (10.0, 2000.0), 2500.0), (530.0, 2500.0));
    assert_eq!(range(2, (10.0, 2000.0), 900.0), (0.0, 900.0));
    // A header without fog still has one there, 75 deep at the clip.
    assert_eq!(range(2, (0.0, 0.0), 600.0), (525.0, 600.0));
    assert_eq!(range(2, (400.0, 200.0), 600.0), (550.0, 600.0));
    // A dungeon keeps the header's depth, or takes 49 without one.
    assert_eq!(range(0, (10.0, 2000.0), 2500.0), (510.0, 2500.0));
    assert_eq!(range(0, (0.0, 0.0), 600.0), (551.0, 600.0));
    assert_eq!(range(0, (-50.0, 100.0), 600.0), (500.0, 600.0));
    // Fog of no depth is a wall at the clip.
    assert_eq!(range(0, (450.0, 450.0), 450.0), (449.0, 450.0));
}

#[test]
fn a_header_s_black_fog_is_grey() {
    assert_eq!(header_fog_colour(&zone(0, [0; 3])), [192.0 / 255.0; 3]);
    assert_eq!(header_fog_colour(&zone(0, [51, 0, 255])), [0.2, 0.0, 1.0]);
}

#[test]
fn a_staged_scenes_sky_shows_until_a_world_has_its_own() {
    let mut online = crate::online::OnlineState::new(true);
    let looks = StagedZone {
        sky: zone(1, [0; 3]),
        clip: 700.0,
    };
    let staged = StagedSky(Some(looks));
    assert_eq!(drawn_sky(online.world(), None), None);
    assert_eq!(drawn_sky(online.world(), Some(&StagedSky(None))), None);
    assert_eq!(drawn_sky(online.world(), Some(&staged)), Some(looks.sky));
    assert_eq!(staged_clip(online.world(), None), None);
    assert_eq!(staged_clip(online.world(), Some(&staged)), Some(700.0));
    let own = zone(0, [51, 0, 255]);
    eq_client_state::online::testing::news(&mut online, [eq_client_core::WorldEvent::Sky(own)]);
    assert_eq!(drawn_sky(online.world(), Some(&staged)), Some(own));
    assert_eq!(staged_clip(online.world(), Some(&staged)), None);
}

#[test]
fn no_login_spots_fog_hides_who_runs_there() {
    // The camera stands up to about this far from the runners.
    const FARTHEST: f32 = 100.0;
    for spot in eq_client_core::login_chase::SPOTS {
        let (start, end) = program_fog_range(&spot.sky, spot.clip);
        let hidden = (FARTHEST - start) / (end - start);
        assert!(hidden < 0.4, "{}: {start} to {end}", spot.zone);
    }
}
