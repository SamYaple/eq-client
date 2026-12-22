use super::*;
fn identity(size: f32) -> Identity {
    Identity {
        session: 7,
        class: 1,
        form: (1, 0, size),
    }
}
fn model(size: f32) -> NativeBody {
    NativeBody::read(
        DefinitionRadius::for_testing(3.0),
        "",
        "HUM",
        identity(size),
    )
    .unwrap()
}
fn observed(size: f32) -> Observation {
    Observation {
        identity: identity(size),
        client: InstalledClient::Titanium,
        zone_scale: Some(0),
        region: Some(RegionKind::DRY),
        posture: Some(PostureState::Standing),
        zone: Some(2),
    }
}
#[test]
fn actual_selected_form_scales_both_width_and_standing_reference() {
    let body = model(5.0).query(observed(5.0)).unwrap();
    assert!((body.sphere.radius() - 3.125 * 0.5 * 0.95).abs() < f32::EPSILON);
    assert!((body.scaled.origin_height - 3.125).abs() < f32::EPSILON);
    let grown = model(10.0).query(observed(10.0)).unwrap();
    assert!((grown.sphere.radius() - body.sphere.radius() * 2.0).abs() < f32::EPSILON);
    assert!((grown.need - body.need * 2.0).abs() < f32::EPSILON);
}
#[test]
fn known_posture_and_origin_region_drive_lift_without_changing_radius() {
    let normal = model(5.0).query(observed(5.0)).unwrap();
    let mut duck = observed(5.0);
    duck.posture = Some(PostureState::Ducking);
    let duck = model(5.0).query(duck).unwrap();
    let mut wet = observed(5.0);
    wet.region = Some(RegionKind::WATER);
    let wet = model(5.0).query(wet).unwrap();
    assert!(normal.sphere.lift() > 0.0);
    assert!(duck.sphere.lift().abs() < f32::EPSILON);
    assert!(wet.sphere.lift().abs() < f32::EPSILON);
    assert!((normal.sphere.radius() - duck.sphere.radius()).abs() < f32::EPSILON);
    assert!((normal.sphere.radius() - wet.sphere.radius()).abs() < f32::EPSILON);
    assert!((duck.need - 4.125).abs() < f32::EPSILON);
}
#[test]
fn stale_admission_size_form_and_missing_scale_region_or_posture_supply_no_new_geometry() {
    let source = model(5.0);
    let mut cases = vec![observed(6.0)];
    let mut changed = observed(5.0);
    changed.identity.class = 65;
    cases.push(changed);
    let mut changed = observed(5.0);
    changed.identity.session += 1;
    cases.push(changed);
    let mut changed = observed(5.0);
    changed.identity.form.0 = 10;
    cases.push(changed);
    let mut changed = observed(5.0);
    changed.identity.form.1 = 1;
    cases.push(changed);
    let mut changed = observed(5.0);
    changed.zone_scale = None;
    cases.push(changed);
    let mut changed = observed(5.0);
    changed.region = None;
    cases.push(changed);
    let mut changed = observed(5.0);
    changed.posture = None;
    cases.push(changed);
    let mut changed = observed(5.0);
    changed.posture = Some(PostureState::Unknown(0x78));
    cases.push(changed);
    let mut changed = observed(5.0);
    changed.client = InstalledClient::EqMac;
    cases.push(changed);
    for observed in cases {
        assert!(source.query(observed).is_none());
    }
    assert!(NativeBody::read(None, "", "HUM", identity(5.0)).is_none());
    assert!(
        NativeBody::read(DefinitionRadius::for_testing(3.0), "", "OGM", identity(5.0)).is_none()
    );
}

struct Dry;
impl eq_client_core::movement::Liquids for Dry {
    fn body_region(&self, _: glam::Vec3) -> Option<u8> {
        Some(0)
    }
    fn liquid_at(&self, _: glam::Vec3) -> Option<eq_client_core::movement::Liquid> {
        None
    }
    fn passes_through(
        &self,
        _: glam::Vec3,
        _: glam::Vec3,
        _: eq_client_core::movement::Liquid,
    ) -> bool {
        false
    }
    fn segment_known(&self, _: glam::Vec3, _: glam::Vec3) -> bool {
        true
    }
    fn within(
        &self,
        _: glam::Vec3,
        _: glam::Vec3,
    ) -> Option<Box<dyn eq_client_core::movement::Liquids>> {
        Some(Box::new(Self))
    }
}
fn floor(y: f32, x: (f32, f32)) -> Vec<[[f32; 3]; 3]> {
    vec![
        [[x.0, y, -20.0], [x.0, y, 20.0], [x.1, y, 20.0]],
        [[x.0, y, -20.0], [x.1, y, 20.0], [x.1, y, -20.0]],
    ]
}
#[test]
fn explicit_ordinary_mode_two_body_climbs_posts_and_rails_without_a_raw_hierarchy_radius() {
    use eq_client_core::movement::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    use glam::Vec3;
    let query = model(6.0).query(observed(6.0)).unwrap();
    // Host f32 factor sequence, separate from the unread x87 environment.
    assert_eq!(query.sphere.radius().to_bits(), 0x3fe4_0001);
    // Synthetic dimensions exercise the supported model path. No identity is
    // inferred for any prior attended post/rail observation.
    for (height, end, stride, steps, reaches_top) in [
        (5.0, 16.0, 0.5, 60, true),
        (4.0, 10.2, 0.5, 60, false),
        (4.0, 10.2, 0.1, 300, true),
    ] {
        let mut faces = floor(0.0, (-20.0, 40.0));
        faces.extend(floor(height, (10.0, end)));
        faces.extend([
            [
                [10.0, 0.0, -20.0],
                [10.0, height, -20.0],
                [10.0, height, 20.0],
            ],
            [[10.0, 0.0, -20.0], [10.0, height, 20.0], [10.0, 0.0, 20.0]],
        ]);
        let world = query.world(&CollisionWorld::new(faces).unwrap().with_liquids(Dry));
        let mut controller = AirborneController::default();
        let mut feet = Vec3::ZERO;
        let mut peak = 0.0_f32;
        let mut peak_at = feet;
        let mut peak_from = feet;
        // Stop on the authored landing before the finite fixture floor ends.
        for _ in 0..steps {
            let from = feet;
            feet = controller.step_into_water(
                &world,
                feet,
                PROVISIONAL_PHYSICS,
                MotionStep {
                    horizontal: Vec3::X * stride,
                    jump: false,
                    seconds: 0.05,
                    height: 7.5,
                },
            );
            if feet.y > peak {
                peak = feet.y;
                peak_at = feet;
                peak_from = from;
            }
        }
        if reaches_top {
            assert!(
                peak >= height,
                "height={height}, stride={stride}, peak={peak}, at={peak_at:?}, from={peak_from:?}, feet={feet:?}"
            );
        } else {
            // Keep the original coarse stride and thin rail. The previous
            // candidate samples its near edge, not the flat top; this frame
            // must consume that sphere-bottom floor with only body retreat.
            assert!(peak_from.x < 10.0 && peak_at.x > end);
            let sphere = query.sphere;
            let floor = world
                .body_candidate_floor(
                    peak_from + Vec3::Y * (sphere.origin_height() + sphere.lift()),
                    sphere.origin_height(),
                )
                .unwrap();
            assert!(floor < height && floor > height - sphere.origin_height() * 0.1);
            assert!(peak <= floor && peak >= floor - 0.001, "{peak} / {floor}");
        }
        assert!(feet.x > 20.0, "height={height}, feet={feet:?}");
        assert!(feet.y >= 0.0 && feet.y < 0.01);
    }
}
#[test]
fn explicit_ogre_thin_door_both_directions_and_frame_spans_require_duck_before_crossing() {
    use eq_client_core::movement::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    use glam::Vec3;
    let id = Identity {
        form: (10, 0, 9.0),
        ..identity(9.0)
    };
    let source = NativeBody::read(DefinitionRadius::for_testing(12.0), "", "OGM", id).unwrap();
    for direction in [-1.0, 1.0] {
        for seconds in [0.05, 0.15] {
            let mut faces = floor(0.0, (-30.0, 30.0));
            faces.extend([
                [
                    [-20.0, 10.0, -0.05],
                    [20.0, 10.0, 0.05],
                    [-20.0, 10.0, 0.05],
                ],
                [
                    [-20.0, 10.0, -0.05],
                    [20.0, 10.0, -0.05],
                    [20.0, 10.0, 0.05],
                ],
            ]);
            let base = CollisionWorld::new(faces).unwrap().with_liquids(Dry);
            let mut observation = observed(9.0);
            observation.identity = id;
            let standing = source.query(observation).unwrap();
            let standing_world = standing.world(&base);
            observation.posture = Some(PostureState::Ducking);
            let ducked = source.query(observation).unwrap();
            let ducked_world = ducked.world(&base);
            let start = Vec3::Z * -direction * 5.0;
            let step = MotionStep {
                horizontal: Vec3::Z * direction * (10.0 * seconds),
                jump: false,
                seconds,
                height: 11.25,
            };
            let mut feet = start;
            let mut controller = AirborneController::default();
            for _ in 0..40 {
                feet = controller.step_into_water(&standing_world, feet, PROVISIONAL_PHYSICS, step);
                assert!(
                    feet.z * direction < 0.0,
                    "standing crossed {direction}/{seconds}: {feet:?}"
                );
            }
            for _ in 0..40 {
                feet = controller.step_into_water(&ducked_world, feet, PROVISIONAL_PHYSICS, step);
                if feet.z * direction > 5.0 {
                    break;
                }
            }
            assert!(
                feet.y >= 0.0 && feet.y < 0.01,
                "cross on the supported fixture floor: {feet:?}"
            );
            assert!(
                feet.z * direction > 5.0,
                "ducked failed {direction}/{seconds}: {feet:?}"
            );
        }
    }
}
#[test]
fn explicit_body_follows_a_supported_slope_without_a_separate_capsule_or_fixed_step() {
    use eq_client_core::movement::{AirborneController, MotionStep, PROVISIONAL_PHYSICS};
    use glam::Vec3;
    let faces = floor(0.0, (-30.0, 40.0))
        .into_iter()
        .map(|face| face.map(|[x, _, z]| [x, 0.1 * x, z]));
    let world = model(6.0)
        .query(observed(6.0))
        .unwrap()
        .world(&CollisionWorld::new(faces).unwrap().with_liquids(Dry));
    let mut controller = AirborneController::default();
    let mut feet = Vec3::ZERO;
    for _ in 0..40 {
        feet = controller.step_into_water(
            &world,
            feet,
            PROVISIONAL_PHYSICS,
            MotionStep {
                horizontal: Vec3::X * 0.25,
                jump: false,
                seconds: 0.05,
                height: 7.5,
            },
        );
    }
    assert!(feet.x > 9.9 && feet.y > 0.9 && feet.y < 1.1, "{feet:?}");
}

#[test]
fn every_case_that_walks_as_the_capsule_says_why() {
    let reason = |change: fn(&mut Observation)| {
        let mut seen = observed(5.0);
        change(&mut seen);
        model(5.0).body(seen).err()
    };
    assert_eq!(
        reason(|_| ()),
        None,
        "a standing Titanium body is the sphere"
    );
    assert_eq!(
        reason(|seen| seen.posture = Some(PostureState::Ducking)),
        None
    );
    for posture in [
        PostureState::Sitting,
        PostureState::Lying,
        PostureState::Looting,
        PostureState::Bandaging,
        PostureState::Frozen,
    ] {
        let mut seen = observed(5.0);
        seen.posture = Some(posture);
        let (body, standing) = (
            model(5.0).body(seen).unwrap(),
            model(5.0).body(observed(5.0)).unwrap(),
        );
        assert_eq!(body.sphere, standing.sphere, "{posture:?}");
        assert_eq!(body.need.to_bits(), standing.need.to_bits(), "{posture:?}");
    }
    assert_eq!(
        reason(|seen| seen.posture = Some(PostureState::Unknown(7))),
        Some(Capsule::Posture(PostureState::Unknown(7)))
    );
    assert_eq!(
        reason(|seen| seen.client = InstalledClient::EqMac),
        Some(Capsule::Generation(InstalledClient::EqMac))
    );
    assert_eq!(
        reason(|seen| seen.identity.session = 8),
        Some(Capsule::StaleModel)
    );
    assert_eq!(
        reason(|seen| seen.zone_scale = None),
        Some(Capsule::Unobserved)
    );
    assert_eq!(reason(|seen| seen.region = None), Some(Capsule::Unobserved));
    assert_eq!(
        reason(|seen| seen.posture = None),
        Some(Capsule::Unobserved)
    );
}
#[test]
fn a_route_passes_over_only_what_its_program_s_raised_body_does() {
    let touches = |client, top: f32| {
        let sill = [
            [[0.0, 0.0, -9.0], [0.0, 0.0, 9.0], [0.0, top, 9.0]],
            [[0.0, 0.0, -9.0], [0.0, top, 9.0], [0.0, top, -9.0]],
        ];
        route_world(client, &CollisionWorld::new(sill).unwrap())
            .clearance(glam::Vec3::ZERO, 6.0, 0.0)
            .is_some()
    };
    assert!(!touches(InstalledClient::Titanium, 1.0));
    assert!(touches(InstalledClient::Titanium, 2.5));
    // The older program's mover is the capsule, which meets the low sill.
    assert!(touches(InstalledClient::EqMac, 1.0));
}
