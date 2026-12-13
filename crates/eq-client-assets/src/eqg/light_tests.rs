//! Static descriptor lights through the public explicit zone reader.
use super::*;
use libeq::pfs::PfsWriter;
use std::{
    io::Cursor,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Directory(std::path::PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "eqg-light-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read(version: u32, rows: &[(&str, [f32; 7])]) -> Result<ZoneAsset, LoadError> {
    let directory = Directory::new();
    let mut strings = Vec::new();
    let mut records = Vec::new();
    for (name, values) in rows {
        records.extend(u32::try_from(strings.len()).unwrap().to_le_bytes());
        strings.extend(name.bytes().chain([0]));
        records.extend(values.iter().flat_map(|value| value.to_le_bytes()));
    }
    let mut bytes = b"EQGZ".to_vec();
    for word in [
        version,
        u32::try_from(strings.len()).unwrap(),
        0,
        0,
        0,
        u32::try_from(rows.len()).unwrap(),
    ] {
        bytes.extend(word.to_le_bytes());
    }
    bytes.extend(strings);
    bytes.extend(records);
    let mut archive = PfsWriter::create(Cursor::new(Vec::new())).unwrap();
    archive.insert("example.zon", bytes.as_slice()).unwrap();
    std::fs::write(
        directory.0.join("example.eqg"),
        archive.finish().unwrap().into_inner(),
    )
    .unwrap();
    load_eqg_zone(&directory.0, "example")
}

const VALUES: [f32; 7] = [2.0, 3.0, 5.0, 1.0, 0.5, 0.25, 9.0];

#[test]
fn eqgz1_point_lights_keep_their_distinct_basis_color_radius_and_duplicate_rows() {
    let asset = read(
        1,
        &[
            ("LIT_duplicate", VALUES),
            ("LIT_duplicate", [-7.0, 11.0, 13.0, 0.0, 0.0, 0.0, 4.0]),
        ],
    )
    .unwrap();
    assert_eq!(
        asset.point_lights,
        [
            crate::lighting::PlacedLight {
                position: [3.0, 5.0, 2.0],
                radius: 9.0,
                rgb: [1.0, 0.5, 0.25],
                level: 1.0
            },
            crate::lighting::PlacedLight {
                position: [11.0, 13.0, -7.0],
                radius: 4.0,
                rgb: [0.0; 3],
                level: 1.0
            },
        ]
    );
    assert!(asset.primitives.is_empty());
    assert!(asset.objects.is_empty());
    assert_eq!(asset.collision, [] as [[[f32; 3]; 3]; 0]);
}

#[test]
fn eqgz1_point_lights_refuse_invalid_values_without_clamping_valid_color() {
    for (index, value) in [
        (0, f32::NAN),
        (2, f32::INFINITY),
        (3, -0.1),
        (4, f32::NAN),
        (6, 0.0),
        (6, -1.0),
        (6, f32::INFINITY),
        (6, f32::MAX),
    ] {
        let mut values = VALUES;
        values[index] = value;
        assert!(
            matches!(
                read(1, &[("LIT_test", values)]),
                Err(LoadError::Unreadable { .. })
            ),
            "index={index} value={value}"
        );
    }
    let mut bright = VALUES;
    bright[3] = 2.0;
    assert_eq!(
        read(1, &[("LIT_test", bright)]).unwrap().point_lights[0].rgb[0],
        2.0
    );
}

#[test]
fn eqgz1_point_lights_bound_versions_and_names_without_restricting_static_labels() {
    for (version, name) in [
        (2, "LIT_test"),
        (1, "ABb_mobile"),
        (1, "ABBounds"),
        (1, "x"),
        (1, ""),
    ] {
        assert!(
            matches!(
                read(version, &[(name, VALUES)]),
                Err(LoadError::Unreadable { .. })
            ),
            "{version}:{name}"
        );
    }
    assert_eq!(
        read(1, &[("Unclassified", VALUES)])
            .unwrap()
            .point_lights
            .len(),
        1
    );
    assert_eq!(
        read(1, &[]).unwrap().point_lights,
        [] as [crate::lighting::PlacedLight; 0]
    );
    assert_eq!(
        read(2, &[]).unwrap().point_lights,
        [] as [crate::lighting::PlacedLight; 0]
    );
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine EQGZ1 Bazaar assets"]
fn installed_bazaar_static_lights_keep_count_and_agree_with_an_asymmetric_lantern_landmark() {
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let asset = load_eqg_zone(&directory, "bazaar").unwrap();
    assert_eq!(asset.point_lights.len(), 237);
    assert!(
        asset
            .point_lights
            .iter()
            .all(|light| light.level.to_bits() == 1.0_f32.to_bits()
                && light.radius > 0.0
                && light.rgb.iter().all(|c| c.is_finite()))
    );
    let mut archive = PfsReader::open(File::open(directory.join("bazaar.eqg")).unwrap()).unwrap();
    let bytes = archive.get("bazaar.zon").unwrap().unwrap();
    let descriptor = zone::parse(&bytes).unwrap();
    let placement = descriptor
        .placements
        .iter()
        .find(|p| descriptor.string(p.name_offset).unwrap() == b"OBJ_lantern_69")
        .unwrap();
    let landmark = eq_client_axes::from_wld(Vec3::from_array(placement.position));
    assert!(asset.objects.iter().any(
        |object| object.translation.map(f32::to_bits) == landmark.to_array().map(f32::to_bits)
    ));
    let light = Vec3::from_array(asset.point_lights[233].position);
    assert!(light.distance(landmark) < 10.0);
    let raw = descriptor.lights[233].data.map(f32::from_bits);
    let wrong = eq_client_axes::from_wld(Vec3::new(raw[0], raw[1], raw[2]));
    assert!(wrong.distance(landmark) > 500.0);
    assert_ne!(
        asset.point_lights[0].position,
        asset.point_lights[1].position
    );
}
