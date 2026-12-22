use super::*;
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
fn the_scene_colours_vertices_by_baked_placed_and_carried_light() {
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
        effect: Effect::Region,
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
    let inputs = interior_inputs(4, None, Vision::Ordinary, None);
    let base = zone_light::base_light(baked, inputs, None);
    let expect = |lights: &[PassLight], index: usize| {
        let mut light = base;
        for (slot, pass) in lights.iter().enumerate() {
            let add = zone_light::point_light(slot, pass, positions[index], [0.0, 1.0, 0.0]);
            light = std::array::from_fn(|channel| light[channel] + add[channel]);
        }
        zone_light::vertex_colour(light)
    };
    let placed_pass = PassLight {
        position: placed.position,
        radius: placed.radius,
        rgb: placed.rgb,
    };
    let torch = carried(1).unwrap().pass(Vec3::new(0.0, 6.0 * 0.65, 0.0));

    app.update();
    // The torch is nearer the triangle than the lamp: it comes first.
    let lit = colours_of(&app, &mesh);
    for (index, colour) in lit.iter().enumerate() {
        assert_eq!(*colour, expect(&[torch, placed_pass], index));
    }

    // Putting the torch away rewrites the colours with the lamp alone.
    session::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Appearance {
            spawn_id: 7,
            change: AppearanceChange::Light(255),
        }],
    );
    app.update();
    assert_eq!(colours_of(&app, &mesh)[0], expect(&[placed_pass], 0));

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
    assert_eq!(colours_of(&app, &mesh)[0], expect(&[placed_pass], 0));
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
    assert_eq!(taken(model, bounds, lights.into_iter()), picked);
    // One too far to be seen keeps its slot from the next.
    let far = [lamp(60.0, 100.0), lamp(50.0, 20.0), lamp(600.0, 100.0)];
    let faint = lamp(110.0, 3.0);
    assert_eq!(
        taken(model, bounds, far.into_iter().chain([faint])),
        far[..2]
    );
    // The ground takes the nearest it is within reach of.
    assert_eq!(
        taken(Effect::Ground, bounds, lights.into_iter()),
        [lights[1]]
    );
}
