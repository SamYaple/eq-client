//! Actual movement input on the installed Erud's Crossing ship.
use super::*;

pub(super) fn player(app: &App) -> eq_client_core::WorldPosition {
    app.world()
        .resource::<online::OnlineState>()
        .world()
        .player()
        .unwrap()
        .position
}

pub(super) fn prepare(
    x: f32,
    y: f32,
    heading: f32,
    speed: f32,
) -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, receiver) = app(InstalledClient::Titanium, 100.0);
    let (_, ship) = crate::probes::sails::ship();
    let pose = eq_client_core::WorldPosition {
        x: 612.0,
        y: -1781.0,
        z: -17.25,
        heading: 0.0,
    };
    let mut npc = testing::pet(96, 7);
    npc.race = 72;
    npc.pet_owner = None;
    npc.position = pose;
    let mut start = eq_client_core::WorldPosition {
        x,
        y,
        z: 5.0,
        heading,
    };
    let (_, deck) = ship
        .spawn_floor(
            Vec3::from_array(eq_client_core::render_position(start)),
            2.0,
            2.0,
        )
        .unwrap();
    start.z = deck + HUMAN.feet_offset;
    app.insert_resource(Collision(Some(ship)));
    let world = app.world_mut();
    let mut online = world.resource_mut::<online::OnlineState>();
    let spawned = WorldEvent::Spawns(vec![npc]);
    let changes = eq_client_core::movement::Carriers::default().observe(
        &spawned,
        GameDialect::Titanium,
        Instant::now(),
    );
    testing::news(&mut online, [spawned, WorldEvent::Carriers(changes)]);
    testing::place(&mut online, start);
    let mut body = world.query_filtered::<&mut Transform, With<Player>>();
    let mut body = body.single_mut(world).unwrap();
    body.translation = Vec3::from_array(eq_client_core::render_position(start));
    body.rotation = Quat::from_rotation_y(eq_client_core::render_heading(start.heading));
    world
        .query::<&mut crate::OrbitCamera>()
        .single_mut(world)
        .unwrap()
        .yaw = eq_client_core::render_heading(start.heading) + std::f32::consts::PI;
    let mut options = world.resource_mut::<crate::options::OptionsState>();
    assert!(options.options.allow_auto_duck);
    options.options.allow_auto_stand = false;
    let mut controls = world.resource_mut::<Controls>();
    controls.test.sampling.span = Some(0.05);
    controls.granted.speed = Some(speed);
    controls.vertical.airborne = Some(AirborneController::default());
    (app, receiver)
}
