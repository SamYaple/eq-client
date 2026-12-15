//! First-run defaults through actual skin loading and retained layout restoration.
use super::*;
use bevy::ecs::system::RunSystemOnce;

mod actions;
mod scaled;
mod songs;

#[test]
fn first_run_defaults_precede_skin_and_arrangement_but_saved_layouts_win() {
    let directory =
        std::env::temp_dir().join(format!("eq-default-window-layout-{}", std::process::id()));
    let skin = directory.join("uifiles/default");
    std::fs::create_dir_all(&skin).unwrap();
    for file in ["EQUI_Animations.xml", "EQUI_Templates.xml"] {
        std::fs::write(skin.join(file), "<XML/>").unwrap();
    }
    for (file, name) in [
        ("EQUI_ActionsWindow.xml", "ActionsWindow"),
        ("EQUI_GroupWindow.xml", "GroupWindow"),
    ] {
        std::fs::write(skin.join(file), format!("<XML><Screen item=\"{name}\"><Location><X>500</X><Y>300</Y></Location><Size><CX>100</CX><CY>100</CY></Size></Screen></XML>")).unwrap();
    }
    std::fs::write(directory.join("defaults.ini"), "[ActionsWindow]\nXPos1920x1200=1700\nYPos1920x1200=1000\n[GroupWindow]\nXPos1920x1200=1400\nYPos1920x1200=69\n").unwrap();
    for saved in [false, true] {
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(directory.clone());
        let world = app.world_mut();
        world
            .query_filtered::<&mut Window, With<PrimaryWindow>>()
            .single_mut(world)
            .unwrap()
            .resolution
            .set_physical_resolution(1920, 1200);
        app.add_systems(Update, crate::skinned::apply)
            .add_systems(PostUpdate, layout::remember);
        let frames = app
            .world_mut()
            .run_system_once(move |mut commands: Commands| {
                [WindowId::ActionsWindow, WindowId::Group]
                    .map(|id| (id, frame(&mut commands, id, Node::default())))
            })
            .unwrap();
        if saved {
            for (id, _) in frames {
                app.world_mut().resource_mut::<Layouts>().0.insert(
                    id,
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
        }
        app.update();
        app.update();
        for (id, entity) in frames {
            let node = app.world().get::<Node>(entity).unwrap();
            let expected = if saved {
                (px(31), px(47))
            } else if id == WindowId::ActionsWindow {
                (px(1700), px(1000))
            } else {
                (px(1400), px(69))
            };
            assert_eq!((node.left, node.top), expected, "{id:?}, saved={saved}");
            assert_eq!(app.world().get::<Frame>(entity).unwrap().placed(), saved);
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with the default and Velious Titanium skins"]
fn installed_first_run_defaults_place_actions_group_and_loot_at_both_screen_sizes() {
    use eq_client_assets::{sidl::Library, ui::InstalledClient};
    super::layout::installed_position_round_trips_preserve_children_choices_and_the_full_window_launcher();
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let defaults = InstalledClient::Titanium
        .settings(&directory)
        .window_defaults()
        .unwrap();
    for skin in ["default", "velious"] {
        let library = Library::read(&directory, skin).unwrap();
        for screen in [(1920, 1200), (2560, 1600)] {
            let mut app = crate::testing::app();
            app.world_mut()
                .resource_mut::<crate::ViewerSettings>()
                .0
                .eq_directory = Some(directory.clone());
            app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
            let world = app.world_mut();
            world
                .query_filtered::<&mut Window, With<PrimaryWindow>>()
                .single_mut(world)
                .unwrap()
                .resolution
                .set_physical_resolution(screen.0, screen.1);
            app.add_systems(Update, crate::skinned::apply)
                .add_systems(PostUpdate, layout::remember);
            for (id, file, name) in [
                (
                    WindowId::ActionsWindow,
                    "EQUI_ActionsWindow.xml",
                    "ActionsWindow",
                ),
                (WindowId::Group, "EQUI_GroupWindow.xml", "GroupWindow"),
                (WindowId::Loot, "EQUI_LootWnd.xml", "LootWnd"),
            ] {
                let authored = library.window(&directory, skin, file, name).unwrap();
                let expected = defaults
                    .position(&id.section().unwrap(), screen, authored.area)
                    .unwrap();
                let entity = app
                    .world_mut()
                    .run_system_once(move |mut commands: Commands| {
                        frame(&mut commands, id, Node::default())
                    })
                    .unwrap();
                app.update();
                let node = app.world().get::<Node>(entity).unwrap();
                assert_eq!(
                    (node.left, node.top),
                    (px(expected.0), px(expected.1)),
                    "{skin} {id:?} {screen:?}"
                );
                assert!(!app.world().get::<Frame>(entity).unwrap().placed());
            }
        }
    }
}

#[test]
fn exact_negative_defaults_wait_for_the_measured_scaled_viewport_constraint() {
    let directory =
        std::env::temp_dir().join(format!("eq-default-window-clamp-{}", std::process::id()));
    let skin = directory.join("uifiles/default");
    std::fs::create_dir_all(&skin).unwrap();
    for file in ["EQUI_Animations.xml", "EQUI_Templates.xml"] {
        std::fs::write(skin.join(file), "<XML/>").unwrap();
    }
    std::fs::write(skin.join("EQUI_LootWnd.xml"), "<XML><Screen item=\"LootWnd\"><Location><X>37</X><Y>49</Y></Location><Size><CX>200</CX><CY>150</CY></Size></Screen></XML>").unwrap();
    std::fs::write(
        directory.join("defaults.ini"),
        "[LootWnd]\nXPos1600x900=-1\nYPos1600x900=-1\n",
    )
    .unwrap();
    for (scale, physical) in [(1.0, (1600, 900)), (1.5, (2400, 1350))] {
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(directory.clone());
        let world = app.world_mut();
        world
            .query_filtered::<&mut Window, With<PrimaryWindow>>()
            .single_mut(world)
            .unwrap()
            .resolution = bevy::window::WindowResolution::new(physical.0, physical.1)
            .with_scale_factor_override(scale);
        app.add_systems(Update, crate::skinned::apply);
        let entity = app
            .world_mut()
            .run_system_once(|mut commands: Commands| {
                frame(&mut commands, WindowId::Loot, Node::default())
            })
            .unwrap();
        app.update();
        let node = app.world().get::<Node>(entity).unwrap();
        assert_eq!((node.left, node.top), (px(-1), px(-1)));
        // Supply the measured physical bounds that the UI layout pass owns.
        // This manual measurement fixture also declares a currently visible
        // frame; no visibility plugin runs in testing::app.
        app.world_mut()
            .entity_mut(entity)
            .insert(InheritedVisibility::VISIBLE);
        {
            let mut measured = app.world_mut().get_mut::<ComputedNode>(entity).unwrap();
            measured.size = Vec2::new(200.0, 150.0) * scale;
            measured.inverse_scale_factor = 1.0 / scale;
        }
        app.world_mut().run_system_once(layout::constrain).unwrap();
        let node = app.world().get::<Node>(entity).unwrap();
        assert_eq!((node.left, node.top), (px(0), px(0)));
    }
    std::fs::remove_dir_all(directory).unwrap();
}
