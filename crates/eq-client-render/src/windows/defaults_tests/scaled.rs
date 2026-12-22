//! Logical defaults and actual measured UI bounds, without a GPU or game.
use super::*;
use bevy::{
    app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin},
    camera::{ComputedCameraValues, RenderTargetInfo},
    ui::{ui_layout_system, ui_surface::UiSurface, update::propagate_ui_target_cameras},
};

const DEFAULTS: &str =
    "[LootWnd]\nXPos1920x1200=1700\nYPos1920x1200=1000\nXPos1280x800=1111\nYPos1280x800=666\n";

struct Install(std::path::PathBuf);

impl Install {
    fn new(name: &str, defaults: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("eq-scaled-defaults-{name}-{}", std::process::id()));
        let skin = directory.join("uifiles/default");
        std::fs::create_dir_all(&skin).unwrap();
        for file in ["EQUI_Animations.xml", "EQUI_Templates.xml"] {
            std::fs::write(skin.join(file), "<XML/>").unwrap();
        }
        std::fs::write(skin.join("EQUI_LootWnd.xml"), r#"<XML>
<Label item="Retained"><Location><X>10</X><Y>10</Y></Location><Size><CX>60</CX><CY>12</CY></Size><Text>Retained</Text></Label>
<Screen item="LootWnd"><Location><X>500</X><Y>300</Y></Location><Size><CX>100</CX><CY>100</CY></Size><Pieces>Retained</Pieces></Screen></XML>"#).unwrap();
        std::fs::write(directory.join("defaults.ini"), defaults).unwrap();
        Self(directory)
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn app(install: &Install, desktop: f32, percent: u16, saved: bool) -> (App, Entity) {
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(install.0.clone());
    let world = app.world_mut();
    world
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(world)
        .unwrap()
        .resolution =
        bevy::window::WindowResolution::new(1920, 1200).with_scale_factor_override(desktop);
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .set_level(eq_client_core::options::Level::UiScale, percent);
    app.insert_resource(UiScale(f32::from(percent) / 100.0))
        .add_systems(Update, crate::skinned::apply)
        .add_systems(
            PostUpdate,
            layout::remember.before(bevy::ui::UiSystems::Layout),
        );
    let entity = app
        .world_mut()
        .run_system_once(|mut commands: Commands| {
            frame(&mut commands, WindowId::Loot, Node::default())
        })
        .unwrap();
    if saved {
        app.world_mut().resource_mut::<Layouts>().0.insert(
            WindowId::Loot,
            layout::Saved {
                entity: Entity::PLACEHOLDER,
                edges: [px(31), px(47), Val::Auto, Val::Auto],
                margin: UiRect::ZERO,
                position_type: PositionType::Absolute,
                minimized: false,
                placed: true,
                size: None,
            },
        );
    }
    (app, entity)
}

fn measured_layout(app: &mut App, desktop: f32) {
    app.add_plugins(TaskPoolPlugin::default())
        .add_plugins(HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(
            PostUpdate,
        ))
        .add_plugins(HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(
            PostUpdate,
        ))
        .init_resource::<UiSurface>()
        .init_resource::<bevy::text::RemSize>()
        .init_resource::<bevy::text::TextPipeline>()
        .init_resource::<bevy::text::FontCx>()
        .init_resource::<bevy::text::ScaleCx>()
        .add_systems(
            PostUpdate,
            (
                propagate_ui_target_cameras,
                ui_layout_system.in_set(bevy::ui::UiSystems::Layout),
            )
                .chain(),
        )
        .configure_sets(
            PostUpdate,
            PropagateSet::<ComputedUiTargetCamera>::default()
                .after(propagate_ui_target_cameras)
                .before(ui_layout_system),
        )
        .configure_sets(
            PostUpdate,
            PropagateSet::<ComputedUiRenderTargetInfo>::default()
                .after(propagate_ui_target_cameras)
                .before(ui_layout_system),
        );
    layout::visibility_tests::install(app);
    layout::install_constraint(app);
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: UVec2::new(1920, 1200),
                    scale_factor: desktop,
                }),
                ..default()
            },
            ..default()
        },
    ));
}

fn position(app: &App, entity: Entity) -> (Val, Val) {
    let node = app.world().get::<Node>(entity).unwrap();
    (node.left, node.top)
}

fn measured(app: &App, entity: Entity, logical: Vec2, factor: f32) {
    let node = app.world().get::<Node>(entity).unwrap();
    assert_eq!((node.width, node.height), (px(100), px(100)));
    let computed = app.world().get::<ComputedNode>(entity).unwrap();
    let transform = app.world().get::<UiGlobalTransform>(entity).unwrap();
    let physical = Rect::from_center_size(transform.translation, computed.size());
    assert!((physical.min - logical * factor).abs().max_element() <= 1.0);
    assert!(
        (computed.size() - Vec2::splat(100.0 * factor))
            .abs()
            .max_element()
            <= 1.0
    );
    assert!((computed.inverse_scale_factor() * factor - 1.0).abs() < 1e-5);
    assert!(physical.min.min_element() >= 0.0);
    assert!(physical.max.cmple(Vec2::new(1920.0, 1200.0)).all());
}

#[test]
fn scaled_defaults_select_logical_keys_and_unlisted_anchors_without_rescaling_saved_positions() {
    let install = Install::new("keys", DEFAULTS);
    for (desktop, percent, expected) in [
        (1.0, 100, (px(1700), px(1000))),
        (1.5, 100, (px(1111), px(666))),
        (1.0, 150, (px(1111), px(666))),
        (1.5, 150, (px(713), px(353))), // Unlisted floor(853.33 x 533.33).
    ] {
        for saved in [false, true] {
            let (mut app, entity) = app(&install, desktop, percent, saved);
            app.update();
            assert_eq!(
                position(&app, entity),
                if saved { (px(31), px(47)) } else { expected }
            );
            assert_eq!(app.world().get::<Frame>(entity).unwrap().placed(), saved);
        }
    }
}

#[test]
fn scaled_defaults_use_actual_measured_bounds_for_one_reachable_clamp() {
    let install = Install::new(
        "clamp",
        "[LootWnd]\nXPos1920x1200=1900\nYPos1920x1200=1190\nXPos1280x800=1250\nYPos1280x800=790\n",
    );
    for (desktop, percent, logical) in [
        (1.0, 100, Vec2::new(1820.0, 1100.0)),
        (1.5, 100, Vec2::new(1180.0, 700.0)),
        (1.0, 150, Vec2::new(1180.0, 700.0)),
    ] {
        let (mut app, entity) = app(&install, desktop, percent, false);
        measured_layout(&mut app, desktop);
        app.update();
        assert_eq!(position(&app, entity), (px(logical.x), px(logical.y)));
        app.update(); // Layout observes the measured clamp's new logical position.
        measured(&app, entity, logical, desktop * f32::from(percent) / 100.0);
        assert!(!app.world().get::<Frame>(entity).unwrap().placed());
    }
}

#[test]
fn hidden_game_defaults_use_intended_scale_before_and_after_the_official_screen_on_the_same_frame()
{
    let install = Install::new("transition", DEFAULTS);
    for saved in [false, true] {
        let (mut app, entity) = app(&install, 1.5, 150, saved);
        measured_layout(&mut app, 1.5);
        app.init_resource::<crate::login::FrontEnd>()
            .init_resource::<crate::login::LoginLook>()
            .insert_resource(crate::loading::Loading::covering_for_tests())
            .insert_resource(crate::loading::Screen::pictured_for_tests());
        crate::device_pixels::install(&mut app);
        // Production presents the loading cover after skin/character drawing.
        // Fitting the scale must not add a reverse scheduling edge.
        app.configure_sets(Update, crate::loading::Shown.after(crate::skinned::apply));
        app.world_mut().get_mut::<Node>(entity).unwrap().display = Display::None;
        app.update();
        assert!((app.world().resource::<UiScale>().0 - 1.0 / 1.5).abs() < 1e-5);
        let expected = if saved {
            Vec2::new(31.0, 47.0)
        } else {
            Vec2::new(713.0, 353.0)
        };
        assert_eq!(position(&app, entity), (px(expected.x), px(expected.y)));
        let children = app.world().get::<Children>(entity).unwrap().to_vec();
        assert_ne!(children, [] as [Entity; 0]);
        app.insert_resource(crate::loading::Loading::default());
        app.world_mut().get_mut::<Node>(entity).unwrap().display = Display::Flex;
        app.update();
        app.update();
        assert!((app.world().resource::<UiScale>().0 - 1.5).abs() < 1e-5);
        assert_eq!(position(&app, entity), (px(expected.x), px(expected.y)));
        assert_eq!(
            app.world().get::<Children>(entity).unwrap().to_vec(),
            children,
            "leaving official mode must not rebuild the cached skin"
        );
        measured(&app, entity, expected, 2.25);
        assert_eq!(app.world().get::<Frame>(entity).unwrap().placed(), saved);
        // Later UI scale changes retain logical placement; they must not
        // re-read first-run keys or rebuild an otherwise unchanged frame.
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .set_level(eq_client_core::options::Level::UiScale, 100);
        app.update();
        app.update();
        assert_eq!(position(&app, entity), (px(expected.x), px(expected.y)));
        assert_eq!(
            app.world().get::<Children>(entity).unwrap().to_vec(),
            children
        );
        measured(&app, entity, expected, 1.5);
    }
}

#[test]
fn physical_canvas_refresh_uses_cached_defaults_without_rebuilding_or_reselecting_on_scale() {
    let install = Install::new("canvas-refresh", DEFAULTS);
    let (mut app, entity) = app(&install, 1.0, 100, false);
    measured_layout(&mut app, 1.0);
    for _ in 0..4 {
        app.update();
    }
    let children = app
        .world()
        .get::<Children>(entity)
        .unwrap()
        .iter()
        .collect::<Vec<_>>();
    assert_eq!(position(&app, entity), (px(1700), px(1000)));
    // Both subsequent source selections must use the entries loaded above.
    std::fs::remove_file(install.0.join("defaults.ini")).unwrap();
    std::fs::remove_file(install.0.join("uifiles/default/EQUI_LootWnd.xml")).unwrap();
    for size in [UVec2::new(1280, 800), UVec2::new(1920, 1200)] {
        let world = app.world_mut();
        world
            .query_filtered::<&mut Window, With<PrimaryWindow>>()
            .single_mut(world)
            .unwrap()
            .resolution
            .set_physical_resolution(size.x, size.y);
        world
            .query::<&mut Camera>()
            .single_mut(world)
            .unwrap()
            .computed
            .target_info
            .as_mut()
            .unwrap()
            .physical_size = size;
        for _ in 0..4 {
            app.update();
        }
        let expected = if size.x == 1280 {
            (px(1111), px(666))
        } else {
            (px(1700), px(1000))
        };
        assert_eq!(position(&app, entity), expected);
        assert_eq!(
            app.world()
                .get::<Children>(entity)
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            children
        );
    }
    for (scale, percent) in [(1.5, 150), (0.75, 75), (1.0, 100)] {
        app.world_mut().resource_mut::<UiScale>().0 = scale;
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .set_level(eq_client_core::options::Level::UiScale, percent);
        for _ in 0..4 {
            app.update();
        }
        let inverse = app
            .world()
            .get::<ComputedNode>(entity)
            .unwrap()
            .inverse_scale_factor();
        let (Val::Px(left), Val::Px(top)) = position(&app, entity) else {
            panic!("expected explicit automatic source coordinates");
        };
        measured(&app, entity, Vec2::new(left, top), inverse.recip());
        let saved = app.world().resource::<Layouts>().0[&WindowId::Loot];
        assert_eq!(saved.edges, [px(1700), px(1000), Val::Auto, Val::Auto]);
    }
    assert_eq!(position(&app, entity), (px(1700), px(1000)));
    assert_eq!(
        app.world()
            .get::<Children>(entity)
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        children
    );
}
