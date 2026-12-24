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
    fn cache(&self, key: u8) -> disk::Cache {
        disk::Cache::new(&self.0.join("eq"), &self.0, [key; 32]).unwrap()
    }
    fn file(&self, key: u8) -> PathBuf {
        self.0
            .join("zone-textures")
            .join(format!("{}.mips", blake3::Hash::from([key; 32])))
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
    zone.prepared_textures.objects_start = zone.textures.len();
    zone
}

#[test]
fn prepared_images_share_bytes_and_restore_masks_mips_and_animation_bindings() {
    let root = Fixture::new();
    let cache = root.cache(1);
    let mut raw = sheet();
    let original = ZoneTextureLayout::capture(&raw);
    let reference = zone_textures::build(&mut raw);
    let mut zone = sheet();
    prepare(&mut zone);
    assert!(zone.textures.is_empty());
    assert_eq!(prepared_texture_bytes(&zone), 2 * 2 * (6 + 1) * 4);
    let shared = zone.clone();
    assert!(Arc::ptr_eq(
        &shared.prepared_textures.images,
        &zone.prepared_textures.images
    ));
    cache.save(&zone.prepared_textures);
    zone.prepared_textures = cache.read().unwrap();
    assert_eq!(zone.prepared_textures.objects_start, 2);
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
fn malformed_relabelled_or_truncated_cache_entries_are_misses_and_repairable() {
    let root = Fixture::new();
    let cache = root.cache(2);
    let mut zone = sheet();
    prepare(&mut zone);
    let table = &zone.prepared_textures;
    cache.save(table);
    let path = root.file(2);
    let bytes = fs::read(&path).unwrap();
    fs::write(root.file(3), &bytes).unwrap();
    assert!(root.cache(3).read().is_none());
    for i in [0, 4, 8, 12, bytes.len() - 1] {
        let mut bad = bytes.clone();
        bad[i] ^= 0xff;
        fs::write(&path, bad).unwrap();
        assert!(cache.read().is_none());
    }
    fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    assert!(cache.read().is_none());
    cache.save(table);
    assert!(cache.read().is_some());
    let game = root.0.join("eq");
    assert!(disk::Cache::new(&game, &game, [0; 32]).is_none());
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
fn stale_warmup_key_cannot_supply_a_previous_texture_table() {
    let root = Fixture::new();
    let game = root.0.join("eq");
    eq_client_assets::testing::write_floor_winding(&game);
    let mut zone = sheet();
    prepare(&mut zone);
    let settings = ZoneCache::at(&game, &root.0).unwrap();
    let cache = disk::Cache::new(&game, &root.0.join("eq-client"), [12; 32]).unwrap();
    cache.save(&zone.prepared_textures);
    assert!(cache.read().is_some());
    let read = load_keyed_zone(
        &game,
        "floor_winding",
        ZoneLayout::Classic,
        &[],
        Some(&settings),
        cache.key,
    )
    .unwrap();
    assert!(!read.unchanged);
    let floor = read.zone;
    assert!(floor.prepared_textures.images.is_empty());
    assert_eq!(floor.collision.len(), 2);
}

#[test]
fn competing_writer_skips_publication_and_cleanup_leaves_unrelated_files() {
    let root = Fixture::new();
    let cache = root.cache(4);
    let mut zone = sheet();
    prepare(&mut zone);
    cache.save(&zone.prepared_textures);
    let folder = root.0.join("zone-textures");
    let keeper = folder.join("custom.mips");
    fs::write(&keeper, b"keep").unwrap();
    let lock = File::options()
        .write(true)
        .open(folder.join("writer.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    root.cache(5).save(&zone.prepared_textures);
    assert!(!root.file(5).exists());
    drop(lock);
    assert!(cache.read().is_some());
    disk::make_room(&folder, 0).unwrap();
    assert!(!root.file(4).exists());
    assert_eq!(fs::read(&keeper).unwrap(), b"keep");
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

#[test]
fn disabling_revokes_existing_workers_before_clearing_saved_images() {
    let root = Fixture::new();
    let game = root.0.join("eq");
    assert!(ZoneCache::at(&game, &game.join("cache")).is_err());
    assert!(!game.join("cache").exists());
    let cache = ZoneCache::at(&game, &root.0).unwrap();
    let worker = cache.clone();
    let mut zone = sheet();
    prepare(&mut zone);
    publish_zone(&worker, &game, [7; 32], &zone);
    assert!(cache.usage().unwrap() > 0);
    assert!(cache.clear().is_err());
    cache.disable();
    cache.clear().unwrap();
    assert!(
        worker
            .with_root(|_| panic!("disabled worker read"))
            .is_none()
    );
    publish_zone(&worker, &game, [8; 32], &zone);
    let next = ZoneCache::at(&game, &root.0).unwrap();
    assert_eq!(next.usage().unwrap(), 0);
    publish_zone(&worker, &game, [9; 32], &zone);
    assert_eq!(next.usage().unwrap(), 0);
}
