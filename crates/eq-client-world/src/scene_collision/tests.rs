use super::{collision_triangles, collision_world};
use bevy::prelude::{Assets, Vec3};
use eq_client_assets::{ZoneAsset, ZoneModel, ZoneObject};
use eq_client_core::movement::{
    AirborneController, BodySphere, HeadroomProbe, MotionStep, PROVISIONAL_PHYSICS,
};

/// Two rails a tenth out of plumb, seen from -x, and nothing between them.
fn rails(name: &str) -> ZoneModel {
    let rail = |z: f32| {
        let [a, b] = [z, z + 0.4].map(|z| [0.0, 0.0, z]);
        let [c, d] = [z + 0.4, z].map(|z| [2.0, 20.0, z]);
        [[a, b, c], [a, c, d]]
    };
    let mut collision = [-2.0, 1.6].map(rail).concat();
    // Their backs, so that they are a solid.
    collision.extend([[[1.0, 0.0, -2.0], [3.0, 20.0, -2.0], [1.0, 0.0, 2.0]]]);
    ZoneModel {
        name: name.to_owned(),
        primitives: Vec::new(),
        materials: Vec::new(),
        collision,
        no_hit_collision: Vec::new(),
        vertex_count: None,
        radius: None,
    }
}

/// How high a body gets that walks at the second of two objects of this name.
fn climbed(name: &str) -> f32 {
    let floor = 30.0;
    let corners = [
        [-floor, 0.0, -floor],
        [-floor, 0.0, floor],
        [floor, 0.0, floor],
        [floor, 0.0, -floor],
    ];
    let object = |model, x| ZoneObject {
        model,
        translation: [x, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        light: None,
    };
    let zone = ZoneAsset {
        collision: [[0, 1, 2], [0, 2, 3]]
            .map(|face| face.map(|corner: usize| corners[corner]))
            .to_vec(),
        models: vec![rails("CRATE"), rails(name)],
        objects: vec![object(0, -20.0), object(1, 5.0)],
        ..ZoneAsset::default()
    };
    let probe = HeadroomProbe {
        floor_radius: 0.3,
        ceiling_radius: 1.4,
        floor_bias: 0.001,
        floor_offset: 0.0,
        retreat: 0.001,
        permits_missing_floor: false,
        permits_missing_ceiling: true,
    };
    let world = collision_world(&zone, collision_triangles(&zone), None)
        .unwrap()
        .with_titanium_walking(3.0)
        .with_body_sphere(BodySphere::new(1.4, 3.0, 1.9))
        .with_body_room(probe, 6.0, 0.5);
    let mut body = AirborneController::default();
    let mut feet = Vec3::ZERO;
    let mut highest = 0.0_f32;
    for _ in 0..200 {
        let input = MotionStep {
            horizontal: Vec3::X * 0.5,
            jump: false,
            seconds: 1.0 / 60.0,
            height: 6.0,
        };
        feet = body.step(&world, feet, PROVISIONAL_PHYSICS, input);
        highest = highest.max(feet.y);
    }
    highest
}

#[test]
fn an_object_is_climbed_whose_models_name_starts_as_a_ladders_does() {
    assert!(climbed("LADDER14") > 5.0);
    assert!(climbed("ladder20") > 5.0);
    assert!(climbed("STEPLADDER") < 2.0);
}

/// The terrain is deliberately identical across entries. Its collision index
/// can be shared, even when the character, regions or drawn faces change.
fn prepare_floor(
    water: f32,
    offset: f32,
    awning: f32,
    preview: bool,
) -> crate::zone::PreparedEntry {
    use crate::{
        staged::Stages,
        zone::{Entry, Preparing},
    };
    use eq_client_assets::{
        MaterialMode, ZonePrimitive,
        regions::{Liquid, ZoneRegions},
    };
    let face = |y| [[-4., y, -4.], [0., y, 4.], [4., y, -4.]];
    let zone = ZoneAsset {
        short_name: "sample".into(),
        regions: ZoneRegions::test_liquid_surface(water, Liquid::Water),
        collision: vec![face(0.)],
        primitives: vec![ZonePrimitive {
            positions: face(awning).to_vec(),
            normals: vec![[0., 1., 0.]; 3],
            texture_coordinates: vec![[0., 0.]; 3],
            indices: vec![0, 1, 2],
            texture: None,
            material_mode: MaterialMode::Opaque,
            light: Vec::new(),
        }],
        ..ZoneAsset::default()
    };
    let stage = Stages::of(
        &Assets::default(),
        &Assets::default(),
        &Assets::default(),
        &Assets::default(),
    )
    .stage();
    let entry = Entry {
        zone,
        character: None,
        placed: bevy::prelude::Transform::IDENTITY,
        body: eq_client_movement::PlayerBody {
            feet_offset: offset,
            height: 6.,
            size: 6.,
        },
        native_head: None,
        native_body: None,
        scale: 1.,
        zone_scale: eq_client_assets::scale::ZoneScale::default(),
    };
    entry.prepare(
        Preparing {
            navmesh: !preview,
            titanium_swimming: !preview,
            terrain_only: false,
        },
        stage,
    )
}

#[test]
fn repeated_zone_geometry_keeps_the_current_body_liquids_cover_and_navmesh_source() {
    let preview = prepare_floor(1., 1., 4., true);
    assert!(preview.navmesh.is_none());
    let shallow = prepare_floor(2., 3., 4., false);
    let deep = prepare_floor(5., 3., 9., false);
    let small = prepare_floor(2., 1., 4., false);
    for (entry, swimming, y) in [(&shallow, false, 4.), (&deep, true, 9.), (&small, true, 4.)] {
        let world = entry.collision.0.as_ref().unwrap();
        assert_eq!(world.origin_in_liquid(Vec3::ZERO, 6.), swimming);
        assert!(world.ground(Vec3::ZERO, 1., 1.).unwrap().abs() < 1e-6);
        assert_eq!(entry.navmesh.as_ref().unwrap(), &world.terrain_triangles());
        let cover = entry.cover.0.as_ref().unwrap();
        assert!((cover.ground(Vec3::Y * y, 1., 1.).unwrap() - y).abs() < 1e-6);
    }
}
