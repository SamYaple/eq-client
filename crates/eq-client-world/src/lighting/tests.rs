use super::*;
use crate::daylight::StagedZone;
use eq_client_core::{
    WorldEvent,
    clock::{Fog, ZoneSky},
};
use eq_client_state::online::testing as session;
use eq_network_game::appearance::AppearanceChange;

#[test]
fn a_surface_merged_with_others_writes_only_its_own_colours() {
    let mut mesh = Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; 5]);
    write_colours(&mut mesh, 2, vec![[0.5; 4]; 2]);
    write_colours(&mut mesh, 0, vec![[0.25; 4]; 2]);
    let Some(bevy::mesh::VertexAttributeValues::Float32x4(colours)) =
        mesh.attribute(Mesh::ATTRIBUTE_COLOR)
    else {
        panic!("no vertex colours");
    };
    assert_eq!(
        colours,
        &[[0.25; 4], [0.25; 4], [0.5; 4], [0.5; 4], [1.0; 4]]
    );
    // So does a mesh of its own.
    write_colours(&mut mesh, 0, vec![[0.75; 4]; 5]);
    assert_eq!(mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap().len(), 5);
}

fn colours_of(app: &App, mesh: &Handle<Mesh>) -> Vec<[f32; 4]> {
    match app
        .world()
        .resource::<Assets<Mesh>>()
        .get(mesh)
        .unwrap()
        .attribute(Mesh::ATTRIBUTE_COLOR)
    {
        Some(bevy::mesh::VertexAttributeValues::Float32x4(colours)) => colours.clone(),
        other => panic!("no vertex colours: {other:?}"),
    }
}

#[test]
#[allow(clippy::too_many_lines)] // Drive the real scene through the ordered light transitions.
fn the_scene_colours_vertices_by_baked_and_carried_light() {
    let mut online = OnlineState::new(true);
    let mut own = session::player(7);
    own.appearance.light = 1;
    session::admit(&mut online, 5, own);
    session::news(
        &mut online,
        [WorldEvent::Sky(ZoneSky {
            sky: 0,
            time_type: 4,
            fog: [Fog {
                color: [0; 3],
                near: 0.0,
                far: 0.0,
            }; 4],
        })],
    );
    let placed = PlacedLight {
        position: [0.0, 10.0, 0.0],
        radius: 20.0,
        rgb: [0.9, 0.3, 0.2],
        level: 1.0,
    };
    let mut scene = SceneLights::new(online.world().zone().to_owned(), vec![placed], None);
    let mut meshes = Assets::<Mesh>::default();
    let positions = vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [0.0, 0.0, 100.0]];
    let mesh = meshes.add(Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    ));
    // A palace vertex: light of its own, no ambient weight.
    let baked = [100, 50, 0, 0];
    scene.meshes.push(LitMesh {
        effect: Effect::Classic,
        faces: vec![0, 1, 2],
        offset: 0,
        mesh: mesh.clone(),
        light: vec![baked; 3],
        placed_at: Some((positions.clone(), vec![[0.0, 1.0, 0.0]; 3])),
        additive: false,
    });

    let mut app = App::new();
    app.insert_resource(online)
        .insert_resource(scene)
        .insert_resource(meshes)
        .insert_resource(ViewerSettings(eq_client_state::ViewerConfig::default()))
        .init_resource::<OptionsState>()
        .init_resource::<NearbyEntities>()
        .init_resource::<Time>()
        .add_systems(Update, update);
    app.world_mut().spawn((
        Player,
        Transform::from_xyz(0.0, 0.0, 0.0),
        PlayerBody {
            feet_offset: 0.0,
            height: 6.0,
            size: 6.0,
        },
    ));
    app.world_mut().spawn(OrbitCamera {
        focus: Vec3::ZERO,
        radius: 120.0,
        yaw: 0.0,
        pitch: -0.5,
        pulled: None,
        view: default(),
        look: 0.0,
    });

    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::RichLighting, false);
    let inputs = interior_inputs(4, None, Vision::Ordinary, None, (0.1, [0.0; 3]));
    let base = Effect::Classic.base_light(baked, inputs, None);
    let expect = |lights: &[PassLight], index: usize| {
        let mut light = base;
        for pass in lights {
            let add = zone_light::point_light(pass, positions[index], [0.0, 1.0, 0.0]);
            light = std::array::from_fn(|channel| light[channel] + add[channel]);
        }
        zone_light::vertex_colour(light)
    };
    let torch = carried(1).unwrap().pass(Vec3::new(0.0, 6.0 * 0.65, 0.0));

    app.update();
    // The torch lights the ground; the zone's own lamp doesn't.
    let lit = colours_of(&app, &mesh);
    for (index, colour) in lit.iter().enumerate() {
        assert_eq!(*colour, expect(&[torch], index));
    }

    // In water its flame is out, and burns again on the shore.
    let water = eq_client_core::movement::CollisionWorld::new([[[0.0; 3]; 3]])
        .unwrap()
        .with_liquids(Deep);
    app.insert_resource(Collision(Some(water)));
    app.update();
    assert_eq!(colours_of(&app, &mesh)[0], expect(&[], 0));
    app.insert_resource(Collision(None));
    // Its mesh has to wait for its turn.
    for _ in 0..TURNS {
        app.update();
    }
    assert_eq!(colours_of(&app, &mesh)[0], expect(&[torch], 0));

    // Putting the torch away rewrites the colours with the base alone.
    session::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Appearance {
            spawn_id: 7,
            change: AppearanceChange::Light(255),
        }],
    );
    for _ in 0..TURNS {
        app.update();
    }
    assert_eq!(colours_of(&app, &mesh)[0], expect(&[], 0));

    // Seeing the world clearly draws the plain textures.
    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::ClearView, true);
    app.update();
    assert_eq!(colours_of(&app, &mesh), vec![[1.0; 4]; 3]);

    app.world_mut()
        .resource_mut::<OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::ClearView, false);
    app.update();
    assert_eq!(colours_of(&app, &mesh)[0], expect(&[], 0));
    // A zone with a sky is drawn as before.
    session::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Sky(ZoneSky {
            sky: 1,
            time_type: 2,
            fog: [Fog {
                color: [0; 3],
                near: 0.0,
                far: 0.0,
            }; 4],
        })],
    );
    app.update();
    assert_eq!(colours_of(&app, &mesh), vec![[1.0; 4]; 3]);
}

#[test]
fn zone_surfaces_stay_unlit_and_fogged() {
    // The colours reach the frame through an unlit material that the
    // zone's distance fog still covers.
    let mut materials = Assets::<StandardMaterial>::default();
    let handle = crate::gpu_assets::create_material(
        eq_client_assets::MaterialMode::Opaque,
        None,
        &mut materials,
        true,
    );
    let material = materials.get(&handle).unwrap();
    assert!(material.unlit);
    assert!(material.fog_enabled);
    assert_eq!(material.base_color, Color::WHITE);
}

#[test]
fn the_interior_ambient_follows_the_time_type_raised_to_the_floor() {
    // 0x441295: type 4 is 0.5 grey and the others without a table 0.1.
    assert_eq!(interior_ambient(4, Vision::Ordinary, None), [0.5; 3]);
    for time_type in [0, 3, 6, 255] {
        assert_eq!(
            interior_ambient(time_type, Vision::Ordinary, None),
            [0.1; 3]
        );
    }
    // The floor is per channel: infravision lifts red above 0.1 but
    // leaves type 4's 0.5 alone.
    let infra = interior_ambient(0, Vision::Infra, None);
    assert_eq!(infra, [65.0 / 255.0, 50.0 / 255.0, 50.0 / 255.0]);
    assert_eq!(interior_ambient(4, Vision::Ultra, None), [0.5; 3]);
}

/// Made-up tables: hour h is h/24 of red ambient, with a fixed green and
/// blue, and a sun of 0.4 + h/40.
fn made_up_day() -> DayLight {
    let hour = |hour| f32::from(u8::try_from(hour).unwrap());
    DayLight {
        ambient: std::array::from_fn(|row| [hour(row) / 24.0, 0.2, 0.05]),
        sun: std::array::from_fn(|row| 0.4 + hour(row) / 40.0),
    }
}

#[test]
fn the_sun_shines_by_the_time_type_and_turns_with_the_hour() {
    let day = made_up_day();
    // Palaces and dungeons have none, whatever the hour.
    for time_type in [0, 3, 4, 6, 255] {
        assert_eq!(
            sunlight(time_type, None, Some(day.at(lit_minute(None)))),
            None
        );
    }
    for time_type in [1, 2, 5] {
        // Overhead at noon, and at noon while the time isn't given.
        let noon = sunlight(time_type, Some(12 * 60), Some(day.at(12 * 60))).unwrap();
        assert_eq!(
            Some(noon),
            sunlight(time_type, None, Some(day.at(lit_minute(None))))
        );
        assert!(noon.toward[1] > 0.999);
        assert!(noon.rgb.iter().all(|channel| (channel - 0.7).abs() < 1e-6));
        // Halfway down by mid-afternoon; the moon is overhead at midnight.
        let late = sunlight(time_type, Some(15 * 60), Some(day.at(15 * 60))).unwrap();
        assert!((late.toward[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
        // In the west by afternoon and the east by morning: X is west.
        let across = |minute| {
            let sun = sunlight(time_type, Some(minute), Some(day.at(minute))).unwrap();
            eq_client_axes::to_world(Vec3::from_array(sun.toward))
        };
        assert!(across(15 * 60).x > 0.7 && across(9 * 60).x < -0.7);
        assert!(across(15 * 60).y.abs() < 1e-5 && across(9 * 60).y.abs() < 1e-5);
        let midnight = sunlight(time_type, Some(0), Some(day.at(0))).unwrap();
        assert!(midnight.toward[1] > 0.999 && midnight.rgb[0] < noon.rgb[0]);
        assert_eq!(sunlight(time_type, None, None), None);
        // A sky's all but black sun and moon are none.
        let mut black = day.at(12 * 60);
        (black.sun, black.moon) = ([1.0 / 255.0; 3], [1.0 / 255.0; 3]);
        assert_eq!(sunlight(time_type, None, Some(black)), None);
    }
}

#[test]
fn time_types_one_two_and_five_follow_the_installed_day_table() {
    let day = made_up_day();
    for time_type in [1, 2, 5] {
        // Noon, and noon when the time isn't given.
        assert_eq!(
            zone_ambient(time_type, Some(day.at(12 * 60))),
            [0.5, 0.2, 0.05]
        );
        assert_eq!(
            zone_ambient(time_type, Some(day.at(lit_minute(None)))),
            [0.5, 0.2, 0.05]
        );
        // Raised to the floor per channel.
        assert_eq!(
            interior_ambient(time_type, Vision::Ordinary, Some(day.at(0))),
            [0.08, 0.2, 0.08]
        );
        // Half past six, halfway from the 6 AM row to the 7 AM one.
        let half = zone_ambient(time_type, Some(day.at(6 * 60 + 30)));
        assert!((half[0] - 6.5 / 24.0).abs() < 1e-6);
        // 11:30 PM goes halfway toward 12 AM's row.
        let late = zone_ambient(time_type, Some(day.at(23 * 60 + 30)));
        assert!((late[0] - 11.5 / 24.0).abs() < 1e-6);
        // Without the installed table, 0.1 grey.
        assert_eq!(zone_ambient(time_type, None), [0.1; 3]);
    }
}

#[test]
fn an_interior_puts_out_the_sun_and_scales_the_ambient() {
    let lit_as = |time_type, interior| {
        let mut lit = crate::daylight::lighting(
            &ZoneSky {
                sky: 0,
                time_type,
                fog: [Fog {
                    color: [0; 3],
                    near: 0.0,
                    far: 0.0,
                }; 4],
            },
            None,
            &eq_client_core::daylight::PROVISIONAL_DAY_NIGHT,
        );
        adjust(&mut lit, Vision::Ordinary, interior, 0.0);
        lit
    };
    let lit = |interior| lit_as(4, interior);
    let palace = lit(Some([0.5; 3]));
    assert_eq!(palace.sun.0, 0.0);
    assert_eq!(palace.ambient, (75.0, [1.0; 3]));
    assert_eq!(lit(Some([0.1; 3])).ambient, (15.0, [1.0; 3]));
    // At noon in a zone the day lights too: its vertices hold that sun.
    for time_type in [1, 2, 5] {
        assert_eq!(lit_as(time_type, Some([0.9; 3])).sun.0, 0.0);
    }
    assert!(lit(None).sun.0 > 0.0);
}

#[test]
fn low_light_vision_comes_from_the_known_race_and_current_buffs() {
    let mut fields = ["0"; 183];
    fields[0] = "42";
    fields[16] = "7";
    fields[20] = "1";
    fields[70] = "100";
    fields[86] = "66";
    let names = SpellNames::parse(&fields.join("^"));
    let mut online = OnlineState::new(true);
    let mut own = session::player(7);
    own.race = 4;
    session::admit(&mut online, 5, own);
    assert_eq!(observer(online.world(), Some(&names)), Vision::Infra);
    let buff = eq_client_core::Buff {
        spell_id: 42,
        caster_level: 20,
        effect_type: 2,
        bard_modifier: 10,
        duration_ticks: 4,
        counters: 0,
        caster_id: 7,
    };
    session::news(
        &mut online,
        [WorldEvent::BuffSnapshot(vec![None, Some(buff)])],
    );
    assert_eq!(observer(online.world(), Some(&names)), Vision::Ultra);
    session::news(
        &mut online,
        [WorldEvent::Buff(eq_client_core::BuffUpdate {
            applies: eq_client_core::buffs::Applies::Received,
            record_type: 0,
            entity_id: 7,
            spell_id: 42,
            slot: 1,
            buff: None,
        })],
    );
    assert_eq!(observer(online.world(), Some(&names)), Vision::Infra);
}

#[test]
fn a_staged_forest_is_lit_by_vertex_until_a_world_is_up() {
    let settings = ViewerSettings::default();
    let staged = |sky| {
        StagedSky(Some(StagedZone {
            sky: ZoneSky {
                sky,
                time_type: 2,
                fog: [Fog {
                    color: [230, 255, 200],
                    near: 10.0,
                    far: 1600.0,
                }; 4],
            },
            clip: 1600.0,
        }))
    };
    let scene = SceneLights::new("gfaydark".to_owned(), Vec::new(), None);
    let mut online = OnlineState::new(true);
    let lit = |online: &OnlineState, scene, staged: &StagedSky, clearly| {
        interior(scene, (online.world(), Some(staged)), &settings, clearly)
    };
    assert!(lit(&online, Some(&scene), &staged(0), false));
    assert!(!lit(&online, Some(&scene), &staged(0), true));
    assert!(!lit(&online, Some(&scene), &staged(1), false));
    assert!(!lit(&online, Some(&scene), &StagedSky(None), false));
    assert!(!lit(&online, None, &staged(0), false));
    session::news(&mut online, [WorldEvent::Sky(staged(1).0.unwrap().sky)]);
    assert!(!lit(&online, Some(&scene), &staged(0), false));
}

#[test]
fn an_eqg_with_baked_ground_is_lit_by_vertex_under_a_sky_too() {
    let mut online = OnlineState::new(true);
    session::admit(&mut online, 5, session::player(7));
    let sky = |sky| {
        WorldEvent::Sky(ZoneSky {
            sky,
            time_type: 2,
            fog: [Fog {
                color: [0; 3],
                near: 0.0,
                far: 0.0,
            }; 4],
        })
    };
    let mut scene = SceneLights::new(online.world().zone().to_owned(), Vec::new(), None);
    assert!(!by_vertex(Some(&scene), online.world()));
    session::news(&mut online, [sky(1)]);
    assert!(!by_vertex(Some(&scene), online.world()));
    scene.surface_light = SurfaceLight::Eqg;
    assert!(by_vertex(Some(&scene), online.world()));
    session::news(&mut online, [sky(0)]);
    scene.surface_light = SurfaceLight::Classic;
    assert!(by_vertex(Some(&scene), online.world()));

    // Its night is in its light: the frame isn't darkened again.
    let night = ZoneSky {
        sky: 1,
        time_type: 2,
        fog: [Fog {
            color: [0; 3],
            near: 0.0,
            far: 0.0,
        }; 4],
    };
    let look = eq_client_core::daylight::PROVISIONAL_DAY_NIGHT;
    let mut lit = crate::daylight::lighting(&night, Some(0), &look);
    assert!(lit.exposure < 0.0);
    let dark = lit.sky;
    adjust(&mut lit, Vision::Ordinary, Some([0.08, 0.08, 0.3]), 1.0);
    assert_eq!(
        (lit.exposure, lit.temperature, lit.saturation),
        (0.0, 0.0, 1.0)
    );
    assert_eq!(lit.sky, dark);
}

#[test]
fn a_model_takes_the_strongest_lights_where_it_stands_however_far() {
    let lamp = |x: f32, radius| PassLight {
        position: [x, 0.0, 0.0],
        radius,
        rgb: [1.0; 3],
    };
    let bounds = ([-1.0; 3], [1.0; 3]);
    let lights = [
        lamp(1000.0, 100.0),
        lamp(60.0, 100.0),
        lamp(-50.0, 20.0),
        lamp(400.0, 200.0),
        lamp(300.0, 100.0),
    ];
    let model = Effect::Model([0.0; 3]);
    let picked = strongest([0.0; 3], lights.into_iter());
    assert_eq!(picked, [lights[1], lights[2], lights[3]]);
    let none = Carried::default();
    assert_eq!(taken(model, bounds, &lights, &none), picked);
    // One carried nearby takes its slot among the zone's.
    let torch = Carried::new(vec![lamp(5.0, 100.0)], Vec3::ZERO);
    assert_eq!(
        taken(model, bounds, &lights, &torch),
        [torch.all[0], lights[1], lights[2]]
    );
    // One too far to be seen keeps its slot from the next.
    let far = [lamp(60.0, 100.0), lamp(50.0, 20.0), lamp(600.0, 100.0)];
    let faint = lamp(110.0, 3.0);
    assert_eq!(
        taken(model, bounds, &[&far[..], &[faint]].concat(), &none),
        far[..2]
    );
    // Terrain takes the three strongest carried by the player, wherever it is,
    // and none of the zone's.
    let carried = Carried::new(lights.to_vec(), Vec3::X * 400.0);
    for effect in [Effect::Region, Effect::Classic, Effect::Ground] {
        assert_eq!(
            taken(effect, bounds, &[lights[1]], &carried),
            [lights[3], lights[4], lights[1]]
        );
    }
}

/// Ground of nine squares, each in two meshes, and models near and far, two to
/// a mesh.
fn crater(meshes: &mut Assets<Mesh>) -> SceneLights {
    let mut scene = SceneLights::new("crater".to_owned(), Vec::new(), None);
    let mut add = |parts: &[(Effect, Vec3, f32)]| {
        let mesh = meshes.add(
            Mesh::new(
                bevy::mesh::PrimitiveTopology::TriangleList,
                bevy::asset::RenderAssetUsages::default(),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0; 3]; parts.len() * 100]),
        );
        for (part, (effect, at, size)) in parts.iter().enumerate() {
            let place = |index: u8| {
                let across = [index % 10, index / 10].map(|step| f32::from(step) / 9.0 - 0.5);
                (*at + Vec3::new(across[0], 0.0, across[1]) * *size).to_array()
            };
            scene.meshes.push(LitMesh {
                mesh: mesh.clone(),
                offset: part * 100,
                light: vec![[60, 60, 60, 113]; 100],
                placed_at: Some(((0..100).map(place).collect(), vec![[0.0, 1.0, 0.0]; 100])),
                faces: Vec::new(),
                effect: *effect,
                additive: false,
            });
        }
    };
    for square in 0_u8..9 {
        let at = [square % 3, square / 3].map(|step| (f32::from(step) - 1.0) * 256.0);
        for _ in 0..2 {
            add(&[(Effect::Ground, Vec3::new(at[0], 0.0, at[1]), 256.0)]);
        }
    }
    for far in [60.0, 300.0, 600.0, 900.0] {
        add(&[0.0, 20.0].map(|beside| {
            let at = Vec3::new(far, 0.0, beside);
            (Effect::Model(at.to_array()), at, 10.0)
        }));
    }
    scene
}

#[test]
fn a_carried_light_writes_only_what_shows_it_move() {
    let mut meshes = Assets::<Mesh>::default();
    let mut scene = crater(&mut meshes);
    let night = Colouring::Lit(
        BaseInputs::new([0.08, 0.08, 0.3], [0.08; 3], [0.0; 3], None),
        false,
        true,
    );
    let tuning = crate::rich_light::Tuning::default();
    let lamp = |step: u8| {
        let light = PassLight {
            position: [f32::from(step) * 0.7 - 40.0, 4.0, 5.0],
            radius: 200.0,
            rgb: [0.4, 0.996, 0.996],
        };
        Carried::new(vec![light], Vec3::ZERO)
    };
    scene.colour(&mut meshes, night, lamp(0), &tuning, 0.0);
    assert_eq!(scene.written.len(), scene.meshes.len());
    scene.written.clear();
    for step in 1..=100 {
        scene.colour(&mut meshes, night, lamp(step), &tuning, 0.0);
        // At most half of the ground and the nearest models, never them all.
        assert!(scene.written.len() <= 11, "{}", scene.written.len());
        // Two parts of a mesh go in the same frame.
        let near = scene.meshes[18].mesh.id();
        let parts = scene.written.iter().filter(|part| part.0 == near).count();
        assert!(parts % 2 == 0, "{parts} at {step}");
        for (mesh, _, _) in scene.written.drain(..) {
            let far = scene.meshes.iter().rposition(|lit| lit.mesh.id() == mesh);
            assert!(far.is_some_and(|index| index < 22), "{far:?} at {step}");
        }
    }
    // Once it stands still, those that waited are written and then nothing.
    scene.colour(&mut meshes, night, lamp(100), &tuning, 0.0);
    assert!(!scene.waiting);
    scene.written.clear();
    scene.colour(&mut meshes, night, lamp(100), &tuning, 0.0);
    assert_eq!(scene.written, []);

    let mut fresh_meshes = Assets::<Mesh>::default();
    let mut fresh = crater(&mut fresh_meshes);
    fresh.colour(&mut fresh_meshes, night, lamp(100), &tuning, 0.0);
    for (kept, new) in scene.meshes.iter().zip(&fresh.meshes) {
        let colours = |meshes: &Assets<Mesh>, lit: &LitMesh| {
            let mesh = meshes.get(&lit.mesh).unwrap();
            let Some(bevy::mesh::VertexAttributeValues::Float32x4(all)) =
                mesh.attribute(Mesh::ATTRIBUTE_COLOR)
            else {
                panic!("no colours");
            };
            all[lit.offset..lit.offset + 100].to_vec()
        };
        for (kept, new) in colours(&meshes, kept)
            .iter()
            .zip(colours(&fresh_meshes, new))
        {
            for (kept, new) in kept.iter().zip(new) {
                assert!((kept - new).abs() <= UNSEEN + 1e-4, "{kept} for {new}");
            }
        }
    }
}

/// A floor of one square at a height, with this alpha.
fn floor_at(height: f32, alpha: u8) -> LitMesh {
    let corner = |x: f32, z: f32| [x * 100.0, height, z * 100.0];
    LitMesh {
        mesh: Handle::default(),
        offset: 0,
        light: vec![[0, 0, 0, alpha]; 4],
        faces: vec![0, 1, 2, 0, 2, 3],
        placed_at: Some((
            vec![
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ],
            vec![[0.0, 1.0, 0.0]; 4],
        )),
        effect: Effect::Classic,
        additive: false,
    }
}

/// Lays a floor with this alpha under everyone in a scene.
pub(crate) fn lay_floor(scene: &mut SceneLights, alpha: u8) {
    scene.meshes.push(floor_at(0.0, alpha));
}

#[test]
fn the_ground_by_the_player_dims_the_floor() {
    let mut scene = SceneLights::new("hall".to_owned(), Vec::new(), None);
    let at = Vec3::new(3.0, 5.0, -7.0);
    // Nothing around: as in full light.
    assert_eq!(scene.brightness_at(at), 1.0);
    scene.meshes.push(floor_at(0.0, 128));
    assert_eq!(scene.brightness_at(at), 0.5);
    // Never less than a tenth.
    scene.meshes[0] = floor_at(0.0, 0);
    assert_eq!(scene.brightness_at(at), 0.1);
    // What is overhead comes first, the nearest of it, and an object's
    // meshes have no say.
    scene.meshes.push(floor_at(90.0, 192));
    scene.meshes.push(floor_at(40.0, 64));
    scene.meshes.push(LitMesh {
        faces: Vec::new(),
        ..floor_at(20.0, 255)
    });
    assert_eq!(scene.brightness_at(at), 0.25);
    // Measured by the meshes' boxes too, once they are known.
    scene.prepare();
    assert_eq!(scene.brightness_at(at), 0.25);
    assert_eq!(scene.brightness_at(at + Vec3::X * 500.0), 1.0);
    assert_eq!(scene.brightness_at(at + Vec3::X * 105.0), 1.0);

    // A second passes before it is measured again, and a small change waits.
    let now = Instant::now();
    let later = |millis| now + std::time::Duration::from_millis(millis);
    assert_eq!(scene.brightness(at, now), 0.25);
    scene.meshes[2] = floor_at(40.0, 192);
    assert_eq!(scene.brightness(at, later(900)), 0.25);
    assert_eq!(scene.brightness(at, later(1100)), 0.75);
    scene.meshes[2] = floor_at(40.0, 204);
    assert_eq!(scene.brightness(at, later(2200)), 0.75);

    let inputs = |brightness| {
        interior_inputs(0, None, Vision::Ultra, None, (brightness, [0.2; 3])).special[2]
    };
    assert!((inputs(1.0) - 0.2).abs() < 1e-6);
    assert!((inputs(0.1) - (120.0 / 255.0 * 0.9 + 0.2)).abs() < 1e-6);
}

#[test]
fn a_zone_s_installed_sky_lights_it_before_the_program_s_table() {
    let mut scene = SceneLights::new("hills".to_owned(), Vec::new(), Some(&made_up_day()));
    let light = |scene: &SceneLights| {
        let now = scene.daytime(None);
        interior_inputs(2, None, Vision::Ordinary, now, (1.0, [0.0; 3]))
    };
    let table = light(&scene);
    assert!(table.sun.is_some() && scene.daytime(None).unwrap().fog.is_none());
    // Nearly every installed sky has a sun of one part in 255.
    let sky = [[1; 3], [1; 3], [200; 3], [229; 3]];
    scene.sky = Some(eq_client_assets::lighting::SkyLight::steady(sky));
    let shown = light(&scene);
    assert_eq!((shown.ambient, shown.sun), ([229.0 / 255.0; 3], None));
}

/// Water everywhere.
struct Deep;
impl eq_client_core::movement::Liquids for Deep {
    fn liquid_at(&self, _: Vec3) -> Option<eq_client_core::movement::Liquid> {
        Some(eq_client_core::movement::Liquid::Water)
    }
    fn passes_through(&self, _: Vec3, _: Vec3, _: eq_client_core::movement::Liquid) -> bool {
        true
    }
    fn within(&self, _: Vec3, _: Vec3) -> Option<Box<dyn eq_client_core::movement::Liquids>> {
        Some(Box::new(Self))
    }
}

/// Every colour the scene's meshes show.
fn shown(scene: &SceneLights, meshes: &Assets<Mesh>) -> Vec<[f32; 4]> {
    let drawn: HashMap<_, _> = scene
        .meshes
        .iter()
        .map(|lit| (lit.mesh.id(), &lit.mesh))
        .collect();
    let mut drawn: Vec<_> = drawn.into_iter().collect();
    drawn.sort_by_key(|(id, _)| *id);
    drawn
        .into_iter()
        .flat_map(
            |(_, mesh)| match meshes.get(mesh).unwrap().attribute(Mesh::ATTRIBUTE_COLOR) {
                Some(bevy::mesh::VertexAttributeValues::Float32x4(all)) => all.clone(),
                _ => panic!("no colours"),
            },
        )
        .collect()
}

/// The light of an open zone as the sun stands this many degrees from
/// overhead.
fn sunlit(degrees: f32) -> Colouring {
    let (away, up) = degrees.to_radians().sin_cos();
    let sun = Sunlight {
        rgb: [0.8; 3],
        toward: [away, up, 0.0],
    };
    Colouring::Lit(
        BaseInputs::new([0.4; 3], [0.08; 3], [0.0; 3], Some(sun)),
        false,
        true,
    )
}

#[test]
fn a_turning_sun_writes_a_few_meshes_a_frame() {
    let tuning = crate::rich_light::Tuning::default();
    let at_once = |light: Colouring| {
        let mut meshes = Assets::<Mesh>::default();
        let mut scene = crater(&mut meshes);
        scene.colour(&mut meshes, light, Carried::default(), &tuning, 0.0);
        shown(&scene, &meshes)
    };
    let mut meshes = Assets::<Mesh>::default();
    let mut scene = crater(&mut meshes);
    // The first light reaches every mesh at once.
    scene.colour(&mut meshes, sunlit(40.0), Carried::default(), &tuning, 0.0);
    assert_eq!(scene.written.len(), scene.meshes.len());
    assert!(std::mem::take(&mut scene.fresh));
    scene.written.clear();

    // A minute later the sun has turned a quarter of a degree.
    let mut frames = |scene: &mut SceneLights, light, count| {
        let mut writes = Vec::new();
        for _ in 0..count {
            scene.colour(&mut meshes, light, Carried::default(), &tuning, 0.05);
            // One mesh, with both its parts where it has two.
            let written: std::collections::HashSet<_> =
                scene.written.iter().map(|part| part.0).collect();
            assert!(written.len() <= 1, "{written:?}");
            let parts = scene
                .meshes
                .iter()
                .filter(|lit| written.contains(&lit.mesh.id()));
            assert_eq!(scene.written.len(), parts.count());
            writes.extend(written);
            scene.written.clear();
        }
        (writes, shown(scene, &meshes))
    };
    // Halfway, the next minute comes: it goes on with the meshes still to do.
    let (first, colours) = frames(&mut scene, sunlit(40.25), 20);
    assert_ne!(colours, at_once(sunlit(40.25)));
    assert!(!scene.spread_out);
    let (rest, colours) = frames(&mut scene, sunlit(40.5), 45);
    assert_eq!(colours, at_once(sunlit(40.5)));
    assert!(std::mem::take(&mut scene.spread_out) && !scene.fresh);
    assert!(
        rest[..22 - first.len()]
            .iter()
            .all(|id| !first.contains(id))
    );
    // It writes nothing while the light stays as it is.
    assert_eq!(frames(&mut scene, sunlit(40.5), 45).0.len(), 0);
    assert!(!scene.spread_out);

    // One long frame does all that has come due.
    scene.colour(&mut meshes, sunlit(40.75), Carried::default(), &tuning, 5.0);
    assert_eq!(shown(&scene, &meshes), at_once(sunlit(40.75)));
    // A change that would show from one mesh to the next is never spread.
    scene.colour(&mut meshes, sunlit(60.0), Carried::default(), &tuning, 0.0);
    assert_eq!(shown(&scene, &meshes), at_once(sunlit(60.0)));
    assert!(scene.fresh);
}

#[test]
fn a_day_without_a_sky_dims_the_fog_by_the_hour_and_the_ground() {
    let bytes = |fog, light, vision, brightness| {
        day_fog(fog, light, vision, brightness).map(|channel| (channel * 255.0).round())
    };
    // The original's Everfrost shows 146, 168, 187 toward noon, on snow whose
    // baked alpha is 236.
    let snow = [200, 230, 255];
    let day = |light: f32| bytes(snow, [light; 3], Vision::Ordinary, 0.9225);
    assert_eq!(day(0.8935), [146.0, 168.0, 187.0]);
    assert_eq!(day(1.0), [184.0, 212.0, 235.0]);
    // North Kaladim's halls by day: its brown fog is all but black.
    let hall = [70, 50, 20];
    assert_eq!(
        bytes(hall, [0.8; 3], Vision::Ordinary, 0.1),
        [4.0, 3.0, 1.0]
    );
    // By night the more of the hour's light and the vision floor's share.
    let night = [0.08, 0.08, 0.3];
    assert_eq!(bytes(snow, night, Vision::Ordinary, 1.0), [2.0, 2.0, 11.0]);
    let dusk = |vision| bytes(snow, [0.1; 3], vision, 0.5);
    assert_eq!(dusk(Vision::Ordinary), [4.0, 4.0, 5.0]);
    assert_eq!(dusk(Vision::Infra), [12.0, 11.0, 12.0]);
}

#[test]
fn a_liquid_s_fog_is_the_programs_own_for_its_kind_and_the_hour() {
    let hour = |light, brightness| HourLight {
        light,
        vision: Vision::Ordinary,
        brightness,
    };
    let bytes = |hour: HourLight, kind| {
        let (colour, start, end) = hour.liquid_fog(kind)?;
        let colour = colour.map(|channel| (channel * 255.0).round());
        Some((colour, start, end))
    };
    // Bright blue-green at noon, each channel no more than a byte holds; next
    // to nothing at midnight.
    let noon = hour([0.9; 3], 1.0);
    assert_eq!(
        bytes(noon, RegionKind::WATER),
        Some(([194.0, 255.0, 255.0], 0.0, 300.0))
    );
    let midnight = hour([0.08, 0.08, 0.3], 1.0);
    assert_eq!(
        bytes(midnight, RegionKind::WATER),
        Some(([2.0, 6.0, 17.0], 0.0, 300.0))
    );
    assert_eq!(
        bytes(noon, RegionKind::LAVA),
        Some(([255.0, 0.0, 0.0], 0.0, 50.0))
    );
    assert_eq!(
        bytes(noon, RegionKind::SLIME),
        Some(([45.0, 45.0, 0.0], 0.0, 50.0))
    );
    assert_eq!(bytes(noon, RegionKind::DRY), None);
}

#[test]
fn a_hall_s_fog_eases_toward_the_ground_by_the_player() {
    let given = [200, 100, 50];
    let mut online = OnlineState::new(true);
    session::enter(&mut online, 5, session::player(7), Some(600.0));
    session::news(
        &mut online,
        [WorldEvent::Sky(ZoneSky {
            sky: 0,
            time_type: 2,
            fog: [Fog {
                color: given,
                near: 10.0,
                far: 175.0,
            }; 4],
        })],
    );
    let zone = online.world().zone().to_owned();
    let mut scene = SceneLights::new(zone, Vec::new(), Some(&made_up_day()));
    scene.brightness = Some((1.0, Instant::now()));
    let mut app = App::new();
    app.insert_resource(online)
        .insert_resource(scene)
        .insert_resource(ViewerSettings(eq_client_state::ViewerConfig::default()))
        .insert_resource(crate::daylight::launch_ambient())
        .init_resource::<OptionsState>()
        .init_resource::<Time>()
        .add_systems(Update, crate::daylight::update);
    let camera = OrbitCamera {
        focus: Vec3::ZERO,
        radius: 120.0,
        yaw: 0.0,
        pitch: -0.5,
        pulled: None,
        view: default(),
        look: 0.0,
    };
    let camera = app.world_mut().spawn(camera).id();
    // An unset clock shows noon.
    let light = interior_ambient(2, Vision::Ordinary, Some(made_up_day().at(12 * 60)));
    let shows = |app: &mut App, brightness| {
        app.update();
        let [red, green, blue] = day_fog(given.map(u16::from), light, Vision::Ordinary, brightness);
        assert_eq!(
            app.world().get::<DistanceFog>(camera).unwrap().color,
            Color::srgb(red, green, blue),
            "{brightness}"
        );
    };
    shows(&mut app, 1.0);
    // Half a second into a dark hall, and long after.
    app.world_mut().resource_mut::<SceneLights>().brightness = Some((0.1, Instant::now()));
    for (passed, brightness) in [(500, 0.7), (5000, 0.1)] {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(passed));
        shows(&mut app, brightness);
    }
}
