//! First open with scale already selected, distinct from changing scale later.
use super::*;

fn initial_app(
    directory: &Path,
    skin: &str,
    xml: Option<&str>,
    percent: u16,
) -> (App, mpsc::Receiver<ClientCommand>) {
    let scale = f32::from(percent) / 100.0;
    let (mut app, received) = fixture_with_setup(directory, skin, xml, |app| {
        app.insert_resource(UiScale(scale));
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
        crate::windows::register_layout::<crate::chat::ChatState>(app);
        app.add_systems(Update, crate::windows::input.before(apply));
    });
    // Do not reset UiScale between first apply and first measured UI layout.
    layout_at_scale(&mut app, scale, UVec2::new(2400, 1600));
    register_border_pixels(&mut app);
    crate::bazaar::fit::register(&mut app);
    app.update();
    app.update();
    (app, received)
}

pub(super) fn zero_delta_press(app: &mut App, scale: f32) {
    let root = frame(app);
    let before = app.world().get::<Node>(root).unwrap().height;
    let rect = bounds(app, root);
    pointer(app, Vec2::new(rect.max.x - 2.0 * scale, rect.center().y));
    crate::clicks::testing::press(app, Some(root));
    assert_eq!(app.world().get::<Node>(root).unwrap().height, before);
    query_inside(app, scale, "first zero-delta press");
    crate::clicks::testing::release(app, None);
    app.update();
}

fn exercise(app: &mut App, received: &mpsc::Receiver<ClientCommand>, scale: f32) {
    let root = frame(app);
    let expected_height = app.world().get::<Node>(root).unwrap().height;
    query_inside(app, scale, "first selected-scale open");
    initial_overflow(app, scale);
    zero_delta_press(app, scale);
    widen(app, scale);
    assert_eq!(
        app.world().get::<Node>(root).unwrap().height,
        expected_height
    );
    controls_inside_and_inert(app, received, scale);
    let size = app
        .world()
        .get::<crate::windows::Frame>(root)
        .unwrap()
        .preferred_size()
        .unwrap();
    assert_eq!(px(size.y), expected_height);
    let rect = bounds(app, root);
    let from = Vec2::new(rect.center().x, rect.max.y - 2.0 * scale);
    drag(app, root, from, from - Vec2::new(0.0, 300.0 * scale));
    let node = app.world().get::<Node>(root).unwrap();
    assert_eq!(node.width, px(size.x));
    assert_eq!(node.height, expected_height);
    query_inside(app, scale, "vertical minimum");
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::BazaarSearch);
    app.update();
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::BazaarSearch);
    app.update();
    app.update();
    let recreated = frame(app);
    assert_eq!(
        app.world()
            .get::<crate::windows::Frame>(recreated)
            .unwrap()
            .preferred_size(),
        Some(size)
    );
    assert_eq!(
        app.world().get::<Node>(recreated).unwrap().height,
        expected_height
    );
    query_inside(app, scale, "reopened saved preference");
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_query_fits_at_first_scaled_open_press_drag_and_saved_reopen() {
    let xml = resize_xml("<Style_Sizable>true</Style_Sizable>");
    for percent in [75, 100, 150] {
        let (mut app, received) = initial_app(
            Path::new("synthetic-bazaar-first-scale"),
            "custom",
            Some(&xml),
            percent,
        );
        exercise(&mut app, &received, f32::from(percent) / 100.0);
    }
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine default and Velious Bazaar skins"]
fn installed_bazaar_query_fits_at_first_scaled_open_press_drag_and_saved_reopen() {
    let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    for skin in ["default", "velious"] {
        for percent in [75, 100, 150] {
            let (mut app, received) = initial_app(&directory, skin, None, percent);
            exercise(&mut app, &received, f32::from(percent) / 100.0);
        }
    }
}
