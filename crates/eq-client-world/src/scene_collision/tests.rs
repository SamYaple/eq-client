use super::{collision_triangles, collision_world};
use bevy::prelude::Vec3;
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
