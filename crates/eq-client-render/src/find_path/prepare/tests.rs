use super::*;

fn style() -> Style {
    Style::parse("[Path]\nShapeSet=Set\nControlSegmentLength=5\nMergeDistance=1\nTextureSpeed=.1\nSineSpeedX=.2\n[Set]\nA=\n[A]\nPoints=4").unwrap()
}

fn player(skip_floor: Option<bool>) -> PlayerSnapshot {
    PlayerSnapshot {
        admission: Some(7),
        feet_raw: Some([0.0; 3]),
        scaled_roffset: Some(1.0),
        skip_floor,
    }
}

#[test]
fn native_path_prepare_reverses_once_merges_near_rows_and_preserves_missing_floor_z() {
    let style = style();
    let rows = [
        [0.0, 0.0, 9.0],
        [10.0, 0.0, 9.0],
        [10.5, 0.0, 9.0],
        [20.0, 0.0, 9.0],
    ];
    let path = Path::receive(
        [20.0, 0.0, 9.0],
        &rows,
        &style,
        &player(Some(false)),
        None,
        1000,
    )
    .unwrap();
    assert_eq!(path.controls.first().unwrap().to_array(), [20.0, 0.0, 9.0]);
    assert_eq!(path.controls.last().unwrap().to_array(), [0.0, 0.0, 9.0]);
    assert!(path.controls.windows(2).all(|pair| pair[0].x > pair[1].x));
    assert!(path.controls.iter().all(|p| (p.z - 9.0).abs() < 0.0001));
    assert!(Path::receive([20.0, 0.0, 9.0], &rows, &style, &player(None), None, 1000).is_err());
    assert!(
        Path::receive(
            [20.0, 0.0, 9.0],
            &[[f32::NAN; 3]],
            &style,
            &player(Some(true)),
            None,
            1000
        )
        .is_err()
    );
}

#[test]
fn native_path_prepare_measures_real_sphere_floor_then_scaled_model_lift() {
    let world = CollisionWorld::new([
        [[-40.0, 0.0, -40.0], [-40.0, 0.0, 40.0], [40.0, 0.0, 40.0]],
        [[-40.0, 0.0, -40.0], [40.0, 0.0, 40.0], [40.0, 0.0, -40.0]],
    ])
    .unwrap();
    let style = style();
    let rows = [[0.0, 0.0, 9.0], [20.0, 0.0, 9.0]];
    let path = Path::receive(
        [20.0, 0.0, 9.0],
        &rows,
        &style,
        &player(Some(false)),
        Some(&world),
        1000,
    )
    .unwrap();
    assert!((path.controls[0].z - 1.002).abs() < 0.0001);
    let bypass = Path::receive(
        [20.0, 0.0, 9.0],
        &rows,
        &style,
        &player(Some(true)),
        Some(&world),
        1000,
    )
    .unwrap();
    assert!((bypass.controls[0].z - 9.0).abs() < 0.0001);
}

#[test]
fn native_curve_polynomial_has_measured_endpoints_and_asymmetric_midpoint() {
    let values = [
        Vec3::new(-2.0, 4.0, 3.0),
        Vec3::new(2.0, 1.0, 5.0),
        Vec3::new(10.0, -3.0, 11.0),
        Vec3::new(15.0, 7.0, 17.0),
    ];
    assert_eq!(catmull(values, 0.0), values[1]);
    assert_eq!(catmull(values, 1.0), values[2]);
    assert!(catmull(values, 0.5).distance(Vec3::new(5.9375, -1.8125, 7.75)) < 0.00001);
}

#[test]
fn native_phase_poll_reuses_texture_tick_elapsed_without_a_catchup_burst() {
    let mut style = style();
    style.frame_millis = 30;
    let mut phase = Phases::new(&style, 1000);
    phase.advance(&style, 1010);
    assert!((phase.texture - 1.0).abs() < 0.0001);
    phase.advance(&style, 1020);
    assert!((phase.texture - 3.0).abs() < 0.0001);
    phase.advance(&style, 1030);
    assert!((phase.texture - 6.0).abs() < 0.0001);
    phase.advance(&style, 1031);
    assert!((phase.texture - 9.1).abs() < 0.0001);
    phase.advance(&style, 2000);
    assert!((phase.texture - 106.0).abs() < 0.0001);
}

#[test]
fn native_finish_range_uses_3d_model_reference_and_strict_equality() {
    let mut style = style();
    style.sampling.finish_range = 10.0;
    let destination = [6.0, 8.0, 1.0];
    let at = reference(&player(Some(true))).unwrap();
    assert!(!arrived(destination, at, &style));
    assert!(arrived(
        destination,
        at + Vec3::new(0.0006, 0.0008, 0.0),
        &style
    ));
    assert!(!arrived(
        destination,
        at - Vec3::new(0.0006, 0.0008, 0.0),
        &style
    ));
}

#[test]
fn path_sampling_bounds_work_even_when_a_tiny_step_repeats_rounded_positions() {
    let mut style = style();
    style.sampling.segment_length = f32::MIN_POSITIVE;
    style.sampling.lod_factor = 0.0;
    let phases = Phases::new(&style, 1000);
    let frame = SampleFrame {
        style: &style,
        phases: &phases,
        reference: Vec3::ZERO,
        alpha_reference: Vec3::ZERO,
        opaque: Range {
            min: 0.0,
            max: 10.0,
        },
        now: 1000,
    };
    assert_eq!(
        sample_controls(&[Vec3::ZERO, Vec3::X * 10.0], 1, &frame),
        Err(GeometryError::Budget)
    );
    let rows = [[0.0, 0.0, 1.0], [10.0, 0.0, 1.0]];
    style.sampling.control_segment_length = f32::MIN_POSITIVE;
    assert!(matches!(
        Path::receive(rows[1], &rows, &style, &player(Some(true)), None, 1000),
        Err(GeometryError::Budget)
    ));
}
