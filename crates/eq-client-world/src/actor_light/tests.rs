use super::*;
use crate::{
    character::{Held, testing as model},
    testing,
    zone_light::Sunlight,
};
use bevy::core_pipeline::tonemapping::Tonemapping;
use eq_client_assets::lighting::PlacedLight;

const fn light(x: f32, radius: f32, rgb: [f32; 3]) -> PassLight {
    PassLight {
        position: [x, 0.0, 5.0],
        radius,
        rgb,
    }
}

fn inputs() -> BaseInputs {
    BaseInputs::new(
        [0.1, 0.1, 0.2],
        [0.05; 3],
        [0.0; 3],
        Some(Sunlight {
            rgb: [0.3, 0.2, 0.1],
            toward: [0.0, 0.6, 0.8],
        }),
    )
}

fn close(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
}

#[test]
fn a_row_holds_the_three_lights_strongest_where_a_character_stands() {
    let lamp = |x| light(x, 20.0, [1.0; 3]);
    let at = |lights: &[PassLight]| {
        let row = row(Taker::Held, inputs(), Vec3::ZERO, lights);
        [3, 5, 7].map(|slot| (row[slot][0], row[slot][3] > 0.0))
    };
    let mut lights = vec![lamp(40.0), lamp(10.0), lamp(300.0), lamp(20.0)];
    assert_eq!(at(&lights), [(10.0, true), (20.0, true), (40.0, true)]);
    // A far light counts by its radius, not by whether it reaches.
    lights[2].radius = 1.0e6;
    assert_eq!(at(&lights), [(300.0, true), (10.0, true), (20.0, true)]);
    // No light near leaves the slots dark.
    assert_eq!(at(&[]), [(0.0, false); 3]);
}

#[test]
fn a_body_takes_the_ambient_and_the_sun_as_far_as_its_ground_is_bright() {
    // North Kaladim at 1 PM: nothing baked is bright, and a Human there shows
    // about a quarter of its texture away from the lights.
    let day = BaseInputs::new([0.8; 3], [0.072; 3], [0.2; 3], inputs().sun);
    let body = |bright| row(Taker::Body(bright), day, Vec3::ZERO, &[]);
    let dark = body(0.1);
    assert!(close(dark[0], [0.28, 0.28, 0.28, 0.0]), "{:?}", dark[0]);
    assert!(close(dark[1], [0.025, 0.015, 0.005, 0.0]), "{:?}", dark[1]);
    assert!(close(dark[2], [0.0, 0.6, 0.8, 0.0]));
    // Out in the light they arrive nearly whole, and the sum of the ambient
    // stops at 1.
    let open = body(1.0);
    assert!(
        close(open[0], [0.9999, 0.9999, 0.9999, 0.0]),
        "{:?}",
        open[0]
    );
    // What it holds takes them whole wherever it stands.
    let held = row(Taker::Held, day, Vec3::ZERO, &[]);
    assert!(close(held[0], [1.0, 1.0, 1.0, 0.0]), "{:?}", held[0]);
    assert!(close(held[1], [0.3, 0.2, 0.1, 0.0]));
}

#[test]
fn only_an_ambient_as_blue_as_ultravision_lifts_the_blue() {
    let lift = |special, taker| {
        let inputs = BaseInputs::new([0.0; 3], special, [0.0; 3], None);
        row(taker, inputs, Vec3::ZERO, &[])[0][3] > 0.0
    };
    let ultravision = [0.31, 0.31, 0.47];
    assert!(lift(ultravision, Taker::Body(0.1)));
    assert!(!lift(ultravision, Taker::Held));
    assert!(!lift([0.47; 3], Taker::Body(0.1)));
    assert!(!lift([0.0, 0.0, 0.3], Taker::Body(0.1)));
}

#[test]
fn a_character_s_brightness_follows_its_ground_within_a_quarter_second() {
    let mut scene = SceneLights::new("hall".into(), Vec::new(), None);
    let start = Instant::now();
    let here = Vec3::Y * 5.0;
    let mut brightness = Surroundings::new(&scene, None, here, start);
    let mut follow = |scene: &SceneLights, at, millis| {
        let shown = brightness
            .follow(scene, None, at, start + Duration::from_millis(millis))
            .w;
        (shown * 1000.0).round() / 1000.0
    };
    assert_eq!(follow(&scene, here, 0), 1.0);
    crate::lighting::tests::lay_floor(&mut scene, 0);
    // It stands still, and so does the zone: nothing is measured again.
    assert_eq!(follow(&scene, here, 5000), 1.0);
    let there = here + Vec3::X;
    assert_eq!(follow(&scene, there, 5100), 0.6);
    assert_eq!(follow(&scene, there, 5200), 0.2);
    assert_eq!(follow(&scene, there, 5300), 0.1);
}

#[test]
fn rich_lighting_gives_a_character_the_glow_of_its_room() {
    let lamp = |x, rgb| PlacedLight {
        position: [x, 5.0, 0.0],
        radius: 20.0,
        rgb,
        level: 1.0,
    };
    let lamps = vec![lamp(0.0, [0.0, 1.0, 0.0]), lamp(500.0, [1.0; 3])];
    let mut scene = SceneLights::new("befallen".into(), lamps, None);
    let tuning = Tuning::default();
    let at = Vec3::Y * 5.0;
    let measure = |scene: &SceneLights, tuning, at| {
        Surroundings::new(scene, tuning, at, Instant::now()).shown
    };
    // The lamp beside it, as it tints the walls; none in the original's look.
    let wash = Vec4::new(0.0, tuning.wash, 0.0, 1.0);
    assert_eq!(measure(&scene, Some(&tuning), at), wash);
    assert_eq!(measure(&scene, None, at), Vec4::W);
    // And the light baked into the ground it stands on.
    crate::lighting::tests::lay_floor(&mut scene, 0);
    scene.meshes[0].light = vec![[51, 0, 0, 0]; 4];
    let both = Vec4::new(0.2, tuning.wash, 0.0, 0.1);
    assert!(measure(&scene, Some(&tuning), at).abs_diff_eq(both, 1e-6));
    // Past the lamps' reach only the ground is left.
    let ground = measure(&scene, Some(&tuning), at + Vec3::X * 60.0);
    assert!(ground.abs_diff_eq(Vec4::new(0.2, 0.0, 0.0, 0.1), 1e-6));
}

#[test]
fn a_zone_s_characters_and_what_they_hold_carry_its_light_and_a_figure_does_not() {
    let mut app = testing::app();
    let world = app.world_mut();
    model::stores(world);
    let prepared = model::prepared(world);
    let [own, other, figure] = [0, 1, 2].map(|_| model::drawn(world, &prepared));
    world.entity_mut(own).insert(Player);
    world
        .entity_mut(other)
        .insert(Transform::from_xyz(100.0, 0.0, 0.0));
    let held = world.spawn_empty().id();
    let blade = world.spawn((Mesh3d::default(), ChildOf(held))).id();
    world.get_mut::<AnimatedCharacter>(other).unwrap().held[0] = Some(Held {
        number: 10,
        entity: held,
        point: eq_client_assets::characters::Attachment::RightHand,
    });
    let mut nearby = NearbyEntities::default();
    nearby.rendered.insert(9, other);
    world.insert_resource(nearby);
    let mut scene = SceneLights::new("befallen".into(), Vec::new(), None);
    let lamp = light(100.0, 20.0, [1.0; 3]);
    scene.set_actors(Some(lighting::Actors {
        inputs: inputs(),
        lights: vec![light(0.0, 20.0, [1.0; 3]), lamp],
        rich: false,
    }));
    world.insert_resource(scene);
    app.add_systems(Update, update);
    app.update();
    let part = |app: &App, root| {
        let part = app.world().get::<AnimatedCharacter>(root).unwrap().parts[0].entity;
        app.world().get::<MeshTag>(part).map(|tag| tag.value)
    };
    // Each has a pair of rows, the second for what it holds.
    assert_eq!(part(&app, own), Some(1));
    assert_eq!(part(&app, other), Some(3));
    let blade = |app: &App| app.world().get::<MeshTag>(blade).map(|tag| tag.value);
    assert_eq!(blade(&app), Some(4));
    assert_eq!(part(&app, figure), None);
    let picture = app.world().resource::<Assets<Image>>().get(LIGHTS.id());
    assert!(picture.is_none(), "drawn without the picture registered");

    // One that comes takes the first free pair, and no one else's changes.
    let late = model::drawn(app.world_mut(), &prepared);
    app.world_mut().entity_mut(own).remove::<Player>();
    app.world_mut()
        .resource_mut::<NearbyEntities>()
        .rendered
        .insert(3, late);
    app.update();
    assert_eq!(part(&app, late), Some(1));
    assert_eq!(part(&app, other), Some(3));

    // Outdoors, or seeing the world clearly, their textures show whole.
    app.world_mut()
        .resource_mut::<SceneLights>()
        .set_actors(None);
    app.update();
    assert_eq!(part(&app, late), Some(0));
    assert_eq!(part(&app, other), Some(0));
    assert_eq!(blade(&app), Some(0));
}

#[test]
#[ignore = "requires a GPU adapter, but no desktop window or game session"]
fn characters_zone_surfaces_and_others_are_each_drawn_by_their_light() {
    for draw in [draw, draw_zone_surface] {
        draw(bevy::render::settings::WgpuSettings::default());
        draw(testing::direct3d());
    }
}

fn draw(settings: bevy::render::settings::WgpuSettings) {
    const SKIN: [u8; 3] = [200, 120, 80];
    let mut app = testing::gpu_app_with(settings, |app| {
        crate::shader_edits::install(app);
        app.insert_resource(ClearColor(Color::BLACK));
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(LIGHTS.id(), picture(&[]))
            .unwrap();
    });
    let target = testing::target(&mut app);
    app.world_mut().spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 0.0, 10.0),
        bevy::camera::RenderTarget::from(target.clone()),
        Tonemapping::None,
        Msaa::Off,
    ));
    let mesh = Mesh::from(Rectangle::new(40.0, 40.0));
    let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
    let mut material = StandardMaterial {
        base_color: Color::srgb_u8(SKIN[0], SKIN[1], SKIN[2]),
        unlit: true,
        ..default()
    };
    takes_light(&mut material);
    let material = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(material);
    let body = app
        .world_mut()
        .spawn((Mesh3d(mesh), MeshMaterial3d(material)))
        .id();
    assert_eq!(testing::pixel(&mut app, &target)[..3], SKIN);

    // The wall faces the camera: a lamp ahead of it lights it, and one behind
    // it doesn't. The first row is another character's.
    let ahead = light(3.0, 8.0, [0.9, 0.5, 0.1]);
    let mut behind = light(0.0, 90.0, [0.0, 1.0, 1.0]);
    behind.position[2] = -5.0;
    let ultravision = BaseInputs::new([0.0; 3], [0.31, 0.31, 0.47], [0.0; 3], None);
    let at = |taker, inputs, lights: &[PassLight]| row(taker, inputs, Vec3::ZERO, lights);
    let rows = [
        at(Taker::Held, ultravision, &[light(0.0, 1.0e4, [1.0; 3])]),
        at(Taker::Held, inputs(), &[ahead, behind]),
        at(Taker::Held, inputs(), &[behind]),
        at(Taker::Body(0.5), ultravision, &[]),
    ];
    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .insert(LIGHTS.id(), picture(&rows))
        .unwrap();
    let facing = [0.0, 0.0, 1.0];
    let model = crate::zone_light::Effect::Model([0.0; 3]);
    let base = model.base_light([0, 0, 0, 255], inputs(), Some(facing));
    let lamp = crate::zone_light::point_light(&ahead, [0.0; 3], facing);
    let lamplit = std::array::from_fn(|channel| base[channel] + lamp[channel]);
    let grey = (0.31 - 0.1) * 1.111;
    for (tag, light) in [(2, lamplit), (3, base), (4, [grey, grey, 1.0])] {
        app.world_mut().entity_mut(body).insert(MeshTag::new(tag));
        let drawn = testing::pixel(&mut app, &target);
        println!("tag {tag}: {drawn:?}");
        for channel in 0..3 {
            let wanted = light[channel].min(1.0) * f32::from(SKIN[channel]);
            assert!(
                (f32::from(drawn[channel]) - wanted).abs() <= 2.0,
                "{} for {wanted}",
                drawn[channel]
            );
        }
    }
}

/// A zone surface multiplies its light in the display's values.
fn draw_zone_surface(settings: bevy::render::settings::WgpuSettings) {
    let mut app = testing::gpu_app_with(settings, crate::shader_edits::install);
    app.insert_resource(ClearColor(Color::BLACK));
    let target = testing::target(&mut app);
    app.world_mut().spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 0.0, 10.0),
        bevy::camera::RenderTarget::from(target.clone()),
        Tonemapping::None,
        Msaa::Off,
    ));
    let wall = app.world_mut().spawn_empty().id();
    // A dark texture in a hall's light, one light for each channel, and light
    // that grows from the wall's left edge to its right: halfway it is half of
    // the right's.
    for (texture, sides) in [
        ([40, 60, 200], [[0.2; 3]; 2]),
        ([200, 120, 80], [[1.0, 0.5, 0.0]; 2]),
        ([200, 200, 40], [[0.0; 3], [0.8; 3]]),
    ] {
        let mut mesh = Mesh::from(Rectangle::new(40.0, 40.0));
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(corners)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no corners");
        };
        let colours: Vec<_> = corners
            .iter()
            .map(|at| crate::zone_light::vertex_colour(sides[usize::from(at[0] > 0.0)]))
            .collect();
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
        let mut material = StandardMaterial {
            base_color: Color::srgb_u8(texture[0], texture[1], texture[2]),
            unlit: true,
            ..default()
        };
        takes_vertex_light(&mut material);
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
        let material = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(material);
        app.world_mut()
            .entity_mut(wall)
            .insert((Mesh3d(mesh), MeshMaterial3d(material)));
        let drawn = testing::pixel(&mut app, &target);
        println!("{texture:?} by {sides:?}: {drawn:?}");
        for channel in 0..3 {
            let light = f32::midpoint(sides[0][channel], sides[1][channel]);
            let engine = f32::from(texture[channel]) * light;
            assert!(
                (f32::from(drawn[channel]) - engine).abs() <= 2.0,
                "{} for {engine}",
                drawn[channel]
            );
        }
    }
}
