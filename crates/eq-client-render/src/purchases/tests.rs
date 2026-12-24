use super::*;
use crate::online::testing;
use eq_client_core::purchases::Update;
use eq_client_core::{
    WorldEvent,
    options::Options,
    purchases::PurchaseAnswer,
    stamp::{Admitted, Stamp, Stamped},
};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

struct Fixture {
    app: App,
    commands: Receiver<ClientCommand>,
    /// Mark NPC's row.
    row: Entity,
    button: Entity,
}

fn fixture(fast: bool) -> Fixture {
    with_player(fast, testing::player(7))
}

fn with_player(fast: bool, player: eq_client_core::PlayerState) -> Fixture {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 9, player);
    testing::news(
        &mut online,
        [
            WorldEvent::PurchaseAnswer(Admitted {
                session_id: 9,
                event: PurchaseAnswer::Points {
                    update: Update::LeadershipRanks(Some([0; 32])),
                },
            }),
            WorldEvent::PurchaseAnswer(Admitted {
                session_id: 9,
                event: PurchaseAnswer::Points {
                    update: Update::LeadershipPoints(Some([5, 10])),
                },
            }),
        ],
    );
    let (queue, commands) = mpsc::sync_channel(4);
    let mut app = App::new();
    let mut shown = Shown::default();
    shown.open(WindowId::Leadership);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(queue)))
        .insert_resource(shown)
        .insert_resource(OptionsState::new(&Options {
            fast_leadership_purchase: fast,
            ..Options::default()
        }))
        .init_resource::<Asked>()
        .init_resource::<PurchaseState>()
        .add_systems(Update, input);
    crate::clicks::testing::install(&mut app);
    let row = app
        .world_mut()
        .spawn((
            Button,
            crate::clicks::OnPress,
            Row {
                window: WindowId::Leadership,
                id: RowId::Leadership(0),
            },
        ))
        .id();
    let button = app
        .world_mut()
        .spawn((Button, BuyButton(WindowId::Leadership)))
        .id();
    Fixture {
        app,
        commands,
        row,
        button,
    }
}

fn assert_leadership_command(received: &Result<ClientCommand, TryRecvError>) {
    assert!(matches!(
        received,
        Ok(ClientCommand::Purchase(Stamped {
            stamp: Stamp { session_id: 9, .. },
            command: PurchaseCommand::Points {
                action: Action::TrainLeadership {
                    ability: 0,
                    rank: 0,
                    cost: 1
                }
            }
        }))
    ));
}

fn news(app: &mut App, update: Update) {
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::PurchaseAnswer(Admitted {
            session_id: 9,
            event: PurchaseAnswer::Points { update },
        })],
    );
}

fn leadership_rows(app: &App) -> Vec<Offer> {
    let online = app.world().resource::<OnlineState>();
    display(online.world(), WindowId::Leadership, &Titles::default(), 9).1
}

#[test]
fn leadership_purchase_confirm_cancel_and_fast_share_the_current_offer() {
    let Fixture {
        mut app,
        commands,
        row,
        button,
    } = fixture(false);
    crate::clicks::testing::click(&mut app, button);
    assert_eq!(
        app.world().resource::<Asked>().question(),
        None,
        "nothing selected"
    );
    crate::clicks::testing::click(&mut app, row);
    assert!(matches!(commands.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(
        app.world().resource::<Asked>().question(),
        None,
        "a row only selects"
    );
    crate::clicks::testing::click(&mut app, button);
    assert!(matches!(commands.try_recv(), Err(TryRecvError::Empty)));
    assert!(matches!(
        app.world().resource::<Asked>().question(),
        Some(Question::Purchase(_))
    ));
    app.world_mut().resource_mut::<Asked>().give(false);
    app.update();
    assert!(matches!(commands.try_recv(), Err(TryRecvError::Empty)));
    crate::clicks::testing::click(&mut app, button);
    app.world_mut().resource_mut::<Asked>().give(true);
    app.update();
    assert_leadership_command(&commands.try_recv());
    crate::clicks::testing::click(&mut app, button);
    assert!(matches!(commands.try_recv(), Err(TryRecvError::Empty)));

    let Fixture {
        mut app,
        commands,
        row,
        button,
    } = fixture(true);
    crate::clicks::testing::click(&mut app, row);
    crate::clicks::testing::click(&mut app, button);
    assert_eq!(app.world().resource::<Asked>().question(), None);
    assert_leadership_command(&commands.try_recv());
}

#[test]
fn a_confirmation_cannot_train_an_already_updated_rank() {
    let Fixture {
        mut app,
        commands,
        row,
        button,
    } = fixture(false);
    crate::clicks::testing::click(&mut app, row);
    crate::clicks::testing::click(&mut app, button);
    news(
        &mut app,
        Update::LeadershipRank {
            ability: 0,
            rank: 1,
            remaining: 4,
        },
    );
    app.world_mut().resource_mut::<Asked>().give(true);
    app.update();
    assert!(matches!(commands.try_recv(), Err(TryRecvError::Empty)));
}

/// The live double-click (claude-492): with Fast Leadership Purchase on,
/// one double-click bought two abilities. As in the official window, a
/// double-click on a row only selects it, and a double-click on the buy
/// button buys once: its second click lands while the first purchase is
/// out, which turns the button off.
#[test]
fn a_double_click_buys_one_rank() {
    let Fixture {
        mut app,
        commands,
        row,
        button,
    } = fixture(true);
    crate::clicks::testing::click(&mut app, row);
    crate::clicks::testing::click(&mut app, row);
    assert!(matches!(commands.try_recv(), Err(TryRecvError::Empty)));

    crate::clicks::testing::click(&mut app, button);
    crate::clicks::testing::click(&mut app, button);
    assert_leadership_command(&commands.try_recv());
    assert!(matches!(commands.try_recv(), Err(TryRecvError::Empty)));
    let state = app.world().resource::<PurchaseState>();
    let online = app.world().resource::<OnlineState>();
    assert!(!state.buyable(online.world(), WindowId::Leadership));
}

/// Once the server's answer arrives the button is on again for the next
/// rank of the same row, as the official window's refresh turns it on.
#[test]
fn the_answer_turns_the_button_back_on_for_the_same_row() {
    let Fixture {
        mut app,
        commands,
        row,
        button,
    } = fixture(true);
    crate::clicks::testing::click(&mut app, row);
    crate::clicks::testing::click(&mut app, button);
    assert_leadership_command(&commands.try_recv());
    news(
        &mut app,
        Update::LeadershipRank {
            ability: 0,
            rank: 1,
            remaining: 4,
        },
    );
    crate::clicks::testing::click(&mut app, button);
    assert!(matches!(
        commands.try_recv(),
        Ok(ClientCommand::Purchase(Stamped {
            command: PurchaseCommand::Points {
                action: Action::TrainLeadership {
                    ability: 0,
                    rank: 1,
                    cost: 2
                }
            },
            ..
        }))
    ));
}

/// Buying a rank, even the last one, leaves every row where it was: the
/// official window builds its rows once and never filters them.
#[test]
fn buying_a_leadership_rank_never_moves_a_row() {
    let Fixture { mut app, .. } = fixture(true);
    let mut ranks = [0; 32];
    ranks[0] = 1;
    news(&mut app, Update::LeadershipRanks(Some(ranks)));
    let before = leadership_rows(&app);
    let place = |rows: &[Offer], id| rows.iter().position(|row| row.id == id).unwrap();
    let delegate = place(&before, RowId::Leadership(4));
    let inspect = place(&before, RowId::Leadership(6));
    assert!(before[delegate].key.is_some());
    assert_eq!(
        before[delegate].caption,
        "Group · Delegate Mark NPC · 0/1 · 4 points"
    );

    news(
        &mut app,
        Update::LeadershipRank {
            ability: 4,
            rank: 1,
            remaining: 9,
        },
    );
    news(
        &mut app,
        Update::LeadershipRank {
            ability: 6,
            rank: 1,
            remaining: 5,
        },
    );
    let after = leadership_rows(&app);
    assert_eq!(
        after.iter().map(|row| row.id).collect::<Vec<_>>(),
        before.iter().map(|row| row.id).collect::<Vec<_>>()
    );
    assert_eq!(after[delegate].key, None, "a bought-up row buys nothing");
    assert_eq!(
        after[delegate].caption,
        "Group · Delegate Mark NPC · 1/1 · --"
    );
    assert_eq!(after[delegate].tone, Tone::Owned);
    assert_eq!(
        after[inspect].caption,
        "Group · Inspect Buffs · 1/2 · 6 points"
    );
    assert!(after[inspect].key.is_none(), "5 points don't cover 6");
}

#[test]
fn a_missing_prerequisite_keeps_its_row_grey() {
    let Fixture { app, .. } = fixture(true);
    let rows = leadership_rows(&app);
    let delegate = rows
        .iter()
        .find(|row| row.id == RowId::Leadership(4))
        .unwrap();
    assert_eq!(delegate.key, None);
    assert_eq!(delegate.tone, Tone::Unavailable);
    let mark = rows
        .iter()
        .find(|row| row.id == RowId::Leadership(0))
        .unwrap();
    assert_eq!(mark.tone, Tone::Buyable);
}

/// The status lines change as a purchase goes out; the rows below them
/// are neither redrawn nor pushed down.
#[test]
fn a_purchase_in_flight_changes_the_status_not_the_rows() {
    let Fixture {
        mut app,
        commands,
        button,
        ..
    } = fixture(true);
    app.add_systems(Update, fill.after(input));
    let status = app
        .world_mut()
        .spawn((Status(WindowId::Leadership), Text::default()))
        .id();
    let list = app
        .world_mut()
        .spawn(List {
            window: WindowId::Leadership,
            drawn: None,
        })
        .id();
    app.update();
    let children = |app: &App| -> Vec<Entity> {
        app.world()
            .get::<Children>(list)
            .map(|children| children.iter().collect())
            .unwrap_or_default()
    };
    let rows = children(&app);
    assert_eq!(rows.len(), leadership_rows(&app).len());
    assert!(
        rows.iter()
            .all(|row| app.world().get::<Row>(*row).is_some())
    );

    crate::clicks::testing::click(&mut app, rows[0]);
    crate::clicks::testing::click(&mut app, button);
    assert_leadership_command(&commands.try_recv());
    app.update();
    let waiting = &app.world().get::<Text>(status).unwrap().0;
    assert!(waiting.ends_with("Waiting for the server."), "{waiting}");
    assert_eq!(children(&app), rows);
}

#[test]
fn fast_flags_default_off_and_persist_independently() {
    let defaults = Options::default();
    let toggles = [
        Toggle::FastAaPurchase,
        Toggle::FastAdventurePurchase,
        Toggle::FastLeadershipPurchase,
    ];
    assert!(toggles.into_iter().all(|toggle| !defaults.get(toggle)));
    for toggle in toggles {
        let settings = Options::read(&format!("{}=true", toggle.key()), defaults);
        let restored = Options::read(&settings.text(), defaults);
        for candidate in toggles {
            assert_eq!(restored.get(candidate), candidate == toggle);
        }
    }
}

/// A purchase waits five seconds for the server and no longer: the button
/// comes back on with its outcome unknown, and nothing is bought again
/// without a press.
#[test]
fn an_unanswered_purchase_lets_the_button_go_after_five_seconds() {
    let Fixture {
        mut app,
        commands,
        row,
        button,
    } = fixture(true);
    let start = Instant::now();
    let at = |app: &mut App, ms: u64| {
        app.insert_resource(crate::real_clock::TestNow(
            start + Duration::from_millis(ms),
        ));
    };
    let buyable = |app: &App| {
        app.world().resource::<PurchaseState>().buyable(
            app.world().resource::<OnlineState>().world(),
            WindowId::Leadership,
        )
    };
    at(&mut app, 0);
    crate::clicks::testing::click(&mut app, row);
    crate::clicks::testing::click(&mut app, button);
    assert_leadership_command(&commands.try_recv());
    assert!(!buyable(&app));
    at(&mut app, 4_999);
    crate::clicks::testing::click(&mut app, button);
    assert!(!buyable(&app));
    assert!(matches!(commands.try_recv(), Err(TryRecvError::Empty)));
    at(&mut app, 5_000);
    app.update();
    assert!(buyable(&app));
    assert!(matches!(commands.try_recv(), Err(TryRecvError::Empty)));
    let feedback = |app: &App| {
        app.world()
            .resource::<PurchaseState>()
            .feedback
            .as_ref()
            .map(|(_, _, text)| text.clone())
    };
    assert_eq!(
        feedback(&app).as_deref(),
        Some("No matching result received. The purchase outcome is unknown.")
    );
    crate::clicks::testing::click(&mut app, button);
    assert_leadership_command(&commands.try_recv());
}

/// A purchase belongs to the admission it was made in: the next one starts
/// with nothing under way.
#[test]
fn a_new_admission_forgets_the_purchase_under_way() {
    let Fixture {
        mut app,
        commands,
        row,
        button,
    } = fixture(true);
    crate::clicks::testing::click(&mut app, row);
    crate::clicks::testing::click(&mut app, button);
    assert_leadership_command(&commands.try_recv());
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        testing::admit(&mut online, 10, testing::player(7));
        for update in [
            Update::LeadershipRanks(Some([0; 32])),
            Update::LeadershipPoints(Some([5, 10])),
        ] {
            testing::news(
                &mut online,
                [WorldEvent::PurchaseAnswer(Admitted {
                    session_id: 10,
                    event: PurchaseAnswer::Points { update },
                })],
            );
        }
    }
    app.update();
    assert!(app.world().resource::<PurchaseState>().buyable(
        app.world().resource::<OnlineState>().world(),
        WindowId::Leadership
    ));
}

#[test]
fn target_of_target_is_a_local_leadership_toggle_separate_from_training() {
    use eq_client_core::group::GroupUpdate;
    let mut player = testing::player(7);
    player.titanium_profile_expansions = Some(eq_client_core::rules::Expansions(0x40));
    let Fixture {
        mut app, commands, ..
    } = with_player(true, player);
    app.add_systems(Update, (window, fill).chain().after(input));
    app.update();
    let (row, button) = {
        let world = app.world_mut();
        let row = world
            .query::<(Entity, &Row)>()
            .iter(world)
            .find(|(_, row)| row.id == RowId::Leadership(14))
            .unwrap()
            .0;
        let button = world
            .query_filtered::<Entity, With<ToggleHealth>>()
            .single(world)
            .unwrap();
        (row, button)
    };
    let open = |app: &App| {
        app.world()
            .resource::<Shown>()
            .displayed(WindowId::TargetOfTarget)
    };
    let display = |app: &App| app.world().get::<Node>(button).unwrap().display;
    crate::clicks::testing::click(&mut app, row);
    assert_eq!(display(&app), Display::None);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [
            WorldEvent::Group(GroupUpdate::Members {
                leader: "Friend".into(),
                members: vec!["Friend".into(), "Other".into()],
            }),
            WorldEvent::Group(GroupUpdate::TargetsTargetRank { rank: Some(1) }),
        ],
    );
    app.update();
    assert_eq!(display(&app), Display::Flex);
    assert!(!open(&app));
    crate::clicks::testing::click(&mut app, button);
    assert!(open(&app));
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [
            WorldEvent::TargetOfTarget(None),
            WorldEvent::Group(GroupUpdate::TargetsTargetRank { rank: None }),
        ],
    );
    app.update();
    assert!(open(&app));
    assert_eq!(display(&app), Display::Flex);
    crate::clicks::testing::click(&mut app, button);
    assert!(!open(&app));
    assert_eq!(display(&app), Display::None);
    crate::clicks::testing::click(&mut app, button);
    assert!(!open(&app));
    assert_eq!(app.world().resource::<Asked>().question(), None);
    assert!(matches!(commands.try_recv(), Err(TryRecvError::Empty)));
}
