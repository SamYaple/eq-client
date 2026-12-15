//! Installed skin loading and layout continuity, without a game or GPU session.
use super::*;
use bevy::ecs::system::RunSystemOnce;

fn loot_frame(app: &mut App) -> Entity {
    app.world_mut()
        .run_system_once(|mut commands: Commands| {
            frame(
                &mut commands,
                WindowId::Loot,
                Node {
                    display: Display::None,
                    ..default()
                },
            )
        })
        .unwrap()
}

fn rectangle(app: &App, entity: Entity) -> [Val; 4] {
    let node = app.world().get::<Node>(entity).unwrap();
    [node.left, node.top, node.width, node.height]
}

fn skin_app(directory: &std::path::Path) -> App {
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(directory.to_owned());
    app.init_resource::<Moves>()
        .add_systems(Update, crate::skinned::apply)
        .add_systems(
            PostUpdate,
            (
                layout::remember,
                scripted_moves,
                crate::skinned::reflow_layout,
            )
                .chain(),
        );
    assert!(
        app.world()
            .resource::<crate::options::OptionsState>()
            .options
            .qol
            .on(eq_client_core::qol::Fix::WindowsApart)
    );
    assert!(WindowId::Loot.arranged(|_| Vec2::ZERO).is_none());
    app
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL with the default and Velious Titanium skins"]
fn installed_loot_skins_keep_effective_first_open_and_cached_reopen_positions() {
    use eq_client_assets::{sidl::Library, ui::InstalledClient};
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    crate::compass::installed_tracked_compass(&directory);
    let defaults = InstalledClient::Titanium
        .settings(&directory)
        .window_defaults();
    for saved in [false, true] {
        let mut app = skin_app(&directory);
        if saved {
            app.world_mut().resource_mut::<Layouts>().0.insert(
                WindowId::Loot,
                layout::Saved {
                    entity: Entity::PLACEHOLDER,
                    edges: [px(211), px(143), Val::Auto, Val::Auto],
                    margin: UiRect::ZERO,
                    position_type: PositionType::Absolute,
                    minimized: false,
                    placed: true,
                    size: None,
                },
            );
        }
        // The same frame changes skins; replacements exercise retained layouts
        // and the production screen/art caches after the first open.
        let mut entity = loot_frame(&mut app);
        for skin in ["default", "velious", "default"] {
            let authored = Library::read(&directory, skin)
                .unwrap()
                .window(&directory, skin, "EQUI_LootWnd.xml", "LootWnd")
                .unwrap()
                .area;
            let viewport = app
                .world_mut()
                .query_filtered::<&Window, With<PrimaryWindow>>()
                .single(app.world())
                .unwrap()
                .physical_size();
            let (left, top) = if saved {
                (211.0, 143.0)
            } else {
                defaults
                    .as_ref()
                    .and_then(|defaults| {
                        defaults.position("LootWnd", (viewport.x, viewport.y), authored)
                    })
                    .unwrap_or((authored.x, authored.y))
            };
            app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
            app.update();
            let expected = [px(left), px(top), px(authored.width), px(authored.height)];
            assert_eq!(
                rectangle(&app, entity),
                expected,
                "hidden {skin}, saved={saved}"
            );
            assert!(
                app.world()
                    .resource::<crate::skinned::Skinned>()
                    .has(WindowId::Loot)
            );
            assert_eq!(app.world().get::<Frame>(entity).unwrap().placed(), saved);
            app.world_mut().get_mut::<Node>(entity).unwrap().display = Display::Flex;
            app.update();
            assert_eq!(
                rectangle(&app, entity),
                expected,
                "shown {skin}, saved={saved}"
            );
            app.world_mut().despawn(entity);
            entity = loot_frame(&mut app);
            app.update();
            assert_eq!(
                rectangle(&app, entity),
                expected,
                "reopened {skin}, saved={saved}"
            );
        }
        // A normal scripted move is explicit too, and survives another skin.
        app.world_mut()
            .resource_mut::<Moves>()
            .0
            .push((WindowId::Loot, Vec2::new(97.0, 61.0)));
        app.update();
        app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = "velious".into();
        app.update();
        assert_eq!(&rectangle(&app, entity)[..2], &[px(97), px(61)]);
        assert!(app.world().get::<Frame>(entity).unwrap().placed());
    }
}

#[test]
fn a_newly_skinned_loot_frame_does_not_inherit_unplaced_fallback_edges() {
    let directory =
        std::env::temp_dir().join(format!("eq-loot-fallback-layout-{}", std::process::id()));
    let default_skin = directory.join("uifiles/default");
    let custom_skin = directory.join("uifiles/custom");
    std::fs::create_dir_all(&default_skin).unwrap();
    std::fs::create_dir_all(&custom_skin).unwrap();
    for file in ["EQUI_Animations.xml", "EQUI_Templates.xml"] {
        std::fs::write(default_skin.join(file), "<XML/>").unwrap();
    }
    std::fs::write(custom_skin.join("EQUI_LootWnd.xml"), "<XML><Screen item=\"LootWnd\"><Location><X>37</X><Y>49</Y></Location><Size><CX>200</CX><CY>150</CY></Size></Screen></XML>").unwrap();
    for explicit in [false, true] {
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(directory.clone());
        app.add_systems(Update, crate::skinned::apply)
            .add_systems(PostUpdate, layout::remember);
        let old = loot_frame(&mut app);
        if explicit {
            let mut node = app.world_mut().get_mut::<Node>(old).unwrap();
            node.left = px(91);
            node.top = px(63);
            app.world_mut().get_mut::<Frame>(old).unwrap().placed = true;
        }
        app.update();
        assert!(
            !app.world()
                .resource::<crate::skinned::Skinned>()
                .has(WindowId::Loot)
        );
        let fallback = rectangle(&app, old);
        app.world_mut().despawn(old);
        app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = "custom".into();
        let new = loot_frame(&mut app);
        app.update();
        let expected = if explicit {
            [fallback[0], fallback[1], px(200), px(150)]
        } else {
            [px(37), px(49), px(200), px(150)]
        };
        assert_eq!(rectangle(&app, new), expected, "explicit={explicit}");
        assert_eq!(app.world().get::<Frame>(new).unwrap().placed(), explicit);
    }
    std::fs::remove_dir_all(directory).unwrap();
}
