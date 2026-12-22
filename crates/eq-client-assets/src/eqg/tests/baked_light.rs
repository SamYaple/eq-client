//! The light baked into an EQG's ground and placed models.
use super::*;
use crate::SurfaceLight;

/// A list of colours, each stored blue first.
fn listed(colours: &[[u8; 4]]) -> Vec<u8> {
    let mut bytes = b"EQGP".to_vec();
    words(&mut bytes, &[u32::try_from(colours.len()).unwrap()]);
    bytes.extend(stored(colours).iter().flat_map(|word| word.to_le_bytes()));
    bytes
}

fn stored(colours: &[[u8; 4]]) -> Vec<u32> {
    let word =
        |[red, green, blue, alpha]: &[u8; 4]| u32::from_le_bytes([*blue, *green, *red, *alpha]);
    colours.iter().map(word).collect()
}

/// One colour for each of a mesh's vertices, told apart by the red.
fn colours<const N: usize>(first: u8) -> [[u8; 4]; N] {
    std::array::from_fn(|index| [first + u8::try_from(index).unwrap(), 20, 30, 40])
}

fn red(light: &[[u8; 4]]) -> Vec<u8> {
    assert!(light.iter().all(|colour| colour[1..] == [20, 30, 40]));
    light.iter().map(|colour| colour[0]).collect()
}

const PLACED: (u32, [f32; 7]) = (1, [1.0, 2.0, 3.0, 0.0, 0.0, 0.0, 1.0]);

/// A version 2 descriptor of one ground and one placed model, each record
/// holding its own colours.
fn holding(ground: &[u32], model: &[u32]) -> Vec<u8> {
    let (table, at) = strings(&["ground.ter", "tree.mod", "Tree01"]);
    let mut bytes = b"EQGZ".to_vec();
    let length = u32::try_from(table.len()).unwrap();
    words(&mut bytes, &[2, length, 2, 2, 0, 0]);
    bytes.extend(&table);
    words(&mut bytes, &at[..2]);
    for (index, list) in [(0, ground), (1, model)] {
        words(&mut bytes, &[index, at[2]]);
        floats(&mut bytes, &PLACED.1);
        words(&mut bytes, &[u32::try_from(list.len()).unwrap()]);
        words(&mut bytes, list);
    }
    bytes
}

#[test]
fn a_list_in_the_archive_colours_the_ground_and_each_placement_s_own_model() {
    let zon = descriptor_with_placements(1, &["ground.ter", "tree.mod"], &[PLACED]);
    let read = |ground: &[[u8; 4]], model: &[[u8; 4]]| {
        let dir = install(&[
            ("example.zon", &zon),
            ("ground.ter", &mesh(*b"EQGT")),
            ("tree.mod", &mesh(*b"EQGM")),
            ("wall.dds", &texture()),
            ("ground.lit", &listed(ground)),
            ("tree01.lit", &listed(model)),
        ]);
        load_eqg_zone(dir.path(), "example").unwrap()
    };
    let zone = read(&colours::<4>(1), &colours::<4>(101));
    assert_eq!(zone.surface_light, SurfaceLight::Eqg);
    // Each vertex drawn takes the colour of the mesh's vertex behind it. The
    // mesh has two materials, and its faces are 0 1 2 and 0 2 3 of the first
    // and 0 1 3 of the second.
    let ground: Vec<_> = zone
        .primitives
        .iter()
        .map(|part| red(&part.light))
        .collect();
    assert_eq!(ground, [vec![1, 2, 3, 1, 3, 4], vec![1, 2, 4]]);
    // A placement's colours run on over its model's primitives, and the model
    // itself has none.
    let own = zone.objects[0].light.as_deref().unwrap();
    let model = &zone.models[0].primitives;
    assert_eq!(
        own.len(),
        model.iter().map(|part| part.positions.len()).sum()
    );
    assert!(model.iter().all(|part| part.light.is_empty()));
    let reds = red(own);
    assert!(reds.iter().all(|red| (101..=104).contains(red)));
    for (corner, red) in model.iter().flat_map(|part| &part.positions).zip(&reds) {
        // The mesh's vertices are the origin and a point along each axis.
        let vertex = [101, 102, 103, 104]
            .into_iter()
            .zip([
                [0.0; 3],
                [10.0, 0.0, 0.0],
                [0.0, 20.0, 0.0],
                [0.0, 0.0, 30.0],
            ])
            .find(|(_, position)| {
                super::super::render(*position).map(f32::to_bits) == corner.map(f32::to_bits)
            });
        assert_eq!(vertex.unwrap().0, *red);
    }

    // A list of another length is no list, and without the ground's the zone
    // is lit as before.
    let zone = read(&colours::<3>(1), &colours::<5>(101));
    assert_eq!(zone.surface_light, SurfaceLight::Classic);
    assert!(zone.primitives.iter().all(|part| part.light.is_empty()));
    assert!(zone.objects[0].light.is_none());
}

#[test]
fn a_descriptor_beside_the_archive_holds_the_colours_itself() {
    let dir = install(&[
        ("ground.ter", &mesh(*b"EQGT")),
        ("tree.mod", &mesh(*b"EQGM")),
        ("wall.dds", &texture()),
        // The archive's own lists are not looked at.
        ("ground.lit", &listed(&colours::<4>(201))),
    ]);
    let zon = holding(&stored(&colours::<4>(1)), &stored(&colours::<4>(101)));
    std::fs::write(dir.path().join("example.zon"), zon).unwrap();
    let zone = load_eqg_zone(dir.path(), "example").unwrap();
    assert_eq!(zone.surface_light, SurfaceLight::Eqg);
    assert_eq!(red(&zone.primitives[1].light), [1, 2, 4]);
    let own = red(zone.objects[0].light.as_deref().unwrap());
    assert!(own.iter().all(|red| (101..=104).contains(red)));
}

#[test]
fn the_blended_ground_is_split_by_squares_once_it_has_light() {
    let zon = descriptor_with_placements(1, &["ground.ter"], &[]);
    let ground = blended_ground(true);
    let light = listed(&colours::<3>(1));
    let read = |more: &[(&str, &[u8])]| {
        let picture = texture();
        let mut files: Vec<(&str, &[u8])> = vec![("example.zon", &zon), ("ground.ter", &ground)];
        for name in ["wall.dds", "rock.dds", "coverage.dds"] {
            files.push((name, &picture));
        }
        files.extend(more);
        load_eqg_zone(install(&files).path(), "example").unwrap()
    };
    let (plain, lit) = (read(&[]), read(&[("ground.lit", &light)]));
    // One small face stays one piece, as it was but for its light.
    assert_eq!(lit.primitives.len(), 1);
    assert_eq!(lit.primitives[0].positions, plain.primitives[0].positions);
    assert_eq!(red(&lit.primitives[0].light), [1, 2, 3]);
    assert_eq!(lit.terrain_materials.len(), 1);

    let face = |x: f32| [[x, 0.0, 0.0], [x + 9.0, 0.0, 0.0], [x, 0.0, 9.0]];
    let wide = ZonePrimitive {
        positions: [face(10.0), face(300.0), face(20.0)].concat(),
        normals: vec![[0.0, 1.0, 0.0]; 9],
        texture_coordinates: vec![[0.0; 2]; 9],
        indices: (0..9).collect(),
        light: colours::<9>(1).to_vec(),
        ..plain.primitives[0].clone()
    };
    let pieces: Vec<_> = super::super::squares(&wide)
        .map(|corners| wide.only(&corners))
        .collect();
    let reds: Vec<_> = pieces.iter().map(|piece| red(&piece.light)).collect();
    assert_eq!(reds, [vec![1, 2, 3, 7, 8, 9], vec![4, 5, 6]]);
    assert_eq!(pieces[1].positions, face(300.0));
    assert_eq!(pieces[1].indices, [0, 1, 2]);
}

/// Four faces a thousand units apart, alternately of a wall and of lava.
fn caves() -> Vec<u8> {
    let (table, at) = strings(&["Wall", "Opaque_MaxCB1.fx", "Lava", "Opaque_MaxLava.fx"]);
    let mut bytes = b"EQGT".to_vec();
    words(
        &mut bytes,
        &[1, u32::try_from(table.len()).unwrap(), 2, 12, 4],
    );
    bytes.extend(&table);
    words(&mut bytes, &[0, at[0], at[1], 0, 1, at[2], at[3], 0]);
    for far in [0.0, 1000.0, 2000.0, 3000.0] {
        for [x, y] in [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]] {
            floats(&mut bytes, &[far + x, y, 5.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        }
    }
    for face in 0..4 {
        words(
            &mut bytes,
            &[face * 3, face * 3 + 1, face * 3 + 2, face % 2, 0],
        );
    }
    bytes
}

#[test]
fn walls_across_the_zone_are_split_and_lava_stays_whole_without_light() {
    let zon = descriptor_with_placements(1, &["caves.ter", "more.ter"], &[]);
    let (caves, more) = (caves(), mesh(*b"EQGT"));
    let (light, short) = (listed(&colours::<12>(1)), listed(&colours::<3>(1)));
    let dir = install(&[
        ("example.zon", &zon),
        ("caves.ter", &caves),
        ("caves.lit", &light),
        ("more.ter", &more),
        ("more.lit", &short),
        ("wall.dds", &texture()),
    ]);
    let zone = load_eqg_zone(dir.path(), "example").unwrap();
    let glows: Vec<_> = zone
        .terrain_materials
        .iter()
        .map(|material| material.glows)
        .collect();
    assert_eq!(glows, [false, false, true, false, false]);
    assert_eq!(red(&zone.primitives[0].light), [1, 2, 3]);
    assert_eq!(red(&zone.primitives[1].light), [7, 8, 9]);
    assert_eq!(zone.primitives[2].positions.len(), 6);
    assert_eq!(zone.primitives[2].light, [] as [[u8; 4]; 0]);
    // A ground mesh whose list doesn't fit is dark, not lava.
    for part in &zone.primitives[3..] {
        assert_eq!(
            part.light,
            vec![[0x1f, 0x1f, 0x1f, 0]; part.positions.len()]
        );
    }
}
