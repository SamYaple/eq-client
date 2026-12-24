use super::*;
use eq_client_assets::graphics_packs::ZoneTextureLayout;
use std::{fs, path::PathBuf, sync::atomic::AtomicUsize};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "zone-mips-{}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => {
                    fs::create_dir(path.join("eq")).unwrap();
                    return Self(path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => panic!("{e}"),
            }
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sheet() -> ZoneAsset {
    let mut zone = crate::water::tests::sheet(60);
    for t in &mut zone.textures {
        t.width = 3;
        t.height = 2;
        t.rgba8 = t.rgba8.repeat(6);
    }
    zone
}

#[test]
fn prepared_images_share_bytes_and_restore_masks_mips_and_animation_bindings() {
    let mut raw = sheet();
    let original = ZoneTextureLayout::capture(&raw);
    let reference = zone_textures::build(&mut raw);
    let mut zone = sheet();
    prepare_zone_images(&mut zone);
    assert!(zone.textures.is_empty());
    assert_eq!(prepared_texture_bytes(&zone), 2 * 2 * (6 + 1) * 4);
    let shared = zone.clone();
    assert!(Arc::ptr_eq(
        &shared.prepared_textures.images,
        &zone.prepared_textures.images
    ));
    let remap = original.remap(&ZoneTextureLayout::capture(&zone)).unwrap();
    assert_eq!(remap.terrain(0), Some(0));
    assert_eq!(remap.terrain(1), Some(1));
    let fresh = zone_textures::build(&mut zone);
    assert_eq!(fresh.0.len(), 2);
    for ((a, m), (b, n)) in fresh.0.into_iter().zip(reference.0) {
        assert_eq!(a.data, b.data);
        assert_eq!(a.texture_descriptor.mip_level_count, 2);
        assert_eq!(a.texture_descriptor.format, b.texture_descriptor.format);
        assert_eq!(m.unwrap().data, n.unwrap().data);
    }
}

#[test]
fn texture_identity_follows_source_bytes_objects_and_pack_order_but_skips_loose_overrides() {
    let root = Fixture::new();
    let game = root.0.join("eq");
    let key = |ids: &[String]| zone_cache_key(&game, "sheet", ZoneLayout::default(), ids);
    fs::write(game.join("sheet.s3d"), [3]).unwrap();
    let first = key(&[]).unwrap();
    fs::write(game.join("sheet.s3d"), [4]).unwrap();
    let next = key(&[]).unwrap();
    assert_ne!(first, next);
    fs::write(game.join("sheet_obj.s3d"), [5]).unwrap();
    let objects = key(&[]).unwrap();
    assert_ne!(next, objects);
    let packs = game.join("graphics/packs");
    for id in ["day", "night"] {
        fs::create_dir_all(packs.join(id)).unwrap();
        fs::write(packs.join(id).join("sheet.s3d"), [7]).unwrap();
    }
    let mut ids = ["day".to_owned(), "night".to_owned()];
    let selected = key(&ids).unwrap();
    assert_ne!(selected, objects);
    ids.reverse();
    assert_ne!(key(&ids).unwrap(), selected);
    ids.reverse();
    fs::write(packs.join("day/sheet.s3d"), [6]).unwrap();
    assert_ne!(key(&ids).unwrap(), selected);
    fs::create_dir(packs.join("night/sheet_obj.s3d")).unwrap();
    assert!(key(&ids).is_none());
    assert_eq!(key(&[]), Some(objects));
}

#[test]
fn eqg_identity_follows_layout_when_an_alternate_archive_appears() {
    let root = Fixture::new();
    let game = root.0.join("eq");
    fs::write(game.join("sheet.eqg"), [7]).unwrap();
    let key = || zone_cache_key(&game, "sheet", ZoneLayout::Revamped, &[]);
    let first = key().unwrap();
    fs::write(game.join("sheet.s3d"), [1]).unwrap();
    assert_ne!(first, key().unwrap());
    fs::write(game.join("sheet.zon"), [2]).unwrap();
    assert!(key().is_none());
}
