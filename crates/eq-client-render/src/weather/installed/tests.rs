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
        kinds: [
            Kind {
                falling: vec![Falling {
                    appearance: appearance.clone(),
                    max_speed: 6.0,
                    acceleration: 4.0,
                }],
                splashing: vec![Splash {
                    appearance,
                    life: 0.5,
                    chance: 1.0,
                }],
            },
            Kind::default(),
        ],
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
fn configured_orientation_branches_use_authored_extents() {
    let mut appearance = definitions().kinds[0].falling[0].appearance.clone();
    let camera = Transform::IDENTITY;
    assert_eq!(axes(&appearance, &camera), (Vec3::X, Vec3::Y * 2.0));
    appearance.orientation = 1;
    assert_eq!(axes(&appearance, &camera), (Vec3::X, Vec3::Y * 2.0));
    appearance.orientation = 2;
    assert_eq!(axes(&appearance, &camera), (Vec3::NEG_Z, Vec3::X * 2.0));
    appearance.orientation = 91;
    assert_eq!(axes(&appearance, &camera), (Vec3::X, Vec3::Y * 2.0));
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
    );
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].positions.len(), 4);
    assert_eq!(
        batches[0].uvs,
        [[0.5, 0.5], [1.0, 0.5], [1.0, 0.0], [0.5, 0.0]]
    );
    particles.active[0].position.y = 0.0;
    particles.active[0].splashing = true;
    assert_eq!(
        geometry(
            &particles,
            &definitions,
            &Transform::IDENTITY,
            &Projection::default()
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
            &Projection::default()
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
        let batches = geometry(&particles, &definitions, &Transform::IDENTITY, &projection);
        let visible = (2.5..=50.0).contains(&depth);
        assert_eq!(batches[0].positions.len(), if visible { 4 } else { 0 });
        assert_eq!(
            batches[0].colors,
            vec![COLORS[0]; if visible { 4 } else { 0 }]
        );
    }
}
