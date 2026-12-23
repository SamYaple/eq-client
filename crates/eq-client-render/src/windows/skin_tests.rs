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
    for skin in ["default", "velious"] {
        for scale in [1.0, 1.5] {
            advanced_display_from_options(&directory, skin, scale);
            installed_effects_resize(&directory, skin, scale);
        }
    }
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
        // An explicit placement also survives another skin.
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

fn advanced_frame(app: &mut App) -> Option<Entity> {
    let world = app.world_mut();
    world
        .query_filtered::<(Entity, &WindowId), With<Frame>>()
        .iter(world)
        .find_map(|(entity, id)| (*id == WindowId::AdvancedDisplay).then_some(entity))
}

fn advanced_button(app: &mut App) -> Entity {
    let world = app.world_mut();
    let entity = world
        .query::<(Entity, &crate::skinned::SkinId, &SelectorButton)>()
        .iter(world)
        .find_map(|(entity, skin, toggle)| {
            (skin.window == WindowId::Options
                && skin.id == "ODP_AdvancedButton"
                && toggle.0 == WindowId::AdvancedDisplay)
                .then_some(entity)
        })
        .unwrap();
    // Follow the real authored page instead of assuming its tab index/order.
    let mut ancestor = entity;
    let mut pages = Vec::new();
    while let Some(parent) = world.get::<ChildOf>(ancestor) {
        ancestor = parent.parent();
        if let Some(page) = world.get::<crate::skinned::SkinPage>(ancestor) {
            pages.push(page.clone());
        }
    }
    for page in pages {
        world
            .resource_mut::<crate::skinned::Tabs>()
            .choose_page(&page);
    }
    app.update();
    let mut ancestor = entity;
    loop {
        if let Some(node) = app.world().get::<Node>(ancestor) {
            assert_ne!(
                node.display,
                Display::None,
                "hidden Advanced button ancestor {ancestor:?}"
            );
        }
        let Some(parent) = app.world().get::<ChildOf>(ancestor) else {
            break;
        };
        ancestor = parent.parent();
    }
    entity
}

fn advanced_display_from_options(directory: &std::path::Path, skin: &str, scale: f32) {
    let mut app = skin_app(directory);
    app.insert_resource(UiScale(scale))
        .add_systems(
            Update,
            (
                stack::toggle,
                crate::skinned::close,
                crate::item_slots::frames,
            )
                .chain()
                .before(crate::skinned::apply),
        )
        .add_systems(Update, crate::skinned::tabs.after(crate::skinned::apply));
    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Options);
    app.update();
    assert!(
        app.world()
            .resource::<crate::skinned::Skinned>()
            .has(WindowId::Options),
        "{skin} {scale}"
    );
    let button = advanced_button(&mut app);
    assert!(advanced_frame(&mut app).is_none());
    crate::clicks::testing::press(&mut app, Some(button));
    assert!(
        !app.world()
            .resource::<Shown>()
            .displayed(WindowId::AdvancedDisplay)
    );
    crate::clicks::testing::release(&mut app, None);
    assert!(advanced_frame(&mut app).is_none(), "cancelled press");
    for reopening in [false, true] {
        crate::clicks::testing::press(&mut app, Some(button));
        assert!(advanced_frame(&mut app).is_none(), "press is not release");
        crate::clicks::testing::release(&mut app, Some(button));
        assert!(
            app.world()
                .resource::<Shown>()
                .displayed(WindowId::AdvancedDisplay),
            "{skin} {scale}, reopening={reopening}"
        );
        let frame = advanced_frame(&mut app).expect("released Advanced button creates its frame");
        assert_ne!(
            app.world().get::<Node>(frame).unwrap().display,
            Display::None
        );
        assert!(
            app.world()
                .resource::<crate::skinned::Skinned>()
                .has(WindowId::AdvancedDisplay),
            "{skin} {scale}"
        );
        app.update();
        assert_eq!(advanced_frame(&mut app), Some(frame), "no repeated toggle");
        // Use the authored close box when present, otherwise normal Escape.
        let close = app
            .world_mut()
            .query::<(Entity, &crate::skinned::Closes)>()
            .iter(app.world())
            .find_map(|(entity, closes)| (closes.0 == WindowId::AdvancedDisplay).then_some(entity));
        if let Some(close) = close {
            crate::clicks::testing::click(&mut app, close);
        } else {
            *app.world_mut().resource_mut::<crate::escape::Escape>() =
                crate::escape::Escape::Close(WindowId::AdvancedDisplay);
            app.update();
            *app.world_mut().resource_mut::<crate::escape::Escape>() =
                crate::escape::Escape::Unused;
        }
        assert!(
            !app.world()
                .resource::<Shown>()
                .displayed(WindowId::AdvancedDisplay)
        );
        assert!(advanced_frame(&mut app).is_none(), "closed frame retired");
        assert!(app.world().resource::<Shown>().displayed(WindowId::Options));
    }
}

#[test]
fn advanced_display_options_button_opens_on_release_and_reopens() {
    let directory = std::env::temp_dir().join(format!("eq-advanced-toggle-{}", std::process::id()));
    let skin = directory.join("uifiles/default");
    std::fs::create_dir_all(&skin).unwrap();
    for file in ["EQUI_Animations.xml", "EQUI_Templates.xml"] {
        std::fs::write(skin.join(file), "<XML/>").unwrap();
    }
    std::fs::write(skin.join("EQUI_OptionsWindow.xml"), r#"<XML>
<Button item="ODP_AdvancedButton"><ScreenID>ODP_AdvancedButton</ScreenID><Location><X>20</X><Y>30</Y></Location><Size><CX>120</CX><CY>24</CY></Size><Text>Advanced</Text></Button>
<Screen item="OptionsWindow"><Size><CX>220</CX><CY>140</CY></Size><Pieces>ODP_AdvancedButton</Pieces></Screen></XML>"#).unwrap();
    std::fs::write(
        skin.join("EQUI_AdvancedDisplayOptionsWnd.xml"),
        r#"<XML>
<Screen item="AdvancedDisplayOptionsWindow"><Size><CX>240</CX><CY>180</CY></Size></Screen></XML>"#,
    )
    .unwrap();
    for scale in [1.0, 1.5] {
        advanced_display_from_options(&directory, "default", scale);
    }
    std::fs::remove_dir_all(directory).unwrap();
}

fn effects_frame(app: &mut App) -> Entity {
    let entity = frame(
        &mut app.world_mut().commands(),
        WindowId::Effects,
        Node::default(),
    );
    app.update();
    assert!(
        app.world()
            .resource::<crate::skinned::Skinned>()
            .has(WindowId::Effects)
    );
    entity
}

fn effect_button(app: &mut App, index: u32) -> Entity {
    let world = app.world_mut();
    let id = format!("Buff{index}");
    world
        .query::<(Entity, &crate::skinned::SkinId)>()
        .iter(world)
        .find(|(_, key)| key.window == WindowId::Effects && key.id == id)
        .unwrap()
        .0
}

fn installed_effects_resize(directory: &std::path::Path, skin: &str, scale: f32) {
    let mut app = skin_app(directory);
    app.insert_resource(UiScale(scale));
    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
    let root = effects_frame(&mut app);
    let first = effect_button(&mut app, 0);
    // The skin's own words decide, read here without the client's reader.
    let sizable = declares_sizable(directory, skin, "BuffWindow");
    assert_eq!(
        app.world().get::<Frame>(root).unwrap().resizable(),
        sizable,
        "{skin}"
    );
    if sizable {
        let second = effect_button(&mut app, 1);
        let [Val::Px(left), top, _, Val::Px(height)] = rectangle(&app, first) else {
            panic!("missing first column in {skin}")
        };
        assert_eq!(top, px(0));
        assert_eq!(rectangle(&app, second)[1], px(height + 1.0));
        let mut node = app.world_mut().get_mut::<Node>(root).unwrap();
        let Val::Px(width) = node.width else {
            panic!("a sizable window has an explicit width in {skin}")
        };
        node.width = px(width + 140.0);
        app.update();
        assert_eq!(first, effect_button(&mut app, 0));
        assert!(matches!(rectangle(&app, first)[0], Val::Px(x) if x > left));
    }
}

/// Whether the installed file's own screen says `Style_Sizable` is true.
fn declares_sizable(directory: &std::path::Path, skin: &str, screen: &str) -> bool {
    let file = directory.join(format!("uifiles/{skin}/EQUI_{screen}.xml"));
    let text = String::from_utf8_lossy(&std::fs::read(file).unwrap())
        .split_whitespace()
        .collect::<String>();
    let (_, own) = text
        .split_once(&format!("<Screenitem=\"{screen}\""))
        .expect("the file holds its own screen");
    let (own, _) = own.split_once("</Screen>").unwrap();
    own.contains("<Style_Sizable>true</Style_Sizable>")
}

#[test]
fn effects_resize_reflows_fixed_slots_and_clips_overflow_until_it_fits() {
    let mut serial = 0_u64;
    let root = loop {
        let path =
            std::env::temp_dir().join(format!("eq-effects-resize-{}-{serial}", std::process::id()));
        match std::fs::create_dir(&path) {
            Ok(()) => break path,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => serial += 1,
            Err(e) => panic!("{e}"),
        }
    };
    let skin = root.join("uifiles/default");
    std::fs::create_dir_all(&skin).unwrap();
    for file in ["EQUI_Animations.xml", "EQUI_Templates.xml"] {
        std::fs::write(skin.join(file), "<XML/>").unwrap();
    }
    let mut xml = String::from("<XML>");
    let mut pieces = String::new();
    for index in 0..25 {
        use std::fmt::Write;
        write!(xml, r#"<Button item="B{index}"><ScreenID>Buff{index}</ScreenID><Location><X>3</X><Y>3</Y></Location><Size><CX>34</CX><CY>34</CY></Size></Button>"#).unwrap();
        write!(pieces, "<Pieces>B{index}</Pieces>").unwrap();
    }
    std::fs::write(skin.join("EQUI_BuffWindow.xml"), format!(r#"{xml}<Screen item="BuffWindow"><Size><CX>140</CX><CY>210</CY></Size><Style_Sizable>true</Style_Sizable>{pieces}</Screen></XML>"#)).unwrap();
    let mut app = skin_app(&root);
    let frame = effects_frame(&mut app);
    assert!(app.world().get::<Frame>(frame).unwrap().resizable());
    assert!(declares_sizable(&root, "default", "BuffWindow"));
    let first = effect_button(&mut app, 0);
    let sixth = effect_button(&mut app, 5);
    let last = effect_button(&mut app, 24);
    assert_eq!(rectangle(&app, first), [px(105), px(0), px(34), px(34)]);
    assert_eq!(rectangle(&app, sixth), [px(105), px(175), px(34), px(34)]);
    assert_eq!(
        app.world().get::<Node>(last).unwrap().display,
        Display::None
    );
    {
        let mut node = app.world_mut().get_mut::<Node>(frame).unwrap();
        node.width = px(175);
        node.height = px(175);
    }
    app.update();
    assert_eq!(rectangle(&app, sixth), [px(105), px(0), px(34), px(34)]);
    assert_eq!(last, effect_button(&mut app, 24));
    assert_eq!(rectangle(&app, last), [px(0), px(140), px(34), px(34)]);
    assert_ne!(
        app.world().get::<Node>(last).unwrap().display,
        Display::None
    );
    std::fs::remove_dir_all(root).unwrap();
}
