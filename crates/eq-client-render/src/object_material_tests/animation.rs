use super::*;
use bevy::ecs::system::RunSystemOnce;
use eq_client_assets::{TextureAnimation, ZoneTexture};
use std::{num::NonZeroU32, time::Duration};

const COLORS: [[u8; 4]; 4] = [
    [30, 60, 90, 255],
    [90, 60, 30, 255],
    [40, 80, 120, 255],
    [120, 80, 40, 255],
];

fn zone() -> ZoneAsset {
    let mut empty = triangle(MaterialMode::Additive);
    empty.indices.clear();
    let mut flame = triangle(MaterialMode::Additive);
    flame.texture = Some(0);
    let mut masked = triangle(MaterialMode::Masked);
    masked.texture = Some(0);
    let material = |animation| ObjectMaterial {
        double_sided: false,
        animation,
    };
    let mut zone = ZoneAsset {
        regions: default(),
        short_name: "synthetic".into(),
        primitives: Vec::new(),
        terrain_materials: Vec::new(),
        point_lights: Vec::new(),
        day_light: None,
        sky_light: None,
        own_ambient: [0.0; 3],
        textures: COLORS
            .into_iter()
            .enumerate()
            .map(|(i, color)| ZoneTexture {
                name: format!("frame{i}.png"),
                width: 1,
                height: 1,
                rgba8: color.to_vec(),
                color_key: None,
                compressed: None,
            })
            .collect(),
        models: vec![ZoneModel {
            name: "TEST_ACTORDEF".into(),
            primitives: vec![empty, triangle(MaterialMode::Opaque), flame, masked],
            materials: vec![
                material(None),
                material(None),
                material(Some(TextureAnimation {
                    frames: vec![0, 1, 2, 3],
                    frame_millis: NonZeroU32::new(100).unwrap(),
                    skip_frames: false,
                })),
                material(Some(TextureAnimation {
                    frames: vec![0, 2, 3, 1],
                    frame_millis: NonZeroU32::new(200).unwrap(),
                    skip_frames: false,
                })),
            ],
            collision: Vec::new(),
            no_hit_collision: Vec::new(),
            vertex_count: Some(3),
            radius: None,
        }],
        objects: Vec::new(),
        prepared_textures: eq_client_assets::prepared::Textures::default(),
        objects_unplaced: 0,
        object_skins_skipped: 0,
        object_lights_skipped: 0,
        pictureless: Vec::new(),
        layout: eq_client_assets::ZoneLayout::default(),
        surface_light: eq_client_assets::SurfaceLight::default(),
        collision: Vec::new(),
    };
    for (index, x) in [0.0, 20.0, 600.0, 640.0].into_iter().enumerate() {
        zone.objects.push(ZoneObject {
            model: 0,
            translation: [x, 0.0, 0.0],
            rotation: Quat::IDENTITY.to_array(),
            scale: [if index == 3 { -1.0 } else { 1.0 }, 1.0, 1.0],
            light: (index == 1).then(|| vec![[80, 90, 100, 255]; 3]),
        });
    }
    zone
}

fn spawn(app: &mut App, zone: ZoneAsset) {
    let mut images = app
        .world_mut()
        .remove_resource::<Assets<Image>>()
        .unwrap_or_default();
    let mut meshes = app
        .world_mut()
        .remove_resource::<Assets<Mesh>>()
        .unwrap_or_default();
    let mut materials = app
        .world_mut()
        .remove_resource::<Assets<StandardMaterial>>()
        .unwrap_or_default();
    let mut queue = CommandQueue::default();
    StaticScene::build(zone, false, &mut images, &mut meshes, &mut materials)
        .spawn(&mut Commands::new(&mut queue, app.world()));
    queue.apply(app.world_mut());
    app.insert_resource(images)
        .insert_resource(meshes)
        .insert_resource(materials);
}

fn fixture() -> App {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .add_systems(Update, gpu_assets::animate_objects);
    spawn(&mut app, zone());
    app
}

fn tick(app: &mut App, millis: u64) {
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(millis));
    app.update();
}

fn frame(app: &App, handle: &Handle<StandardMaterial>) -> Vec<u8> {
    let material = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(handle)
        .unwrap();
    let image = app
        .world()
        .resource::<Assets<Image>>()
        .get(material.base_color_texture.as_ref().unwrap())
        .unwrap();
    image.data.as_ref().unwrap()[..4].to_vec()
}

fn controllers(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query::<&gpu_assets::ObjectAnimation>()
        .iter(world)
        .count()
}

#[test]
fn shared_object_timers_keep_authored_intervals_reflected_frames_and_material_state() {
    let mut app = fixture();
    let model = &app.world().resource::<doors::Models>().0["TEST"];
    let still = model.primitives[0].1.clone();
    let flame = model.primitives[1].1.clone();
    let masked = model.primitives[2].1.clone();
    // Doors take the same material handles from this zone model registry.
    let door = app.world_mut().spawn(MeshMaterial3d(flame.clone())).id();
    let mut draws = app.world_mut().query::<&MeshMaterial3d<StandardMaterial>>();
    let handles: Vec<_> = draws.iter(app.world()).map(|draw| draw.0.clone()).collect();
    let material_assets = app.world().resource::<Assets<StandardMaterial>>();
    let reflected = handles
        .iter()
        .find(|handle| {
            let material = material_assets.get(*handle).unwrap();
            material.alpha_mode == AlphaMode::Add && material.cull_mode == Some(Face::Front)
        })
        .unwrap()
        .clone();
    let original = material_assets.get(&flame).unwrap().clone();
    let reflected_original = material_assets.get(&reflected).unwrap().clone();
    let still_original = material_assets
        .get(&still)
        .unwrap()
        .base_color_texture
        .clone();
    let mesh_count = app.world().resource::<Assets<Mesh>>().len();
    assert_eq!(controllers(&mut app), 2);
    assert_eq!(handles.iter().filter(|handle| **handle == flame).count(), 4);
    assert_eq!(
        handles
            .iter()
            .filter(|handle| **handle == reflected)
            .count(),
        1
    );
    assert_eq!(
        handles.iter().filter(|handle| **handle == masked).count(),
        2
    );
    for (millis, flame_frame, masked_frame) in
        [(100, 0, 0), (1, 1, 0), (100, 1, 2), (1, 2, 2), (900, 3, 3)]
    {
        tick(&mut app, millis);
        assert_eq!(frame(&app, &flame), COLORS[flame_frame]);
        assert_eq!(frame(&app, &reflected), COLORS[flame_frame]);
        assert_eq!(frame(&app, &masked), COLORS[masked_frame]);
        assert_eq!(
            &app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(door)
                .unwrap()
                .0,
            &flame
        );
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), mesh_count);
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        for (handle, before) in [(&flame, &original), (&reflected, &reflected_original)] {
            let material = materials.get(handle).unwrap();
            assert_eq!(material.alpha_mode, before.alpha_mode);
            assert_eq!(material.cull_mode, before.cull_mode);
            assert_eq!(material.base_color, before.base_color);
            assert_eq!(material.unlit, before.unlit);
            assert_eq!(material.double_sided, before.double_sided);
        }
        assert_eq!(
            materials.get(&still).unwrap().base_color_texture,
            still_original
        );
    }
}

#[test]
fn the_production_zone_leave_drops_controllers_and_reentry_starts_at_frame_zero() {
    let mut app = fixture();
    let previous_scene = scene_id(&mut app);
    let previous = app.world().resource::<doors::Models>().0["TEST"].primitives[1]
        .1
        .clone();
    tick(&mut app, 101);
    assert_eq!(frame(&app, &previous), COLORS[1]);
    app.world_mut()
        .run_system_once(|mut commands: Commands, mut scene: crate::zone::Scene| {
            scene.leave(
                &mut commands,
                &mut eq_client_assets::regions::ZoneRegions::default(),
            );
        })
        .unwrap();
    assert_eq!(controllers(&mut app), 0);
    assert!(app.world().resource::<doors::Models>().0.is_empty());
    tick(&mut app, 1000);
    assert_eq!(frame(&app, &previous), COLORS[1]);
    spawn(&mut app, zone());
    assert_eq!(controllers(&mut app), 2);
    assert!(!gpu_assets::ZoneTextures::replace(
        app.world_mut(),
        previous_scene,
        zone().into()
    ));
    let next = &app.world().resource::<doors::Models>().0["TEST"].primitives[1].1;
    assert_ne!(next, &previous);
    assert_eq!(frame(&app, next), COLORS[0]);
}

#[test]
fn still_actor_callers_keep_their_texture_and_do_not_install_object_timers() {
    let source = zone();
    let model = source.models.into_iter().next().unwrap();
    let mut app = App::new();
    let mut images = Assets::default();
    let textures = create_texture_images(source.textures, "synthetic", &mut images);
    let mut materials = Assets::default();
    let draws = create_render_primitives(
        model.primitives,
        &model.materials,
        &textures,
        &mut Assets::default(),
        &mut materials,
        false,
        character::ON_A_SPAWN,
    );
    app.insert_resource(images).insert_resource(materials);
    assert_eq!(controllers(&mut app), 0);
    assert_eq!(frame(&app, &draws[1].1), COLORS[0]);
}

// Preserve the source clock and material handles across a texture-only swap.
fn textured_zone(split: bool) -> ZoneAsset {
    let mut zone = zone();
    let mut ground = triangle(MaterialMode::Opaque);
    ground.texture = Some(0);
    zone.primitives.push(ground);
    zone.terrain_materials
        .push(eq_client_assets::TerrainMaterial {
            double_sided: true,
            animation: Some(TextureAnimation {
                frames: vec![0, 1, 0],
                frame_millis: NonZeroU32::new(100).unwrap(),
                skip_frames: false,
            }),
            blend: None,
            glows: false,
        });
    if split {
        let mut separate = zone.textures.clone();
        for texture in &mut separate {
            texture.rgba8[0] += 1;
        }
        // The same named, keyed member is whole on the terrain.
        let key = [90, 60, 30];
        zone.textures[1].color_key = Some(key);
        separate[1].color_key = Some([91, 60, 30]);
        zone.textures.extend(separate);
        let model = &mut zone.models[0];
        for part in &mut model.primitives {
            if let Some(i) = &mut part.texture {
                *i += 4;
            }
        }
        for material in &mut model.materials {
            if let Some(animation) = &mut material.animation {
                for i in &mut animation.frames {
                    *i += 4;
                }
            }
        }
    }
    zone
}

fn scene_id(app: &mut App) -> Entity {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<gpu_assets::ZoneTextures>>()
        .single(world)
        .unwrap()
}

fn ground_image(app: &mut App) -> Vec<u8> {
    let world = app.world_mut();
    let material = world
        .query_filtered::<&MeshMaterial3d<StandardMaterial>, With<gpu_assets::TerrainAnimation>>()
        .single(world)
        .unwrap()
        .0
        .clone();
    frame(app, &material)
}

#[test]
fn a_texture_change_keeps_the_current_frame_deadline_and_mirrored_door_material() {
    let mut app = App::new();
    app.init_resource::<Time>().add_systems(
        Update,
        (gpu_assets::animate_terrain, gpu_assets::animate_objects).chain(),
    );
    spawn(&mut app, textured_zone(false));
    let scene = scene_id(&mut app);
    let door = app.world().resource::<doors::Models>().0["TEST"].primitives[1]
        .1
        .clone();
    let mut draws = app.world_mut().query::<&MeshMaterial3d<StandardMaterial>>();
    let materials = app.world().resource::<Assets<StandardMaterial>>();
    let reflected = draws
        .iter(app.world())
        .find(|draw| {
            let mat = materials.get(&draw.0).unwrap();
            mat.alpha_mode == AlphaMode::Add && mat.cull_mode == Some(Face::Front)
        })
        .unwrap()
        .0
        .clone();
    let meshes = app.world().resource::<Assets<Mesh>>().len();
    tick(&mut app, 101);
    assert_eq!(ground_image(&mut app), COLORS[1]);
    assert_eq!(frame(&app, &door), COLORS[1]);
    let mut bad = textured_zone(true);
    bad.models[0].name.clear();
    assert!(!gpu_assets::ZoneTextures::replace(
        app.world_mut(),
        scene,
        bad.into()
    ));
    assert_eq!(ground_image(&mut app), COLORS[1]);
    assert_eq!(frame(&app, &door), COLORS[1]);
    assert!(gpu_assets::ZoneTextures::replace(
        app.world_mut(),
        scene,
        textured_zone(true).into()
    ));
    assert_eq!(ground_image(&mut app), COLORS[1]);
    for handle in [&door, &reflected] {
        assert_eq!(frame(&app, handle), [91, 60, 30, 0]);
    }
    tick(&mut app, 100);
    assert_eq!(frame(&app, &door), [91, 60, 30, 0]);
    tick(&mut app, 1);
    assert_eq!(ground_image(&mut app), COLORS[0]);
    for handle in [&door, &reflected] {
        assert_eq!(frame(&app, handle), [41, 80, 120, 255]);
    }
    assert!(gpu_assets::ZoneTextures::replace(
        app.world_mut(),
        scene,
        textured_zone(false).into()
    ));
    assert_eq!(frame(&app, &door), COLORS[2]);
    tick(&mut app, 101);
    assert_eq!(frame(&app, &reflected), COLORS[3]);
    assert_eq!(app.world().resource::<Assets<Mesh>>().len(), meshes);
    assert_eq!(controllers(&mut app), 2);
    assert_eq!(
        app.world().resource::<doors::Models>().0["TEST"].primitives[1].1,
        door
    );
}

fn reload_fixture() -> App {
    reload_scene(textured_zone(false))
}

fn reload_scene(zone: ZoneAsset) -> App {
    let mut app = App::new();
    app.init_resource::<ViewerSettings>()
        .init_resource::<crate::options_windows::pack_options::Browser>()
        .init_resource::<outfit::Wardrobe>()
        .init_resource::<item_models::ItemLibrary>()
        .insert_resource(online::OnlineState::new(false))
        .insert_resource(SceneInfo {
            zone_name: zone.short_name.clone(),
        })
        .add_systems(
            Update,
            crate::options_windows::pack_refresh::poll
                .run_if(resource_exists::<crate::options_windows::pack_refresh::Pending>),
        );
    let settings = &mut app.world_mut().resource_mut::<ViewerSettings>().0;
    settings.eq_directory = Some("fixture".into());
    settings.graphics_packs = vec!["initial".into()];
    spawn(&mut app, zone);
    app
}

fn active(app: &App) -> &[String] {
    &app.world().resource::<ViewerSettings>().0.graphics_packs
}

#[test]
fn applying_graphics_keeps_the_last_good_scene_until_a_matching_result() {
    use crate::options_windows::pack_refresh::stage;
    let mut app = reload_fixture();
    let original = ground_image(&mut app);
    let fresh = |red| {
        let mut zone = textured_zone(false);
        zone.textures[0].rgba8[0] = red;
        Ok(zone)
    };
    // A second request supersedes a ready but unpolled result.
    stage(app.world_mut(), &["first"], fresh(11));
    stage(app.world_mut(), &["second"], Err("unreadable".into()));
    app.update();
    assert_eq!(active(&app), ["initial"]);
    assert_eq!(ground_image(&mut app), original);

    let scene = scene_id(&mut app);
    for (ids, red) in [
        (&["low", "high"][..], 12),
        (&["high", "low"][..], 13),
        (&["high", "low"][..], 14),
        (&[][..], 15),
    ] {
        stage(app.world_mut(), ids, fresh(red));
        app.update();
        assert_eq!(active(&app), ids);
        assert_eq!(scene_id(&mut app), scene);
        assert_eq!(ground_image(&mut app)[0], red);
        assert!(
            !app.world()
                .contains_resource::<crate::options_windows::pack_refresh::Pending>()
        );
    }
}

#[test]
fn a_new_admission_directory_or_scene_cannot_receive_a_previous_refresh() {
    use crate::online::testing;
    use crate::options_windows::pack_refresh::stage;
    let mut app = reload_fixture();
    let before = ground_image(&mut app);
    stage(app.world_mut(), &["other"], Ok(textured_zone(true)));
    testing::admit(
        &mut app.world_mut().resource_mut::<online::OnlineState>(),
        5,
        testing::player(7),
    );
    app.update();
    assert_eq!(active(&app), ["initial"]);
    stage(app.world_mut(), &["other"], Ok(textured_zone(true)));
    app.world_mut()
        .resource_mut::<ViewerSettings>()
        .0
        .eq_directory = Some("other".into());
    app.update();
    assert_eq!(active(&app), ["initial"]);
    stage(app.world_mut(), &["other"], Ok(textured_zone(true)));
    let prior = scene_id(&mut app);
    let bindings = app
        .world_mut()
        .entity_mut(prior)
        .take::<gpu_assets::ZoneTextures>()
        .unwrap();
    app.world_mut().spawn((SceneEntity, bindings));
    app.update();
    assert_eq!(active(&app), ["initial"]);
    assert_eq!(ground_image(&mut app), before);
}

fn door_zone(red: u8) -> ZoneAsset {
    let mut zone = textured_zone(false);
    zone.short_name = "qeytoqrg".into();
    zone.models[0].primitives[1].texture = Some(0);
    zone.textures[0].rgba8[0] = red;
    zone
}

fn lit_door() -> (App, Entity, Entity) {
    use crate::online::testing;
    let mut app = reload_scene(door_zone(30));
    let mut state = online::OnlineState::new(true);
    testing::admit(&mut state, 5, testing::player(7));
    let mut bytes = [0u8; 80];
    bytes[..4].copy_from_slice(b"TEST");
    bytes[52] = 100;
    let update = eq_client_core::doors::decode(0x4c24, &bytes)
        .unwrap()
        .unwrap();
    testing::doors(&mut state, &update, std::time::Instant::now());
    let mut options = options::OptionsState::default();
    options
        .options
        .qol
        .set(eq_client_core::qol::Fix::RichLighting, true);
    app.insert_resource(state)
        .insert_resource(options)
        .init_resource::<Time>()
        .init_resource::<doors::Hinges>()
        .init_resource::<doors::LiftReach>()
        .init_resource::<entities::NearbyEntities>()
        .init_resource::<Assets<rich_light::RichMaterial>>()
        .init_resource::<rich_light::RichState>()
        .init_resource::<rich_light::Tuning>()
        .add_systems(
            Update,
            (
                doors::reconcile,
                rich_light::gather,
                rich_light::swap,
                rich_light::follow_frames,
            )
                .chain()
                .after(crate::options_windows::pack_refresh::poll),
        );
    app.update();
    let world = app.world_mut();
    let (root, children) = world
        .query_filtered::<(Entity, &Children), With<doors::DoorEntity>>()
        .single(world)
        .unwrap();
    let leaf = children[0];
    (app, root, leaf)
}

#[test]
fn applying_and_clearing_graphics_refresh_the_drawn_lit_door_in_place() {
    let (mut app, root, leaf) = lit_door();
    let model = app.world().resource::<doors::Models>().0["TEST"].primitives[0].clone();
    let check = |app: &App, red| {
        let world = app.world();
        assert_eq!(world.get::<ChildOf>(leaf).unwrap().parent(), root);
        assert_eq!(world.get::<Mesh3d>(leaf).unwrap().0, model.0);
        assert_eq!(world.get::<rich_light::Parked>(leaf).unwrap().0, model.1);
        assert_eq!(frame(app, &model.1)[0], red);
        let draw = world
            .get::<MeshMaterial3d<rich_light::RichMaterial>>(leaf)
            .unwrap();
        let rich = world
            .resource::<Assets<rich_light::RichMaterial>>()
            .get(&draw.0)
            .unwrap();
        let image = rich.base.base_color_texture.as_ref().unwrap();
        assert_eq!(
            world
                .resource::<Assets<Image>>()
                .get(image)
                .unwrap()
                .data
                .as_ref()
                .unwrap()[0],
            red,
            "the door child still displays the old image"
        );
    };
    check(&app, 30);
    for (order, red) in [(&["pack"][..], 81), (&[][..], 30)] {
        crate::options_windows::pack_refresh::stage(app.world_mut(), order, Ok(door_zone(red)));
        app.update();
        assert_eq!(active(&app), order);
        check(&app, red);
    }
}
