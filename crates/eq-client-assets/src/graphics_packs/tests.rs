use super::*;
use crate::test_world::{archive, damage_first_block};
use image::{ImageFormat, Rgba, RgbaImage};
use std::{
    fs::File,
    io::Cursor,
    sync::atomic::{AtomicUsize, Ordering},
};

pub(crate) struct Installation(pub(crate) PathBuf);
impl Installation {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "texture-packs-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("{e}"),
            }
        }
    }
    pub(crate) fn put(&self, path: &str, bytes: &[u8]) {
        let p = self.0.join("graphics/packs").join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }
    fn select(&self, ids: &[&str]) -> GraphicsPacks {
        GraphicsPacks::open(
            &self.0,
            &ids.iter().map(|&id| id.to_owned()).collect::<Vec<_>>(),
        )
        .unwrap()
    }
}
impl Drop for Installation {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

pub(crate) fn png(value: u8) -> Vec<u8> {
    let mut data = Cursor::new(Vec::new());
    RgbaImage::from_pixel(1, 1, Rgba([value, 1, 2, 255]))
        .write_to(&mut data, ImageFormat::Png)
        .unwrap();
    data.into_inner()
}

#[test]
fn archive_identity_and_full_member_path_survive_priority_changes() {
    let root = Installation::new();
    let stock = archive(&[("lake.wld", vec![11]), ("a/b.png", png(2))]);
    fs::write(root.0.join("lake.s3d"), &stock).unwrap();
    let empty = root.select(&[]);
    assert!(
        empty
            .archive("lake.s3d")
            .unwrap()
            .texture("a/b.png")
            .unwrap()
            .is_none()
    );
    root.put(
        "one/Lake.S3D",
        &archive(&[
            ("lake.wld", vec![99]),
            ("a/b.png", png(3)),
            ("b.png", png(4)),
        ]),
    );
    root.put("one/hill.s3d/a/b.png", &png(5));
    root.put("two/lake.s3d/A/B.png", &png(6));
    for (ids, expected) in [(["one", "two"], 6), (["two", "one"], 3)] {
        let selected = root.select(&ids);
        let mut lake = selected.archive("lake.s3d").unwrap();
        let result = lake.texture("a/b.PNG").unwrap().unwrap();
        assert_eq!(result.name, "a/b.PNG");
        assert_eq!(result.rgba8[0], expected);
        assert_eq!(lake.texture("b.png").unwrap().unwrap().rgba8[0], 4);
        assert!(lake.texture("c/b.png").unwrap().is_none());
        assert!(lake.texture("lake.wld").is_err());
        assert_eq!(
            selected
                .archive("hill.s3d")
                .unwrap()
                .texture("a/b.png")
                .unwrap()
                .unwrap()
                .rgba8[0],
            5
        );
    }
    assert_eq!(fs::read(root.0.join("lake.s3d")).unwrap(), stock);
}

#[test]
fn dds_under_a_bitmap_name_keeps_the_original_archive_row_convention() {
    let root = Installation::new();
    let mut data = vec![0; 128];
    data[..4].copy_from_slice(b"DDS ");
    for (at, word) in [
        (4, 124u32),
        (12, 2),
        (16, 1),
        (76, 32),
        (80, 0x41),
        (88, 32),
        (92, 0xff),
        (96, 0xff00),
        (100, 0xff_0000),
        (104, 0xff00_0000),
    ] {
        data[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
    data.extend([10, 0, 0, 255, 20, 0, 0, 255]);
    root.put("hd/lake.s3d", &archive(&[("wall 1.bmp", data.clone())]));
    root.put("hd/lake.eqg/wall 1.bmp", &data);
    let packs = root.select(&["hd"]);
    for (file, first) in [("lake.s3d", 20), ("lake.eqg", 10)] {
        let t = packs
            .archive(file)
            .unwrap()
            .texture("wall 1.bmp")
            .unwrap()
            .unwrap();
        assert_eq!(
            (t.width, t.height, t.rgba8[0], t.color_key),
            (1, 2, first, None)
        );
    }
}

#[test]
fn missing_and_corrupt_sources_are_distinct_and_reopening_reads_current_bytes() {
    let root = Installation::new();
    root.put("one/effects/snow.png", &png(1));
    root.put("two/effects/snow.png", b"bad");
    let selected = root.select(&["one", "two"]);
    assert!(selected.loose_texture("absent.png").unwrap().is_none());
    let err = selected.loose_texture("effects/snow.png").unwrap_err();
    assert!(err.to_string().contains("two") && err.to_string().contains("snow.png"));
    root.put("two/effects/snow.png", &png(8));
    assert_eq!(
        root.select(&["one", "two"])
            .loose_texture("EFFECTS/snow.png")
            .unwrap()
            .unwrap()
            .rgba8[0],
        8
    );
    root.put("two/bad.s3d", b"bad");
    assert!(selected.archive("bad.s3d").is_err());
    root.put("two/lake.s3d/snow.png", b"BM");
    assert!(
        selected
            .archive("lake.s3d")
            .unwrap()
            .texture("snow.png")
            .is_err()
    );
}

#[test]
fn ordered_packs_do_not_depend_on_launcher_metadata() {
    let root = Installation::new();
    root.put("one/tree.png", &png(1));
    root.put("two/tree.png", &png(2));
    let cache = root.0.join(".eq-launcher-graphics");
    let check = || {
        assert!(!GraphicsPacks::open(&root.0, &[]).unwrap().selected());
        for (ids, expected) in [(["one", "two"], 2), (["two", "one"], 1)] {
            let packs = GraphicsPacks::open(&root.0, &ids.map(String::from)).unwrap();
            let tree = packs.loose_texture("tree.png").unwrap().unwrap();
            assert_eq!(tree.rgba8[0], expected);
        }
    };
    check();
    assert!(!cache.exists());
    fs::create_dir(&cache).unwrap();
    fs::write(cache.join("switch.json"), b"unfinished").unwrap();
    check();
    fs::remove_file(cache.join("switch.json")).unwrap();
    fs::create_dir(cache.join("original")).unwrap();
    fs::write(cache.join("active.json"), b"stale").unwrap();
    check();
    assert!(!cache.join("switch.lock").exists());
    let unrelated = File::create(cache.join("switch.lock")).unwrap();
    unrelated.try_lock().unwrap();
    check();
    assert_eq!(fs::read(cache.join("active.json")).unwrap(), b"stale");
}

#[test]
fn pack_and_image_lookups_reject_unsafe_or_unrelated_paths() {
    let root = Installation::new();
    root.put("one/tree.bmp", &png(1));
    for id in ["..", "NUL", "missing", "ONE", "d:", "one/../two"] {
        assert!(GraphicsPacks::open(&root.0, &[id.into()]).is_err());
    }
    assert!(GraphicsPacks::open(&root.0, &["one".into(), "one".into()]).is_err());
    let packs = root.select(&["one"]);
    for file in [
        "../lake.s3d",
        "/lake.s3d",
        "NUL.s3d",
        "sub/lake.s3d",
        "lake.wld",
    ] {
        assert!(packs.archive(file).is_err());
    }
    for name in [
        "../tree.bmp",
        "t\\x.bmp",
        "x//t.bmp",
        "/t.bmp",
        "a:stream.bmp",
        "a./x.bmp",
        "con.bmp",
        "UiFiles/tree.png",
        "lake.s3d/tree.bmp",
        "tree.wld",
        "door.zon",
        "data.exe",
        "script.txt",
    ] {
        assert!(packs.loose_texture(name).is_err(), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn linked_and_case_ambiguous_graphics_paths_are_never_opened() {
    let root = Installation::new();
    root.put("hd/A/b.png", &png(1));
    let pack = root.0.join("graphics/packs/hd");
    std::os::unix::fs::symlink(pack.join("A"), pack.join("link")).unwrap();
    let selected = root.select(&["hd"]);
    assert!(selected.loose_texture("link/b.png").is_err());
    if !pack.join("a").exists() {
        root.put("hd/a/b.png", &png(2));
        assert!(selected.loose_texture("A/b.png").is_err());
    }
}

#[test]
fn indexed_replacements_keep_the_original_mask_color() {
    let root = Installation::new();
    let mut bmp = vec![0u8; 66];
    bmp[..2].copy_from_slice(b"BM");
    for (at, word) in [
        (2, 66u32),
        (10, 62),
        (14, 40),
        (18, 2),
        (22, 1),
        (26, 0x0008_0001),
        (34, 4),
        (46, 2),
    ] {
        bmp[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
    bmp[54..62].copy_from_slice(&[255, 0, 255, 0, 0, 0, 20, 0]);
    bmp[63] = 1;
    root.put("classic/lake.s3d/leaf.bmp", &bmp);
    let mut lake = root.select(&["classic"]).archive("lake.s3d").unwrap();
    let leaf = lake.texture("leaf.bmp").unwrap().unwrap();
    assert_eq!(leaf.color_key, Some([255, 0, 255]));
    assert_eq!(leaf.rgba8, [255, 0, 255, 255, 20, 0, 0, 255]);
}

#[test]
fn stock_archive_members_outside_the_pack_namespace_still_load() {
    let root = Installation::new();
    root.put("hd/lake.s3d/stone.png", &png(9));
    let selection = root.select(&["hd"]);
    let stock = archive(&[("con.bmp", png(3)), ("stone.png", png(4))]);
    let mut original = Archive::new(Cursor::new(stock), Path::new("lake.s3d")).unwrap();
    let mut textures = Vec::new();
    let mut index = selection.index("lake.s3d").unwrap();
    // A reserved device name can be an original PFS member, never a pack path.
    assert!(
        selection
            .archive("lake.s3d")
            .unwrap()
            .texture("con.bmp")
            .is_err()
    );
    let first = crate::load_texture(&mut original, "con.bmp", &mut textures, &mut index)
        .unwrap()
        .unwrap();
    assert_eq!(textures[first].rgba8[0], 3);
    let second = crate::load_texture(&mut original, "stone.png", &mut textures, &mut index)
        .unwrap()
        .unwrap();
    assert_eq!(textures[second].rgba8[0], 9);
}

#[test]
fn an_oversized_replacement_leaves_the_installed_texture_in_charge() {
    // Wider than any graphics card draws, yet only a few bytes long.
    let mut wide = Cursor::new(Vec::new());
    RgbaImage::new(16_385, 1)
        .write_to(&mut wide, ImageFormat::Png)
        .unwrap();
    let root = Installation::new();
    root.put("one/lake.s3d/wide.png", wide.get_ref());
    root.put("one/loose.png", wide.get_ref());
    let ids = ["one".to_owned()];
    let mut reports = 0;
    for loose in [false, true] {
        let texture = read_textures(
            &ids,
            |ids| {
                let packs = GraphicsPacks::open(&root.0, ids).unwrap();
                if loose {
                    packs.loose_texture("loose.png")
                } else {
                    packs.archive("lake.s3d").unwrap().texture("wide.png")
                }
                .map_err(crate::LoadError::GraphicsPack)
            },
            |_| reports += 1,
        );
        assert!(texture.unwrap().is_none());
    }
    assert_eq!(reports, 2);
}

#[test]
fn a_damaged_pack_archive_leaves_the_installed_texture_in_charge() {
    let root = Installation::new();
    let installed = root.0.join("lake.s3d");
    fs::write(&installed, archive(&[("wall.png", png(3))])).unwrap();
    let mut damaged = archive(&[("wall.png", png(7))]);
    damage_first_block(&mut damaged);
    root.put("hd/lake.s3d", &damaged);
    let mut reports = Vec::new();
    let texture = read_textures(
        &["hd".to_owned()],
        |ids| {
            let packs = GraphicsPacks::open(&root.0, ids).unwrap();
            let mut textures = Vec::new();
            let texture = crate::load_texture(
                &mut Archive::open(&installed)?,
                "wall.png",
                &mut textures,
                &mut packs.index("lake.s3d")?,
            )?;
            Ok(textures.swap_remove(texture.unwrap()))
        },
        |error| reports.push(error.to_string()),
    );
    assert_eq!(texture.unwrap().rgba8[0], 3);
    assert_eq!(reports.len(), 1);
    let pack = Path::new("hd").join("lake.s3d");
    let named = format!("{}, wall.png: ", pack.display());
    assert!(reports[0].contains(&named), "{}", reports[0]);
}

#[test]
fn an_oversized_replacement_file_is_not_read() {
    let root = Installation::new();
    root.put("one/huge.bmp", b"BM");
    let huge = root.0.join("graphics/packs/one/huge.bmp");
    let length = u64::from(libeq::pfs::MAX_FILE_SIZE) + 1;
    File::options()
        .write(true)
        .open(&huge)
        .and_then(|file| file.set_len(length))
        .unwrap();
    let error = root.select(&["one"]).loose_texture("huge.bmp").unwrap_err();
    assert!(error.to_string().contains("too large"), "{error}");
}
