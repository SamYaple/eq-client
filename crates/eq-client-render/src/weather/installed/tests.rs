use super::*;
use crate::weather::emission::Drop;
use eq_client_assets::precipitation::Splash;
fn definitions() -> Definitions {
    let appearance = Appearance {
        width: 2.0,
        height: 4.0,
        rate: 2.0,
        frames: 4,
        orientation: 0,
        texture: Some(0),
    };
    Definitions {
        source: PathBuf::from("synthetic.ini"),
        kinds: std::array::from_fn(|at| {
            if at == 0 {
                Kind {
                    falling: vec![Falling {
                        appearance: appearance.clone(),
                        max_speed: 6.0,
                        acceleration: 4.0,
                    }],
                    splashing: vec![Splash {
                        appearance: appearance.clone(),
                        life: 0.5,
                        chance: 1.0,
                    }],
                }
            } else {
                Kind::default()
            }
        }),
        textures: vec![eq_client_assets::ZoneTexture {
            name: "synthetic.dds".into(),
            width: 1,
            height: 1,
            rgba8: vec![11, 22, 33, 255],
            color_key: None,
            compressed: None,
        }],
        diagnostics: Vec::new(),
    }
}
fn particle() -> Drop {
    Drop::fixture(
        Vec3::new(0.0, 5.0, -20.0),
        Vec3::new(0.0, 0.0, -20.0),
        Some((0, 0.5)),
    )
}
#[test]
fn installed_motion_accelerates_downward_then_contacts_and_expires() {
    let definitions = definitions();
    let mut drop = particle();
    assert!(drop.advance(&definitions, 0.5));
    assert!((drop.position.y - 3.5).abs() < f32::EPSILON);
    assert!((drop.speed - 3.0).abs() < f32::EPSILON);
    assert!(drop.advance(&definitions, 1.0));
    assert!(drop.position.y.abs() < f32::EPSILON);
    assert_eq!((drop.position.x, drop.position.z), (0.0, -20.0));
    assert!(drop.advance(&definitions, 0.25));
    assert!(!drop.advance(&definitions, 0.25));
    let mut without_contact = particle();
    without_contact.contact = None;
    assert!(!without_contact.advance(&definitions, 2.0));
}
#[test]
fn a_sprite_hangs_from_its_particle_by_orientation_never_from_its_centre() {
    let mut appearance = definitions().kinds[0].falling[0].appearance.clone();
    let camera = Transform::IDENTITY;
    let at = Vec3::new(1.0, 5.0, -20.0);
    // Facing the camera: right and down from the particle.
    assert_eq!(
        corners(&appearance, &camera, at, None),
        [
            at,
            at + Vec3::X * 2.0,
            at + Vec3::new(2.0, -4.0, 0.0),
            at - Vec3::Y * 4.0
        ]
    );
    appearance.orientation = 91;
    assert_eq!(
        corners(&appearance, &camera, at, None)[2],
        at + Vec3::new(2.0, -4.0, 0.0)
    );
    // A streak: the particle is its lower end, the width to the right.
    appearance.orientation = 1;
    assert_eq!(
        corners(&appearance, &camera, at, None),
        [
            at + Vec3::Y * 4.0,
            at + Vec3::new(2.0, 4.0, 0.0),
            at + Vec3::X * 2.0,
            at
        ]
    );
    // Flat: from a corner, the height along the world's X (the renderer's
    // -Z) and the width against its Y (the renderer's -X).
    appearance.orientation = 2;
    assert_eq!(
        corners(&appearance, &camera, at, Some(1000.0)),
        [
            at - Vec3::Z * 4.0,
            at + Vec3::new(-2.0, 0.0, -4.0),
            at - Vec3::X * 2.0,
            at
        ]
    );
}
#[test]
fn a_width_under_three_quarters_of_a_pixel_draws_one_pixel_wide() {
    let mut appearance = definitions().kinds[0].falling[0].appearance.clone();
    let camera = Transform::IDENTITY;
    let at = Vec3::new(0.0, 0.0, -100.0);
    let width = |appearance: &Appearance, pixels| {
        let [left, right, ..] = corners(appearance, &camera, at, Some(pixels));
        right.x - left.x
    };
    // 1000 pixels a unit at depth one is 10 pixels a unit at depth 100.
    appearance.width = 0.074;
    assert!(
        (width(&appearance, 1000.0) - 0.1).abs() < 1e-6,
        "grown to a pixel"
    );
    appearance.width = 0.075;
    assert!(
        (width(&appearance, 1000.0) - 0.075).abs() < 1e-6,
        "kept at 0.75"
    );
    appearance.width = 0.09;
    assert!(
        (width(&appearance, 1000.0) - 0.09).abs() < 1e-6,
        "kept under one"
    );
    // The height is never grown, and a flat sprite has no least width.
    appearance.width = 0.01;
    appearance.height = 0.01;
    let [top, .., bottom] = corners(&appearance, &camera, at, Some(1000.0));
    assert!((top.y - bottom.y - 0.01).abs() < 1e-6);
    appearance.orientation = 2;
    let [.., across, corner] = corners(&appearance, &camera, at, Some(1000.0));
    assert!((corner.x - across.x - 0.01).abs() < 1e-6);
    // A streak keeps one screen width at both ends: wider in the world at
    // its farther end.
    appearance.orientation = 1;
    appearance.width = 0.01;
    appearance.height = 10.0;
    let tilted = Transform::from_rotation(Quat::from_rotation_x(0.5));
    let [top, top_right, bottom_right, bottom] = corners(&appearance, &tilted, at, Some(1000.0));
    let depth = |point: Vec3| point.dot(tilted.rotation * Vec3::NEG_Z);
    let low = (bottom_right - bottom).length() / depth(bottom);
    let high = (top_right - top).length() / depth(top);
    assert!((low - 0.001).abs() < 1e-7 && (high - low).abs() < 1e-7);
}
#[test]
fn installed_geometry_batches_by_texture_and_uses_animated_uvs_for_fall_and_splash() {
    let definitions = definitions();
    let mut drop = particle();
    drop.age = 0.5;
    let mut particles = Particles::default();
    particles.active.push_back(drop);
    let batches = geometry(
        &particles,
        &definitions,
        &Transform::IDENTITY,
        &Projection::default(),
        None,
    );
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].positions.len(), 4);
    assert_eq!(
        batches[0].uvs,
        [[0.5, 0.0], [1.0, 0.0], [1.0, 0.5], [0.5, 0.5]]
    );
    particles.active[0].position.y = 0.0;
    particles.active[0].splashing = true;
    assert_eq!(
        geometry(
            &particles,
            &definitions,
            &Transform::IDENTITY,
            &Projection::default(),
            None,
        )[0]
        .positions
        .len(),
        4
    );
    let mut no_image = definitions.clone();
    no_image.kinds[0].splashing[0].appearance.texture = None;
    assert_eq!(
        geometry(
            &particles,
            &no_image,
            &Transform::IDENTITY,
            &Projection::default(),
            None,
        )[0]
        .positions,
        Vec::<[f32; 3]>::new()
    );
}
#[test]
fn installed_read_is_scoped_to_both_admission_and_zone() {
    let world = World::new();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    let mut commands = Commands::new(&mut queue, &world);
    let mut runtime = Runtime::default();
    runtime.prepare(
        (3, 0),
        "example",
        Some(Path::new("missing-synthetic-install")),
        &mut commands,
    );
    for (admission, epoch, zone) in [(3, 1, "example"), (4, 1, "example"), (4, 1, "next")] {
        runtime.read.keep_pending(admission);
        runtime.particles.active.push_back(particle());
        runtime.prepare(
            (admission, epoch),
            zone,
            Some(Path::new("missing-synthetic-install")),
            &mut commands,
        );
        assert!(runtime.particles.active.is_empty());
        assert_eq!(runtime.key.as_ref().unwrap().admission, (admission, epoch));
        assert_eq!(runtime.key.as_ref().unwrap().zone, zone);
    }
    runtime.clear(&mut commands);
    assert!(runtime.key.is_none());
    assert!(!runtime.read.pending(Some(4)));
}

#[test]
fn depth_boundaries_cull_without_distance_or_density_alpha_fades() {
    let definitions = definitions();
    let mut particles = Particles::default();
    let projection = Projection::Perspective(PerspectiveProjection {
        far: 50.0,
        ..default()
    });
    for depth in [2.499, 2.5, 10.0, 50.0, 50.001] {
        let mut drop = particle();
        drop.position = Vec3::new(0.0, 5.0, -depth);
        particles.active.clear();
        particles.active.push_back(drop);
        let batches = geometry(
            &particles,
            &definitions,
            &Transform::IDENTITY,
            &projection,
            None,
        );
        let visible = (2.5..=50.0).contains(&depth);
        assert_eq!(batches[0].positions.len(), if visible { 4 } else { 0 });
        assert_eq!(
            batches[0].colors,
            vec![COLORS[0]; if visible { 4 } else { 0 }]
        );
    }
}
