use super::*;
use crate::keys::Holder;
use bevy::window::PrimaryWindow;

#[test]
fn titanium_window_keys_control_hud_visibility_and_open_floating_windows() {
    let mut app = crate::testing::app();
    app.add_systems(Update, (toggle, hide).chain());
    let frames = [WindowId::Player, WindowId::Target].map(|id| {
        app.world_mut()
            .spawn((super::super::Frame::default(), id, Node::default()))
            .id()
    });
    let press = |app: &mut App, key| {
        {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.reset_all();
            input.press(KeyCode::AltLeft);
            input.press(key);
        }
        app.update();
    };
    for (frame, key) in frames.into_iter().zip([KeyCode::KeyY, KeyCode::KeyT]) {
        press(&mut app, key);
        assert_eq!(
            app.world().get::<Node>(frame).unwrap().display,
            Display::None
        );
        press(&mut app, key);
        assert_eq!(
            app.world().get::<Node>(frame).unwrap().display,
            Display::Flex
        );
    }
    press(&mut app, KeyCode::KeyG);
    assert!(app.world().resource::<Shown>().displayed(WindowId::Guild));
    press(&mut app, KeyCode::KeyG);
    assert!(!app.world().resource::<Shown>().displayed(WindowId::Guild));
    // The group window's key shows and closes it with no group.
    assert!(app.world().resource::<Shown>().displayed(WindowId::Group));
    press(&mut app, KeyCode::KeyP);
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Group));
    press(&mut app, KeyCode::KeyP);
    assert!(app.world().resource::<Shown>().displayed(WindowId::Group));
}

#[test]
fn a_window_something_else_opens_stays_hidden_until_the_player_shows_it() {
    let mut shown = Shown::default();
    shown.toggle(WindowId::ShortEffects);
    assert!(!shown.is_open(WindowId::ShortEffects));
    shown.open(WindowId::ShortEffects);
    assert!(!shown.displayed(WindowId::ShortEffects));
    shown.toggle(WindowId::ShortEffects);
    assert!(shown.displayed(WindowId::ShortEffects));
}

#[test]
fn the_players_choice_reads_and_writes_what_their_toggle_flips() {
    let mut shown = Shown::default();
    // A window the player opens: the pet window starts closed.
    assert!(!shown.chosen(WindowId::PetInfo));
    shown.toggle(WindowId::PetInfo);
    assert!(shown.chosen(WindowId::PetInfo) && shown.displayed(WindowId::PetInfo));
    shown.choose(WindowId::PetInfo, false);
    assert!(!shown.is_open(WindowId::PetInfo));
    // A window something else opens: the choice is the hiding, whether
    // or not it is open now.
    assert!(shown.chosen(WindowId::ShortEffects));
    shown.choose(WindowId::ShortEffects, false);
    shown.open(WindowId::ShortEffects);
    assert!(!shown.chosen(WindowId::ShortEffects));
    assert!(!shown.displayed(WindowId::ShortEffects));
    shown.toggle(WindowId::ShortEffects);
    assert!(shown.chosen(WindowId::ShortEffects));
}

#[test]
fn a_raised_window_draws_in_front_of_the_rest() {
    let mut stack = Stack::default();
    stack.raise(WindowId::Inventory);
    assert!(stack.z(WindowId::Inventory) > stack.z(WindowId::Loot));
    assert_eq!(stack.front_to_back().next(), Some(WindowId::Inventory));
    stack.raise(WindowId::Loot);
    assert_eq!(
        stack.front_to_back().take(2).collect::<Vec<_>>(),
        [WindowId::Loot, WindowId::Inventory]
    );
}

#[test]
fn a_window_comes_to_the_front_when_it_opens() {
    let mut app = crate::testing::app();
    app.add_systems(Update, raise_opened);
    let frame = |app: &mut App, id: WindowId| {
        app.world_mut()
            .spawn((
                super::super::Frame::default(),
                id,
                Node {
                    display: Display::None,
                    ..default()
                },
            ))
            .id()
    };
    let inventory = frame(&mut app, WindowId::Inventory);
    let merchant = frame(&mut app, WindowId::Merchant);
    app.update();
    let set = |app: &mut App, entity, node: Node| {
        *app.world_mut().get_mut::<Node>(entity).unwrap() = node;
    };
    let front = |app: &App| app.world().resource::<Stack>().front_to_back().next();
    let shown = Node {
        display: Display::Flex,
        ..default()
    };
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Inventory);
    set(&mut app, inventory, shown.clone());
    app.update();
    assert_eq!(front(&app), Some(WindowId::Inventory));
    // The server opens a shop over the inventory.
    set(&mut app, merchant, shown.clone());
    app.update();
    assert_eq!(front(&app), Some(WindowId::Merchant));
    // Moving an open window leaves it where it is in the stack.
    set(
        &mut app,
        inventory,
        Node {
            left: px(5),
            ..shown
        },
    );
    app.update();
    assert_eq!(front(&app), Some(WindowId::Merchant));
    // A close while the frame is absent still ends that opening.
    app.world_mut().despawn(inventory);
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::Inventory);
    app.update();
    let inventory = frame(&mut app, WindowId::Inventory);
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Inventory);
    set(&mut app, inventory, Node::default());
    app.update();
    assert_eq!(front(&app), Some(WindowId::Inventory));
}

#[test]
fn tools_share_the_world_stack_but_stay_above_the_front_end() {
    let mut app = crate::testing::app();
    app.add_systems(Update, (raise_opened, restack).chain());
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Scripts);
    let scripts = app
        .world_mut()
        .spawn((
            super::super::Frame::default(),
            WindowId::Scripts,
            Node::default(),
            GlobalZIndex(0),
        ))
        .id();
    app.update();
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Options);
    let options = app
        .world_mut()
        .spawn((
            super::super::Frame::default(),
            WindowId::Options,
            Node::default(),
            GlobalZIndex(0),
        ))
        .id();
    app.update();
    let z = |app: &App, entity| app.world().get::<GlobalZIndex>(entity).unwrap().0;
    assert!(z(&app, options) > z(&app, scripts));
    app.world_mut()
        .resource_mut::<Stack>()
        .raise(WindowId::Scripts);
    app.update();
    assert!(z(&app, scripts) > z(&app, options));
    assert!(z(&app, scripts) < Layer::Popup.base());
    // With an online run still at login, the tool clears the full-screen UI.
    app.insert_resource(crate::online::OnlineState::new(true));
    app.update();
    assert!(z(&app, scripts) > Layer::Screen.base());
    app.insert_resource(crate::online::OnlineState::new(false));
    app.update();
    assert!(z(&app, scripts) < Layer::Popup.base());
}

#[test]
fn native_map_keys_toggle_and_control_m_keeps_its_native_reservation() {
    use eq_client_assets::ui::InstalledClient;
    for client in [InstalledClient::Titanium, InstalledClient::EqMac] {
        let mut app = crate::testing::app();
        app.insert_resource(crate::keys::KeyMap::for_client(client));
        app.add_systems(Update, toggle);
        for (key, opened) in [(KeyCode::Backspace, true), (KeyCode::KeyM, false)] {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(key);
            app.update();
            assert_eq!(
                app.world().resource::<Shown>().is_open(WindowId::Map),
                opened
            );
        }
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::KeyM);
        app.update();
        assert!(!app.world().resource::<Shown>().is_open(WindowId::Map));
    }
}

#[test]
fn the_map_opens_without_a_server_capability() {
    use eq_client_core::{Capability, WorldEvent};
    let mut app = crate::testing::app();
    app.add_systems(Update, toggle);
    let mut online = crate::online::OnlineState::new(true);
    // A session that offers everything but the map.
    crate::online::testing::news(
        &mut online,
        [WorldEvent::Entered {
            capabilities: Capability::ALL
                .into_iter()
                .filter(|capability| *capability != Capability::Map)
                .collect(),
            choices: Vec::new(),
            session_id: 1,
            zone: "qeytoqrg".into(),
            player: Box::new(crate::online::testing::player(7)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    app.insert_resource(online);
    let button = app
        .world_mut()
        .spawn((SelectorButton(WindowId::Map), Interaction::None))
        .id();
    crate::clicks::testing::click(&mut app, button);
    assert!(app.world().resource::<Shown>().is_open(WindowId::Map));
    // A second click closes it, without changing server capabilities.
    crate::clicks::testing::click(&mut app, button);
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Map));
    // Offered, it opens just the same.
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
    app.insert_resource(online);
    crate::clicks::testing::click(&mut app, button);
    assert!(app.world().resource::<Shown>().is_open(WindowId::Map));
}

#[test]
fn keys_and_the_selector_open_and_close_the_toggled_windows() {
    let mut app = crate::testing::app();
    app.add_systems(Update, toggle);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyI);
    app.update();
    assert!(app.world().resource::<Shown>().is_open(WindowId::Inventory));
    assert_eq!(
        app.world().resource::<Stack>().front_to_back().next(),
        Some(WindowId::Inventory)
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    let button = app
        .world_mut()
        .spawn((SelectorButton(WindowId::Inventory), Interaction::None))
        .id();
    crate::clicks::testing::click(&mut app, button);
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Inventory));
    // The open chat line passes Ctrl chords on to the key map, as
    // Titanium's chat edit does (0x5b9730), but another text field keeps
    // every key.
    app.world_mut().entity_mut(button).despawn();
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .set(Holder::Quantity, true);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyB);
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Spellbook));
    {
        let world = app.world_mut();
        world
            .resource_mut::<crate::keys::Typing>()
            .set(Holder::Quantity, false);
        world.resource_mut::<crate::keys::Typing>().composing = true;
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyB);
    app.update();
    assert!(app.world().resource::<Shown>().is_open(WindowId::Spellbook));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    // Escape closes the window it picked.
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Spellbook);
    *app.world_mut().resource_mut::<crate::escape::Escape>() =
        crate::escape::Escape::Close(WindowId::Spellbook);
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(WindowId::Spellbook));
}

#[test]
fn the_selector_hides_and_shows_a_window_something_else_opens() {
    let mut app = crate::testing::app();
    app.add_systems(Update, (toggle, hide).chain());
    let hotbar = app
        .world_mut()
        .spawn((
            WindowId::Actions,
            super::super::Frame::default(),
            Node::default(),
        ))
        .id();
    let press = |app: &mut App, window| {
        let button = app
            .world_mut()
            .spawn((SelectorButton(window), Interaction::None))
            .id();
        crate::clicks::testing::click(app, button);
        app.world_mut().entity_mut(button).despawn();
    };
    let display = |app: &App| app.world().get::<Node>(hotbar).unwrap().display;
    app.update();
    assert_eq!(display(&app), Display::Flex);
    // Hidden, the hotbar stays open but its frame is gone from view.
    press(&mut app, WindowId::Actions);
    let shown = app.world().resource::<Shown>();
    assert!(shown.is_open(WindowId::Actions) && !shown.displayed(WindowId::Actions));
    assert_eq!(display(&app), Display::None);
    press(&mut app, WindowId::Actions);
    assert_eq!(display(&app), Display::Flex);
    // The pet window is the player's to show and close, pet or no pet.
    press(&mut app, WindowId::PetInfo);
    assert!(app.world().resource::<Shown>().displayed(WindowId::PetInfo));
    press(&mut app, WindowId::PetInfo);
    assert!(!app.world().resource::<Shown>().is_open(WindowId::PetInfo));
}

#[test]
fn spell_gem_frames_follow_the_profile_without_overwriting_saved_choices() {
    for client in [
        eq_client_assets::ui::InstalledClient::Titanium,
        eq_client_assets::ui::InstalledClient::EqMac,
    ] {
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .installed_client = client;
        app.add_systems(Update, (crate::hud::spell_visibility, hide).chain());
        // Both kinds of HUD frame share the same window visibility owner.
        let frames: Vec<_> = (0..2)
            .map(|_| {
                app.world_mut()
                    .spawn((
                        WindowId::Spells,
                        super::super::Frame::default(),
                        Node::default(),
                    ))
                    .id()
            })
            .collect();
        let enter = |app: &mut App, class| {
            let mut player = crate::online::testing::player(1);
            player.class = Some(class);
            player.level = 65;
            // Contradictory mana/gems on melee classes must not expose the UI.
            let caster = !matches!(class, 1 | 7 | 9 | 16);
            player.mana = if caster { 0 } else { 100 };
            player.memorized_spells = if caster { [None; 8] } else { [Some(42); 8] };
            crate::online::testing::admit(
                &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
                7,
                player,
            );
            app.update();
        };
        let display = |app: &App, wanted| {
            for frame in &frames {
                assert_eq!(app.world().get::<Node>(*frame).unwrap().display, wanted);
            }
        };
        for class in 1..=16 {
            enter(&mut app, class);
            display(
                &app,
                if matches!(class, 1 | 7 | 9 | 16) {
                    Display::None
                } else {
                    Display::Flex
                },
            );
        }
        app.world_mut()
            .resource_mut::<Shown>()
            .hide(WindowId::Spells, true);
        enter(&mut app, 1);
        enter(&mut app, 2);
        display(&app, Display::None);
        app.world_mut()
            .resource_mut::<Shown>()
            .hide(WindowId::Spells, false);
        app.update();
        display(&app, Display::Flex);
    }
}

#[test]
fn closing_a_window_something_else_opens_hides_it() {
    let mut shown = Shown::default();
    let id = WindowId::ShortEffects;
    shown.open(id);
    shown.dismiss(id);
    assert!(shown.is_open(id) && !shown.displayed(id));
    // Its owner closing and opening it again leaves it hidden.
    shown.close(id);
    shown.open(id);
    assert!(!shown.displayed(id));
    // Any other window is closed.
    shown.open(WindowId::Inventory);
    shown.dismiss(WindowId::Inventory);
    assert!(!shown.is_open(WindowId::Inventory));
}

#[test]
fn floating_windows_drawn_take_places_only_among_those_drawn() {
    let mut stack = Stack::default();
    let floating: Vec<WindowId> = WindowId::ALL
        .into_iter()
        .filter(|id| id.describe().layer == Layer::Floating && id.describe().layer.stacked())
        .collect();
    let front = *floating.last().unwrap();
    stack.raise(front);
    // Counting every window in the stack puts the frontmost one at least as
    // far up as there are floating windows registered: 40 or more reach the
    // popups' places.
    let count = i32::try_from(floating.len()).unwrap();
    assert!(stack.z(front) >= Layer::Floating.base() + count - 1);
    // Counting only the windows drawn keeps it in its layer, in front of
    // the others drawn, whose order holds.
    let drawn = [floating[0], floating[1], front];
    let among = |id| stack.z_among(id, |other| drawn.contains(&other));
    assert_eq!(among(floating[0]), Layer::Floating.base());
    assert_eq!(among(floating[1]), Layer::Floating.base() + 1);
    assert_eq!(among(front), Layer::Floating.base() + 2);
    stack.raise(floating[0]);
    let among = |id| stack.z_among(id, |other| drawn.contains(&other));
    assert_eq!(among(floating[0]), Layer::Floating.base() + 2);
    assert_eq!(among(front), Layer::Floating.base() + 1);
}

#[test]
fn confirmation_stays_above_entity_info_and_popups_in_world_and_at_login() {
    let mut app = crate::testing::app();
    app.add_systems(Update, restack);
    let confirm = app
        .world_mut()
        .spawn((WindowId::Confirmation, GlobalZIndex(0)))
        .id();
    let dialog = app
        .world_mut()
        .spawn((WindowId::ServerDialog, GlobalZIndex(Layer::Dialog.base())))
        .id();
    let popup = app
        .world_mut()
        .spawn((WindowId::Item, GlobalZIndex(Layer::Popup.base())))
        .id();
    for in_world in [false, true] {
        let mut online = crate::online::OnlineState::new(true);
        if in_world {
            crate::online::testing::admit(&mut online, 1, crate::online::testing::player(7));
        }
        app.insert_resource(online);
        app.world_mut()
            .resource_mut::<Stack>()
            .raise(WindowId::ServerDialog);
        app.update();
        let z = |id| app.world().get::<GlobalZIndex>(id).unwrap().0;
        assert!(z(confirm) > z(dialog));
        assert!(z(confirm) > z(popup));
    }
}

#[test]
fn restored_windows_keep_their_order_when_an_open_frame_arrives_late() {
    let mut app = crate::testing::app();
    app.add_systems(Update, (raise, raise_opened, restack).chain());
    let frame = |app: &mut App, id, at: Vec2, size| {
        app.world_mut()
            .spawn((
                super::super::Frame::default(),
                id,
                Node::default(),
                GlobalZIndex(0),
                ComputedNode { size, ..default() },
                UiGlobalTransform::from_xy(at.x, at.y),
            ))
            .id()
    };
    let above = |app: &App, a, b| {
        let z = |entity| app.world().get::<GlobalZIndex>(entity).unwrap().0;
        z(a) > z(b)
    };
    // Both windows are already shown. The effects panel has to wait
    // for the first buff snapshot before it can build its frame.
    app.world_mut().resource_mut::<Shown>().open(WindowId::Map);
    let map = frame(
        &mut app,
        WindowId::Map,
        Vec2::new(365., 295.),
        Vec2::new(590., 470.),
    );
    app.update();
    let effects = frame(
        &mut app,
        WindowId::Effects,
        Vec2::new(400., 337.5),
        Vec2::new(200., 375.),
    );
    app.update();
    assert!(
        above(&app, map, effects),
        "late frame covered the restored map"
    );
    // A real close and reopen must still move the panel to the front.
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::Effects);
    app.world_mut().get_mut::<Node>(effects).unwrap().display = Display::None;
    app.update();
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Effects);
    app.world_mut().get_mut::<Node>(effects).unwrap().display = Display::Flex;
    app.update();
    assert!(above(&app, effects, map));
    // A native press in the exposed part of the map raises it again.
    let world = app.world_mut();
    world
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(world)
        .unwrap()
        .set_physical_cursor_position(Some(bevy::math::DVec2::new(410., 120.)));
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    assert!(above(&app, map, effects));
}

/// A window drawn during a frame, over one already open, is in front in that
/// very frame, whether the player or the server opened it.
#[test]
fn a_window_is_in_front_in_the_frame_that_draws_it() {
    #[derive(Resource)]
    struct Opens(WindowId);
    for id in [WindowId::AlternateAdvancement, WindowId::Merchant] {
        let mut app = crate::testing::app();
        crate::systems::configure_stages(&mut app);
        crate::windows::register_layout::<crate::chat::ChatState>(&mut app);
        app.add_systems(
            Update,
            (|opens: Res<Opens>, mut commands: Commands| {
                super::super::frame(&mut commands, opens.0, Node::default());
            })
            .run_if(resource_added::<Opens>)
            .in_set(crate::Stage::Present),
        );
        let place = |app: &mut App, id| {
            let world = app.world_mut();
            world
                .query::<(&WindowId, &GlobalZIndex)>()
                .iter(world)
                .find_map(|(other, z)| (*other == id).then_some(z.0))
                .unwrap()
        };
        app.world_mut()
            .run_system_cached(|mut commands: Commands| {
                super::super::frame(&mut commands, WindowId::Options, Node::default());
            })
            .unwrap();
        app.world_mut()
            .resource_mut::<Shown>()
            .open(WindowId::Options);
        app.update();
        app.update();

        if id.describe().toggle == Toggle::Opens {
            app.world_mut().resource_mut::<Shown>().open(id);
        }
        app.insert_resource(Opens(id));
        app.update();
        assert!(
            place(&mut app, id) > place(&mut app, WindowId::Options),
            "{id:?}"
        );
    }
}
