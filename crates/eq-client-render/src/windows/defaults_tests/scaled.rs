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
        // Returning to 100% must select the desktop's 1280 by 800 defaults
        // without rebuilding the window or changing a saved placement.
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .set_level(eq_client_core::options::Level::UiScale, 100);
        app.update();
        app.update();
        let expected = if saved {
            expected
        } else {
            Vec2::new(1111.0, 666.0)
        };
        assert_eq!(position(&app, entity), (px(expected.x), px(expected.y)));
        assert_eq!(
            app.world().get::<Children>(entity).unwrap().to_vec(),
            children
        );
        measured(&app, entity, expected, 1.5);
    }
}

#[test]
fn physical_and_logical_canvas_changes_reuse_cached_defaults_without_rebuilding() {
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
    for (scale, percent, expected) in [
        (1.5, 150, (1111, 666)),
        (0.75, 75, (2420, 1420)),
        (1.0, 100, (1700, 1000)),
    ] {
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
        assert_eq!(
            saved.edges,
            [px(expected.0), px(expected.1), Val::Auto, Val::Auto]
        );
        assert_eq!(position(&app, entity), (px(expected.0), px(expected.1)));
        assert!(!saved.placed);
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

#[test]
fn a_character_scale_loaded_after_the_shared_scale_uses_the_same_anchors_as_a_fresh_open() {
    let install = Install::new("character-scale", DEFAULTS);
    let (mut fresh, other) = app(&install, 1.0, 85, false);
    measured_layout(&mut fresh, 1.0);
    let (mut app, entity) = app(&install, 1.0, 100, false);
    measured_layout(&mut app, 1.0);
    let directory = crate::profile_files::Scratch::new();
    let saved = eq_client_core::options::Options {
        ui_scale: 85,
        ..default()
    }
    .text();
    let shared = eq_client_core::options::Options {
        ui_scale: 100,
        ..default()
    }
    .text();
    std::fs::write(directory.0.join("options.txt"), shared).unwrap();
    let own = directory.0.join("options-ExampleWorld-Example.txt");
    std::fs::write(&own, &saved).unwrap();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .settings_directory = Some(directory.0.clone());
    app.add_systems(
        Update,
        (crate::profile_files::follow, crate::options::persist)
            .chain()
            .before(crate::skinned::apply),
    );
    for _ in 0..4 {
        fresh.update();
        app.update();
    }
    let children = app.world().get::<Children>(entity).unwrap().to_vec();
    assert_eq!(position(&app, entity), (px(1700), px(1000)));
    assert_eq!(position(&fresh, other), (px(2118), px(1231)));
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::WorldName {
            short_name: "ExampleWorld".into(),
        }],
    );
    let mut player = crate::online::testing::player(7);
    player.name = "Example".into();
    crate::online::testing::admit(&mut online, 1, player);
    app.insert_resource(online);
    app.world_mut().resource_mut::<UiScale>().0 = 0.85;
    // The first draw at the character's scale already has the new placement.
    app.update();
    assert_eq!(
        app.world()
            .resource::<crate::options::OptionsState>()
            .options
            .ui_scale,
        85
    );
    assert_eq!(position(&app, entity), position(&fresh, other));
    measured(&app, entity, Vec2::new(2118., 1231.), 0.85);
    assert_eq!(
        children,
        app.world().get::<Children>(entity).unwrap().to_vec()
    );
    assert_eq!(std::fs::read_to_string(own).unwrap(), saved);
}

#[test]
fn untouched_options_keeps_its_open_position_when_the_slider_changes_scale() {
    let install = Install::new(
        "options-slider",
        "[OptionsWindow]\nXPos1920x1200=310\nYPos1920x1200=202\nXPos1280x800=110\nYPos1280x800=66\n",
    );
    std::fs::write(
        install.0.join("uifiles/default/EQUI_OptionsWindow.xml"),
        r#"<XML><Screen item="OptionsWindow"><Location><X>0</X><Y>0</Y></Location><Size><CX>270</CX><CY>240</CY></Size></Screen></XML>"#,
    ).unwrap();
    let (mut app, _) = app(&install, 1.0, 100, false);
    measured_layout(&mut app, 1.0);
    app.add_systems(
        Update,
        crate::item_slots::frames.before(crate::skinned::apply),
    );
    let open = |app: &mut App| {
        app.world_mut()
            .resource_mut::<Shown>()
            .open(WindowId::Options);
        app.update();
        let world = app.world_mut();
        world
            .query::<(Entity, &WindowId)>()
            .iter(world)
            .find_map(|(entity, id)| (*id == WindowId::Options).then_some(entity))
            .unwrap()
    };
    let entity = open(&mut app);
    for percent in [100, 150, 100, 150] {
        app.world_mut().resource_mut::<UiScale>().0 = f32::from(percent) / 100.0;
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .set_level(eq_client_core::options::Level::UiScale, percent);
        for _ in 0..4 {
            app.update();
        }
        assert_eq!(position(&app, entity), (px(310), px(202)));
        let saved = app.world().resource::<Layouts>().0[&WindowId::Options];
        assert_eq!(saved.edges, [px(310), px(202), Val::Auto, Val::Auto]);
        assert!(!saved.placed);
    }
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::Options);
    app.update();
    assert!(app.world().get_entity(entity).is_err());
    let reopened = open(&mut app);
    assert_eq!(position(&app, reopened), (px(110), px(66)));
}

/// An inventory over the loot window's opening, with untouched windows kept
/// apart.
fn beside_inventory(app: &mut App) -> Entity {
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::WindowsApart, true);
    app.world_mut()
        .spawn((
            WindowId::Inventory,
            Frame::default(),
            InheritedVisibility::VISIBLE,
            Node {
                position_type: PositionType::Absolute,
                left: px(280),
                top: px(150),
                width: px(300),
                height: px(340),
                ..default()
            },
        ))
        .id()
}

#[test]
fn a_loot_window_arranged_beside_inventory_takes_the_default_of_a_new_scale() {
    let install = Install::new(
        "beside",
        "[LootWnd]\nXPos1920x1200=300\nYPos1920x1200=200\nXPos1280x800=900\nYPos1280x800=500\n",
    );
    let (mut app, loot) = app(&install, 1.0, 100, false);
    measured_layout(&mut app, 1.0);
    let inventory = beside_inventory(&mut app);
    let mut arranged = None;
    for (percent, default) in [(100, [300, 200]), (150, [900, 500]), (100, [300, 200])] {
        app.world_mut().resource_mut::<UiScale>().0 = f32::from(percent) / 100.0;
        app.world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .set_level(eq_client_core::options::Level::UiScale, percent);
        for _ in 0..6 {
            app.update();
        }
        let [x, y] = default.map(px);
        let saved = app.world().resource::<Layouts>().0[&WindowId::Loot];
        assert_eq!(saved.edges, [x, y, Val::Auto, Val::Auto]);
        assert!(!saved.placed);
        assert_eq!(position(&app, inventory), (px(280), px(150)));
        // The inventory lies over its place at 100% only.
        let place = position(&app, loot);
        assert_eq!(place == (x, y), percent == 150);
        if percent == 100 {
            assert_eq!(*arranged.get_or_insert(place), place);
        }
    }
}

#[test]
fn a_loot_window_arranged_beside_inventory_takes_the_default_of_a_new_screen_size() {
    let install = Install::new(
        "beside-resize",
        "[LootWnd]\nXPos1920x1200=300\nYPos1920x1200=200\nXPos1280x800=900\nYPos1280x800=500\n",
    );
    let (mut app, loot) = app(&install, 1.0, 100, false);
    measured_layout(&mut app, 1.0);
    let inventory = beside_inventory(&mut app);
    for _ in 0..4 {
        app.update();
    }
    assert_ne!(position(&app, loot), (px(300), px(200)));
    let size = UVec2::new(1280, 800);
    let world = app.world_mut();
    world
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(world)
        .unwrap()
        .resolution
        .set_physical_resolution(size.x, size.y);
    let mut camera = world.query::<&mut Camera>().single_mut(world).unwrap();
    camera.computed.target_info.as_mut().unwrap().physical_size = size;
    for _ in 0..6 {
        app.update();
    }
    assert_eq!(position(&app, loot), (px(900), px(500)));
    assert_eq!(position(&app, inventory), (px(280), px(150)));
    let saved = app.world().resource::<Layouts>().0[&WindowId::Loot];
    assert_eq!(saved.edges, [px(900), px(500), Val::Auto, Val::Auto]);
    assert!(!saved.placed);
}
