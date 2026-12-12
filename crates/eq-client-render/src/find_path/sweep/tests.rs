use super::*;

fn style() -> Style {
    Style::parse("[Path]\nShapeSet=Set\n[Set]\nExample=\n[Example]\nPoints=4").unwrap()
}

fn samples() -> [Sample; 2] {
    [
        Sample {
            position: [10.0, 20.0, 30.0],
            tangent: [0.0, 1.0, 0.0],
            scale: 1.0,
            twist: 0.0,
            texture_coordinate: 2.0,
            color: [255; 4],
            draw_opacity: 255,
        },
        Sample {
            position: [10.0, 25.0, 30.0],
            tangent: [0.0, 1.0, 0.0],
            scale: 1.0,
            twist: 0.0,
            texture_coordinate: 3.0,
            color: [255; 4],
            draw_opacity: 255,
        },
    ]
}

fn near(actual: [f32; 3], expected: [f32; 3]) {
    assert!(
        Vec3::from_array(actual).distance(Vec3::from_array(expected)) < 0.00001,
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn find_path_sweep_raw_axes_seam_uv_and_strip_triangle_order_are_explicit() {
    let mesh = sweep(&style(), &samples()).unwrap();
    assert_eq!(mesh.positions.len(), 10);
    near(mesh.positions[0], [9.0, 30.0, -20.0]);
    near(mesh.positions[1], [10.0, 29.0, -20.0]);
    near(mesh.positions[5], [9.0, 30.0, -25.0]);
    assert_eq!(mesh.positions[0], mesh.positions[4]);
    assert_eq!(mesh.texture_coordinates[0], [2.0, 0.0]);
    assert_eq!(mesh.texture_coordinates[4], [2.0, 1.0]);
    assert_eq!(mesh.texture_coordinates[5], [3.0, 0.0]);
    assert_eq!(&mesh.indices[..6], [0, 5, 1, 1, 5, 6]);
    assert_eq!(mesh.indices.len(), 24);
    assert!(
        mesh.indices
            .iter()
            .all(|i| (*i as usize) < mesh.positions.len())
    );
}

#[test]
fn find_path_sweep_zero_twist_does_not_invent_a_perpendicular_billboard_basis() {
    let mut input = samples();
    input[0].tangent = [1.0, 2.0, 3.0];
    input[1].tangent = [0.0, 0.0, 1.0];
    let mesh = sweep(&style(), &input).unwrap();
    near(mesh.positions[0], [9.0, 30.0, -20.0]);
    near(mesh.positions[5], [9.0, 30.0, -25.0]);
    input[0].tangent = [0.0, 1.0, 0.0];
    input[0].twist = std::f32::consts::FRAC_PI_2;
    near(
        sweep(&style(), &input).unwrap().positions[0],
        [10.0, 29.0, -20.0],
    );
}

#[test]
fn find_path_sweep_section_scale_twist_uv_and_byte_color_are_independent() {
    let style = Style::parse("[Path]\nShapeSet=Set\n[Set]\nA=\nB=\n[A]\nPoints=4\nX=2\nY=7\nScale=3\nTextureScale=.25\nRed=128\nGreen=64\nBlue=32\nAlpha=100\n[B]\nPoints=3\nScale=0").unwrap();
    let mut input = samples();
    input[0].scale = 2.0;
    input[0].color = [64, 128, 255, 200];
    input[0].draw_opacity = 128;
    let mesh = sweep(&style, &input).unwrap();
    near(mesh.positions[0], [34.0, 42.0, -20.0]);
    assert_eq!(mesh.texture_coordinates[0], [0.5, 0.0]);
    assert_eq!(mesh.colors[0], [32.0, 32.0, 31.0, 39.0].map(|v| v / 255.0));
    assert_eq!(mesh.positions.len(), 18);
    assert_eq!(mesh.indices.len(), 42);
    assert!(mesh.indices[..24].iter().all(|i| *i < 10));
    assert!(mesh.indices[24..].iter().all(|i| *i >= 10));
}

#[test]
fn find_path_sweep_invalid_degenerate_overbudget_and_partial_data_withhold_mesh() {
    let style = style();
    assert_eq!(sweep(&style, &[]), Err(GeometryError::Incomplete));
    assert_eq!(
        sweep(&style, &samples()[..1]),
        Err(GeometryError::Incomplete)
    );
    let mut input = samples();
    input[1].position = input[0].position;
    assert_eq!(sweep(&style, &input), Err(GeometryError::Invalid));
    input = samples();
    input[0].tangent = [0.0; 3];
    assert_eq!(sweep(&style, &input), Err(GeometryError::Invalid));
    input = samples();
    input[0].texture_coordinate = f32::NAN;
    assert_eq!(sweep(&style, &input), Err(GeometryError::Invalid));
    input = samples();
    input[0].scale = f32::MAX;
    let mut large = style.clone();
    large.shapes[0].scale = 2.0;
    assert_eq!(sweep(&large, &input), Err(GeometryError::Invalid));
    assert_eq!(
        sweep(&style, &vec![samples()[0]; 10_001]),
        Err(GeometryError::Budget)
    );
    let mut unclosed = style;
    unclosed.shapes[0].section.pop();
    assert_eq!(sweep(&unclosed, &samples()), Err(GeometryError::Incomplete));
}
