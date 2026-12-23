use super::*;

fn aa_enter(app: &mut App, session: u64, mask: Option<u32>, gm: Option<bool>, listed: bool) {
    let mut player = crate::online::testing::player(7);
    player.titanium_profile_expansions = mask.map(eq_client_core::rules::Expansions);
    player.titanium_aa_game_master = gm;
    player.listing.game_master = listed;
    let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
    online.enabled = true;
    crate::online::testing::news(
        &mut online,
        [eq_client_core::WorldEvent::Entered {
            capabilities: Vec::new(),
            choices: Vec::new(),
            session_id: session,
            zone: "fixture".into(),
            player: Box::new(player),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }],
    );
    crate::online::testing::connect(&mut online, true);
}

fn aa_window_fixture(
    mask: Option<u32>,
    gm: Option<bool>,
    listed: bool,
) -> (
    App,
    std::sync::mpsc::Receiver<eq_client_core::ClientCommand>,
    Entity,
) {
    let mut app = crate::testing::app();
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    app.insert_resource(crate::outbox::Outbox::new(Some(sender)))
        .init_resource::<crate::purchases::PurchaseState>()
        .add_systems(Startup, spawn)
        .add_systems(
            Update,
            (
                super::super::stack::toggle,
                crate::purchases::input,
                crate::purchases::window,
                input,
                present,
            )
                .chain(),
        );
    aa_enter(&mut app, 7, mask, gm, listed);
    app.update();
    let world = app.world_mut();
    let entry = world
        .query::<(Entity, &Entry)>()
        .iter(world)
        .find_map(|(entity, entry)| (entry.0 == WindowId::AlternateAdvancement).then_some(entity))
        .unwrap();
    (app, receiver, entry)
}

fn aa_key(app: &mut App, key: KeyCode) {
    {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        input.press(key);
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
}

fn aa_key_routes(app: &mut App, allowed: bool) {
    let aa = WindowId::AlternateAdvancement;
    aa_key(app, KeyCode::KeyV);
    assert_eq!(app.world().resource::<Shown>().displayed(aa), allowed);
    app.update();
    assert_eq!(
        app.world().resource::<Shown>().displayed(aa),
        allowed,
        "held key is not another press"
    );
    aa_key(app, KeyCode::KeyV);
    assert!(!app.world().resource::<Shown>().is_open(aa));
    crate::keys::testing::bind(
        app,
        crate::keys::Act::Toggle(aa),
        crate::keys::Chord::key(KeyCode::F6),
    );
    aa_key(app, KeyCode::KeyV);
    assert!(!app.world().resource::<Shown>().is_open(aa));
    aa_key(app, KeyCode::F6);
    assert_eq!(app.world().resource::<Shown>().displayed(aa), allowed);
    aa_key(app, KeyCode::F6);
}

fn aa_menu_routes(app: &mut App, entry: Entity, allowed: bool) {
    let aa = WindowId::AlternateAdvancement;
    app.world_mut().resource_mut::<Menu>().open = true;
    crate::clicks::testing::click(app, entry);
    assert_eq!(app.world().resource::<Shown>().displayed(aa), allowed);
    if allowed {
        let world = app.world_mut();
        let button = world
            .query_filtered::<Entity, With<crate::purchases::BuyButton>>()
            .single(world)
            .unwrap();
        crate::clicks::testing::click(app, button);
        assert_eq!(
            app.world().resource::<crate::confirm::Asked>().question(),
            None
        );
    }
    app.world_mut().resource_mut::<Shown>().close(aa);
    app.world_mut()
        .resource_mut::<eq_client_state::asks::Asks>()
        .ask(crate::windows::Toggled(aa));
    app.update();
    assert_eq!(app.world().resource::<Shown>().displayed(aa), allowed);
}

#[test]
fn aa_key_menu_and_typed_toggle_share_current_profile_evidence() {
    use eq_client_core::GameDialect::{EqMac, Rof2, Titanium};
    let aa = WindowId::AlternateAdvancement;
    for (generation, mask, gm, listed, allowed) in [
        (Titanium, None, None, true, false),
        (Titanium, None, Some(false), true, false),
        (Titanium, Some(0), Some(false), true, false),
        (Titanium, Some(1), Some(false), false, false),
        (Titanium, Some(4), Some(false), false, true),
        (Titanium, Some(u32::MAX), None, false, true),
        (Titanium, None, Some(true), false, true),
        (EqMac, Some(4), Some(true), true, false),
        (Rof2, Some(4), Some(true), true, false),
    ] {
        let (mut app, receiver, entry) = aa_window_fixture(mask, gm, listed);
        {
            let mut online = app.world_mut().resource_mut::<crate::online::OnlineState>();
            crate::online::testing::generation(&mut online, generation);
            crate::online::testing::news(
                &mut online,
                [eq_client_core::WorldEvent::Expansions(
                    eq_client_core::rules::Expansions(u32::MAX),
                )],
            );
        }
        app.update();
        assert_eq!(
            super::super::selector::allowed(
                aa,
                app.world().resource::<crate::online::OnlineState>().world()
            ),
            allowed
        );
        aa_key_routes(&mut app, allowed);
        aa_menu_routes(&mut app, entry, allowed);
        assert!(
            receiver.try_recv().is_err(),
            "opening never grants transactions"
        );
        assert_eq!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .history
                .lines(eq_client_core::chat::ChatTab::All)
                .len(),
            0
        );
    }
}

#[test]
fn aa_opening_respects_typing_and_replaces_profile_evidence_without_carryover() {
    let aa = WindowId::AlternateAdvancement;
    let (mut app, receiver, _) = aa_window_fixture(Some(4), Some(false), false);
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    aa_key(&mut app, KeyCode::KeyV);
    assert!(!app.world().resource::<Shown>().is_open(aa));
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = false;
    aa_key(&mut app, KeyCode::KeyV);
    assert!(app.world().resource::<Shown>().displayed(aa));
    for (session, mask) in [(8, Some(0)), (9, None)] {
        aa_enter(&mut app, session, mask, Some(false), true);
        app.update();
        assert!(!app.world().resource::<Shown>().is_open(aa));
        aa_key(&mut app, KeyCode::KeyV);
        assert!(!app.world().resource::<Shown>().is_open(aa));
    }
    aa_enter(&mut app, 10, None, Some(true), false);
    aa_key(&mut app, KeyCode::KeyV);
    assert!(app.world().resource::<Shown>().displayed(aa));
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::Listing {
            spawn_id: 7,
            change: eq_client_core::listing::ListingChange::GameMaster(false),
        }],
    );
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(aa));
    aa_enter(&mut app, 11, Some(4), Some(false), false);
    aa_key(&mut app, KeyCode::KeyV);
    assert!(app.world().resource::<Shown>().displayed(aa));
    crate::online::testing::connect(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        false,
    );
    app.update();
    assert!(!app.world().resource::<Shown>().is_open(aa));
    assert!(receiver.try_recv().is_err());
}

#[test]
fn launcher_stays_translucent_below_movable_windows() {
    for layer in [
        super::super::Layer::Hud,
        super::super::Layer::Floating,
        super::super::Layer::Tool,
    ] {
        assert!(LAUNCHER_LAYER < layer.base());
    }
    for state in [
        Interaction::None,
        Interaction::Hovered,
        Interaction::Pressed,
    ] {
        assert!(opacity(state) > 0.0 && opacity(state) < 1.0);
    }
}

#[test]
fn the_button_and_its_menu_show_only_in_a_world() {
    let (mut app, _receiver, _) = aa_window_fixture(None, None, false);
    let displays = |app: &mut App| {
        let world = app.world_mut();
        let mut nodes = world.query_filtered::<&Node, Or<(With<Launcher>, With<Panel>)>>();
        let shown = nodes.iter(world).map(|node| node.display != Display::None);
        shown.collect::<Vec<_>>()
    };
    app.world_mut().resource_mut::<Menu>().open = true;
    app.update();
    assert_eq!(displays(&mut app), [true, true]);
    // Back to the login screen, where its key opens nothing either.
    *app.world_mut().resource_mut::<crate::online::OnlineState>() =
        crate::online::OnlineState::new(true);
    app.update();
    assert_eq!(displays(&mut app), [false, false]);
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::Toggle(WindowId::Selector),
        crate::keys::Chord::key(KeyCode::F6),
    );
    aa_key(&mut app, KeyCode::F6);
    assert_eq!(displays(&mut app), [false, false]);
    aa_enter(&mut app, 8, None, None, false);
    app.update();
    let mut back = displays(&mut app);
    back.sort_unstable();
    assert_eq!(back, [false, true], "the button is back, its menu closed");
}

#[test]
fn windows_are_listed_only_in_a_world() {
    let shown = Shown::default();
    assert!(!shown.displayed(WindowId::Scripts));
    assert!(!available(WindowId::Scripts, false, &shown));
    assert!(available(WindowId::Scripts, true, &shown));
    assert!(!available(WindowId::Map, false, &shown));
    assert!(available(WindowId::Map, true, &shown));
    // The pet window is listed with no pet; one something else opens
    // is listed only while it is open.
    assert!(available(WindowId::PetInfo, true, &shown));
    assert!(!available(WindowId::ShortEffects, true, &shown));
}

/// Minimal laid-out controls using the real driver, release click rule,
/// menu handler, shared window toggle and presentation in production order.
fn scripted_menu() -> (App, Entity, Entity) {
    use crate::script::{ClickTarget, Script, Step};
    let mut app = crate::testing::app();
    app.insert_resource(Time::<Real>::new(std::time::Instant::now()))
        .init_resource::<crate::windows::Moves>()
        .init_resource::<crate::script::RunStatus>()
        .init_resource::<crate::script::RunControl>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_message::<bevy::window::WindowFocused>()
        .add_message::<AppExit>()
        .insert_resource(Script::new(vec![Step::Click(ClickTarget::Toggle(
            "inventory",
        ))]))
        .add_systems(PreUpdate, crate::script::drive.before(crate::clicks::track))
        .add_systems(
            Update,
            (
                super::super::stack::toggle,
                input,
                present,
                crate::script::observe,
            )
                .chain(),
        );
    {
        let mut state = app.world_mut().resource_mut::<crate::online::OnlineState>();
        state.enabled = true;
        crate::online::testing::admit(&mut state, 1, crate::online::testing::player(7));
    }
    let geometry = |at: Vec2, side: f32, stack| {
        (
            InheritedVisibility::VISIBLE,
            ComputedNode {
                size: Vec2::splat(side),
                ..default()
            },
            UiGlobalTransform::from_xy(at.x, at.y),
            bevy::ui::ComputedStackIndex(stack),
        )
    };
    let launcher = app
        .world_mut()
        .spawn((
            Button,
            Launcher,
            GlobalZIndex(0),
            crate::skinned::SkinId {
                window: WindowId::Selector,
                id: "EQButton".into(),
            },
            geometry(Vec2::new(1200.0, 680.0), 40.0, 1),
        ))
        .id();
    let panel = app
        .world_mut()
        .spawn((
            Panel,
            Node {
                display: Display::None,
                ..default()
            },
            geometry(Vec2::new(400.0, 300.0), 200.0, 10),
        ))
        .id();
    for (id, at) in [
        (WindowId::Inventory, Vec2::new(400.0, 300.0)),
        (WindowId::Spellbook, Vec2::new(450.0, 300.0)),
        (WindowId::Options, Vec2::new(400.0, 350.0)),
    ] {
        app.world_mut().spawn((
            Button,
            Entry(id),
            super::super::SelectorButton(id),
            ChildOf(panel),
            geometry(at, 40.0, 11),
        ));
    }
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .set_physical_cursor_position(Some(bevy::math::DVec2::new(100.0, 100.0)));
    (app, window, launcher)
}

fn menu_frame(app: &mut App, ms: u64) {
    // The input plugin clears edge flags before each frame in the real app.
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    let mut time = app.world_mut().resource_mut::<Time<Real>>();
    let startup = time.startup();
    time.update_with_instant(startup + std::time::Duration::from_millis(ms));
    app.update();
}

/// Starts the script's click on the entry, whose first half is the menu's own
/// button, while the real pointer rests in the window.
fn click_launcher(app: &mut App) {
    for ms in [42_000, 42_001, 42_251, 42_252] {
        menu_frame(app, ms);
    }
}

#[test]
fn titanium_selector_shortcut_toggles_the_live_corner_menu() {
    let mut app = crate::testing::app();
    app.add_systems(Update, input);
    for expected in [true, false] {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::AltLeft);
        keys.press(KeyCode::KeyW);
        app.update();
        assert_eq!(app.world().resource::<Menu>().open, expected);
    }
}

#[test]
fn consecutive_scripted_window_clicks_reopen_the_menu_after_the_previous_release() {
    for source in [
        "click(\"window\", \"spellbook\")\nclick(\"window\", \"options\")\n",
        "hold_click(1, \"window\", \"spellbook\")\nclick(\"window\", \"options\")\n",
    ] {
        let (mut app, ..) = scripted_menu();
        let program = crate::script::Program::parse(source, std::path::Path::new(".")).unwrap();
        app.insert_resource(crate::script::Script::from_program(program));
        app.world_mut()
            .resource_mut::<Shown>()
            .open(WindowId::Spellbook);
        click_launcher(&mut app);
        for ms in (42_253..=44_253).step_by(16) {
            menu_frame(&mut app, ms);
        }
        let status = app.world().resource::<crate::script::RunStatus>();
        assert_eq!(
            status.phase(),
            crate::script::Phase::Completed,
            "{source}: {:?}",
            status.events().back()
        );
        let shown = app.world().resource::<Shown>();
        assert!(!shown.displayed(WindowId::Spellbook));
        assert!(shown.displayed(WindowId::Options));
        assert!(!app.world().resource::<Menu>().open);
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Left)
        );
    }
}

#[test]
fn the_combat_abilities_script_key_toggles_the_real_window_without_the_menu() {
    let (mut app, primary, _) = scripted_menu();
    app.add_systems(
        Update,
        crate::combat_abilities::window
            .after(super::super::stack::toggle)
            .before(present),
    );
    let program = crate::script::Program::parse(
        "press(\"combat-abilities\")\nwait(500)\npress(\"combat-abilities\")",
        std::path::Path::new("."),
    )
    .unwrap();
    app.insert_resource(crate::script::Script::from_program(program));
    app.world_mut().write_message(bevy::window::WindowFocused {
        window: primary,
        focused: true,
    });

    for ms in (0..200).step_by(16) {
        menu_frame(&mut app, ms);
    }
    let window = WindowId::CombatAbilities;
    assert!(app.world().resource::<Shown>().displayed(window));
    assert!(!app.world().resource::<Menu>().open);
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<crate::combat_abilities::AbilitiesFrame>>()
            .iter(app.world())
            .count(),
        1
    );

    for ms in (200..=800).step_by(16) {
        menu_frame(&mut app, ms);
    }
    assert_eq!(
        app.world().resource::<crate::script::RunStatus>().phase(),
        crate::script::Phase::Completed
    );
    assert!(!app.world().resource::<Shown>().displayed(window));
    assert!(!app.world().resource::<Menu>().open);
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<crate::combat_abilities::AbilitiesFrame>>()
            .iter(app.world())
            .count(),
        0
    );
}

#[test]
fn a_scripted_menu_entry_observes_release_before_delivery() {
    let (mut app, ..) = scripted_menu();
    click_launcher(&mut app);
    // The real handler opens it in Update, after the driver's PreUpdate
    // release. The old queued timestamp failed the run earlier that frame
    // even though this menu is now visible.
    assert!(app.world().resource::<Menu>().open);
    assert!(
        app.world()
            .resource::<crate::script::RunStatus>()
            .phase()
            .active()
    );
    assert!(
        !app.world()
            .resource::<Shown>()
            .displayed(WindowId::Inventory)
    );
    for ms in [42_253, 42_254, 42_504, 42_505] {
        menu_frame(&mut app, ms);
    }
    // Visibility alone does not establish the requested action: the
    // actual shared toggle must receive the entry's own release.
    assert!(
        app.world()
            .resource::<Shown>()
            .displayed(WindowId::Inventory)
    );
    assert!(!app.world().resource::<Menu>().open);
    assert_ne!(
        app.world().resource::<crate::script::RunStatus>().phase(),
        crate::script::Phase::Failed
    );
}

#[test]
fn an_unhandled_menu_opener_still_fails_one_second_after_its_release() {
    let (mut app, _, launcher) = scripted_menu();
    // It remains a reachable matching button, but no menu handler owns
    // it. Releasing input must not count as opening the menu.
    app.world_mut().entity_mut(launcher).remove::<Launcher>();
    click_launcher(&mut app);
    for ms in [42_253, 43_251] {
        menu_frame(&mut app, ms);
        assert!(
            app.world()
                .resource::<crate::script::RunStatus>()
                .phase()
                .active()
        );
        assert!(!app.world().resource::<Menu>().open);
    }
    menu_frame(&mut app, 43_252);
    let status = app.world().resource::<crate::script::RunStatus>();
    assert_eq!(status.phase(), crate::script::Phase::Failed);
    assert_eq!(
        status.events().back().unwrap().message,
        "the EQ menu did not open for the click"
    );
    assert!(
        !app.world()
            .resource::<Shown>()
            .displayed(WindowId::Inventory)
    );
    assert!(
        !app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
}

#[test]
fn a_covered_menu_opener_still_refuses_the_scripted_click() {
    let (mut app, ..) = scripted_menu();
    app.world_mut().spawn((
        Node::default(),
        bevy::ui::FocusPolicy::Block,
        InheritedVisibility::VISIBLE,
        ComputedNode {
            size: Vec2::splat(60.0),
            ..default()
        },
        UiGlobalTransform::from_xy(1200.0, 680.0),
        bevy::ui::ComputedStackIndex(20),
    ));
    click_launcher(&mut app);
    let status = app.world().resource::<crate::script::RunStatus>();
    assert_eq!(status.phase(), crate::script::Phase::Failed);
    assert_eq!(
        status.events().back().unwrap().message,
        "the click target is covered"
    );
    assert!(!app.world().resource::<Menu>().open);
    assert!(
        !app.world()
            .resource::<Shown>()
            .displayed(WindowId::Inventory)
    );
}

#[test]
fn menu_opens_scripts_through_the_shared_toggle_and_dismisses() {
    let mut app = crate::testing::app();
    app.add_systems(Startup, spawn)
        .add_systems(Update, (super::super::stack::toggle, input).chain());
    app.update();
    let launcher = app
        .world_mut()
        .query_filtered::<Entity, With<Launcher>>()
        .single(app.world())
        .unwrap();
    let entry = app
        .world_mut()
        .query::<(Entity, &Entry)>()
        .iter(app.world())
        .find_map(|(entity, Entry(id))| (*id == WindowId::Scripts).then_some(entity))
        .unwrap();
    crate::clicks::testing::click(&mut app, launcher);
    assert!(app.world().resource::<Menu>().open);
    crate::clicks::testing::click(&mut app, entry);
    assert!(!app.world().resource::<Menu>().open);
    assert!(app.world().resource::<Shown>().displayed(WindowId::Scripts));
    crate::clicks::testing::click(&mut app, launcher);
    *app.world_mut().resource_mut::<crate::escape::Escape>() =
        crate::escape::Escape::Close(WindowId::Selector);
    app.update();
    assert!(!app.world().resource::<Menu>().open);
    assert!(app.world().resource::<Shown>().displayed(WindowId::Scripts));
    *app.world_mut().resource_mut::<crate::escape::Escape>() = crate::escape::Escape::Unused;
    crate::clicks::testing::click(&mut app, launcher);
    let outside = app
        .world_mut()
        .query_filtered::<Entity, With<Dismiss>>()
        .single(app.world())
        .unwrap();
    crate::clicks::testing::click(&mut app, outside);
    assert!(!app.world().resource::<Menu>().open);
    assert!(app.world().resource::<Shown>().displayed(WindowId::Scripts));
}

/// The shipped corner menu exposes the same selector identities as the skin.
#[test]
fn selector_guild_and_combat_controls_follow_received_state_at_release() {
    use crate::{
        clicks::testing::{click, press, release},
        online::{
            OnlineState,
            testing::{admit, news, player},
        },
        skinned::SkinId,
    };
    use eq_client_core::{WorldEvent, rules::Expansions};
    let mut app = crate::testing::app();
    app.add_systems(Startup, spawn).add_systems(
        Update,
        (super::super::stack::toggle, input, present).chain(),
    );
    let mut online = OnlineState::new(true);
    crate::online::testing::generation(&mut online, eq_client_core::GameDialect::Titanium);
    admit(&mut online, 11, player(7));
    app.insert_resource(online);
    app.update();
    let control = |app: &mut App, id: &str| {
        let world = app.world_mut();
        world
            .query::<(Entity, &SkinId)>()
            .iter(world)
            .find_map(|(entity, skin)| {
                (skin.window == WindowId::Selector && skin.id == id).then_some(entity)
            })
            .unwrap()
    };
    let guild = control(&mut app, "SELW_GuildToggleButton");
    let combat = control(&mut app, "SELW_CombatSkillsToggleButton");
    app.world_mut().resource_mut::<Menu>().open = true;
    click(&mut app, guild);
    assert!(!app.world().resource::<Shown>().displayed(WindowId::Guild));
    assert!(app.world().resource::<Menu>().open);
    let mask = |app: &mut App, bits| {
        news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Expansions(Expansions(bits))],
        );
    };
    mask(&mut app, 16);
    press(&mut app, Some(guild));
    mask(&mut app, 0);
    release(&mut app, Some(guild));
    assert!(!app.world().resource::<Shown>().displayed(WindowId::Guild));
    assert!(app.world().resource::<Menu>().open);
    mask(&mut app, 16);
    click(&mut app, guild);
    assert!(app.world().resource::<Shown>().displayed(WindowId::Guild));
    assert!(!app.world().resource::<Menu>().open);
    for expected in [true, false] {
        app.world_mut().resource_mut::<Menu>().open = true;
        click(&mut app, combat);
        assert_eq!(
            app.world()
                .resource::<Shown>()
                .displayed(WindowId::CombatAbilities),
            expected
        );
    }
}

#[test]
fn advanced_display_is_listed_and_toggles_from_menu_keys_and_typed_requests() {
    let mut app = crate::testing::app();
    app.add_systems(Startup, spawn).add_systems(
        Update,
        (super::super::stack::toggle, input, present).chain(),
    );
    aa_enter(&mut app, 7, None, None, false);
    app.update();
    let id = WindowId::AdvancedDisplay;
    assert!(lists(id, true, app.world().resource::<Shown>()));
    assert!(!lists(id, false, app.world().resource::<Shown>()));
    let entries: Vec<_> = app
        .world_mut()
        .query::<(Entity, &Entry)>()
        .iter(app.world())
        .map(|(entity, entry)| (entity, entry.0))
        .collect();
    let entry = entries
        .iter()
        .find_map(|(entity, window)| (*window == id).then_some(*entity))
        .expect("Advanced Display is a normal menu entry");
    app.world_mut().resource_mut::<Menu>().open = true;
    crate::clicks::testing::press(&mut app, Some(entry));
    assert!(!app.world().resource::<Shown>().displayed(id));
    crate::clicks::testing::release(&mut app, Some(entry));
    assert!(app.world().resource::<Shown>().displayed(id));
    assert!(!app.world().resource::<Menu>().open);
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::Toggle(id),
        crate::keys::Chord::key(KeyCode::F6),
    );
    aa_key(&mut app, KeyCode::F6);
    assert!(!app.world().resource::<Shown>().displayed(id));
    app.update();
    assert!(!app.world().resource::<Shown>().displayed(id), "held key");
    aa_key(&mut app, KeyCode::F6);
    assert!(app.world().resource::<Shown>().displayed(id));
    app.world_mut()
        .resource_mut::<eq_client_state::asks::Asks>()
        .ask(crate::windows::Toggled(id));
    app.update();
    assert!(!app.world().resource::<Shown>().displayed(id));
    for never in [WindowId::Training, WindowId::CastBar] {
        assert!(!lists(never, true, app.world().resource::<Shown>()));
        assert!(!entries.iter().any(|(_, id)| *id == never));
        app.world_mut()
            .resource_mut::<eq_client_state::asks::Asks>()
            .ask(crate::windows::Toggled(never));
        app.update();
        assert!(!app.world().resource::<Shown>().displayed(never));
    }
}

#[test]
fn advanced_display_script_window_key_reaches_the_normal_menu_entry() {
    let (mut app, ..) = scripted_menu();
    let program = crate::script::Program::parse(
        r#"click("window", "advanced_display")"#,
        std::path::Path::new("."),
    )
    .unwrap();
    app.insert_resource(crate::script::Script::from_program(program));
    // Reuse the existing laid-out menu fixture's entry and its real release path.
    let world = app.world_mut();
    let entry = world
        .query::<(Entity, &Entry)>()
        .iter(world)
        .find_map(|(entity, entry)| (entry.0 == WindowId::Inventory).then_some(entity))
        .unwrap();
    world.entity_mut(entry).insert((
        Entry(WindowId::AdvancedDisplay),
        super::super::SelectorButton(WindowId::AdvancedDisplay),
    ));
    click_launcher(&mut app);
    for ms in [42_253, 42_254, 42_504, 42_505, 42_506] {
        menu_frame(&mut app, ms);
    }
    assert_eq!(
        app.world().resource::<crate::script::RunStatus>().phase(),
        crate::script::Phase::Completed
    );
    assert!(
        app.world()
            .resource::<Shown>()
            .displayed(WindowId::AdvancedDisplay)
    );
    assert!(!app.world().resource::<Menu>().open);
    assert!(
        !app.world()
            .resource::<Shown>()
            .displayed(WindowId::Inventory)
    );
}

#[test]
fn the_menu_at_rest_is_not_laid_out_again() {
    let (mut app, _receiver, _) = aa_window_fixture(None, None, false);
    for open in [false, true] {
        app.world_mut().resource_mut::<Menu>().open = open;
        app.update();
        assert_eq!(crate::testing::touched::<Node>(&mut app), 0);
        assert_eq!(crate::testing::touched::<BackgroundColor>(&mut app), 0);
        assert_eq!(crate::testing::touched::<GlobalZIndex>(&mut app), 0);
    }
}
