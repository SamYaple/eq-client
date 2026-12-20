//! Zone-only EQGM planes and their placement, independent of attachment order.
use super::*;

fn attributed_model() -> Vec<u8> {
    let (table, offsets) = strings(&["Plane"]);
    let mut bytes = b"EQGM".to_vec();
    words(
        &mut bytes,
        &[1, u32::try_from(table.len()).unwrap(), 1, 3, 1, 0],
    );
    bytes.extend(table);
    words(&mut bytes, &[0, offsets[0], u32::MAX, 0]);
    for (position, normal, uv) in [
        ([2.0, -3.0, 5.0], [0.1, 0.2, 0.9], [0.125, 0.25]),
        ([11.0, -3.0, 8.0], [-0.2, 0.1, 0.8], [0.375, 0.5]),
        ([2.0, 7.0, 6.0], [0.3, -0.1, 0.7], [0.625, 0.75]),
    ] {
        floats(&mut bytes, &position);
        floats(&mut bytes, &normal);
        floats(&mut bytes, &uv);
    }
    words(&mut bytes, &[0, 1, 2, 0, 0]);
    bytes
}

fn graphics_basis(point: Vec3) -> Vec3 {
    Vec3::new(point.x, point.z, -point.y)
}

// Direct coefficients for the independently read graphics Rz * Ry * Rx order.
fn graphics_rotation(point: Vec3, [heading, pitch, roll]: [f32; 3]) -> glam::DVec3 {
    // Keep the independent reference precise through scale and translation;
    // production remains f32. Round only the final expected renderer point.
    let point = point.as_dvec3();
    let (sh, ch) = f64::from(heading).sin_cos();
    let (sp, cp) = f64::from(pitch).sin_cos();
    let (sr, cr) = f64::from(roll).sin_cos();
    glam::DVec3::new(
        cp * ch * point.x + (sr * sp * ch - cr * sh) * point.y + (cr * sp * ch + sr * sh) * point.z,
        cp * sh * point.x + (sr * sp * sh + cr * ch) * point.y + (cr * sp * sh - sr * ch) * point.z,
        -sp * point.x + sr * cp * point.y + cr * cp * point.z,
    )
}

fn native_plane([a, b, c]: [Vec3; 3]) -> Vec3 {
    // EQGraphicsDX9.dll's static EQGM path stores [a,c,b] internally and
    // normalizes (p1-p2) cross (p0-p1). This determines its derived plane,
    // without identifying the native GPU culling state.
    (c - b).cross(a - c).normalize()
}

fn transformed_face(object: &ZoneObject, face: [[f32; 3]; 3]) -> [Vec3; 3] {
    face.map(|point| {
        Quat::from_array(object.rotation)
            * (Vec3::from_array(point) * Vec3::from_array(object.scale))
            + Vec3::from_array(object.translation)
    })
}

#[test]
fn zone_eqgm_plane_keeps_position_normal_and_uv_corners_paired() {
    let bytes = attributed_model();
    let dir = install(&[
        (
            "example.zon",
            &descriptor_with_placements(1, &["plane.mod"], &[]),
        ),
        ("plane.mod", &bytes),
    ]);
    let zone = load_eqg_zone(dir.path(), "example").unwrap();
    let model = &zone.models[0];
    let positions = [[2.0, 5.0, 3.0], [11.0, 8.0, 3.0], [2.0, 6.0, -7.0]];
    assert_eq!(model.collision, [positions]);
    assert_eq!(model.primitives[0].positions, positions);
    assert_eq!(
        model.primitives[0].normals,
        [[0.1, 0.9, -0.2], [-0.2, 0.8, -0.1], [0.3, 0.7, 0.1]],
    );
    assert_eq!(
        model.primitives[0].texture_coordinates,
        [[0.125, 0.25], [0.375, 0.5], [0.625, 0.75]],
    );
    assert_eq!(model.primitives[0].indices, [0, 1, 2]);
    let expected = graphics_basis(native_plane([
        Vec3::new(2.0, -3.0, 5.0),
        Vec3::new(11.0, -3.0, 8.0),
        Vec3::new(2.0, 7.0, 6.0),
    ]));
    assert!((normal(model.collision[0]) - expected).length() < 1e-6);
}

#[test]
fn zone_eqgm_native_plane_survives_the_actual_three_angle_placement() {
    let angles = [0.3, -0.2, 0.4];
    let position = Vec3::new(17.0, -11.0, 23.0);
    let bytes = attributed_model();
    let dir = install(&[
        (
            "example.zon",
            &descriptor_with_placements(
                1,
                &["plane.mod"],
                &[(0, [17.0, -11.0, 23.0, angles[0], angles[1], angles[2], 2.0])],
            ),
        ),
        ("plane.mod", &bytes),
    ]);
    let zone = load_eqg_zone(dir.path(), "example").unwrap();
    let object = &zone.objects[0];
    let raw = [
        Vec3::new(2.0, -3.0, 5.0),
        Vec3::new(11.0, -3.0, 8.0),
        Vec3::new(2.0, 7.0, 6.0),
    ];
    let expected = raw.map(|p| {
        graphics_basis((graphics_rotation(p, angles) * 2.0 + position.as_dvec3()).as_vec3())
    });
    let actual = transformed_face(object, zone.models[object.model].collision[0]);
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!(
            (actual - expected).length() < 1e-5,
            "corner actual {actual:?}, expected {expected:?}, delta {}",
            (actual - expected).length(),
        );
    }
    let expected_normal = graphics_basis(graphics_rotation(native_plane(raw), angles).as_vec3());
    let actual_normal = (actual[1] - actual[0])
        .cross(actual[2] - actual[0])
        .normalize();
    assert!(expected_normal.y > 0.0);
    assert!((actual_normal - expected_normal).length() < 1e-6);
    // The authored winding reaches the ordinary floor-side predicate unchanged.
    assert!(actual_normal.y >= 0.0);
}

#[test]
fn zone_eqgm_bone_metadata_keeps_the_unread_skeletal_order() {
    let bytes = attributed_model();
    let dir = install(&[("plane.mod", &bytes)]);
    let mut archive = PfsReader::open(File::open(dir.path().join("example.eqg")).unwrap()).unwrap();
    let mut mesh = mesh::parse(&bytes).unwrap();
    // Bone suffixes are opaque to the raw reader. Exercise staging's metadata
    // boundary without inventing a skeletal pose or a native bone record.
    mesh.bone_count = Some(1);
    let Ok(staged) = Staged::from(
        &mesh,
        MeshUse::Zone,
        &mut archive,
        &mut Vec::new(),
        &mut crate::TextureIndex::default(),
    ) else {
        panic!("valid synthetic geometry must stage");
    };
    assert_eq!(
        staged.collision,
        [[[2.0, 5.0, 3.0], [2.0, 6.0, -7.0], [11.0, 8.0, 3.0]]],
    );
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with an installed EQGZ1 Bazaar"]
fn installed_bazaar_placed_bench_keeps_native_plane_after_actual_pose() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let mut archive = PfsReader::open(File::open(directory.join("bazaar.eqg")).unwrap()).unwrap();
    let descriptor_bytes = archive.get("bazaar.zon").unwrap().unwrap();
    let descriptor = zone::parse(&descriptor_bytes).unwrap();
    assert_eq!(descriptor.version, 1);
    let definition = descriptor
        .models
        .iter()
        .position(|offset| {
            offset.is_some_and(|offset| {
                descriptor
                    .string(offset)
                    .unwrap()
                    .eq_ignore_ascii_case(b"obj_bench.mod")
            })
        })
        .unwrap();
    let model_bytes = archive.get("obj_bench.mod").unwrap().unwrap();
    let mesh = mesh::parse(&model_bytes).unwrap();
    let source = mesh
        .triangles
        .iter()
        .find(|triangle| {
            let points = triangle
                .vertex_indices
                .map(|i| Vec3::from_array(mesh.vertices[usize::try_from(i).unwrap()].position));
            let cross = (points[1] - points[0]).cross(points[2] - points[0]);
            triangle.flags & PASSABLE == 0
                && cross.length_squared() > 0.0
                && cross.normalize().z > 0.99
        })
        .unwrap();
    let raw = source
        .vertex_indices
        .map(|i| Vec3::from_array(mesh.vertices[usize::try_from(i).unwrap()].position));
    let placement = descriptor
        .placements
        .iter()
        .find(|placement| {
            placement.model_index == Some(u32::try_from(definition).unwrap())
                && placement.scale > 0.0
                && placement.rotation[1] == 0.0
                && placement.rotation[2] == 0.0
        })
        .unwrap();
    let asset = load_eqg_zone(&directory, "bazaar").unwrap();
    let model_index = asset
        .models
        .iter()
        .position(|model| model.name.eq_ignore_ascii_case("obj_bench.mod"))
        .unwrap();
    let object = asset
        .objects
        .iter()
        .find(|object| {
            object.model == model_index
                && object.translation.map(f32::to_bits)
                    == render(placement.position).map(f32::to_bits)
                && object.scale.map(f32::to_bits) == [placement.scale.to_bits(); 3]
        })
        .unwrap();
    let local = raw.map(|point| graphics_basis(point).to_array());
    let face = *asset.models[model_index]
        .collision
        .iter()
        .find(|face| face.iter().all(|point| local.contains(point)))
        .unwrap();
    let actual = transformed_face(object, face);
    let expected = raw.map(|point| {
        graphics_basis(
            (graphics_rotation(point, placement.rotation) * f64::from(placement.scale)
                + Vec3::from_array(placement.position).as_dvec3())
            .as_vec3(),
        )
    });
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!((actual - expected).length() < 1e-3);
    }
    let actual_normal = (actual[1] - actual[0])
        .cross(actual[2] - actual[0])
        .normalize();
    let expected_normal =
        graphics_basis(graphics_rotation(native_plane(raw), placement.rotation).as_vec3());
    assert!(expected_normal.y > 0.99);
    assert!(actual_normal.dot(expected_normal) > 0.9999);
    assert!(actual_normal.y > 0.0);
}
