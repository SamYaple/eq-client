//! Compare the button's real clip with the separately rounded frame artwork.
//! CPU layout evidence only; an installed look still needs visual confirmation.
use super::*;
use eq_client_assets::sidl::{Border, TitleBar, WindowTemplate};

#[path = "grid_controls.rs"]
mod grid_controls;

fn painted_app(
    directory: &Path,
    skin: &str,
    synthetic: Option<Screen>,
    percent: u16,
    viewport: UVec2,
) -> (App, mpsc::Receiver<ClientCommand>) {
    painted_app_at_dpi(directory, skin, synthetic, percent, viewport, 1.0)
}

fn painted_app_at_dpi(
    directory: &Path,
    skin: &str,
    synthetic: Option<Screen>,
    percent: u16,
    viewport: UVec2,
    dpi: f32,
) -> (App, mpsc::Receiver<ClientCommand>) {
    let scale = f32::from(percent) / 100.0;
    let (mut app, received) = fixture_with_setup(directory, skin, None, |app| {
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
            .set_physical_resolution(viewport.x, viewport.y);
        world
            .query::<&mut Window>()
            .single_mut(world)
            .unwrap()
            .resolution
            .set_scale_factor_override(Some(dpi));
        if let Some(screen) = synthetic {
            let mut screens = Screens::default();
            let key = (directory.to_owned(), skin.to_owned());
            screens.libraries.insert(key.clone(), None);
            screens
                .screens
                .insert((key, "BazaarSearchWnd"), Some(screen));
            app.insert_resource(screens)
                .insert_resource(crate::window_skins::all());
            crate::sheets::testing::sheet(
                app,
                "query-fit-test.tga",
                image::RgbaImage::from_pixel(8, 16, image::Rgba([40, 90, 150, 255])),
            );
        }
        crate::windows::register_layout::<crate::chat::ChatState>(app);
        app.add_systems(Update, crate::windows::input.before(apply));
    });
    layout_at_scale_and_dpi(&mut app, scale, viewport, dpi);
    // Use the production registration and its real layout/clipping sets.
    register_border_pixels(&mut app);
    crate::bazaar::fit::register(&mut app);
    app.update();
    app.update();
    (app, received)
}

fn query_clear_of_paint(app: &mut App, phase: &str) -> bool {
    let root = frame(app);
    let query = named(app, "BZR_QueryButton").unwrap();
    let (full, visible) = clipped(app, query);
    let node = app.world().get::<Node>(root).unwrap();
    let Val::Px(height) = node.height else {
        panic!("authored Bazaar must have a logical height")
    };
    let scale = app.world().resource::<UiScale>().0;
    let outer = bounds(app, root);
    let client = app.world().get::<ChildOf>(query).unwrap().parent();
    let client_bounds = bounds(app, client);
    let bottom: Vec<_> = {
        let world = app.world_mut();
        world
            .query::<(Entity, &pixel_edges::Piece, &ChildOf)>()
            .iter(world)
            .filter(|(_, piece, parent)| {
                world
                    .get::<ChildOf>(parent.parent())
                    .is_some_and(|parent| parent.parent() == root)
                    && world.get::<pixel_edges::Frame>(parent.parent()).is_some()
                    && piece.0.min.y > height * 0.5
                    && (piece.0.max.y - height).abs() < 0.01
            })
            .map(|(entity, piece, _)| (entity, piece.0))
            .collect()
    };
    assert!(
        !bottom.is_empty(),
        "the actual bottom artwork must be loaded"
    );
    let painted: Vec<_> = bottom
        .into_iter()
        .map(|(entity, logical)| {
            let (picture, visible) = clipped(app, entity);
            (logical, picture, visible)
        })
        .collect();
    let welcome = named(app, "BZR_WelcomeButton").map(|entity| clipped(app, entity));
    eprintln!(
        "painted Query {phase} scale={scale} height={height} outer={outer:?} \
         client={client_bounds:?} query={full:?} visible={visible:?} \
         welcome={welcome:?} bottom={painted:?}"
    );
    let mut clear = full.size().cmpgt(Vec2::ZERO).all()
        && (full.min - visible.min).length() < 0.05
        && (full.max - visible.max).length() < 0.05;
    for (_, _, paint) in painted {
        let overlap = full.intersect(paint).size().max(Vec2::ZERO);
        if overlap.x > 0.0 && overlap.y > 0.0 {
            clear = false;
            eprintln!(
                "Query overlaps painted bottom border: {phase} scale={scale} \
                 query={full:?} border={paint:?} overlap={overlap:?}"
            );
        }
    }
    clear
}

fn select_scale(app: &mut App, percent: u16) {
    app.insert_resource(UiScale(f32::from(percent) / 100.0));
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .set_level(eq_client_core::options::Level::UiScale, percent);
    app.update();
    app.update();
}

fn exercise_paint(app: &mut App, received: &mpsc::Receiver<ClientCommand>) -> bool {
    let mut clear = query_clear_of_paint(app, "first open");
    for percent in [100, 75, 150, 75] {
        select_scale(app, percent);
        clear &= query_clear_of_paint(app, "scale transition");
    }
    let root = frame(app);
    let height = app.world().get::<Node>(root).unwrap().height;
    zero_delta_paint_press(app);
    assert_eq!(app.world().get::<Node>(root).unwrap().height, height);
    clear &= query_clear_of_paint(app, "zero-delta horizontal press");
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::BazaarSearch);
    app.update();
    let old = app.world().get::<Node>(root);
    let despawned = old.is_none();
    assert!(old.is_none_or(|node| node.display == Display::None));
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::BazaarSearch);
    app.update();
    app.update();
    let reopened = frame(app);
    assert_ne!(
        app.world().get::<Node>(reopened).unwrap().display,
        Display::None
    );
    if despawned {
        assert_ne!(reopened, root);
    }
    clear &= query_clear_of_paint(app, "reopened");
    assert!(received.try_recv().is_err());
    clear
}

fn zero_delta_paint_press(app: &mut App) {
    let root = frame(app);
    let rect = bounds(app, root);
    let scale = app
        .world()
        .get::<ComputedNode>(root)
        .unwrap()
        .inverse_scale_factor()
        .recip();
    pointer(app, Vec2::new(rect.max.x - 2.0 * scale, rect.center().y));
    crate::clicks::testing::press(app, Some(root));
    crate::clicks::testing::release(app, None);
    app.update();
}

fn synthetic(height: f32) -> Screen {
    let xml = resize_xml("<Style_Sizable>true</Style_Sizable>");
    let mut screen = Library::parse("<XML/>", "<XML/>")
        .unwrap()
        .screen(&xml, "BazaarSearchWnd")
        .unwrap();
    screen.area.height = height;
    screen.area.y = 50.0;
    screen.border = true;
    screen.title_bar = Some(TitleBar {
        close_box: false,
        minimize_box: false,
    });
    let piece = |width, height| Piece {
        texture: "query-fit-test.tga".into(),
        x: 0,
        y: 0,
        width,
        height,
    };
    screen.template = Some(WindowTemplate {
        border: Border {
            top: Some(piece(2, 2)),
            bottom: Some(piece(2, 2)),
            ..default()
        },
        title: [None, Some(piece(2, 16)), None],
        ..default()
    });
    screen
}

#[test]
fn bazaar_query_clears_painted_border_at_fractional_scale_and_live_viewport() {
    let (mut app, received) = painted_app(
        Path::new("synthetic-query-paint"),
        "custom",
        Some(synthetic(400.0)),
        75,
        UVec2::new(1000, 900),
    );
    assert!(exercise_paint(&mut app, &received));
}

#[test]
fn bazaar_query_keeps_an_already_tall_authored_frame_clear_of_paint() {
    let (mut app, received) = painted_app(
        Path::new("synthetic-query-paint-tall"),
        "custom",
        Some(synthetic(500.0)),
        75,
        UVec2::new(1000, 900),
    );
    assert!(exercise_paint(&mut app, &received));
    let root = frame(&mut app);
    assert_eq!(app.world().get::<Node>(root).unwrap().height, px(500));
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with genuine default and Velious Bazaar skins"]
fn installed_bazaar_query_clears_painted_border_at_live_and_large_viewports() {
    let directory = PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let mut failures = Vec::new();
    for skin in ["default", "velious"] {
        for viewport in [UVec2::new(1000, 900), UVec2::new(2400, 1600)] {
            for percent in [75, 100] {
                eprintln!(
                    "installed painted Query skin={skin} viewport={viewport:?} first={percent}"
                );
                let (mut app, received) = painted_app(&directory, skin, None, percent, viewport);
                if !exercise_paint(&mut app, &received) {
                    failures.push((skin, viewport, percent));
                }
            }
        }
    }
    assert!(failures.is_empty(), "painted Query cases: {failures:?}");
}
