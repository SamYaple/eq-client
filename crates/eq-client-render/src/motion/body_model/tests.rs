use super::*;
use crate::online::{OnlineState, testing};
use bevy::prelude::Vec3;
use eq_client_assets::regions::RegionKind;
use eq_client_assets::{body::DefinitionRadius, regions::ZoneRegions, ui::InstalledClient};
use eq_client_core::movement::BodySphere;
use eq_client_core::{PostureState, WorldEvent, zones::ZoneDescription};
use eq_client_movement::body_model::{NativeBody, Query};
use std::path::Path;

pub(in crate::motion) fn header(flag: Option<u32>) -> WorldEvent {
    WorldEvent::ZoneDescription(ZoneDescription {
        long_name: "Synthetic body fixture".into(),
        zone_type: 0,
        gravity: 0.4,
        safe_point: [0.0; 3],
        max_z: 100.0,
        underworld: -1000.0,
        min_clip: 10.0,
        max_clip: 1000.0,
        experience_multiplier: 1.0,
        weather: [eq_client_core::zones::WeatherOdds::default(); 4],
        music: None,
        sky_lock: None,
        graveyard_minutes: None,
        classic_model_scale_flag: flag,
    })
}
fn state(flag: Option<u32>) -> OnlineState {
    let mut state = OnlineState::new(true);
    let mut player = testing::player(7);
    player.posture = Some(PostureState::Standing);
    testing::admit(&mut state, 11, player);
    testing::news(
        &mut state,
        [
            header(flag),
            WorldEvent::BuffSnapshot(Vec::new()),
            WorldEvent::Posture {
                spawn_id: 7,
                posture: PostureState::Standing,
            },
        ],
    );
    state.regions = ZoneRegions::test_region_above(-100.0);
    state
}
fn selected(state: &OnlineState) -> Selected {
    Selected::testing(
        NativeBody::read(
            DefinitionRadius::for_testing(12.0),
            "",
            "HUM",
            identity(state.world()).unwrap(),
        )
        .unwrap(),
    )
}
fn query(source: Selected, state: &OnlineState) -> Option<Query> {
    source.query(
        InstalledClient::Titanium,
        state.world(),
        &state.regions,
        Vec3::Y * 3.75,
    )
}
#[test]
fn entered_profile_posture_is_not_an_observed_zone_posture() {
    let mut state = state(Some(0));
    let source = selected(&state);
    let mut player = testing::player(7);
    player.posture = Some(PostureState::Standing);
    testing::admit(&mut state, 11, player);
    testing::news(&mut state, [header(Some(0))]);
    assert_eq!(state.world().posture(7), None);
    assert!(query(source, &state).is_none());
    testing::news(
        &mut state,
        [WorldEvent::Posture {
            spawn_id: 7,
            posture: PostureState::Standing,
        }],
    );
    assert!(query(source, &state).is_some());
}

/// One body in the water and out of it, which a wet origin only stops lifting.
fn assert_same_body(dry: BodySphere, wet: BodySphere) {
    assert_eq!(dry.radius().to_bits(), wet.radius().to_bits());
    assert_eq!(dry.origin_height().to_bits(), wet.origin_height().to_bits());
    assert!(dry.lift() > 0.0);
    assert_eq!(wet.lift().to_bits(), 0.0_f32.to_bits());
}

#[test]
fn selected_model_requires_current_header_region_posture_and_admission() {
    let mut state = state(Some(0));
    let source = selected(&state);
    let body = query(source, &state).unwrap();
    // Explicit host f32 factor order; this is not an x87 precision claim.
    assert_eq!(body.scaled.origin_height.to_bits(), 0x4070_0001);
    assert_eq!(body.sphere.radius().to_bits(), 0x3fe4_0001);
    state.regions = ZoneRegions::default();
    assert!(query(source, &state).is_none());
    state.regions = ZoneRegions::test_kind_surface(100.0, RegionKind::WATER);
    let wet = query(source, &state).unwrap().sphere;
    assert_same_body(body.sphere, wet);
    state.regions = ZoneRegions::test_region_above(100.0);
    let within_a_solid = query(source, &state).unwrap().sphere;
    assert_eq!(within_a_solid, body.sphere);
    state.regions = ZoneRegions::test_region_above(-100.0);
    testing::news(&mut state, [header(None)]);
    assert!(query(source, &state).is_none());
    testing::news(
        &mut state,
        [
            header(Some(0)),
            WorldEvent::Posture {
                spawn_id: 7,
                posture: PostureState::Unknown(0x77),
            },
        ],
    );
    assert!(query(source, &state).is_none());
    let mut player = testing::player(7);
    player.posture = Some(PostureState::Standing);
    testing::admit(&mut state, 12, player);
    testing::news(&mut state, [header(Some(0))]);
    assert!(source.resized(state.world()).is_none());
    assert!(
        query(source, &state).is_none(),
        "same spawn ID is not the same admission"
    );
}
#[test]
fn the_zones_scale_resizes_a_body_read_before_or_after_its_header() {
    let mut state = state(None);
    let source = selected(&state);
    assert!(source.dimensions(state.world()).is_none());
    assert!(query(source, &state).is_none());
    testing::news(&mut state, [header(Some(0))]);
    assert!(query(source, &state).is_some());
    let before = source.dimensions(state.world()).unwrap();
    testing::news(&mut state, [header(Some(1))]);
    let after = source.dimensions(state.world()).unwrap();
    assert!(after.feet_offset < before.feet_offset && after.height < before.height);
    let normal = query(source, &state).unwrap();
    testing::news(
        &mut state,
        [WorldEvent::Posture {
            spawn_id: 7,
            posture: PostureState::Ducking,
        }],
    );
    let ducked = query(source, &state).unwrap();
    assert!((normal.sphere.radius() - ducked.sphere.radius()).abs() < f32::EPSILON);
    assert!(ducked.sphere.lift().abs() < f32::EPSILON);
}
#[test]
fn missing_metadata_or_unresolved_selected_definition_never_installs_a_default_body() {
    let state = state(Some(0));
    assert!(
        load(
            Path::new("__nonexistent_body_metadata_fixture__"),
            DefinitionRadius::for_testing(12.0),
            Some("HUM"),
            identity(state.world()).unwrap(),
            InstalledClient::Titanium
        )
        .is_none()
    );
    assert!(NativeBody::read(None, "", "HUM", identity(state.world()).unwrap()).is_none());
}

#[test]
fn scheduled_input_uses_selected_body_refusal_then_observed_duck_allows_forward() {
    use crate::{
        Collision, Player,
        motion::{Controls, input},
    };
    use bevy::prelude::*;
    use eq_client_core::{
        ClientCommand, Posture, StepCommand,
        movement::{AirborneController, CollisionWorld},
        stamp::Stamped,
    };
    let (mut app, _) = crate::motion::tests::fixture();
    let (sender, receiver) = std::sync::mpsc::sync_channel(32);
    let mut state = state(Some(0));
    testing::place(
        &mut state,
        eq_client_core::world_position([0.0, 3.75, 0.0], 0.0),
    );
    let source = selected(&state);
    let dimensions = source.dimensions(state.world()).unwrap();
    let faces = |y: f32, up: bool| {
        let mut faces = vec![
            [[-20.0, y, -20.0], [-20.0, y, 20.0], [20.0, y, 20.0]],
            [[-20.0, y, -20.0], [20.0, y, 20.0], [20.0, y, -20.0]],
        ];
        if !up {
            for face in &mut faces {
                face.swap(1, 2);
            }
        }
        faces
    };
    let collision = CollisionWorld::new(faces(0.0, true).into_iter().chain(faces(7.9, false)))
        .unwrap()
        .with_liquids(crate::scene_collision::ZoneLiquids(state.regions.clone()));
    app.insert_resource(state)
        .insert_resource(Collision(Some(collision)))
        .insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .add_systems(Update, (crate::posture::refresh, input).chain());
    {
        let world = app.world_mut();
        let entity = world
            .query_filtered::<Entity, With<Player>>()
            .single(world)
            .unwrap();
        world
            .entity_mut(entity)
            .insert((source, dimensions, Transform::from_xyz(0.0, 3.75, 0.0)));
        let mut controls = world.resource_mut::<Controls>();
        controls.test.sampling.span = Some(0.05);
        controls.vertical.airborne = Some(AirborneController::default());
        controls.vertical.climb_sent = None;
    }
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .allow_auto_duck = true;
    app.update();
    assert!(app.world().resource::<Controls>().vertical.headroom_refused);
    assert_eq!(answer_moves(&mut app, &receiver), Vec::<Posture>::new());
    app.update();
    assert!(answer_moves(&mut app, &receiver).contains(&Posture::Ducking));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Posture {
            spawn_id: 7,
            posture: PostureState::Ducking,
        }],
    );
    app.update();
    assert!(!app.world().resource::<Controls>().vertical.headroom_refused);
    let commands: Vec<_> = receiver.try_iter().collect();
    assert!(commands.iter().any(|command| matches!(command,
        ClientCommand::Step(Stamped {command: StepCommand::Move(request), ..})
            if request.mode == eq_client_core::MovementMode::Forward && request.position.x.abs() > 0.01)), "{commands:?}");
    let world = app.world_mut();
    let body = world.query::<&crate::PlayerBody>().single(world).unwrap();
    assert_eq!(body.feet_offset.to_bits(), 0x4070_0001);
}

// Feed normal worker receipts into the actual host; never clear pending input
// or manufacture an accepted posture merely to make the following move run.
fn answer_moves(
    app: &mut bevy::prelude::App,
    receiver: &std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
) -> Vec<eq_client_core::Posture> {
    use eq_client_core::{
        ClientCommand, PostureCommand, StepCommand,
        movement::MotionAnswer,
        stamp::{Admitted, Stamped},
    };
    let mut postures = Vec::new();
    for command in receiver.try_iter() {
        match command {
            ClientCommand::Posture(Stamped {
                command: PostureCommand::Set { posture, .. },
                ..
            }) => postures.push(posture),
            ClientCommand::Step(Stamped {
                stamp,
                command: StepCommand::Move(request),
            }) => {
                testing::news(
                    &mut app.world_mut().resource_mut::<OnlineState>(),
                    [WorldEvent::MotionAnswer(Admitted {
                        session_id: stamp.session_id,
                        event: MotionAnswer::Sent {
                            created: stamp.created,
                            position: request.position,
                            refused: None,
                        },
                    })],
                );
                let mut controls = app.world_mut().resource_mut::<crate::motion::Controls>();
                assert!(controls.moved(Some(stamp.session_id), stamp.created));
                controls.resolve_carrier(stamp.created, false);
                controls.sample.last_accepted = controls
                    .now()
                    .checked_sub(std::time::Duration::from_millis(100))
                    .unwrap();
            }
            _ => (),
        }
    }
    postures
}

fn online(state: &OnlineState) -> eq_client_movement::Online<'_> {
    eq_client_movement::Online {
        world: state.world(),
        regions: &state.regions,
        enabled: true,
        server_placement: state.server_placement(),
        placement_revision: state.placement_revision(),
    }
}
#[test]
fn frame_uses_fresh_flight_permission_and_requires_available_inputs() {
    use eq_client_core::movement::MovementOptions;
    let state = state(Some(0));
    let source = selected(&state);
    let mut controls = eq_client_movement::Controls::default();
    let fly = MovementOptions {
        fly: true,
        ..MovementOptions::default()
    };
    assert!(
        source
            .frame(
                online(&state),
                &controls,
                (InstalledClient::Titanium, Some(fly), Some(false))
            )
            .is_none()
    );
    controls.choices.movement_options = fly;
    assert!(
        source
            .frame(
                online(&state),
                &controls,
                (
                    InstalledClient::Titanium,
                    Some(MovementOptions::default()),
                    Some(false)
                )
            )
            .is_some(),
        "previous frame's flight latch cannot override current inputs"
    );
    assert!(
        source
            .frame(
                online(&state),
                &controls,
                (InstalledClient::Titanium, None, Some(false))
            )
            .is_none()
    );
    assert!(
        source
            .frame(
                online(&state),
                &controls,
                (
                    InstalledClient::Titanium,
                    Some(MovementOptions::default()),
                    Some(true)
                )
            )
            .is_none()
    );
}
#[test]
fn frame_uses_only_current_admission_owned_origin_before_region_selection() {
    use eq_client_core::movement::MovementOptions;
    let mut state = state(Some(0));
    testing::place(
        &mut state,
        eq_client_core::world_position([0.0, 3.75, 0.0], 0.0),
    );
    state.regions = ZoneRegions::test_kind_surface(0.0, RegionKind::WATER);
    let source = selected(&state);
    let mut controls = eq_client_movement::Controls::default();
    let frame =
        eq_client_movement::ground::Frame::resting_for_test(controls.now(), Vec3::Y * -10.0, 3.75)
            .unwrap();
    controls.ground.start(99, &frame);
    let current = (
        InstalledClient::Titanium,
        Some(MovementOptions::default()),
        Some(false),
    );
    let dry = source.frame(online(&state), &controls, current).unwrap();
    assert!(
        dry.sphere.lift() > 0.0,
        "old admission's frame must not replace the current known origin"
    );
    controls.ground.start(11, &frame);
    let wet = source.frame(online(&state), &controls, current).unwrap();
    assert_same_body(dry.sphere, wet.sphere);
}
#[test]
fn a_lift_declines_the_body_and_water_and_a_boat_keep_it() {
    use eq_client_core::{
        GameDialect,
        movement::{Carriers, MovementOptions},
    };
    let mut state = state(Some(0));
    let source = selected(&state);
    let mut controls = eq_client_movement::Controls::default();
    let current = (
        InstalledClient::Titanium,
        Some(MovementOptions::default()),
        Some(false),
    );
    let before = source.frame(online(&state), &controls, current).unwrap();
    state.regions = ZoneRegions::test_kind_surface(100.0, RegionKind::WATER);
    let swimming = source.frame(online(&state), &controls, current).unwrap();
    assert_same_body(before.sphere, swimming.sphere);
    state.regions = ZoneRegions::test_region_above(-100.0);
    controls.carrier.riding = Some((1, controls.now(), 0.0));
    assert!(source.frame(online(&state), &controls, current).is_none());
    controls.carrier.riding = None;
    let mut boat = testing::pet(72, 0);
    boat.race = 72;
    let mut carriers = Carriers::default();
    carriers.observe(
        &WorldEvent::Spawns(vec![boat]),
        GameDialect::Titanium,
        controls.now(),
    );
    let report = carriers.latest(72).expect("synthetic received boat");
    controls.carrier.boat = Some(eq_client_movement::boats::Riding {
        sample: report.sample(),
        pose: report.pose(controls.now()),
        position: state.world().player().unwrap().position,
    });
    // The program's one move takes no notice of the boat link.
    let aboard = source.frame(online(&state), &controls, current).unwrap();
    assert_eq!(before.sphere, aboard.sphere);
    controls.carrier.boat = None;
    let after = source.frame(online(&state), &controls, current).unwrap();
    assert_eq!(before.sphere, after.sphere);
}

#[test]
fn missing_mount_proxy_and_non_titanium_client_never_establish_supported_geometry() {
    use eq_client_core::movement::MovementOptions;
    let state = state(Some(0));
    let source = selected(&state);
    let controls = eq_client_movement::Controls::default();
    assert_eq!(
        mount_state(state.world(), None),
        Some(false),
        "empty host buff set"
    );
    assert!(
        source
            .frame(
                online(&state),
                &controls,
                (
                    InstalledClient::Titanium,
                    Some(MovementOptions::default()),
                    None
                )
            )
            .is_none()
    );
    let mut unknown = OnlineState::new(true);
    testing::admit(&mut unknown, 11, testing::player(7));
    assert_eq!(
        mount_state(unknown.world(), None),
        None,
        "no authoritative buff snapshot"
    );
    testing::news(
        &mut unknown,
        [WorldEvent::BuffSnapshot(vec![Some(eq_client_core::Buff {
            spell_id: 123_456,
            caster_level: 1,
            effect_type: 2,
            bard_modifier: 0,
            duration_ticks: 10,
            counters: 0,
            caster_id: 0,
        })])],
    );
    assert_eq!(
        mount_state(unknown.world(), None),
        None,
        "unresolved held spell is not evidence of no mount"
    );
    for client in [InstalledClient::EqMac, InstalledClient::Rof2] {
        assert!(
            source
                .frame(
                    online(&state),
                    &controls,
                    (client, Some(MovementOptions::default()), Some(false))
                )
                .is_none()
        );
    }
    assert!(
        source
            .frame(
                online(&state),
                &controls,
                (
                    InstalledClient::Titanium,
                    Some(MovementOptions::default()),
                    Some(false)
                )
            )
            .is_some()
    );
}

#[test]
fn a_body_with_its_origin_in_no_region_is_the_dry_body() {
    use eq_client_core::movement::MovementOptions;
    let mut state = state(Some(0));
    // The zone's regions start at height 0. The server can place a body with
    // its origin under a floor, and one on an edge has it inside the solid.
    state.regions = ZoneRegions::test_region_above(0.0);
    let controls = eq_client_movement::Controls::default();
    let source = selected(&state);
    let mut spheres = [0.5, -0.5, -1.5]
        .map(|height| {
            testing::place(
                &mut state,
                eq_client_core::world_position([0.0, height, 0.0], 0.0),
            );
            let current = (
                InstalledClient::Titanium,
                Some(MovementOptions::default()),
                Some(false),
            );
            source
                .frame(online(&state), &controls, current)
                .unwrap()
                .sphere
        })
        .into_iter();
    let over = spheres.next().unwrap();
    assert!(over.lift() > 0.0);
    assert!(spheres.all(|sphere| sphere == over));
}
