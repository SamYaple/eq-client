use super::*;
use eq_client_assets::sidl::{
    Anchor, Anchors, Button, ButtonLook, Element, FrameLook, Label, Page, Piece, Slider, SliderLook,
};
use eq_client_core::options::Level;

fn area(x: f32, y: f32, width: f32, height: f32) -> Area {
    Area {
        x,
        y,
        width,
        height,
    }
}

/// Invented skin geometry, including anchors which a transplanted control
/// must replace. No installed skin or captured artwork is included.
pub(in crate::skinned) fn source() -> Page {
    let anchors = Some(Anchors {
        left: Anchor::End(50.0),
        right: Anchor::End(5.0),
        top: Anchor::Start(700.0),
        bottom: Anchor::Start(720.0),
    });
    Page {
        name: "General".into(),
        title: Some("General".into()),
        area: None,
        template: None,
        icon: [None, None],
        title_colors: [None, None],
        tooltip: None,
        pieces: vec![
            (
                "checkbox".into(),
                Element::Button(Button {
                    id: None,
                    area: area(6.0, 700.0, 150.0, 20.0),
                    placed: false,
                    anchors,
                    look: ButtonLook::default(),
                    checkbox: true,
                    text: Some("Original".into()),
                    text_color: None,
                    font: Some(2),
                    decal: None,
                    decal_area: None,
                    decal_grid: None,
                    tooltip: None,
                }),
            ),
            (
                "ExampleValueLabel".into(),
                Element::Label(Label {
                    id: None,
                    client_value: None,
                    area: area(160.0, 700.0, 40.0, 14.0),
                    anchors,
                    eq_type: None,
                    text: "100 %".into(),
                    color: None,
                    align: Align::Right,
                    font: Some(2),
                    wraps: false,
                }),
            ),
            (
                "ExampleSlider".into(),
                Element::Slider(Slider {
                    id: Some("ExampleSlider".into()),
                    area: area(10.0, 700.0, 150.0, 18.0),
                    look: SliderLook::default(),
                }),
            ),
        ],
    }
}

pub(in crate::skinned) fn page_frame() -> FrameLook {
    let piece = |width, height| {
        Some(Piece {
            texture: "synthetic-missing-frame.tga".into(),
            x: 0,
            y: 0,
            width,
            height,
        })
    };
    FrameLook {
        left: piece(7, 1),
        right: piece(9, 1),
        top: piece(1, 3),
        bottom: piece(1, 5),
        ..FrameLook::default()
    }
}

#[test]
fn generated_columns_fit_the_page_frame_and_keep_the_skins_controls() {
    for size in [
        Vec2::new(386.0, 430.0),
        Vec2::new(180.0, 100.0),
        Vec2::new(640.0, 220.0),
        Vec2::new(52.0, 80.0),
    ] {
        let skin = source();
        let frame = page_frame();
        let made = pages(
            std::slice::from_ref(&skin),
            WindowId::Options,
            size,
            Some(&frame),
        );
        assert_eq!(made[0], skin, "the imported page stays intact");
        let page = made.last().unwrap();
        let width = size.x - 16.0;
        let mut rects: Vec<Area> = Vec::new();
        for (_, element) in &page.pieces {
            let rect = match element {
                Element::Button(button) => {
                    assert!(button.anchors.is_none() && button.placed);
                    assert_eq!(button.font, Some(2));
                    assert_eq!(button.look, ButtonLook::default());
                    button.area
                }
                Element::Label(label) => {
                    assert!(label.anchors.is_none());
                    assert_eq!(label.font, Some(2));
                    label.area
                }
                Element::Slider(slider) => {
                    assert_eq!(slider.look, SliderLook::default());
                    slider.area
                }
                _ => panic!("generated setting control"),
            };
            assert!(rect.x >= 0.0 && rect.width >= 0.0);
            assert!(
                rect.x + rect.width <= width + 0.01,
                "{rect:?} inside {width}"
            );
            for other in &rects {
                assert!(
                    rect.x + rect.width <= other.x + 0.01
                        || other.x + other.width <= rect.x + 0.01
                        || rect.y + rect.height <= other.y + 0.01
                        || other.y + other.height <= rect.y + 0.01,
                    "{rect:?} overlaps {other:?}"
                );
            }
            rects.push(rect);
        }
        let bottom = rects
            .into_iter()
            .map(|rect| rect.y + rect.height)
            .fold(0.0, f32::max);
        assert_eq!(content_height(page), Some(bottom + MARGIN));
        if size.x < 200.0 {
            assert!(
                bottom > size.y,
                "narrow pages grow into the vertical scroll range"
            );
        }
    }
}

fn piece<'a>(page: &'a Page, id: &str) -> &'a Element {
    &page.pieces.iter().find(|(name, _)| name == id).unwrap().1
}

fn label<'a>(page: &'a Page, id: &str) -> &'a Label {
    let Element::Label(label) = piece(page, id) else {
        panic!("{id} must be a label")
    };
    label
}

fn slider<'a>(page: &'a Page, id: &str) -> &'a Slider {
    let Element::Slider(slider) = piece(page, id) else {
        panic!("{id} must be a slider")
    };
    slider
}

fn check_setting_sections(page: &Page, headings: [&Label; 3], dangerous: &[Fix]) -> f32 {
    let mut rightmost = headings[0].area.x;
    assert!(!page.pieces.iter().any(|(_, element)| {
        matches!(element, Element::Button(button)
            if button.text.as_deref() == Some("Move While Bandaging")
                || button.id.as_deref() == Some("EQC_QoL_move_while_bandaging"))
    }));
    for fix in Fix::settings() {
        let id = qol_checkbox_id(fix);
        let Element::Button(button) = piece(page, &id) else {
            panic!("{id} must be a checkbox")
        };
        assert!(button.checkbox);
        assert_eq!(button.id.as_deref(), Some(id.as_str()));
        assert_eq!(button.text.as_deref(), Some(fix.label()));
        assert_eq!(button.tooltip.as_deref(), Some(fix.tooltip()));
        assert_eq!(super::super::bindings::qol_checkbox(&id), Some(fix));
        rightmost = rightmost.max(button.area.x);
        let section = usize::from(dangerous.contains(&fix));
        assert!(button.area.y >= headings[section].area.y + headings[section].area.height);
        if let Some(next) = headings.get(section + 1) {
            assert!(button.area.y + button.area.height < next.area.y);
        }
    }
    rightmost
}

fn check_map_controls(page: &Page, heading: &Label) {
    let compass_id = qol_checkbox_id(Fix::TrackedCompass);
    let Element::Button(compass) = piece(page, &compass_id) else {
        panic!("compass checkbox")
    };
    let Element::Button(outline) = piece(page, OUTLINE_TRACKED) else {
        panic!("outline checkbox")
    };
    assert!(outline.checkbox);
    assert_eq!(outline.id.as_deref(), Some(OUTLINE_TRACKED));
    assert_eq!(outline.text.as_deref(), Some("Outline tracked names"));
    assert_eq!(
        outline.tooltip.as_deref(),
        Some(crate::map::OUTLINES_TOOLTIP)
    );
    assert!(compass.area.y + compass.area.height < heading.area.y);
    assert!(outline.area.y >= heading.area.y + heading.area.height);
    assert!(
        outline.area.x >= compass.area.x + compass.area.width
            || outline.area.y >= compass.area.y + compass.area.height
    );
    let index = |id: &str| page.pieces.iter().position(|(name, _)| name == id).unwrap();
    assert!(index(&compass_id) < index(OUTLINE_TRACKED));
}

fn check_section_sliders(page: &Page, ordinary: &Label, warning: &Label, map: &Label) {
    for (level, key, prefix, title) in [
        (
            Level::UiScale,
            "ui_scale",
            "EQC_QoL_UiScale",
            "Interface scale",
        ),
        (
            Level::RunSpeed,
            "run_boost",
            "EQC_QoL_RunSpeed",
            "Run a Little Faster",
        ),
    ] {
        let caption = label(page, &format!("{prefix}Label"));
        let slider_id = format!("{prefix}Slider");
        let slider = slider(page, &slider_id);
        let value_id = format!("{prefix}ValueLabel");
        let value = label(page, &value_id);
        assert_eq!(caption.text, title);
        assert_eq!(slider.id.as_deref(), Some(slider_id.as_str()));
        assert_eq!(level.key(), key);
        assert_eq!(
            controls::slider_sets(slider.id.as_deref(), WindowId::Options),
            Some(controls::Sets::Level(level))
        );
        assert!(
            matches!(controls::value_label(&value_id, WindowId::Options), Some(controls::ValueLabel::Shows(bound)) if bound == level)
        );
        assert!(
            slider.area.y >= caption.area.y + caption.area.height
                || slider.area.x >= caption.area.x + caption.area.width
        );
        let (start, end) = if level == Level::UiScale {
            (ordinary, warning)
        } else {
            (warning, map)
        };
        assert!(caption.area.y >= start.area.y + start.area.height);
        assert!(value.area.y >= start.area.y + start.area.height);
        for area in [caption.area, slider.area, value.area] {
            assert!(area.y + area.height < end.area.y);
        }
    }
}

#[test]
fn dangerous_section_groups_the_existing_choices_and_run_speed() {
    let dangerous = [
        Fix::WalkWhileWinded,
        Fix::MoveWhileFeigned,
        Fix::StaySittingWhenHit,
        Fix::KeepCampingWhenHit,
        Fix::MeleePositioning,
        Fix::WalkThroughObjects,
        Fix::WalkFromMap,
        Fix::MemorizeWhileStanding,
        Fix::IgnoreEnvironmentalDamage,
        Fix::GillsForDays,
        Fix::Fly,
        Fix::JesusMode,
        Fix::IgnoreRoots,
        Fix::ExitAtOnce,
        Fix::ZoneAnywhere,
        Fix::ActWhileCasting,
    ];
    for size in [Vec2::new(640.0, 220.0), Vec2::new(180.0, 100.0)] {
        let mut skin = source();
        // Without destination tabs, every choice remains on the generated QoL page.
        skin.name = "CustomPage".into();
        skin.title = None;
        let made = pages(std::slice::from_ref(&skin), WindowId::Options, size, None);
        let page = made.last().unwrap();
        let ordinary = label(page, "EQC_QoL_SettingsCaption");
        let warning = label(page, "EQC_QoL_UnsafeCaption");
        let map = label(page, "EQC_QoL_MapCaption");
        assert_eq!(ordinary.text, "Quality of Life");
        assert_eq!(warning.text, "Dangerous");
        assert_eq!(map.text, "Map");
        assert!((ordinary.area.width - (size.x - 2.0 * MARGIN)).abs() < f32::EPSILON);
        for heading in [warning, map] {
            assert!((heading.area.width - ordinary.area.width).abs() < f32::EPSILON);
        }
        assert!(ordinary.area.y + ordinary.area.height < warning.area.y);
        assert!(warning.area.y + warning.area.height < map.area.y);
        let index = |id: &str| page.pieces.iter().position(|(name, _)| name == id).unwrap();
        assert!(index("EQC_QoL_SettingsCaption") < index("EQC_QoL_UnsafeCaption"));
        assert!(index("EQC_QoL_UnsafeCaption") < index("EQC_QoL_MapCaption"));
        let rightmost = check_setting_sections(page, [ordinary, warning, map], &dangerous);
        assert_eq!(rightmost > ordinary.area.x, size.x > 200.0);
        check_map_controls(page, map);
        check_section_sliders(page, ordinary, warning, map);
    }
}

#[test]
fn section_headings_use_checkbox_typography_if_the_skin_has_no_label() {
    let mut skin = source();
    skin.pieces
        .retain(|(_, piece)| !matches!(piece, Element::Label(_)));
    let Element::Button(checkbox) = &mut skin.pieces[0].1 else {
        panic!("checkbox")
    };
    checkbox.text_color = Some([40, 150, 100]);

    let made = pages(&[skin], WindowId::Options, Vec2::new(180.0, 100.0), None).into_owned();
    let page = made.last().unwrap();
    for (id, text) in [
        ("EQC_QoL_SettingsCaption", "Quality of Life"),
        ("EQC_QoL_UnsafeCaption", "Dangerous"),
        ("EQC_QoL_MapCaption", "Map"),
    ] {
        let heading = label(page, id);
        assert_eq!(heading.text, text);
        assert_eq!(heading.font, Some(2));
        assert_eq!(heading.color, Some([40, 150, 100]));
        assert!((heading.area.height - 20.0).abs() < f32::EPSILON);
        assert!(heading.eq_type.is_none() && heading.anchors.is_none());
    }
    assert_eq!(
        page.pieces
            .iter()
            .filter(|(_, piece)| matches!(piece, Element::Button(_)))
            .count(),
        Fix::settings().count() + 2,
        "the fixes, Look Spring and the tracked-name outline checkbox"
    );
    assert!(
        page.pieces
            .iter()
            .all(|(_, piece)| !matches!(piece, Element::Slider(_)))
    );
}

#[test]
fn wrapped_slider_values_extend_the_sections_and_scroll_extent() {
    let mut skin = source();
    let Element::Slider(skin_slider) = &mut skin.pieces[2].1 else {
        panic!("slider")
    };
    skin_slider.area.height = 80.0;
    let made = pages(
        std::slice::from_ref(&skin),
        WindowId::Options,
        Vec2::new(76.0, 100.0),
        None,
    );
    let page = made.last().unwrap();
    let warning = label(page, "EQC_QoL_UnsafeCaption");
    let scale = slider(page, controls::UI_SCALE_SLIDER).area;
    let scale_value = label(page, controls::UI_SCALE_VALUE).area;
    let speed = slider(page, controls::RUN_SPEED_SLIDER).area;
    let speed_value = label(page, controls::RUN_SPEED_VALUE).area;
    assert!((scale.width - warning.area.width).abs() < f32::EPSILON);
    assert!((speed.width - warning.area.width).abs() < f32::EPSILON);
    assert!(scale_value.y > scale.y + scale.height);
    assert!(warning.area.y > scale_value.y + scale_value.height);
    assert!(speed_value.y > speed.y + speed.height);
    assert!(
        page.pieces
            .iter()
            .all(|(id, _)| super::super::color_picker::binding(id).is_none())
    );
    assert!(content_height(page).unwrap() >= speed_value.y + speed_value.height + MARGIN);
}

#[test]
fn tracked_compass_checkbox_is_ordinary_before_dangerous_and_map() {
    let authored = [source()];
    let pages = pages(&authored, WindowId::Options, Vec2::new(395.0, 432.0), None);
    let page = pages.last().unwrap();
    let id = qol_checkbox_id(Fix::TrackedCompass);
    let Element::Button(button) = piece(page, &id) else {
        panic!("compass checkbox")
    };
    assert!(button.checkbox);
    assert_eq!(button.text.as_deref(), Some(Fix::TrackedCompass.label()));
    assert_eq!(
        button.tooltip.as_deref(),
        Some(Fix::TrackedCompass.tooltip())
    );
    assert!(!Fix::TrackedCompass.is_unsafe());
    assert_eq!(Fix::TrackedCompass.key(), "tracked_compass");
    let ordinary = label(page, "EQC_QoL_SettingsCaption");
    let dangerous = label(page, "EQC_QoL_UnsafeCaption");
    let map = label(page, "EQC_QoL_MapCaption");
    assert!(button.area.y >= ordinary.area.y + ordinary.area.height);
    assert!(button.area.y + button.area.height < dangerous.area.y);
    assert!(dangerous.area.y < map.area.y);
    assert_eq!(
        super::super::bindings::qol_checkbox(&id),
        Some(Fix::TrackedCompass)
    );
    let index = |id: &str| page.pieces.iter().position(|(name, _)| name == id).unwrap();
    assert!(index(&id) < index("EQC_QoL_UnsafeCaption"));
    check_map_controls(page, map);
}
