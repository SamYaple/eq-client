use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Installation(PathBuf);

impl Installation {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let root = std::env::temp_dir().join(format!(
                "map-packs-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => {
                    fs::create_dir_all(root.join("maps/packs")).unwrap();
                    return Self(root);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{error}"),
            }
        }
    }

    fn put(&self, name: &str, bytes: &[u8]) {
        let file = self.0.join("maps").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }
}

impl Drop for Installation {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn overlapping_packs_keep_order_and_exact_numeric_identity_across_gaps() {
    let install = Installation::new();
    let huge = "123456789012345678901234567890123456789012";
    install.put("lake.txt", b"fallback");
    install.put("packs/Atlas-2/lake.txt", b"base");
    install.put("packs/Atlas-2/lake_4.txt", b"B");
    install.put("packs/Atlas-2/lake_1.txt", b"one");
    install.put("packs/z.1/lake_10.txt", b"ten");
    install.put("packs/z.1/LAKE_04.TXT", b"P 0,0,0,1,2,3,1,Caf\xe9");
    install.put(&format!("packs/z.1/lake_{huge}.txt"), b"last");
    for other in [
        "lakes_1.txt",
        "lake_2_4.txt",
        "lake_+7.txt",
        "lake_0.txt",
        "lake_5.bak",
    ] {
        install.put(&format!("packs/z.1/{other}"), b"decoy");
    }
    let layers = read_pack_layers(&install.0, "lake", &["z.1", "Atlas-2"]).unwrap();
    let rows: Vec<_> = layers
        .iter()
        .map(|layer| {
            (
                layer.pack.as_deref(),
                layer.number.as_deref(),
                layer.text.as_str(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (Some("z.1"), Some("4"), "P 0,0,0,1,2,3,1,Café"),
            (Some("z.1"), Some("10"), "ten"),
            (Some("z.1"), Some(huge), "last"),
            (Some("Atlas-2"), None, "base"),
            (Some("Atlas-2"), Some("1"), "one"),
            (Some("Atlas-2"), Some("4"), "B"),
        ]
    );
    let reversed = read_pack_layers(&install.0, "lake", &["Atlas-2", "z.1"]).unwrap();
    assert_eq!(reversed[..3], layers[3..]);
    assert_eq!(reversed[3..], layers[..3]);
}

#[test]
fn fallback_is_for_a_whole_zone_and_never_supplies_missing_pack_layers() {
    let install = Installation::new();
    install.put("lake.txt", b"fallback");
    install.put("lake_4.txt", b"four");
    install.put("packs/one/lakes.txt", b"other");
    install.put("packs/two/lake_10.txt", b"ten");
    install.put("player/lake_1.txt", b"mine");
    let fallback = read_pack_layers(&install.0, "lake", &["one"]).unwrap();
    assert_eq!(fallback.len(), 2);
    assert!(fallback.iter().all(|layer| layer.pack.is_none()));
    assert_eq!(fallback[1].number.as_deref(), Some("4"));
    let selected = read_pack_layers(&install.0, "lake", &["one", "two"]).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].text, "ten");
    assert_eq!(
        read_pack_layers(&install.0, "nowhere", &["one"]).unwrap(),
        Vec::<MapSource>::new()
    );
    assert_eq!(
        fs::read(install.0.join("maps/player/lake_1.txt")).unwrap(),
        b"mine"
    );
}

#[test]
fn invalid_or_unavailable_sources_never_turn_into_a_fallback() {
    let install = Installation::new();
    install.put("lake.txt", b"base");
    install.put("packs/one/lake_04.txt", b"four");
    install.put("packs/one/lake_4.txt", b"collision");
    install.put("packs/two/elsewhere.txt", b"other");
    fs::create_dir(install.0.join("maps/packs/two/lake.txt")).unwrap();
    for id in [
        "", ".", "..", "../one", r"a\b", "a/b", "a:b", "name.", "com1.txt", "NUL", "a~1", "é",
        " pack", "_one",
    ] {
        let error = read_pack_layers(&install.0, "lake", &[id]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{id:?}");
    }
    for (zone, selection) in [
        ("../lake", &["one"][..]),
        ("lake", &["one"]),
        ("lake", &["two"]),
        ("nowhere", &["one", "ONE"]),
        ("lake", &[]),
    ] {
        let error = read_pack_layers(&install.0, zone, selection).unwrap_err();
        assert_eq!(
            error.kind(),
            io::ErrorKind::InvalidInput,
            "{zone} {selection:?}"
        );
    }
    for selection in [&["missing"][..], &["two", "missing"], &["ONE"]] {
        let error = read_pack_layers(&install.0, "elsewhere", selection).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound, "{selection:?}");
    }
}

#[cfg(unix)]
#[test]
fn symbolic_links_and_case_collisions_are_not_pack_sources() {
    use std::os::unix::fs::symlink;
    let install = Installation::new();
    install.put("lake.txt", b"original");
    install.put("packs/red/else.txt", b"other");
    let packs = install.0.join("maps/packs");
    symlink("../../lake.txt", packs.join("red/lake.txt")).unwrap();
    symlink("red", packs.join("blue")).unwrap();
    assert!(read_pack_layers(&install.0, "lake", &["red"]).is_err());
    assert!(read_pack_layers(&install.0, "lake", &["blue"]).is_err());
    if !packs.join("RED").exists() {
        fs::create_dir(packs.join("RED")).unwrap();
        assert!(read_pack_layers(&install.0, "else", &["red"]).is_err());
    }
}
