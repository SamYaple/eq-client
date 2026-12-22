use super::*;
use eq_client_assets::TextureAnimation;
use std::num::NonZeroU32;
use std::time::Duration;

fn primitive(mode: MaterialMode) -> ZonePrimitive {
    ZonePrimitive {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        texture_coordinates: vec![[0.0, 0.0]; 3],
        // Both authored sides remain in the mesh; raster culling selects one.
        indices: vec![0, 1, 2, 2, 1, 0],
        texture: Some(0),
        material_mode: mode,
        light: Vec::new(),
    }
}

fn textures(images: &mut Assets<Image>) -> Vec<TextureImages> {
    texture_pair(images, true)
}

fn texture_pair(images: &mut Assets<Image>, keyed: bool) -> Vec<TextureImages> {
    create_texture_images(
        [[20, 40, 60], [60, 40, 20]]
            .into_iter()
            .map(|rgb| eq_client_assets::ZoneTexture {
                name: "synthetic.png".to_owned(),
                width: 1,
                height: 1,
                rgba8: vec![rgb[0], rgb[1], rgb[2], 255],
                color_key: keyed.then_some(rgb),
                compressed: None,
            })
            .collect(),
        "synthetic",
        images,
    )
}

#[test]
fn shares_one_image_when_the_key_clears_nothing() {
    let mut images = Assets::<Image>::default();
    let texture = |rgba8: Vec<u8>, color_key| eq_client_assets::ZoneTexture {
        name: "synthetic.dds".to_owned(),
        width: 2,
        height: 1,
        rgba8,
        color_key,
        compressed: None,
    };
    let made = create_texture_images(
        vec![
            // No texel matches the key: one image for both.
            texture(vec![9, 9, 9, 255, 1, 2, 3, 255], Some([0, 0, 0])),
            // A keyed texel that is already clear changes nothing either.
            texture(vec![0, 0, 0, 0, 1, 2, 3, 255], Some([0, 0, 0])),
            // A visible keyed texel needs its own masked image.
            texture(vec![0, 0, 0, 255, 1, 2, 3, 255], Some([0, 0, 0])),
            // Without a key (a DDS), black is just black.
            texture(vec![0, 0, 0, 255, 1, 2, 3, 255], None),
        ],
        "synthetic",
        &mut images,
    );
    assert_eq!(made[0].opaque, made[0].masked);
    assert_eq!(made[1].opaque, made[1].masked);
    assert_ne!(made[2].opaque, made[2].masked);
    assert_eq!(made[3].opaque, made[3].masked);
    assert_eq!(images.len(), 5);
    let masked = images.get(&made[2].masked).unwrap().data.as_ref().unwrap();
    assert_eq!(&masked[..8], &[0, 0, 0, 0, 1, 2, 3, 255]);
}

#[test]
fn a_compressed_texture_keeps_its_blocks_and_gains_encoded_mips() {
    let texture = eq_client_assets::ZoneTexture {
        name: "synthetic.dds".to_owned(),
        width: 8,
        height: 4,
        rgba8: [255, 0, 0, 255].repeat(32),
        color_key: None,
        compressed: Some(eq_client_assets::CompressedTexture {
            format: BlockFormat::Bc1,
            blocks: vec![9; 16],
        }),
    };
    let image = create_compressed_image(&texture, texture.compressed.as_ref().unwrap());
    assert_eq!(
        image.texture_descriptor.format,
        TextureFormat::Bc1RgbaUnormSrgb
    );
    // 8x4, 4x2, 2x1 and 1x1: the file's two blocks, then one block each.
    assert_eq!(image.texture_descriptor.mip_level_count, 4);
    let data = image.data.as_ref().unwrap();
    assert_eq!(data.len(), 16 + 3 * 8);
    assert_eq!(&data[..16], &[9; 16]);
    // The encoded levels are the decoded red, not the file's bytes.
    assert_ne!(&data[16..24], &[9; 8]);
}

#[test]
fn masks_only_textures_a_masked_or_additive_draw_shows() {
    let draw = |texture, mode| ZonePrimitive {
        texture: Some(texture),
        ..primitive(mode)
    };
    let animation = TextureAnimation {
        frames: vec![4, 5],
        frame_millis: NonZeroU32::new(100).unwrap(),
        skip_frames: false,
    };
    let opaque = draw(0, MaterialMode::Opaque);
    let blended = draw(1, MaterialMode::Blended(BlendOpacity::Half));
    let masked = draw(2, MaterialMode::Masked);
    let additive = draw(3, MaterialMode::Additive);
    let animated = draw(4, MaterialMode::Masked);
    let used = masked_texture_use(
        7,
        [
            (&opaque, None),
            (&blended, None),
            (&masked, None),
            (&additive, None),
            (&animated, Some(&animation)),
        ],
    );
    assert_eq!(used, [false, false, true, true, true, true, false]);

    // A texture no masked draw shows keeps one image, keyed texel or not.
    let mut images = Assets::<Image>::default();
    let keyed = || eq_client_assets::ZoneTexture {
        name: "synthetic.bmp".to_owned(),
        width: 1,
        height: 1,
        rgba8: vec![0, 0, 0, 255],
        color_key: Some([0, 0, 0]),
        compressed: None,
    };
    let made = create_texture_images_masking(
        vec![keyed(), keyed()],
        "synthetic",
        Some(&[false, true]),
        &mut images,
    );
    assert_eq!(made[0].opaque, made[0].masked);
    assert_ne!(made[1].opaque, made[1].masked);
}

fn authored(double_sided: bool) -> TerrainMaterial {
    TerrainMaterial {
        double_sided,
        animation: Some(TextureAnimation {
            frames: vec![0, 1, 0],
            frame_millis: NonZeroU32::new(100).unwrap(),
            skip_frames: false,
        }),
        blend: None,
        glows: false,
    }
}

#[test]
fn water_stays_opaque_when_replacement_frames_need_a_separate_mask() {
    let mut images = Assets::default();
    let mut materials = Assets::default();
    let original = texture_pair(&mut images, false);
    let replacement = textures(&mut images);
    let mut source = authored(false);
    let animation = source.animation.as_ref().unwrap();
    let make = |set: &[TextureImages], materials: &mut Assets<StandardMaterial>| {
        let draw = create_material(MaterialMode::Masked, Some(&set[0]), materials, true);
        let sequence =
            material_animation(animation, MaterialMode::Masked, set, &draw, materials).unwrap();
        let (water, interval) = opaque_frames(Some(0), Some(&source), set);
        assert_eq!(interval, Some(animation.frame_millis));
        assert_eq!(water.len(), animation.frames.len());
        for (frame, index) in animation.frames.iter().copied().enumerate() {
            assert_eq!(water[frame], set[index].opaque);
            assert_eq!(sequence.frames[frame], set[index].masked);
        }
        (draw, water)
    };
    let (active, old_water) = make(&original, &mut materials);
    let (staged, new_water) = make(&replacement, &mut materials);
    assert_ne!(old_water, new_water);
    let first = |draw: &Handle<StandardMaterial>| {
        materials
            .get(draw)
            .unwrap()
            .base_color_texture
            .as_ref()
            .unwrap()
            .id()
    };
    assert_eq!(first(&active), old_water[0].id());
    assert_ne!(first(&staged), new_water[0].id());
    assert_eq!(first(&staged), replacement[0].masked.id());

    // An incomplete sequence still falls back as a whole, even for a keyed image.
    source.animation.as_mut().unwrap().frames.push(2);
    assert_eq!(
        opaque_frames(Some(1), Some(&source), &replacement),
        (vec![replacement[1].opaque.clone()], None)
    );
    assert_eq!(
        opaque_frames(None, Some(&source), &replacement),
        (vec![], None)
    );
}

#[test]
fn terrain_preserves_authored_sides_geometry_and_blend_modes() {
    let mut images = Assets::<Image>::default();
    let textures = textures(&mut images);
    for texture in &textures {
        assert_eq!(
            images.get(&texture.opaque).unwrap().data.as_ref().unwrap()[3],
            255
        );
        assert_eq!(
            images.get(&texture.masked).unwrap().data.as_ref().unwrap()[3],
            0
        );
    }
    let mut meshes = Assets::<Mesh>::default();
    let mut materials = Assets::<StandardMaterial>::default();
    for (mode, alpha) in [
        (MaterialMode::Opaque, AlphaMode::Opaque),
        (MaterialMode::Masked, AlphaMode::Mask(0.5)),
        (MaterialMode::Blended(BlendOpacity::Half), AlphaMode::Blend),
        (MaterialMode::Additive, AlphaMode::Add),
    ] {
        for double_sided in [false, true] {
            let draws = create_terrain_primitives(
                vec![primitive(mode)],
                &[authored(double_sided)],
                &textures,
                &mut meshes,
                &mut materials,
            );
            let draw = &draws[0];
            let material = materials.get(&draw.material).unwrap();
            assert_eq!(material.double_sided, double_sided);
            assert_eq!(material.cull_mode, (!double_sided).then_some(Face::Back));
            assert_eq!(material.alpha_mode, alpha);
            let mesh = meshes.get(&draw.mesh).unwrap();
            assert_eq!(mesh.indices().unwrap().len(), 6);
            let frames = &draw.animation.as_ref().unwrap().frames;
            let masked = matches!(mode, MaterialMode::Masked | MaterialMode::Additive);
            let expected = if masked {
                &textures[1].masked
            } else {
                &textures[1].opaque
            };
            assert_eq!(&frames[1], expected);
        }
    }
}

#[test]
fn empty_primitives_do_not_shift_the_source_material_metadata() {
    let mut empty = primitive(MaterialMode::Opaque);
    empty.indices.clear();
    let mut materials = Assets::<StandardMaterial>::default();
    let draws = create_terrain_primitives(
        vec![empty, primitive(MaterialMode::Opaque)],
        &[authored(true), authored(false)],
        &[],
        &mut Assets::<Mesh>::default(),
        &mut materials,
    );
    assert_eq!(draws.len(), 1);
    assert_eq!(
        materials.get(&draws[0].material).unwrap().cull_mode,
        Some(Face::Back)
    );
    // The invalid texture references keep this material still.
    assert!(draws[0].animation.is_none());
}

#[test]
fn delayed_updates_respect_no_skip_keep_material_state_and_end_with_the_entity() {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Update, animate_terrain);
    let mut images = Assets::<Image>::default();
    let textures = textures(&mut images);
    let mut draws = create_terrain_primitives(
        vec![primitive(MaterialMode::Blended(BlendOpacity::Half))],
        &[authored(false)],
        &textures,
        &mut Assets::<Mesh>::default(),
        &mut app.world_mut().resource_mut::<Assets<StandardMaterial>>(),
    );
    let draw = draws.pop().unwrap();
    let entity = app
        .world_mut()
        .spawn((MeshMaterial3d(draw.material), draw.animation.unwrap()))
        .id();
    let mut seen = Vec::new();
    for (delta, expected) in [(100, 0), (1, 1), (250, 0), (100, 0), (1, 0), (1000, 1)] {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(delta));
        app.update();
        let handle = app
            .world()
            .get::<MeshMaterial3d<StandardMaterial>>(entity)
            .unwrap()
            .0
            .clone();
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        let material = materials.get(&handle).unwrap();
        assert_eq!(
            material.base_color_texture,
            Some(textures[expected].opaque.clone())
        );
        assert_eq!(material.alpha_mode, AlphaMode::Blend);
        assert_eq!(material.cull_mode, Some(Face::Back));
        assert!(!material.double_sided);
        assert!((material.base_color.alpha() - 0.5).abs() < f32::EPSILON);
        seen.push(handle);
    }
    // The surface swaps between materials, and no material changes:
    // the renderer would prepare a changed one again.
    let materials = app.world().resource::<Assets<StandardMaterial>>();
    assert_eq!(materials.len(), 2);
    assert_ne!(seen[0], seen[1]);
    assert_eq!(
        materials.get(&seen[0]).unwrap().base_color_texture,
        Some(textures[0].opaque.clone())
    );
    app.world_mut().despawn(entity);
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(100));
    app.update();
    let mut terrain = app.world_mut().query::<&TerrainAnimation>();
    assert_eq!(terrain.iter(app.world()).count(), 0);
}

#[test]
fn still_surfaces_of_a_material_merge_in_their_cell_and_keep_their_place() {
    let mut images = Assets::<Image>::default();
    let textures = textures(&mut images);
    let mut meshes = Assets::<Mesh>::default();
    let mut materials = Assets::<StandardMaterial>::default();
    let moved = |mode, x: f32| {
        let mut primitive = primitive(mode);
        for position in &mut primitive.positions {
            position[0] += x;
        }
        primitive
    };
    let still = TerrainMaterial {
        double_sided: false,
        animation: None,
        blend: None,
        glows: false,
    };
    let draws = create_merged_terrain(
        vec![
            moved(MaterialMode::Opaque, 0.0),
            moved(MaterialMode::Blended(BlendOpacity::Half), 0.0),
            moved(MaterialMode::Opaque, 10.0),
            // Water, the only surface of its kind.
            moved(MaterialMode::Opaque, 20.0),
            // Another cell.
            moved(MaterialMode::Opaque, 300.0),
            // Animated.
            moved(MaterialMode::Opaque, 30.0),
            moved(MaterialMode::Opaque, 40.0),
        ],
        &[
            still.clone(),
            still.clone(),
            still.clone(),
            still.clone(),
            still.clone(),
            authored(false),
            still,
        ],
        (&[0, 0, 0, 1], Some(TERRAIN_CELL)),
        &textures,
        (&mut meshes, &mut materials),
    );
    assert_eq!(draws.len(), 7);
    let merged = &draws[0].mesh;
    let parts: Vec<_> = draws
        .iter()
        .map(|draw| (&draw.mesh == merged, draw.offset, draw.spawn))
        .collect();
    assert_eq!(
        parts,
        [
            (true, 0, true),
            (false, 0, true),
            (true, 3, false),
            (false, 0, true),
            (false, 0, true),
            (false, 0, true),
            (true, 6, false),
        ]
    );
    let mesh = meshes.get(merged).unwrap();
    assert_eq!(mesh.count_vertices(), 9);
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("positions");
    };
    // The third surface's first vertex, where its draw says it starts.
    assert_eq!(positions[3], [10.0, 0.0, 0.0]);
    let Some(Indices::U32(indices)) = mesh.indices() else {
        panic!("indices");
    };
    assert_eq!(indices[6..12], [3, 4, 5, 5, 4, 3]);
    // Five meshes for seven surfaces.
    assert_eq!(meshes.len(), 5);
}

#[test]
fn liquid_surfaces_merge_by_kind_in_any_blend_and_animated_ones_by_pace() {
    let mut images = Assets::<Image>::default();
    let textures = textures(&mut images);
    let mut meshes = Assets::<Mesh>::default();
    let mut materials = Assets::<StandardMaterial>::default();
    let moved = |mode, x: f32| {
        let mut primitive = primitive(mode);
        for position in &mut primitive.positions {
            position[0] += x;
        }
        primitive
    };
    let half = MaterialMode::Blended(BlendOpacity::Half);
    let still = TerrainMaterial {
        double_sided: false,
        animation: None,
        blend: None,
        glows: false,
    };
    let mut slower = authored(false);
    slower.animation.as_mut().unwrap().frame_millis = NonZeroU32::new(200).unwrap();
    let draws = create_merged_terrain(
        vec![
            // Two blended water sheets merge; a blended sheet of
            // ordinary terrain does not.
            moved(half, 0.0),
            moved(half, 10.0),
            moved(half, 20.0),
            // Lava of the same look keeps to itself.
            moved(half, 30.0),
            // Two animated water sheets in step merge; a slower one
            // stays alone.
            moved(MaterialMode::Opaque, 40.0),
            moved(MaterialMode::Opaque, 50.0),
            moved(MaterialMode::Opaque, 60.0),
        ],
        &[
            still.clone(),
            still.clone(),
            still.clone(),
            still,
            authored(false),
            authored(false),
            slower,
        ],
        (&[1, 1, 0, 2, 1, 1, 1], Some(TERRAIN_CELL)),
        &textures,
        (&mut meshes, &mut materials),
    );
    let parts: Vec<_> = draws
        .iter()
        .map(|draw| (draw.offset, draw.spawn, draw.animation.is_some()))
        .collect();
    assert_eq!(
        parts,
        [
            (0, true, false),
            (3, false, false),
            (0, true, false),
            (0, true, false),
            (0, true, true),
            (3, false, true),
            (0, true, true),
        ]
    );
    assert_eq!(draws[0].mesh, draws[1].mesh);
    assert_eq!(draws[4].mesh, draws[5].mesh);
    assert_ne!(draws[0].mesh, draws[4].mesh);
    // Five meshes for seven surfaces.
    assert_eq!(meshes.len(), 5);
}

#[test]
fn surfaces_alike_share_one_material() {
    let mut images = Assets::<Image>::default();
    let textures = textures(&mut images);
    let mut materials = Assets::<StandardMaterial>::default();
    let still = TerrainMaterial {
        double_sided: false,
        animation: None,
        blend: None,
        glows: false,
    };
    let draws = create_terrain_primitives(
        vec![
            primitive(MaterialMode::Opaque),
            primitive(MaterialMode::Opaque),
            primitive(MaterialMode::Masked),
            primitive(MaterialMode::Opaque),
        ],
        &[still.clone(), still.clone(), still, authored(true)],
        &textures,
        &mut Assets::<Mesh>::default(),
        &mut materials,
    );
    assert_eq!(draws[0].material, draws[1].material);
    assert_ne!(draws[0].material, draws[2].material);
    assert_ne!(draws[0].material, draws[3].material);
    // Opaque one-sided, masked one-sided, and the two frames two-sided.
    assert_eq!(materials.len(), 4);
}

#[test]
fn texture_skipping_is_explicit_and_keeps_the_authored_deadline_phase() {
    let mut images = Assets::<Image>::default();
    let textures = textures(&mut images);
    let mut source = authored(false);
    source.animation.as_mut().unwrap().skip_frames = true;
    let mut draws = create_terrain_primitives(
        vec![primitive(MaterialMode::Opaque)],
        &[source],
        &textures,
        &mut Assets::<Mesh>::default(),
        &mut Assets::<StandardMaterial>::default(),
    );
    let mut animation = draws.pop().unwrap().animation.unwrap();
    let advance = |animation: &mut TerrainAnimation, millis| {
        animation
            .advance(Duration::from_millis(millis))
            .map(|frame| animation.frames[frame].clone())
    };
    assert!(advance(&mut animation, 100).is_none());
    assert_eq!(advance(&mut animation, 1), Some(textures[1].opaque.clone()));
    assert_eq!(
        advance(&mut animation, 249),
        Some(textures[0].opaque.clone())
    );
    assert_eq!(animation.next_frame_millis, 400);
    assert!(advance(&mut animation, 50).is_none());
    assert_eq!(advance(&mut animation, 1), Some(textures[1].opaque.clone()));
    // The program's large-delay path uses division above sixteen intervals.
    assert_eq!(
        advance(&mut animation, 1700),
        Some(textures[0].opaque.clone())
    );
    assert_eq!(animation.next_frame_millis, 2200);
}
