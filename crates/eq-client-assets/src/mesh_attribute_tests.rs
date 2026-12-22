//! Malformed WLD attributes must not shift a later merged primitive.
use super::{StagedPrimitive, mesh_light, parse_wld, stage_mesh};
use crate::test_world::{Coordinates, OLD_FORMAT, WorldFile, coloured_triangle, material, palette};

fn staged(normals: u16, coordinates: u16, colors: u16, normal: [u8; 3]) -> StagedPrimitive {
    let mut file = WorldFile::new(OLD_FORMAT);
    let name = file.name("MAT_MDF");
    let mat = file.fragment(0x30, material(name, 0x8000_0001));
    let name = file.name("PAL_MP");
    let pal = file.fragment(0x31, palette(name, mat));
    let name = file.name("MESH_DMSPRITEDEF");
    let uv = Coordinates::Old([(0, 0), (256, 0), (0, 256)]);
    let mut body = coloured_triangle(name, pal, &uv, &vec![0xff12_3456; usize::from(colors)]);
    // The fixture's original three normals follow three positions and three UVs.
    body.splice(126..135, normal.repeat(usize::from(normals)));
    let coordinates_bytes: Vec<_> = [(0_i16, 0_i16), (256, 0), (0, 256), (256, 256)]
        .into_iter()
        .take(usize::from(coordinates))
        .flat_map(|(u, v)| u.to_le_bytes().into_iter().chain(v.to_le_bytes()))
        .collect();
    body.splice(114..126, coordinates_bytes);
    body[78..80].copy_from_slice(&coordinates.to_le_bytes());
    body[80..82].copy_from_slice(&normals.to_le_bytes());
    file.fragment(0x36, body);
    let world = parse_wld(&file.bytes(), "synthetic.wld").unwrap();
    let mesh = world.meshes().next().unwrap();
    let raw = world
        .doc()
        .fragment_iter::<libeq::wld::parser::DmSpriteDef2>()
        .next()
        .unwrap();
    stage_mesh(&mesh, &mesh_light(raw), Some((world.doc(), raw)))
        .unwrap()
        .remove(0)
}

#[test]
fn excess_normals_are_trimmed_before_the_next_primitive_is_merged() {
    let mut first = staged(4, 3, 0, [127, 0, 0]);
    assert_eq!(first.normals.len(), first.positions.len());
    let second = staged(3, 3, 0, [0, 0, 127]);
    let expected = second.normals.clone();
    first.append(second);
    assert_eq!(first.positions.len(), 6);
    assert_eq!(first.normals.len(), 6);
    assert_eq!(&first.normals[3..], expected);
    assert_eq!(first.indices, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn short_or_absent_normals_keep_later_vertices_and_normals_aligned() {
    for count in [0, 2] {
        let mut first = staged(count, 3, 0, [127, 0, 0]);
        assert_eq!(first.normals.len(), 3);
        assert_eq!(
            &first.normals[usize::from(count)..],
            &vec![[0.0; 3]; 3 - usize::from(count)]
        );
        let second = staged(3, 3, 0, [0, 0, 127]);
        let positions = second.positions.clone();
        let normals = second.normals.clone();
        first.append(second);
        assert_eq!(&first.positions[3..], positions);
        assert_eq!(&first.normals[3..], normals);
    }
}

#[test]
fn malformed_uv_counts_do_not_shift_the_next_primitive() {
    for count in [0, 2, 4] {
        let mut first = staged(3, count, 0, [127, 0, 0]);
        assert_eq!(first.texture_coordinates.len(), 3);
        if count < 3 {
            assert_eq!(
                &first.texture_coordinates[usize::from(count)..],
                &vec![[0.0; 2]; 3 - usize::from(count)]
            );
        }
        let second = staged(3, 3, 0, [0, 0, 127]);
        let expected = second.texture_coordinates.clone();
        first.append(second);
        assert_eq!(first.texture_coordinates.len(), 6);
        assert_eq!(&first.texture_coordinates[3..], expected);
    }
}

#[test]
fn missing_vertex_colors_are_white_and_malformed_ones_are_omitted() {
    let mut first = staged(3, 3, 0, [127, 0, 0]);
    assert_eq!(first.light, [[255; 4]; 3]);
    let second = staged(3, 3, 3, [0, 0, 127]);
    let light = second.light.clone();
    first.append(second);
    assert_eq!(first.light[3..], light);
    for count in [2, 4] {
        let mut first = staged(3, 3, count, [127, 0, 0]);
        assert_eq!(first.light, Vec::<[u8; 4]>::new());
        first.append(staged(3, 3, 3, [0, 0, 127]));
        assert_eq!(first.light, Vec::<[u8; 4]>::new());
        assert_eq!(first.normals.len(), 6);
    }
    let mut first = staged(3, 3, 3, [127, 0, 0]);
    let normals = first.normals.clone();
    let uv = first.texture_coordinates.clone();
    let light = first.light.clone();
    first.append(first.clone());
    assert_eq!(first.normals, [normals.clone(), normals].concat());
    assert_eq!(first.texture_coordinates, [uv.clone(), uv].concat());
    assert_eq!(first.light, [light.clone(), light].concat());
}
