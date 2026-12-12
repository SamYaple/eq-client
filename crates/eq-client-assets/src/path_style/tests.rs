use super::*;

fn style(path: &str, shape: &str) -> String {
    format!(
        "[Path]\nShapeSet=TestSet\n{path}\n[TestSet]\nExample=ignored-value\n[Example]\n{shape}\n"
    )
}

fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.00001,
        "{actual} != {expected}"
    );
}

#[test]
fn path_style_absent_keys_use_native_defaults_without_a_bundled_shape() {
    let parsed = Style::parse(&style("", "")).unwrap();
    assert_eq!(parsed.frames, ["Path.tga"]);
    assert_eq!(parsed.frame_millis, 0);
    assert!(parsed.additive);
    assert_eq!(parsed.alpha, 128);
    assert_eq!(
        parsed.fade,
        Range {
            min: 80.0,
            max: 110.0
        }
    );
    assert_eq!(
        parsed.opaque,
        Range {
            min: 10.0,
            max: 20.0
        }
    );
    near(parsed.sampling.segment_length, 5.0);
    near(parsed.sampling.floor_offset, 1.0);
    near(parsed.sampling.curve_scale, 20.0);
    assert_eq!(parsed.motion.scale, Range { min: 0.5, max: 1.5 });
    assert_eq!(parsed.motion.sine_radius, [0.0; 3]);
    assert_eq!(parsed.shapes[0].section.len(), 9);
    assert_eq!(
        parsed.shapes[0].section.first(),
        parsed.shapes[0].section.last()
    );
    near(parsed.shapes[0].section[0][0], -1.0);
    near(parsed.shapes[0].section[0][1], 0.0);
    for text in [
        "",
        "[Path]\nTexture=Present",
        "[Path]\nShapeSet=*NULL*",
        "[Path]\nShapeSet=Missing",
        "[Path]\nShapeSet=Empty\n[Empty]",
    ] {
        assert!(Style::parse(text).is_err(), "{text}");
    }
}

#[test]
fn path_style_named_set_uses_keys_and_keeps_multiple_authored_sections() {
    let parsed = Style::parse("[pAtH]\nShapeSet=Ordered\n[Ordered]\nSecond=First\nFirst=\n[First]\nPoints=3\n[Second]\nPoints=4\nX=2\nY=7\nScale=3\nTwist=-2\nTextureScale=.25\nRed=10\nGreen=20\nBlue=30\nAlpha=40").unwrap();
    assert_eq!(
        parsed
            .shapes
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["Second", "First"]
    );
    let section = &parsed.shapes[0];
    assert_eq!(section.section.len(), 5);
    // Starts at pi, centers are swapped, and Scale is the circle radius.
    near(section.section[0][0], 4.0);
    near(section.section[0][1], 2.0);
    near(section.section[1][0], 7.0);
    near(section.section[1][1], -1.0);
    near(section.section[2][0], 10.0);
    near(section.section[2][1], 2.0);
    assert_eq!(section.color, [10, 20, 30, 40]);
    near(section.scale, 3.0);
    near(section.twist, -2.0);
    near(section.texture_scale, 0.25);
}

#[test]
fn path_style_zero_values_ranges_frames_and_effective_axis_keys_are_distinct() {
    let parsed = Style::parse(&style("Texture=Example\nFrameCount=3\nDuration=17\nAlpha=0\nAdditive=0\nTextureScale=0\nFloorOffset=0\nScaleMin=4\nScaleMax=2\nFadeStart=9\nFadeEnd=9\nSinePeriodX=1\nSinePeriodY=2\nSinePeriodZ=3\nSineOffsetX=4\nSineOffsetY=8\nSineOffsetZ=6", "")).unwrap();
    assert_eq!(
        parsed.frames,
        ["Example0.tga", "Example1.tga", "Example2.tga"]
    );
    assert_eq!(parsed.frame_millis, 17);
    assert_eq!(parsed.alpha, 0);
    assert!(!parsed.additive);
    near(parsed.texture_scale, 0.0);
    near(parsed.floor_lift(Some(9.0)).unwrap(), 0.0);
    assert_eq!(parsed.motion.scale, Range { min: 2.0, max: 4.0 });
    assert_eq!(parsed.fade, Range { min: 9.0, max: 9.0 });
    assert_eq!(parsed.motion.sine_period, [1.0, 2.0, 3.0]);
    assert_eq!(parsed.motion.sine_offset, [4.0, 6.0, 6.0]);
    assert_eq!(
        Style::parse(&style("FrameCount=-1", "")).unwrap().frames,
        ["Path.tga"]
    );
}

#[test]
fn path_style_lift_uses_confirmed_scaled_roffset_once_and_preserves_unknown() {
    let parsed = Style::parse(&style("FloorOffset=2.5", "")).unwrap();
    near(parsed.floor_lift(Some(3.0 * 1.5)).unwrap(), 11.25);
    assert_eq!(parsed.floor_lift(None), None);
    assert_eq!(parsed.floor_lift(Some(f32::NAN)), None);
    assert_eq!(parsed.floor_lift(Some(-1.0)), None);
}

#[test]
fn path_style_invalid_explicit_numbers_and_unsafe_texture_never_fall_back() {
    for line in [
        "Alpha=256",
        "Duration=-1",
        "FrameCount=257",
        "Texture=../Other",
        "Texture=C:Other",
        "Texture=folder\\Other",
        "Texture=folder/Other",
        "Texture=",
        "Additive=invalid",
        "FloorOffset=NaN",
        "GrowSpeed=inf",
        "TextureScale=oops",
        "ScaleMin=1000001",
    ] {
        assert!(Style::parse(&style(line, "")).is_err(), "{line}");
    }
    for line in [
        "Points=0",
        "Points=2",
        "Points=257",
        "Scale=inf",
        "Green=-1",
        "Twist=oops",
    ] {
        assert!(Style::parse(&style("", line)).is_err(), "{line}");
    }
    assert!(matches!(
        Style::parse(&"x".repeat(MAX_BYTES + 1)),
        Err(StyleError::TooLarge)
    ));
}

#[test]
fn path_style_comments_case_quotes_and_unrelated_effect_keys_do_not_add_assets() {
    let parsed = Style::parse(&format!("\u{feff}; comment\n# comment\n{}", style(
        "Texture=\"Custom_Name\"\nFrameCount=0\nFrameCount=2\nEmitter0=NotImplemented\nSoundDistance=99", ""))).unwrap();
    assert_eq!(parsed.frames, ["Custom_Name.tga"]);
    assert_eq!(parsed.shapes.len(), 1);
}

#[test]
fn path_style_shape_count_budget_and_missing_named_shape_fail_without_substitution() {
    let mut text = String::from("[Path]\nShapeSet=Many\n[Many]\n");
    for i in 0..=MAX_SHAPES {
        use std::fmt::Write;
        writeln!(&mut text, "Shape{i}=").unwrap();
    }
    assert!(Style::parse(&text).is_err());
    assert!(
        Style::parse("[Path]\nShapeSet=Set\n[Set]\nMissing=Present\n[Present]\nPoints=4").is_err()
    );
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
fn installed_path_style_reads_named_sections_and_local_frame_names() {
    let directory = std::env::var_os("EQ_PROBE_INSTALL").expect("set EQ_PROBE_INSTALL");
    let parsed = Style::read_titanium(Path::new(&directory)).unwrap();
    assert_ne!(parsed.frames, Vec::<String>::new());
    assert_ne!(parsed.shapes, Vec::<Shape>::new());
    for shape in &parsed.shapes {
        assert!(shape.section.len() >= 4);
        assert_eq!(shape.section.first(), shape.section.last());
    }
    // Style loading does not claim that these images can be decoded or drawn.
    assert!(
        parsed
            .frames
            .iter()
            .all(|f| Path::new(f).components().count() == 1)
    );
}
