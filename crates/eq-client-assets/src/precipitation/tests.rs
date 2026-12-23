use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "precipitation-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(path.join("rEsOuRcEs/pReCiPiTaTiOn")).unwrap();
        Self(path)
    }
    fn file(&self, name: &str, bytes: impl AsRef<[u8]>) {
        std::fs::write(self.0.join("rEsOuRcEs/pReCiPiTaTiOn").join(name), bytes).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn dds() -> Vec<u8> {
    let mut bytes = vec![0_u8; 128];
    bytes[..4].copy_from_slice(b"DDS ");
    for (offset, word) in [
        (4, 124_u32),
        (12, 1),
        (16, 1),
        (76, 32),
        (80, 0x41),
        (88, 32),
        (92, 0xff),
        (96, 0xff00),
        (100, 0x00ff_0000),
        (104, 0xff00_0000),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
    }
    bytes.extend([13, 27, 41, 255]);
    bytes
}
#[test]
fn zone_valid_one_selects_authored_variants_and_local_dds() {
    let fixture = Fixture::new();
    fixture.file("default.ini", "[Settings]\nRainFalling1=9\n");
    fixture.file("ExAmPlE.InI", "[Settings]\nValid=1\nRainFalling1=7\nRainFalling2=4\nRainFalling3=7\nRainFalling4=8\nRainSplashing1=3\nSnowFalling1=6\n[Falling7]\nFile=TeSt\nWidth=2\nHeight=3\nMaxSpeed=9\nAcceleration=4\nFrames=4\nRate=2\nOrientation=1\n[Falling4]\nFile=test\n[Falling6]\nFile=test\nOrientation=87\n[Splashing3]\nFile=test\nLife=2\nChance=0.25\nOrientation=2\n");
    fixture.file("TEST.DDS", dds());
    let result = read(&fixture.0, "example").unwrap().unwrap();
    assert!(
        result
            .source
            .file_name()
            .unwrap()
            .to_string_lossy()
            .eq_ignore_ascii_case("ExAmPlE.InI"),
        "selected zone file: {:?}",
        result.source
    );
    assert_eq!(result.kinds[0].falling.len(), 3);
    assert_eq!(result.kinds[1].falling.len(), 1);
    let fall = &result.kinds[0].falling[0];
    assert_eq!((fall.max_speed, fall.acceleration), (9.0, 4.0));
    assert_eq!((fall.appearance.width, fall.appearance.height), (2.0, 3.0));
    assert_eq!(fall.appearance.orientation, 1);
    assert_eq!(result.kinds[1].falling[0].appearance.orientation, 87);
    assert_eq!(
        (
            result.kinds[0].splashing[0].life,
            result.kinds[0].splashing[0].chance
        ),
        (2.0, 0.25)
    );
    assert_eq!(result.textures.len(), 1);
    assert_eq!(result.textures[0].rgba8, [13, 27, 41, 255]);
    assert_eq!(result.diagnostics, Vec::<String>::new());
}
#[test]
fn invalid_or_missing_zone_uses_default_and_missing_fields_use_loader_defaults() {
    let fixture = Fixture::new();
    fixture.file(
        "default.ini",
        "[Settings]\nRainFalling1=2\nRainSplashing1=3\n",
    );
    fixture.file("example.ini", "[Settings]\nValid=2\nSnowFalling1=1\n");
    fixture.file("malformed.ini", "[Settings]\nValid=not-a-number\n");
    for zone in ["example", "absent", "malformed"] {
        let result = read(&fixture.0, zone).unwrap().unwrap();
        assert_eq!(result.source.file_name().unwrap(), "default.ini");
        let fall = &result.kinds[0].falling[0];
        assert_eq!(
            (fall.max_speed, fall.acceleration),
            (FLOAT_DEFAULT, FLOAT_DEFAULT)
        );
        assert_eq!(
            (
                fall.appearance.width,
                fall.appearance.height,
                fall.appearance.rate
            ),
            (1.0, 1.0, 1.0)
        );
        assert_eq!(
            (fall.appearance.frames, fall.appearance.orientation),
            (0, 0)
        );
        assert_eq!(fall.appearance.texture, None);
        assert_eq!(
            (
                result.kinds[0].splashing[0].life,
                result.kinds[0].splashing[0].chance
            ),
            (FLOAT_DEFAULT, FLOAT_DEFAULT)
        );
        assert_eq!(result.kinds[1].falling, Vec::<Falling>::new());
    }
}
#[test]
fn missing_and_bad_images_remain_unavailable_without_replacing_authored_data() {
    let fixture = Fixture::new();
    fixture.file("default.ini","[Settings]\nRainFalling1=1\nRainFalling2=2\n[Falling1]\nFile=missing\n[Falling2]\nFile=bad\n");
    fixture.file("bad.dds", b"not an image");
    let result = read(&fixture.0, "example").unwrap().unwrap();
    assert_eq!(result.diagnostics.len(), 2);
    assert!(result.textures.is_empty());
    assert!(
        result.kinds[0]
            .falling
            .iter()
            .all(|entry| entry.appearance.texture.is_none())
    );
    assert!(
        read(&fixture.0.join("absent"), "example")
            .unwrap()
            .is_none()
    );
    assert!(read(&fixture.0, "../default").is_err());
}
#[test]
fn one_bad_number_keeps_its_file_and_its_sibling_fields() {
    let fixture = Fixture::new();
    fixture.file(
        "default.ini",
        "[Settings]\nRainFalling1= 7up\nRainFalling2=-2\nRainFalling3=none\n\
         SnowFalling1=-1\nRainSplashing1=+4\n\
         [Falling7]\nMaxSpeed=NaN\nAcceleration=-3.5\nWidth=wide\nHeight=2.5\n\
         Rate=inf\nFrames=16cells\nOrientation=-1\n\
         [Falling-2]\nMaxSpeed=12\n[Falling0]\nMaxSpeed=9\n\
         [Splashing4]\nLife=-0.25\nChance=often\n",
    );
    let result = read(&fixture.0, "example").unwrap().unwrap();
    let rain = &result.kinds[0];
    // A present integer keeps its signed decimal prefix, or zero without digits.
    assert_eq!(
        rain.falling
            .iter()
            .map(|fall| fall.max_speed)
            .collect::<Vec<_>>(),
        [FLOAT_DEFAULT, 12.0, 9.0]
    );
    let first = &rain.falling[0];
    assert_eq!(first.acceleration, -3.5);
    assert_eq!(
        (
            first.appearance.width,
            first.appearance.height,
            first.appearance.rate
        ),
        (1.0, 2.5, 1.0)
    );
    assert_eq!(
        (first.appearance.frames, first.appearance.orientation),
        (16, -1)
    );
    assert_eq!(
        (rain.splashing[0].life, rain.splashing[0].chance),
        (-0.25, FLOAT_DEFAULT)
    );
    assert_eq!(result.kinds[1].falling, Vec::<Falling>::new());
}
#[test]
fn a_zone_file_that_cannot_be_opened_or_scanned_uses_the_default() {
    let fixture = Fixture::new();
    fixture.file("default.ini", "[Settings]\nRainFalling1=1\n");
    // A directory in the zone file's place cannot be read as a file.
    std::fs::create_dir(fixture.0.join("rEsOuRcEs/pReCiPiTaTiOn/blocked.ini")).unwrap();
    fixture.file("signed.ini", "[Settings]\nValid=-1\nSnowFalling1=1\n");
    fixture.file("prefix.ini", "[Settings]\nValid=1x\nSnowFalling1=1\n");
    for (zone, source) in [
        ("blocked", "default.ini"),
        ("signed", "default.ini"),
        ("prefix", "prefix.ini"),
    ] {
        let result = read(&fixture.0, zone).unwrap().unwrap();
        assert_eq!(result.source.file_name().unwrap(), source, "{zone}");
    }
}
#[test]
fn acceleration_precedes_displacement_and_caps_at_the_configured_speed() {
    let mut speed = 1.0;
    assert_eq!(advance(&mut speed, 4.0, 6.0, 0.5), 1.5);
    assert_eq!(speed, 3.0);
    assert_eq!(advance(&mut speed, 4.0, 6.0, 1.0), 6.0);
    assert_eq!(advance(&mut speed, 4.0, 6.0, 0.0), 0.0);
}
#[test]
fn atlas_selectors_animate_at_the_authored_rate_and_other_values_use_the_whole_image() {
    let mut sprite = Appearance {
        width: 1.0,
        height: 1.0,
        rate: 2.0,
        frames: 4,
        orientation: 0,
        texture: None,
    };
    assert_eq!(sprite.uv(0.5), [0.5, 0.0, 1.0, 0.5]);
    assert_eq!(sprite.uv(2.0), [0.0, 0.0, 0.5, 0.5]);
    sprite.frames = 16;
    assert_eq!(sprite.uv(2.5), [0.25, 0.25, 0.5, 0.5]);
    for frames in [0, 1, 8, -1] {
        sprite.frames = frames;
        assert_eq!(sprite.uv(3.0), [0.0, 0.0, 1.0, 1.0]);
    }
}
#[test]
#[ignore = "reads only the explicitly supplied local installation"]
fn installed_precipitation_definitions_decode_without_copying_assets() {
    let path = std::env::var_os("EQ_PROBE_INSTALL").expect("EQ_PROBE_INSTALL");
    let result = read(Path::new(&path), "ecommons")
        .unwrap()
        .expect("precipitation directory");
    assert_eq!(result.diagnostics, Vec::<String>::new());
    // An installation needn't define all seven types, but every variant its file
    // selects is read, rain and snow among them.
    let text = String::from_utf8_lossy(&std::fs::read(&result.source).unwrap()).to_lowercase();
    let selected = text
        .split("[settings]")
        .nth(1)
        .expect("settings")
        .lines()
        .map(str::trim)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.starts_with(['#', ';']))
        .filter_map(|line| line.split_once('='))
        .filter(|(key, value)| {
            (key.contains("falling") || key.contains("splashing")) && value.trim() != "-1"
        })
        .count();
    let read: Vec<_> = KINDS
        .into_iter()
        .zip(&result.kinds)
        .map(|(name, kind)| (name, kind.falling.len(), kind.splashing.len()))
        .collect();
    println!("{read:?}");
    let total: usize = read
        .iter()
        .map(|(_, falling, splash)| falling + splash)
        .sum();
    assert_eq!(total, selected);
    assert!(read[..2].iter().all(|(_, falling, _)| *falling > 0));
    for kind in &result.kinds {
        assert!(
            kind.falling
                .iter()
                .all(|entry| entry.appearance.texture.is_some())
        );
        assert!(
            kind.splashing
                .iter()
                .all(|entry| entry.appearance.texture.is_some())
        );
    }
    assert!(
        result
            .textures
            .iter()
            .all(|image| image.width > 0 && image.height > 0 && !image.rgba8.is_empty())
    );
}
#[test]
fn each_of_the_seven_types_reads_its_own_keys_in_the_reports_kind_order() {
    use std::fmt::Write;
    let fixture = Fixture::new();
    let mut settings = String::from("[Settings]\n");
    for (kind, name) in KINDS.into_iter().enumerate() {
        writeln!(settings, "{name}Falling1={kind}").unwrap();
    }
    settings.push_str("HailSplashing1=4\n[Splashing4]\nLife=3\n");
    for kind in 0..KINDS.len() {
        writeln!(settings, "[Falling{kind}]\nMaxSpeed={}", kind + 10).unwrap();
    }
    fixture.file("default.ini", settings);
    let result = read(&fixture.0, "example").unwrap().unwrap();
    for (kind, read) in result.kinds.iter().enumerate() {
        assert_eq!(read.falling.len(), 1, "{}", KINDS[kind]);
        #[allow(clippy::cast_precision_loss)]
        let speed = (kind + 10) as f32;
        assert!((read.falling[0].max_speed - speed).abs() < f32::EPSILON);
        assert_eq!(read.splashing.len(), usize::from(kind == 2));
    }
    assert!((result.kinds[2].splashing[0].life - 3.0).abs() < f32::EPSILON);
}
