//! Complete synthetic archives exercise object palettes, shared names and posing.
use super::{bitmap, png, words};
use crate::{
    MaterialMode, ZoneAsset,
    actors::{ActorAsset, load_installed_actor},
    load_zone, load_zone_collision,
    test_world::{OLD_FORMAT, WorldFile, material, mesh, palette_of, write_archive},
};

#[derive(Clone, Copy)]
enum Incomplete {
    MissingImage,
    Layered,
    NoInterval,
    ZeroInterval,
    CurrentFrame,
}

fn actor(world: &mut WorldFile, name: &str, sprite: i32) {
    let name = world.name(name);
    world.fragment(
        0x14,
        words(&[
            name.cast_unsigned(),
            0,
            0,
            0,
            1,
            0,
            sprite.cast_unsigned(),
            0,
        ]),
    );
}

fn object_world(incomplete: Option<Incomplete>) -> Vec<u8> {
    model_world(incomplete, "TWO_ACTORDEF")
}

fn model_world(incomplete: Option<Incomplete>, second: &str) -> Vec<u8> {
    let mut world = WorldFile::new(OLD_FORMAT);
    let a = bitmap(&mut world, &["a.png"]);
    let b = bitmap(&mut world, &["b.png"]);
    let c = bitmap(
        &mut world,
        if matches!(incomplete, Some(Incomplete::Layered)) {
            &["c.png", "a.png"]
        } else {
            &["c.png"]
        },
    );
    let name = world.name("STATIC_MDF");
    let solid = world.fragment(0x30, material(name, 0x8000_0001));
    let name = world.name("HIDDEN_MDF");
    let hidden = world.fragment(0x30, material(name, 0x8000_0000));
    let mut sprites = Vec::new();
    for (index, frames) in [[a, b, a, c], [a, c, b, a]].into_iter().enumerate() {
        let flags = 0x1a
            | if index == 1 { 0x40 } else { 0 }
            | if index == 0 && matches!(incomplete, Some(Incomplete::CurrentFrame)) {
                0x20
            } else {
                0
            };
        let timed = index != 0 || !matches!(incomplete, Some(Incomplete::NoInterval));
        let flags = if timed { flags } else { flags & !0x10 };
        let mut body = words(&[0, flags, 4]);
        if flags & 0x20 != 0 {
            body.extend(1_u32.to_le_bytes());
        }
        if timed {
            let interval = if index == 0 && matches!(incomplete, Some(Incomplete::ZeroInterval)) {
                0
            } else if index == 0 {
                100_u32
            } else {
                200
            };
            body.extend(interval.to_le_bytes());
        }
        body.extend(frames.into_iter().flat_map(i32::to_le_bytes));
        let texture = world.fragment(4, body);
        let reference = world.fragment(5, words(&[0, texture.cast_unsigned(), 0]));
        // Identical names must not substitute another palette's interval or frames.
        let name = world.name("SAME_MDF");
        let mut body = material(name, 0x8000_000b);
        body[24..28].copy_from_slice(&reference.to_le_bytes());
        let animated = world.fragment(0x30, body);
        let name = world.name("SAME_MP");
        let palette = world.fragment(0x31, palette_of(name, &[hidden, solid, animated]));
        let name = world.name("SAME_DMSPRITEDEF");
        let mesh = world.fragment(
            0x36,
            mesh(
                name,
                palette,
                &[[0, 0, 0], [1, 0, 0], [0, 1, 0]],
                &[[0, 1, 2]; 3],
                &[(1, 0), (1, 1), (1, 2)],
                &[],
            ),
        );
        let sprite = world.fragment(0x2d, words(&[0, mesh.cast_unsigned(), 0]));
        actor(
            &mut world,
            if index == 0 { "ONE_ACTORDEF" } else { second },
            sprite,
        );
        sprites.push(sprite);
    }
    // Two rigid bone meshes, each referencing its own same-named material.
    let name = world.name("POSED_HS_DEF");
    let mut body = words(&[name.cast_unsigned(), 0, 2, 0]);
    for sprite in sprites {
        body.extend(words(&[0, 0, 0, sprite.cast_unsigned(), 0]));
    }
    let skeleton = world.fragment(0x10, body);
    let sprite = world.fragment(0x11, words(&[0, skeleton.cast_unsigned(), 0]));
    actor(&mut world, "POSED_ACTORDEF", sprite);
    world.bytes()
}

fn load(label: &str, incomplete: Option<Incomplete>) -> (ZoneAsset, ActorAsset) {
    let directory = std::env::temp_dir().join(format!(
        "eq-object-animation-{label}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let mut placements = WorldFile::new(OLD_FORMAT);
    for name in ["ONE_ACTORDEF", "TWO_ACTORDEF", "POSED_ACTORDEF"] {
        let name = placements.name(name);
        let mut body = words(&[0, name.cast_unsigned(), 2, 0]);
        body.extend([0_u8; 28]);
        body.extend(0_u32.to_le_bytes());
        placements.fragment(0x15, body);
    }
    write_archive(
        &directory,
        "test.s3d",
        &[
            ("test.wld", WorldFile::new(OLD_FORMAT).bytes()),
            ("objects.wld", placements.bytes()),
        ],
    );
    let objects = object_world(incomplete);
    let mut textures = vec![
        ("a.png", png([30, 60, 90, 255])),
        ("b.png", png([90, 60, 30, 255])),
    ];
    if !matches!(incomplete, Some(Incomplete::MissingImage)) {
        textures.push(("c.png", png([40, 80, 120, 255])));
    }
    let mut files = textures.clone();
    files.push(("test_obj.wld", objects.clone()));
    write_archive(&directory, "test_obj.s3d", &files);
    textures.push(("test_chr.wld", objects));
    write_archive(&directory, "test_chr.s3d", &textures);
    let zone = load_zone(&directory, "test").unwrap();
    let collision = load_zone_collision(&directory, "test").unwrap();
    assert!(collision.textures.is_empty() && collision.terrain_materials.is_empty());
    assert_eq!(collision.objects.len(), zone.objects.len());
    for (solid, whole) in collision.models.iter().zip(&zone.models) {
        assert_eq!(solid.collision, whole.collision);
        assert!(solid.materials.is_empty() && solid.primitives.is_empty());
    }
    let actor = load_installed_actor(&directory, "test", "ONE").unwrap();
    std::fs::remove_dir_all(directory).unwrap();
    (zone, actor)
}

#[test]
fn object_palettes_keep_their_own_frames_and_intervals_through_static_and_posed_loading() {
    let (zone, actor) = load("identity", None);
    assert_eq!(zone.objects.len(), 3);
    for (name, interval, order, skip) in [
        ("ONE_ACTORDEF", 100, [0, 1, 0, 2], false),
        ("TWO_ACTORDEF", 200, [0, 2, 1, 0], true),
    ] {
        let model = zone.models.iter().find(|model| model.name == name).unwrap();
        assert_eq!(model.materials.len(), 2);
        assert!(model.materials[0].animation.is_none());
        assert_eq!(model.primitives[1].material_mode, MaterialMode::Additive);
        let animation = model.materials[1].animation.as_ref().unwrap();
        assert_eq!(animation.frame_millis.get(), interval);
        assert_eq!(animation.skip_frames, skip);
        let colors = [[30, 60, 90, 255], [90, 60, 30, 255], [40, 80, 120, 255]];
        let actual: Vec<_> = animation
            .frames
            .iter()
            .map(|&index| zone.textures[index].rgba8[..4].to_vec())
            .collect();
        assert_eq!(actual, order.map(|index| colors[index].to_vec()));
    }
    let posed = zone
        .models
        .iter()
        .find(|model| model.name == "POSED_ACTORDEF")
        .unwrap();
    let intervals: Vec<_> = posed
        .materials
        .iter()
        .filter_map(|material| material.animation.as_ref().map(|a| a.frame_millis.get()))
        .collect();
    assert_eq!(intervals, [100, 200]);
    // Named carrier/boat actors retain metadata in the shared loader too.
    assert_eq!(
        actor.model.materials[1]
            .animation
            .as_ref()
            .unwrap()
            .frame_millis
            .get(),
        100
    );
}

#[test]
fn incomplete_object_sequences_retain_the_initial_texture_without_guessing_timing() {
    for (label, incomplete) in [
        ("missing", Incomplete::MissingImage),
        ("layered", Incomplete::Layered),
        ("untimed", Incomplete::NoInterval),
        ("zero", Incomplete::ZeroInterval),
        ("current", Incomplete::CurrentFrame),
    ] {
        let (zone, _) = load(label, Some(incomplete));
        let model = zone
            .models
            .iter()
            .find(|m| m.name == "ONE_ACTORDEF")
            .unwrap();
        assert!(model.materials[1].animation.is_none());
        let texture = model.primitives[1].texture.unwrap();
        assert_eq!(&zone.textures[texture].rgba8[..4], [30, 60, 90, 255]);
    }
}

fn overlapping_archives() -> crate::graphics_packs::tests::Installation {
    let dir = crate::graphics_packs::tests::Installation::new();
    let mut placements = WorldFile::new(OLD_FORMAT);
    let name = placements.name("ONE_ACTORDEF");
    let mut body = words(&[0, name.cast_unsigned(), 2, 0]);
    body.extend([0_u8; 28]);
    body.extend(0_u32.to_le_bytes());
    placements.fragment(0x15, body);
    write_archive(
        &dir.0,
        "test.s3d",
        &[
            ("test.wld", super::world(0, Some(120), false, false)),
            ("objects.wld", placements.bytes()),
            ("a.png", png([1, 0, 0, 255])),
            ("b.png", png([2, 0, 0, 255])),
        ],
    );
    write_archive(
        &dir.0,
        "test_obj.s3d",
        &[
            ("test_obj.wld", object_world(None)),
            ("a.png", png([3, 0, 0, 255])),
            ("b.png", png([4, 0, 0, 255])),
            ("c.png", png([5, 0, 0, 255])),
        ],
    );
    dir
}

#[test]
fn zone_pack_keeps_terrain_and_object_animation_members_in_their_own_archives() {
    let dir = overlapping_archives();
    dir.put(
        "one/test.s3d",
        &crate::test_world::archive(&[("test.wld", vec![0]), ("a.png", png([6, 0, 0, 255]))]),
    );
    dir.put("two/test_obj.s3d/b.png", &png([7, 0, 0, 255]));
    dir.put("two/test.s3d/a.png", &png([8, 0, 0, 255]));
    let solid = load_zone_collision(&dir.0, "test").unwrap();
    for (ids, a) in [(["one", "two"], 8), (["two", "one"], 6)] {
        let zone = crate::load_zone_with_graphics(
            &dir.0,
            "test",
            crate::ZoneLayout::Classic,
            &ids.map(str::to_owned),
        )
        .unwrap();
        assert_eq!(zone.collision, solid.collision);
        assert_eq!(zone.objects.len(), 1);
        let object = zone
            .models
            .iter()
            .find(|m| m.name == "ONE_ACTORDEF")
            .unwrap();
        assert_eq!(
            object.collision,
            solid
                .models
                .iter()
                .find(|m| m.name == "ONE_ACTORDEF")
                .unwrap()
                .collision
        );
        let red = |i: &usize| zone.textures[*i].rgba8[0];
        let terrain = &zone.terrain_materials[0].animation.as_ref().unwrap().frames;
        let model = &object.materials[1].animation.as_ref().unwrap().frames;
        assert_eq!(terrain.iter().map(red).collect::<Vec<_>>(), [a, 2, a]);
        assert_eq!(model.iter().map(red).collect::<Vec<_>>(), [3, 7, 3, 5]);
        assert_eq!(zone.primitives[0].texture, Some(terrain[0]));
        assert_eq!(object.primitives[1].texture, Some(model[0]));
        assert_eq!(terrain[0], terrain[2]);
        assert_eq!(model[0], model[2]);
        // Neither the name nor the old image index alone identifies a draw
        // across a change from stock to packs. Both shared frames split.
        for i in 0..2 {
            assert_eq!(zone.textures[terrain[i]].name, zone.textures[model[i]].name);
            assert_ne!(terrain[i], model[i]);
        }
    }
    dir.put("two/test_obj.s3d/b.png", b"broken");
    assert!(matches!(
        crate::load_zone_with_graphics(&dir.0, "test", crate::ZoneLayout::Classic, &["two".into()]),
        Err(crate::LoadError::GraphicsPack(_))
    ));
    // Without packs the old single name table is unchanged.
    let stock = load_zone(&dir.0, "test").unwrap();
    assert_eq!(stock.textures.len(), 3);
    assert_eq!(
        stock.textures[stock.primitives[0].texture.unwrap()].rgba8[0],
        1
    );
    let terrain = &stock.terrain_materials[0]
        .animation
        .as_ref()
        .unwrap()
        .frames;
    let object = &stock.models[stock.objects[0].model];
    assert_eq!(object.name, "ONE_ACTORDEF");
    let model = &object.materials[1].animation.as_ref().unwrap().frames;
    assert_eq!(terrain[..], model[..3]);
    assert_eq!(stock.textures[model[1]].rgba8[0], 2);
    assert_eq!(stock.textures[model[3]].rgba8[0], 5);
    assert_eq!(stock.collision, solid.collision);
}

#[test]
fn replacing_and_clearing_packs_resolves_shared_frames_by_draw_role() {
    use crate::graphics_packs::ZoneTextureLayout;
    let dir = overlapping_archives();
    let stock = load_zone(&dir.0, "test").unwrap();
    let layout = ZoneTextureLayout::capture(&stock);
    let model = stock.objects[0].model;
    let shared = &stock.terrain_materials[0]
        .animation
        .as_ref()
        .unwrap()
        .frames;
    let old = &stock.models[model].materials[1]
        .animation
        .as_ref()
        .unwrap()
        .frames;
    assert_eq!(shared, &old[..3]);
    for value in [7, 9] {
        // Re-read the same pack ID after editing a single object member.
        dir.put("hd/test_obj.s3d/b.png", &png([value, 0, 0, 255]));
        let fresh = crate::load_zone_with_graphics(
            &dir.0,
            "test",
            crate::ZoneLayout::Classic,
            &["hd".into()],
        )
        .unwrap();
        let split = ZoneTextureLayout::capture(&fresh);
        let enable = layout.remap(&split).unwrap();
        let clear = split.remap(&layout).unwrap();
        let terrain = shared
            .iter()
            .map(|&i| enable.terrain(i).unwrap())
            .collect::<Vec<_>>();
        let objects = old
            .iter()
            .map(|&i| enable.object(i).unwrap())
            .collect::<Vec<_>>();
        let red = |i: &usize| fresh.textures[*i].rgba8[0];
        assert_eq!(terrain.iter().map(red).collect::<Vec<_>>(), [1, 2, 1]);
        assert_eq!(
            objects.iter().map(red).collect::<Vec<_>>(),
            [3, value, 3, 5]
        );
        assert_eq!(enable.terrain(old[3]), None);
        for (&new, &orig) in terrain.iter().zip(shared) {
            assert_eq!(clear.terrain(new), Some(orig));
            assert_eq!(clear.object(new), None);
        }
        for (&new, &orig) in objects.iter().zip(old) {
            assert_eq!(clear.object(new), Some(orig));
            assert_eq!(clear.terrain(new), None);
        }
    }
}

#[test]
fn incompatible_zone_draws_cannot_partially_replace_the_current_textures() {
    use crate::graphics_packs::ZoneTextureLayout;
    let dir = overlapping_archives();
    let stock = load_zone(&dir.0, "test").unwrap();
    let layout = ZoneTextureLayout::capture(&stock);
    let incompatible = |change: fn(&mut ZoneAsset)| {
        let mut next = stock.clone();
        change(&mut next);
        assert!(layout.remap(&ZoneTextureLayout::capture(&next)).is_none());
    };
    incompatible(|next| next.short_name.push('x'));
    incompatible(|next| next.models[0].name.push('x'));
    incompatible(|next| next.models.clear());
    incompatible(|next| next.primitives.clear());
    incompatible(|next| next.textures.clear());
    incompatible(|next| next.textures[0].name.push('x'));
    incompatible(|next| next.primitives[0].texture = None);
    incompatible(|next| {
        let mode = &mut next.primitives[0].material_mode;
        *mode = if *mode == MaterialMode::Opaque {
            MaterialMode::Masked
        } else {
            MaterialMode::Opaque
        };
    });
    incompatible(|next| {
        let a = next.terrain_materials[0].animation.as_mut().unwrap();
        a.frames.push(a.frames[0]);
    });
    incompatible(|next| next.terrain_materials[0].animation = None);
    incompatible(|next| {
        let m = &mut next.models[next.objects[0].model].materials[1];
        m.double_sided = !m.double_sided;
    });
    incompatible(|next| {
        let a = next.terrain_materials[0].animation.as_mut().unwrap();
        a.frames.swap(0, 1);
    });
    incompatible(|next| {
        let a = next.terrain_materials[0].animation.as_mut().unwrap();
        a.skip_frames = !a.skip_frames;
    });
    incompatible(|next| {
        let a = next.terrain_materials[0].animation.as_mut().unwrap();
        a.frame_millis = std::num::NonZeroU32::new(1).unwrap();
    });
    incompatible(|next| {
        let shared = next.primitives[0].texture.unwrap();
        next.textures.push(next.textures[shared].clone());
        let a = next.terrain_materials[0].animation.as_mut().unwrap();
        a.frames[2] = next.textures.len() - 1;
    });
    assert!(layout.remap(&ZoneTextureLayout::capture(&stock)).is_some());
}

fn item_archives() -> crate::graphics_packs::tests::Installation {
    let dir = crate::graphics_packs::tests::Installation::new();
    // Skip gequip2. ONE is present twice and must still come from gequip.
    for (stem, second, value) in [
        ("gequip", "TWO_ACTORDEF", 1),
        ("gequip3", "THREE_ACTORDEF", 3),
    ] {
        write_archive(
            &dir.0,
            &format!("{stem}.s3d"),
            &[
                (&format!("{stem}.wld"), model_world(None, second)),
                ("a.png", png([value, 0, 0, 255])),
            ],
        );
    }
    dir
}

#[test]
fn packed_equipment_selects_complete_model_sources_and_keeps_missing_items() {
    use crate::{items::ItemModels, test_world::archive};
    let dir = item_archives();
    for (id, second, red) in [("low", "FOUR_ACTORDEF", 4), ("high", "FIVE_ACTORDEF", 5)] {
        dir.put(
            &format!("{id}/gequip.s3d"),
            &archive(&[
                ("gequip.wld", model_world(None, second)),
                ("a.png", png([red, 0, 0, 255])),
            ]),
        );
    }
    dir.put(
        "extra/gequip2.s3d",
        &archive(&[
            ("gequip2.wld", model_world(None, "SIX_ACTORDEF")),
            ("a.png", png([6, 0, 0, 255])),
        ]),
    );
    for (first, last, pixel) in [("low", "high", 5), ("high", "low", 4)] {
        let mut items =
            ItemModels::open_with_graphics(&dir.0, &[first.into(), last.into(), "extra".into()])
                .unwrap();
        for (name, expected) in [
            ("ONE", pixel),
            ("FOUR", 4),
            ("FIVE", 5),
            ("SIX", 6),
            ("THREE", 3),
            ("TWO", 1),
        ] {
            let model = items
                .model(name)
                .unwrap()
                .unwrap_or_else(|| panic!("{name}"));
            let index = model.primitives.iter().find_map(|p| p.texture).unwrap();
            assert_eq!(model.textures[index].rgba8[0], expected, "{name}");
        }
        assert!(items.installed_model("FOUR").unwrap().is_none());
        assert_eq!(
            items.installed_model("ONE").unwrap().unwrap().textures[0].rgba8[0],
            1
        );
    }
    assert!(!ItemModels::open(&dir.0).unwrap().contains("FIVE"));
}

#[test]
fn item_packs_follow_the_winning_archive_and_start_each_model_with_fresh_indices() {
    use crate::items::ItemModels;
    use crate::test_world::archive;

    let dir = item_archives();
    dir.put(
        "low/gequip.s3d",
        &archive(&[("gequip.wld", vec![0]), ("a.png", png([7, 0, 0, 255]))]),
    );
    dir.put("high/gequip.s3d/a.png", &png([9, 0, 0, 255]));
    dir.put("high/gequip2.s3d/a.png", &png([2, 0, 0, 255]));
    dir.put("high/gequip3.s3d/a.png", &png([8, 0, 0, 255]));
    let mut stock = ItemModels::open(&dir.0).unwrap();
    for (ids, first, third) in [
        (vec![], 1, 3),
        (vec!["low".into()], 7, 3),
        (vec!["low".into(), "high".into()], 9, 8),
        (vec!["high".into(), "low".into()], 7, 8),
    ] {
        let mut items = ItemModels::open_with_graphics(&dir.0, &ids).unwrap();
        assert_eq!(items.len(), stock.len());
        for (key, expected) in [
            ("ONE", first),
            ("THREE", third),
            ("TWO", first),
            ("ONE", first),
        ] {
            let model = items.model(key).unwrap().unwrap();
            let original = stock.model(key).unwrap().unwrap();
            assert_eq!(model.flat, original.flat);
            assert_eq!(model.primitives.len(), original.primitives.len());
            for (part, before) in model.primitives.iter().zip(&original.primitives) {
                assert_eq!(part.positions, before.positions);
                assert_eq!(part.indices, before.indices);
            }
            let index = model.primitives.iter().find_map(|p| p.texture).unwrap();
            assert_eq!(model.textures[index].rgba8[0], expected, "{ids:?} {key}");
        }
    }
    dir.put("high/gequip.s3d/a.png", b"broken");
    let mut items = ItemModels::open_with_graphics(&dir.0, &["low".into(), "high".into()]).unwrap();
    assert!(matches!(
        items.model("ONE"),
        Err(crate::LoadError::GraphicsPack(_))
    ));
    assert!(items.model("THREE").unwrap().is_some());
}

#[test]
fn an_unreadable_item_overlay_keeps_other_archives_and_original_model_priority() {
    use crate::items::ItemModels;
    let dir = item_archives();
    dir.put("low/gequip.s3d/a.png", &png([7, 0, 0, 255]));
    dir.put("high/gequip.s3d", b"not an archive");
    dir.put("high/gequip3.s3d/a.png", &png([9, 0, 0, 255]));
    let ids = ["low".into(), "high".into()];
    assert!(matches!(
        ItemModels::open_with_graphics(&dir.0, &ids),
        Err(crate::LoadError::GraphicsPack(_))
    ));
    let mut errors = 0;
    let mut items = ItemModels::open_with_archive_fallback(&dir.0, &ids, |name, _| {
        assert_eq!(name, "gequip.s3d");
        errors += 1;
    })
    .unwrap();
    assert_eq!(errors, 1);
    for (key, expected) in [("THREE", 9), ("ONE", 1), ("TWO", 1), ("THREE", 9)] {
        let model = items.model(key).unwrap().unwrap();
        let index = model.primitives.iter().find_map(|p| p.texture).unwrap();
        assert_eq!(model.textures[index].rgba8[0], expected, "{key}");
    }
    assert!(items.model("MISSING").unwrap().is_none());
}
