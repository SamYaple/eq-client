use super::*;
use eq_client_core::LeaveCommand;
use eq_client_core::PostureCommand;
use eq_client_core::combat::CombatCommand;
use eq_client_core::{group::GroupCommand, stamp::Stamp};
use eq_client_core::{knights::KnightAnswer, stamp::Admitted};

#[test]
fn a_slot_needs_what_its_binding_sends_and_an_empty_one_nothing() {
    use crate::outbox::Needs;
    use eq_client_core::{Capability, ClientCommand, Posture};
    assert_eq!(need(None), Needs::Nothing);
    for action in [Action::Sit, Action::Stand] {
        assert_eq!(need(Some(action)), Needs::Capability(Capability::Posture));
    }
    // Sitting and standing use the independent posture capability.
    let posture = ClientCommand::Posture(Stamp::now(1).on(PostureCommand::Set {
        spawn_id: 1,
        posture: Posture::Sitting,
    }));
    assert_eq!(posture.capability(), Some(Capability::Posture));
    let item = Action::Item {
        slot: eq_client_core::inventory::InventorySlot(22),
        id: 9,
    };
    for action in [Action::Gem(4), item] {
        assert_eq!(need(Some(action)), Needs::Capability(Capability::Casting));
    }
    let bash = eq_client_core::abilities::Ability::Bash;
    assert_eq!(need(Some(Action::Ability(bash))), Needs::Ability(bash));
}

#[test]
fn the_actions_windows_kinds_need_what_their_commands_need() {
    use crate::outbox::Needs;
    use eq_client_core::ClientCommand;
    let created = std::time::Instant::now();
    let sent = [
        (
            Action::Attack,
            ClientCommand::Combat(
                Stamp {
                    session_id: 1,
                    created,
                }
                .on(CombatCommand::AutoAttack { enabled: true }),
            ),
        ),
        (
            Action::Camp,
            ClientCommand::Leave(
                Stamp {
                    session_id: 1,
                    created,
                }
                .on(LeaveCommand::Camp),
            ),
        ),
        (
            Action::Invite,
            ClientCommand::Group(Stamp::now(1).on(GroupCommand::Invite {
                name: "Example".into(),
            })),
        ),
        (
            Action::Disband,
            ClientCommand::Group(Stamp::now(1).on(GroupCommand::Disband)),
        ),
    ];
    for (action, command) in sent {
        let capability = command.capability().unwrap();
        assert_eq!(
            need(Some(action)),
            Needs::Capability(capability),
            "{action:?}"
        );
    }
    // Following a player sends no request of its own; it needs a group.
    assert_eq!(
        need(Some(Action::Follow)),
        Needs::Capability(eq_client_core::Capability::Grouping)
    );
}

/// The viewer's app with a player in the world whose first gem holds a
/// spell, the default hotbar, and the slots' words presented and fitted.
fn words_app() -> App {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    crate::online::testing::spell(
        &mut online,
        eq_client_core::SpellUpdate::Slot {
            slot: 0,
            spell_id: 73,
            mode: 1,
        },
    );
    app.init_resource::<Bindings>()
        .init_resource::<crate::options::OptionsState>()
        .init_resource::<crate::spellbook::SpellNames>()
        .insert_resource(online)
        .add_systems(Update, (presentation, fit_words).chain());
    app
}

fn text(app: &App, entity: Entity) -> &str {
    &app.world().get::<Text>(entity).unwrap().0
}

#[test]
fn a_kind_without_a_picture_shows_its_words_centred_and_a_picture_its_corner_tag() {
    let mut app = words_app();
    app.world_mut().resource_mut::<Bindings>().0[3] = None;
    let spawn = |app: &mut App, slot| {
        let corner = app.world_mut().spawn((Caption(slot), Text::default())).id();
        let words = app.world_mut().spawn((Words(slot), Text::default())).id();
        (corner, words)
    };
    let gem = spawn(&mut app, 0);
    let sit = spawn(&mut app, 8);
    let empty = spawn(&mut app, 3);
    let spellless = spawn(&mut app, 1);
    app.update();
    // A gem's spell icon keeps its corner tag; Sit's words are centred;
    // an empty slot or gem keeps its small mark in the corner.
    assert_eq!((text(&app, gem.0), text(&app, gem.1)), ("G1", ""));
    assert_eq!((text(&app, sit.0), text(&app, sit.1)), ("", "Sit"));
    assert_eq!((text(&app, empty.0), text(&app, empty.1)), ("-", ""));
    assert_eq!(
        (text(&app, spellless.0), text(&app, spellless.1)),
        ("-", "")
    );
}

#[test]
fn words_are_measured_hidden_and_shown_once_at_the_largest_size_that_fits() {
    let mut app = words_app();
    // A button 40 logical pixels square, at a scale factor of 2.
    let button = app
        .world_mut()
        .spawn(ComputedNode {
            size: Vec2::new(80.0, 80.0),
            inverse_scale_factor: 0.5,
            ..default()
        })
        .id();
    let words = app
        .world_mut()
        .spawn((
            Words(8),
            Fit::default(),
            Visibility::Hidden,
            Text::default(),
            TextFont::default(),
            bevy::text::TextLayoutInfo::default(),
            ChildOf(button),
        ))
        .id();
    let measure = |app: &mut App, width: f32, height: f32| {
        app.world_mut()
            .get_mut::<bevy::text::TextLayoutInfo>(words)
            .unwrap()
            .size = Vec2::new(width, height);
    };
    let shown = |app: &App| {
        let fit = *app.world().get::<Fit>(words).unwrap();
        let font = app.world().get::<TextFont>(words).unwrap().font_size;
        assert_eq!(font, theme::font(fit.size).font_size);
        (
            fit.size,
            *app.world().get::<Visibility>(words).unwrap() == Visibility::Inherited,
        )
    };
    measure(&mut app, 60.0, 15.0);
    app.update();
    assert_eq!(text(&app, words), "Sit");
    assert_eq!(shown(&app), (Size::Heading, false));
    // Too wide: a size smaller, still hidden.
    app.update();
    assert_eq!(shown(&app), (Size::Label, false));
    // It fits: shown at that size, and kept there while the words stay.
    measure(&mut app, 30.0, 14.0);
    app.update();
    assert_eq!(shown(&app), (Size::Label, true));
    app.update();
    assert_eq!(shown(&app), (Size::Label, true));
    // New words start hidden from the largest again.
    app.world_mut().resource_mut::<Bindings>().0[8] = Some(Action::Stand);
    app.update();
    assert_eq!(
        (text(&app, words), shown(&app)),
        ("Stand", (Size::Heading, false))
    );
    app.update();
    assert_eq!(shown(&app), (Size::Heading, true));
    // Words that never fit show at the smallest size.
    app.world_mut().resource_mut::<Bindings>().0[8] = Some(Action::Disband);
    measure(&mut app, 100.0, 15.0);
    for _ in 0..6 {
        app.update();
    }
    assert_eq!(shown(&app), (Size::Caption, true));
    // A button not laid out yet keeps them hidden.
    app.world_mut()
        .get_mut::<ComputedNode>(button)
        .unwrap()
        .size = Vec2::ZERO;
    app.world_mut().resource_mut::<Bindings>().0[8] = Some(Action::Camp);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(shown(&app), (Size::Heading, false));
}

#[test]
fn a_knights_hover_shows_the_servers_reuse_as_this_clients_label() {
    use eq_client_core::knights::{KnightAbility, ReuseSource};
    use std::time::Duration;
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    let mut bindings = Bindings::default();
    bindings.0[0] = Some(Action::KnightAbility(KnightAbility::LayOnHands));
    let qol = eq_client_core::qol::Settings::default();
    let names = crate::spellbook::SpellNames::default();
    let map = crate::keys::KeyMap::default();
    let hover = |online: &crate::online::OnlineState| {
        hovered_detail(
            &bindings,
            Some(0),
            (online.world(), &qol),
            (&names, &map),
            std::time::Instant::now(),
        )
    };
    assert_eq!(hover(&online), "Lay on Hands\nRecovery unknown");
    for (source, words) in [
        (ReuseSource::LocalEstimate, "Server reuse 4320s (estimated)"),
        (ReuseSource::Profile, "Server reuse 4320s"),
    ] {
        crate::online::testing::news(
            &mut online,
            [eq_client_core::WorldEvent::KnightAnswer(Admitted {
                session_id: 1,
                event: KnightAnswer::Reuse {
                    remaining: Duration::from_mins(72),
                    source,
                },
            })],
        );
        assert_eq!(hover(&online), format!("Lay on Hands\n{words}"));
    }
}

#[test]
fn a_skinned_hot_buttons_tooltip_says_what_it_holds_and_its_wait() {
    use eq_client_core::knights::{KnightAbility, ReuseSource};
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    let mut bindings = Bindings::default();
    bindings.0[0] = Some(Action::KnightAbility(KnightAbility::LayOnHands));
    app.insert_resource(bindings)
        .init_resource::<crate::options::OptionsState>()
        .insert_resource(online)
        .init_resource::<crate::spellbook::SpellNames>()
        .add_systems(Update, presentation);
    let button = app
        .world_mut()
        .spawn((
            Slot(0),
            Interaction::None,
            crate::skinned::SkinButton(eq_client_assets::sidl::ButtonLook::default()),
            crate::tooltip::Tooltip("1".into()),
        ))
        .id();
    let tooltip = |app: &App| {
        app.world()
            .get::<crate::tooltip::Tooltip>(button)
            .unwrap()
            .0
            .clone()
    };
    // Away from the pointer it keeps the skin's words.
    app.update();
    assert_eq!(tooltip(&app), "1");
    *app.world_mut().get_mut::<Interaction>(button).unwrap() = Interaction::Hovered;
    app.update();
    assert_eq!(tooltip(&app), "Lay on Hands\nRecovery unknown");
    crate::online::testing::news(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        [eq_client_core::WorldEvent::KnightAnswer(Admitted {
            session_id: 1,
            event: KnightAnswer::Reuse {
                remaining: std::time::Duration::from_mins(72),
                source: ReuseSource::Profile,
            },
        })],
    );
    app.update();
    assert_eq!(tooltip(&app), "Lay on Hands\nServer reuse 4320s");
    // A button the skin gave no words still gets them: the second
    // starts out on an empty gem.
    let bare = app
        .world_mut()
        .spawn((
            Slot(1),
            Interaction::Hovered,
            crate::skinned::SkinButton(eq_client_assets::sidl::ButtonLook::default()),
        ))
        .id();
    app.update();
    assert!(
        app.world()
            .get::<crate::tooltip::Tooltip>(bare)
            .unwrap()
            .0
            .starts_with("Gem 2 is empty")
    );
}

#[test]
fn hover_follows_current_spell_and_distinguishes_empty_from_unassigned() {
    let mut fields = vec!["0"; 145];
    fields[0] = "73";
    fields[1] = "Synthetic spell";
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    app.init_resource::<Bindings>()
        .init_resource::<crate::options::OptionsState>()
        .insert_resource(online)
        .insert_resource(crate::spellbook::SpellNames::parse(&fields.join("^")))
        .add_systems(Update, presentation);
    app.world_mut()
        .spawn((Slot(0), Interaction::Hovered, BackgroundColor::default()));
    let hint = app.world_mut().spawn((Hint, Text::default())).id();
    app.update();
    assert!(
        app.world()
            .get::<Text>(hint)
            .unwrap()
            .0
            .contains("Gem 1 is empty")
    );
    crate::online::testing::spell(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        eq_client_core::SpellUpdate::Slot {
            slot: 0,
            spell_id: 73,
            mode: 1,
        },
    );
    app.update();
    assert!(
        app.world()
            .get::<Text>(hint)
            .unwrap()
            .0
            .contains("Synthetic spell")
    );
    crate::online::testing::pending_cast(
        &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
        Some(73),
    );
    app.update();
    assert!(
        app.world()
            .get::<Text>(hint)
            .unwrap()
            .0
            .contains("Awaiting cast acknowledgement")
    );
    app.world_mut().resource_mut::<Bindings>().0[0] = Some(Action::Gem(1));
    app.update();
    assert_eq!(app.world().resource::<Bindings>().gem(0), Some(1));
    assert!(
        app.world()
            .get::<Text>(hint)
            .unwrap()
            .0
            .contains("Gem 2 is empty")
    );
    app.world_mut().resource_mut::<Bindings>().0[0] = None;
    app.update();
    assert!(
        app.world()
            .get::<Text>(hint)
            .unwrap()
            .0
            .starts_with("Unassigned")
    );
}
fn choose_editing_keys(app: &mut App) {
    for (index, key) in [
        (0, KeyCode::Digit1),
        (1, KeyCode::Digit2),
        (2, KeyCode::Digit3),
    ] {
        crate::keys::testing::bind(
            app,
            crate::keys::Act::BindSlot(index),
            crate::keys::Chord::ctrl(key),
        );
        crate::keys::testing::bind(
            app,
            crate::keys::Act::ClearSlot(index),
            crate::keys::Chord::ctrl_shift(key),
        );
    }
}

#[test]
fn binding_and_clearing_requires_non_chat_input() {
    let mut app = App::new();
    crate::keys::testing::install(&mut app);
    choose_editing_keys(&mut app);
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 1, crate::online::testing::player(1));
    crate::online::testing::spell(
        &mut online,
        eq_client_core::SpellUpdate::Slot {
            slot: 4,
            spell_id: 73,
            mode: 1,
        },
    );
    app.init_resource::<Bindings>()
        .init_resource::<crate::abilities::Choices>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<crate::chat::ChatState>()
        .init_resource::<eq_client_state::asks::Asks>()
        .insert_resource(online)
        .add_systems(Update, update);
    app.world_mut()
        .spawn((Window::default(), bevy::window::PrimaryWindow));
    let gem = app
        .world_mut()
        .spawn((Interaction::Hovered, Pickable(Source::Gem(4))))
        .id();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::Digit1);
    }
    app.update();
    assert_eq!(
        app.world().resource::<Bindings>().0[0],
        Some(Action::Gem(4))
    );
    // An Actions window button binds what it does; an empty gem binds
    // nothing, as a hold picks nothing up from it.
    *app.world_mut().get_mut::<Interaction>(gem).unwrap() = Interaction::None;
    let attack = app
        .world_mut()
        .spawn((
            Interaction::Hovered,
            Pickable(Source::Fixed(Action::Attack)),
        ))
        .id();
    // Only the digit pressed last is fresh, with Ctrl still held.
    let press = |app: &mut App, digit| {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for key in [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3] {
            keys.release(key);
        }
        keys.clear();
        keys.press(digit);
    };
    press(&mut app, KeyCode::Digit2);
    app.update();
    assert_eq!(
        app.world().resource::<Bindings>().0[1],
        Some(Action::Attack)
    );
    app.world_mut().entity_mut(attack).despawn();
    app.world_mut()
        .spawn((Interaction::Hovered, Pickable(Source::Gem(5))));
    press(&mut app, KeyCode::Digit3);
    app.update();
    assert_eq!(
        app.world().resource::<Bindings>().0[2],
        Some(Action::Gem(2))
    );
    press(&mut app, KeyCode::Digit1);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ShiftLeft);
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = true;
    app.update();
    assert_eq!(
        app.world().resource::<Bindings>().0[0],
        Some(Action::Gem(4))
    );
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .composing = false;
    app.update();
    assert_eq!(app.world().resource::<Bindings>().0[0], None);
}
