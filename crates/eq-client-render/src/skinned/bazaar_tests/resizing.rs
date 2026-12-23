//! Physical border input, retained clipping and the normal own-layout store.
use super::*;
use bevy::{ecs::system::RunSystemOnce, ui::ComputedStackIndex};

#[path = "first_scale.rs"]
mod first_scale;
#[path = "painted_query.rs"]
mod painted_query;

const FIND: &str = "BZR_FindTraderButton";
const HIDE: &str = "BZR_HideTradersButton";

fn resize_xml(sizable: &str) -> String {
    format!(
        r#"<XML>
<Button item="Find"><ScreenID>{FIND}</ScreenID><AutoStretch>true</AutoStretch><LeftAnchorOffset>440</LeftAnchorOffset><RightAnchorOffset>530</RightAnchorOffset><TopAnchorOffset>300</TopAnchorOffset><BottomAnchorOffset>320</BottomAnchorOffset></Button>
<Button item="Hide"><ScreenID>{HIDE}</ScreenID><AutoStretch>true</AutoStretch><LeftAnchorOffset>535</LeftAnchorOffset><RightAnchorOffset>625</RightAnchorOffset><TopAnchorOffset>300</TopAnchorOffset><BottomAnchorOffset>320</BottomAnchorOffset></Button>
<Button item="Query"><ScreenID>BZR_QueryButton</ScreenID><Location><X>10</X><Y>390</Y></Location><Size><CX>80</CX><CY>20</CY></Size></Button>
<Listbox item="Items"><ScreenID>BZR_ItemList</ScreenID><AutoStretch>true</AutoStretch><LeftAnchorOffset>10</LeftAnchorOffset><RightAnchorToLeft>false</RightAnchorToLeft><RightAnchorOffset>10</RightAnchorOffset><TopAnchorOffset>80</TopAnchorOffset><BottomAnchorOffset>180</BottomAnchorOffset><Columns><Width>120</Width></Columns><Columns><Width>70</Width></Columns><Columns><Width>90</Width></Columns><Columns><Width>50</Width></Columns></Listbox>
<Screen item="BazaarSearchWnd"><Location><X>57</X><Y>43</Y></Location><Size><CX>515</CX><CY>400</CY></Size>{sizable}<Pieces>Find</Pieces><Pieces>Hide</Pieces><Pieces>Query</Pieces><Pieces>Items</Pieces></Screen>
</XML>"#
    )
}

fn resize_app(
    directory: &Path,
    skin: &str,
    xml: Option<&str>,
    percent: u16,
    settings: Option<&Path>,
) -> (App, mpsc::Receiver<ClientCommand>) {
    let scale = f32::from(percent) / 100.0;
    let (mut app, received) = fixture_with_setup(directory, skin, xml, |app| {
        if let Some(settings) = settings {
            app.world_mut()
                .resource_mut::<crate::ViewerSettings>()
                .0
                .settings_directory = Some(settings.to_owned());
        }
        crate::windows::register_layout::<crate::chat::ChatState>(app);
        app.add_systems(Update, crate::windows::input.before(apply));
    });
    layout(&mut app);
    // The production pass that keeps the skin's boxes on whole pixels.
    register_border_pixels(&mut app);
    crate::bazaar::fit::register(&mut app);
    app.insert_resource(UiScale(scale));
    // The window's place is worked out at the chosen scale, as in the client:
    // it then opens with room on its right for the drag.
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .set_level(eq_client_core::options::Level::UiScale, percent);
    let world = app.world_mut();
    world
        .query::<&mut Window>()
        .single_mut(world)
        .unwrap()
        .resolution
        .set_physical_resolution(2400, 1600);
    for mut camera in world.query::<&mut Camera>().iter_mut(world) {
        camera.computed.target_info.as_mut().unwrap().physical_size = UVec2::new(2400, 1600);
    }
    app.update();
    app.update();
    (app, received)
}

fn bounds(app: &App, entity: Entity) -> Rect {
    Rect::from_center_size(
        app.world()
            .get::<UiGlobalTransform>(entity)
            .unwrap()
            .translation,
        app.world().get::<ComputedNode>(entity).unwrap().size(),
    )
}

fn clipped(app: &App, entity: Entity) -> (Rect, Rect) {
    let full = bounds(app, entity);
    let clip = app
        .world()
        .get::<CalculatedClip>(entity)
        .unwrap()
        .clip_rect();
    (full, full.intersect(clip))
}

fn initial_overflow(app: &mut App, scale: f32) {
    let root = frame(app);
    assert_eq!(app.world().get::<Node>(root).unwrap().width, px(515));
    for id in [FIND, HIDE] {
        let entity = named(app, id).unwrap();
        let (full, visible) = clipped(app, entity);
        eprintln!("initial {id} scale={scale} full={full:?} visible={visible:?}");
        assert_full_width(app, entity, full, scale);
        assert!(visible.width() < full.width());
        if id == HIDE {
            assert!(visible.width() <= 0.0);
        } else {
            assert!(visible.width() > 0.0);
        }
    }
}

fn assert_full_width(app: &App, entity: Entity, full: Rect, scale: f32) {
    assert_eq!(app.world().get::<Node>(entity).unwrap().width, px(90));
    // Layout rounds the two physical edges independently. Preserve the exact
    // logical span while allowing their difference to vary by one pixel.
    assert!((full.width() - 90.0 * scale).abs() <= 1.0);
}

fn pointer(app: &mut App, at: Vec2) {
    let world = app.world_mut();
    world
        .query::<&mut Window>()
        .single_mut(world)
        .unwrap()
        .set_physical_cursor_position(Some(at.as_dvec2()));
}

fn drag(app: &mut App, entity: Entity, from: Vec2, to: Vec2) {
    pointer(app, from);
    crate::clicks::testing::press(app, Some(entity));
    pointer(app, to);
    app.update();
    crate::clicks::testing::release(app, None);
    app.update();
}

fn widen(app: &mut App, scale: f32) {
    let frame = frame(app);
    let before = bounds(app, frame);
    let controls = [FIND, HIDE].map(|id| (id, named(app, id).unwrap()));
    let from = Vec2::new(before.max.x - 2.0 * scale, before.center().y);
    let delta = Vec2::new(180.0 * scale, 0.0);
    drag(app, frame, from, from + delta);
    let after = bounds(app, frame);
    let Val::Px(width) = app.world().get::<Node>(frame).unwrap().width else {
        panic!("resized frame must retain an explicit logical width")
    };
    // The press starts from the measured, pixel-rounded physical rectangle.
    let expected = (before.width() + delta.x) / scale;
    eprintln!(
        "drag scale={scale} before={before:?} after={after:?} width={width} expected={expected}"
    );
    assert!((width - expected).abs() < 0.01);
    assert!((after.min - before.min).length() <= 1.0);
    assert!((after.max.x - before.max.x - delta.x).abs() <= 1.0);
    assert!((after.height() - before.height()).abs() <= 1.0);
    for (id, entity) in controls {
        assert_eq!(named(app, id), Some(entity));
    }
}

fn rows(app: &mut App) -> Entity {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<Rows>>()
        .single(world)
        .unwrap()
}

fn controls_inside_and_inert(app: &mut App, received: &mpsc::Receiver<ClientCommand>, scale: f32) {
    for id in [FIND, HIDE] {
        let entity = named(app, id).unwrap();
        let (full, visible) = clipped(app, entity);
        eprintln!("resized {id} scale={scale} full={full:?} visible={visible:?}");
        assert!(full.size().cmpgt(Vec2::ZERO).all(), "{id}: {full:?}");
        assert!(
            (full.min - visible.min).length() < 0.05 && (full.max - visible.max).length() < 0.05,
            "{id} full={full:?} visible={visible:?} scale={scale}"
        );
        assert_full_width(app, entity, full, scale);
        // Exercise the shared world-input hit path at the newly revealed edge.
        // The unsupported controls still do not acquire a command binding.
        app.world_mut()
            .entity_mut(entity)
            .insert(ComputedStackIndex(100));
        let point = Vec2::new(full.max.x - scale, full.center().y);
        let top = app
            .world_mut()
            .run_system_once(move |ui: crate::windows::pointer::WorldUi| ui.top_at(point))
            .unwrap();
        assert_eq!(top, Some(entity));
        assert!(app.world().get::<Action>(entity).is_none());
        click(app, entity);
        assert!(received.try_recv().is_err());
    }
    query_inside(app, scale, "after resize/control checks");
}

fn query_inside(app: &mut App, scale: f32, phase: &str) {
    let root = frame(app);
    let query = named(app, "BZR_QueryButton").unwrap();
    let (full, visible) = clipped(app, query);
    let node = app.world().get::<Node>(root).unwrap();
    eprintln!(
        "Query {phase} scale={scale} raw_height={:?} minimum={:?} full={full:?} visible={visible:?}",
        node.height, node.min_height
    );
    assert!(full.size().cmpgt(Vec2::ZERO).all());
    assert!((full.min - visible.min).length() < 0.05);
    assert!((full.max - visible.max).length() < 0.05);
}

#[test]
fn bazaar_border_resize_reveals_both_controls_without_changing_default_width_at_scaled_ui() {
    for percent in [75, 100, 150] {
        let scale = f32::from(percent) / 100.0;
        let xml = resize_xml("<Style_Sizable>true</Style_Sizable>");
        let (mut app, received) = resize_app(
            Path::new("synthetic-bazaar-resize"),
            "custom",
            Some(&xml),
            percent,
            None,
        );
        let root = frame(&mut app);
        let node = app.world().get::<Node>(root).unwrap();
        assert_eq!((node.width, node.height), (px(515), px(410)));
        initial_overflow(&mut app, scale);
        let rows = rows(&mut app);
        let listing = bounds(&app, rows);
        widen(&mut app, scale);
        let grown = bounds(&app, rows);
        eprintln!("rows scale={scale} before={listing:?} after={grown:?}");
        assert!((grown.width() - listing.width() - 180.0 * scale).abs() <= 1.0);
        controls_inside_and_inert(&mut app, &received, scale);
        // A vertical gesture keeps the existing Query height minimum.
        let rect = bounds(&app, root);
        let from = Vec2::new(rect.center().x, rect.max.y - 2.0 * scale);
        drag(&mut app, root, from, from - Vec2::new(0.0, 300.0 * scale));
        assert_eq!(app.world().get::<Node>(root).unwrap().height, px(410));
        controls_inside_and_inert(&mut app, &received, scale);
        // Nor does a drag leave it narrower than the skin made it.
        let rect = bounds(&app, root);
        let from = Vec2::new(rect.max.x - 2.0 * scale, rect.center().y);
        drag(&mut app, root, from, from - Vec2::new(500.0 * scale, 0.0));
        let Val::Px(width) = app.world().get::<Node>(root).unwrap().width else {
            panic!("a resized window has an explicit width")
        };
        assert!((width - 515.0).abs() < 0.01, "{width}");
        let kept = app
            .world()
            .get::<crate::windows::Frame>(root)
            .unwrap()
            .preferred_size();
        assert_eq!(kept.map(|size| size.x), Some(width));
    }
}

/// The resize border is hit before whatever the skin puts at the edge, such
/// as a list's scrollbar, and the title bar's buttons before the border.
#[test]
fn a_sizable_window_puts_its_resize_border_over_its_contents_and_under_its_title_buttons() {
    for (sizable, borders) in [("true", 4), ("false", 0)] {
        let xml = resize_xml(&format!("<Style_Sizable>{sizable}</Style_Sizable>"));
        let (mut app, _received) = resize_app(
            Path::new("synthetic-bazaar-border"),
            "custom",
            Some(&xml),
            100,
            None,
        );
        let root = frame(&mut app);
        let world = app.world_mut();
        let children: Vec<_> = world.get::<Children>(root).unwrap().iter().collect();
        let mut border = Vec::new();
        let mut buttons = Vec::new();
        let mut contents = Vec::new();
        for child in children {
            let child = world.entity(child);
            let layer = child.get::<ZIndex>().map_or(0, |layer| layer.0);
            let resizes = child
                .get::<crate::windows::DragHandle>()
                .is_some_and(|handle| handle.0 == root);
            if resizes && child.contains::<Button>() {
                border.push(layer);
            } else if child.contains::<TitleBox>() {
                buttons.push(layer);
            } else {
                contents.push(layer);
            }
        }
        assert_eq!(border.len(), borders);
        assert_ne!(contents.len(), 0);
        for border in border {
            assert!(contents.iter().all(|content| *content < border));
            assert!(buttons.iter().all(|button| *button > border));
        }
    }
}

#[test]
fn bazaar_fixed_omitted_invalid_and_zero_custom_screens_do_not_gain_resize_or_fallback() {
    for sizable in [
        "",
        "<Style_Sizable>false</Style_Sizable>",
        "<Style_Sizable>invalid</Style_Sizable>",
    ] {
        let xml = resize_xml(sizable);
        let (mut app, received) = resize_app(
            Path::new("synthetic-bazaar-fixed"),
            "custom",
            Some(&xml),
            100,
            None,
        );
        let root = frame(&mut app);
        let before = bounds(&app, root).size();
        let rect = bounds(&app, root);
        let from = Vec2::new(rect.max.x - 2.0, rect.center().y);
        drag(&mut app, root, from, from + Vec2::new(180.0, 0.0));
        assert_eq!(bounds(&app, root).size(), before);
        assert!(
            app.world()
                .get::<crate::windows::Frame>(root)
                .unwrap()
                .preferred_size()
                .is_none()
        );
        assert!(received.try_recv().is_err());
    }
    let xml =
        resize_xml("<Style_Sizable>true</Style_Sizable>").replace("<CX>515</CX>", "<CX>0</CX>");
    let (mut app, _) = resize_app(
        Path::new("synthetic-bazaar-hidden"),
        "custom",
        Some(&xml),
        100,
        None,
    );
    assert!(named(&mut app, FIND).is_none());
    let root = frame(&mut app);
    assert_eq!(app.world().get::<Node>(root).unwrap().width, px(0));
}

#[test]
fn bazaar_resize_uses_own_saved_size_on_reopen_and_restart_only_for_matching_skin_layout() {
    let directory = std::env::temp_dir().join(format!("eq-bazaar-resize-{}", std::process::id()));
    assert!(!directory.exists(), "stale test directory {directory:?}");
    std::fs::create_dir_all(&directory).unwrap();
    let install = Path::new("synthetic-bazaar-persistence");
    let xml = resize_xml("<Style_Sizable>true</Style_Sizable>");
    let (mut app, received) = resize_app(install, "custom", Some(&xml), 100, Some(&directory));
    widen(&mut app, 1.0);
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::BazaarSearch);
    app.update();
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::BazaarSearch);
    app.update();
    controls_inside_and_inert(&mut app, &received, 1.0);
    app.world_mut().write_message(AppExit::Success);
    app.update();
    let file = directory.join("windows.txt");
    assert!(std::fs::read_to_string(&file).unwrap().contains("size:"));
    drop(app);
    for (skin, current, expected) in [
        ("custom", xml.clone(), 695),
        ("other", xml.clone(), 515),
        ("custom", xml.replace("<X>57</X>", "<X>58</X>"), 515),
        (
            "custom",
            xml.replace("true</Style_Sizable>", "false</Style_Sizable>"),
            515,
        ),
    ] {
        let (mut app, _) = resize_app(install, skin, Some(&current), 100, Some(&directory));
        let root = frame(&mut app);
        assert_eq!(app.world().get::<Node>(root).unwrap().width, px(expected));
    }
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir(&directory).unwrap();
}

#[test]
fn bazaar_resizing_retains_nested_view_and_first_page_anchors() {
    let xml = resize_xml("<Style_Sizable>true</Style_Sizable>")
        .replace("<Screen item=\"BazaarSearchWnd\">", r#"
<Button item="End"><ScreenID>NestedEnd</ScreenID><AutoStretch>true</AutoStretch><LeftAnchorToLeft>false</LeftAnchorToLeft><RightAnchorToLeft>false</RightAnchorToLeft><LeftAnchorOffset>100</LeftAnchorOffset><RightAnchorOffset>10</RightAnchorOffset><TopAnchorOffset>0</TopAnchorOffset><BottomAnchorOffset>20</BottomAnchorOffset></Button>
<Screen item="NestedView"><AutoStretch>true</AutoStretch><LeftAnchorOffset>10</LeftAnchorOffset><RightAnchorToLeft>false</RightAnchorToLeft><RightAnchorOffset>10</RightAnchorOffset><TopAnchorOffset>80</TopAnchorOffset><BottomAnchorOffset>140</BottomAnchorOffset><Pieces>End</Pieces></Screen>
<Page item="Page"><Pieces>Screen:NestedView</Pieces></Page>
<TabBox item="Tabs"><Pages>Page:Page</Pages></TabBox>
<Screen item="BazaarSearchWnd">"#)
        .replace("<Pieces>Find</Pieces>", "<Pieces>TabBox:Tabs</Pieces><Pieces>Find</Pieces>");
    let (mut app, received) = resize_app(
        Path::new("synthetic-bazaar-nested-resize"),
        "custom",
        Some(&xml),
        100,
        None,
    );
    let child = named(&mut app, "NestedEnd").unwrap();
    let before = bounds(&app, child);
    widen(&mut app, 1.0);
    assert_eq!(named(&mut app, "NestedEnd"), Some(child));
    let after = bounds(&app, child);
    assert!((after.min.x - before.min.x - 180.0).abs() < 0.05);
    assert!((after.width() - before.width()).abs() < 0.05);
    let (full, visible) = clipped(&app, child);
    assert!((full.max - visible.max).length() < 0.05);
    assert!(received.try_recv().is_err());
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine default and Velious Bazaar skins"]
fn bazaar_installed_sizable_skins_reveal_full_find_and_hide_after_border_resize() {
    let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        for percent in [75, 100, 150] {
            let scale = f32::from(percent) / 100.0;
            let (mut app, received) = resize_app(&directory, skin, None, percent, None);
            query_inside(&mut app, scale, "initial scale transition before press");
            initial_overflow(&mut app, scale);
            first_scale::zero_delta_press(&mut app, scale);
            widen(&mut app, scale);
            controls_inside_and_inert(&mut app, &received, scale);
        }
    }
}
