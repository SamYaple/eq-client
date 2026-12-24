//! Whom a gem press casts at, from the chosen target to what goes out.
use super::*;
use std::sync::mpsc::Receiver;

const FOE: u16 = 40;

/// The installed spell in gem 1, with these fields of its line set.
fn spells(fields: &[(usize, &str)]) -> crate::spellbook::SpellNames {
    let mut line = vec!["0"; 183];
    line[0] = "73";
    line[1] = "Synthetic spell";
    for (field, value) in fields {
        line[*field] = value;
    }
    crate::spellbook::SpellNames::parse(&line.join("^"))
}

/// A press of gem 1 with this target chosen: whom the cast names, if one
/// goes, and the refusal's words.
fn press(
    names: &crate::spellbook::SpellNames,
    messages: &messages::Messages,
    chosen: Option<u16>,
    intent: impl FnOnce(PressedGem) -> GemIntent,
) -> (Option<u16>, String) {
    let mut online = admitted();
    testing::spawns(&mut online, vec![testing::pet(FOE, 0)]);
    online.select_target(chosen);
    let (tx, rx): (_, Receiver<ClientCommand>) = std::sync::mpsc::sync_channel(4);
    let mut chat = ChatState::default();
    let sent = press_gem(
        intent(PressedGem {
            gem: 0,
            spell: 73,
            target: chosen,
        }),
        (&mut chat, &mut online, &Outbox::new(Some(tx))),
        (names, messages, &crate::ViewerSettings::default()),
        (&crate::keys::KeyMap::default(), None),
        std::time::Instant::now(),
    );
    let at = rx.try_iter().find_map(|command| match command {
        ClientCommand::Casting(Stamped {
            command: CastCommand::Spell { target_id, .. },
            ..
        }) => Some(target_id),
        _ => None,
    });
    assert_eq!(sent, at.is_some());
    (at, chat.newest())
}

fn cast(song: PressedGem) -> GemIntent {
    GemIntent::Cast(song.gem)
}

#[test]
fn a_spell_that_needs_a_target_is_never_cast_at_the_caster_for_want_of_one() {
    let bolt = spells(&[(98, "5")]);
    let ours = messages::Messages::default();
    let (at, said) = press(&bolt, &ours, None, cast);
    assert_eq!(at, None);
    assert!(said.contains("That spell needs a target."), "{said}");
    // The installed line where there is one.
    let table = messages::Messages::parse("EQST0002\n0 1\n214 Synthetic target line\n");
    let (at, said) = press(&bolt, &table, None, cast);
    assert_eq!(at, None);
    assert!(said.contains("Synthetic target line"), "{said}");
    // A chosen target is named, the caster too.
    assert_eq!(press(&bolt, &ours, Some(FOE), cast).0, Some(FOE));
    assert_eq!(press(&bolt, &ours, Some(12), cast).0, Some(12));
}

#[test]
fn self_and_group_spells_go_with_no_target_named() {
    for kind in ["2", "3", "4", "6", "40", "41"] {
        let names = spells(&[(98, kind)]);
        let ours = messages::Messages::default();
        assert_eq!(press(&names, &ours, None, cast).0, Some(0), "type {kind}");
        // A song broken off for an item, sung with none chosen, is the same.
        assert_eq!(
            press(&names, &ours, None, GemIntent::Again).0,
            Some(0),
            "type {kind} again"
        );
    }
}

#[test]
fn a_spell_the_original_keeps_off_the_caster_is_refused_with_them_targeted() {
    let tap = spells(&[(98, "13"), (150, "1234")]);
    let ours = messages::Messages::default();
    let (at, said) = press(&tap, &ours, Some(12), cast);
    assert_eq!(at, None);
    assert!(said.contains("You can't cast that on yourself."), "{said}");
    assert_eq!(press(&tap, &ours, Some(FOE), cast).0, Some(FOE));
    // Without the field it goes, for the server to judge.
    let plain = spells(&[(98, "13")]);
    assert_eq!(press(&plain, &ours, Some(12), cast).0, Some(12));
}

#[test]
fn a_spell_the_table_lacks_names_no_one_with_nothing_targeted() {
    let names = crate::spellbook::SpellNames::default();
    let ours = messages::Messages::default();
    assert_eq!(press(&names, &ours, None, cast).0, Some(0));
}

/// What left for the session about whom something is for, in order: the id a
/// cast or an item use names, or the target chosen with the pet it was chosen
/// as.
#[derive(Debug, PartialEq)]
enum Told {
    Cast(u16),
    Use(u16),
    Target(Option<u16>, Option<u16>),
}

fn told(rx: &Receiver<ClientCommand>) -> Vec<Told> {
    use eq_client_core::{inventory::InventoryCommand, targets::TargetCommand};
    rx.try_iter()
        .filter_map(|command| match command {
            ClientCommand::Casting(Stamped {
                command: CastCommand::Spell { target_id, .. },
                ..
            }) => Some(Told::Cast(target_id)),
            ClientCommand::Inventory(Stamped {
                command: InventoryCommand::Use(request),
                ..
            }) => Some(Told::Use(request.target_id)),
            ClientCommand::Target(Stamped {
                command:
                    TargetCommand::Select {
                        spawn_id,
                        expected_pet,
                        ..
                    },
                ..
            }) => Some(Told::Target(spawn_id, expected_pet.map(|pet| pet.spawn_id))),
            _ => None,
        })
        .collect()
}

const PET: u16 = 41;

/// The player with `FOE` targeted, and a pet where `owned`.
fn fighting(owned: bool) -> OnlineState {
    let mut online = admitted();
    let master = if owned { 12 } else { 0 };
    testing::spawns(
        &mut online,
        vec![testing::pet(FOE, 0), testing::pet(PET, master)],
    );
    let pet = owned.then_some(eq_client_core::pets::PetIdentity {
        spawn_id: PET,
        revision: 1,
    });
    testing::news(
        &mut online,
        [WorldEvent::PetAnswer(Admitted {
            session_id: 7,
            event: eq_client_core::pets::PetAnswer::Own { pet },
        })],
    );
    online.select_target(Some(FOE));
    online
}

#[test]
fn a_pets_spell_leaves_the_pet_targeted_and_without_one_no_one() {
    let heal = spells(&[(98, "14")]);
    // The target a press leaves chosen, and what the session is told.
    let after = |mut online: OnlineState, intent: fn(PressedGem) -> GemIntent| {
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        press_gem(
            intent(PressedGem {
                gem: 0,
                spell: 73,
                target: Some(FOE),
            }),
            (
                &mut ChatState::default(),
                &mut online,
                &Outbox::new(Some(tx)),
            ),
            (
                &heal,
                &messages::Messages::default(),
                &crate::ViewerSettings::default(),
            ),
            (&crate::keys::KeyMap::default(), None),
            std::time::Instant::now(),
        );
        (online.world().target().selected, told(&rx))
    };
    // The cast goes out first, then the target it left, once and as the pet.
    let sent = vec![Told::Cast(PET), Told::Target(Some(PET), Some(PET))];
    assert_eq!(after(fighting(true), cast), (Some(PET), sent));
    assert_eq!(
        after(fighting(false), cast),
        (None, vec![Told::Target(None, None)])
    );
    // Forgetting the gem casts nothing, so the target stays, and so it does
    // for a press that only stops a song.
    let forget = |song: PressedGem| GemIntent::Forget(song.gem);
    assert_eq!(after(fighting(true), forget), (Some(FOE), vec![]));
    let mut singing = fighting(true);
    testing::news(
        &mut singing,
        [WorldEvent::CastAnswer(Admitted {
            session_id: 7,
            event: CastAnswer::Singing { spell_id: Some(73) },
        })],
    );
    assert_eq!(after(singing, cast), (Some(FOE), vec![Told::Cast(PET)]));
}

#[test]
fn a_potion_leaves_its_drinker_targeted_right_clicked_and_from_the_hot_bar() {
    use eq_client_core::inventory::{ClickEffect, ClickKind, InventorySlot, InventoryUpdate};
    const PLACE: InventorySlot = InventorySlot(23);
    let mut potion = crate::preview::items().remove(0);
    potion.slot = PLACE;
    potion.bag_slots = 0;
    potion.book = None;
    potion.charges = 5;
    potion.rules.titanium_item_class = Some(0);
    potion.rules.item_type = 21;
    potion.activation.effect = Some(ClickEffect {
        spell_id: 73,
        kind: ClickKind::Click,
        required_level: 1,
        effect_level: 1,
        cast_time_ms: 1000,
        recast_delay_seconds: 0,
        recast_type: 0,
    });
    for hot_bar in [false, true] {
        let mut online = fighting(true);
        testing::inventory(&mut online, InventoryUpdate::Snapshot(vec![potion.clone()]));
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let mut app = crate::testing::app();
        app.insert_resource(online)
            .insert_resource(Outbox::new(Some(tx)))
            .insert_resource(spells(&[(98, "5")]))
            .add_systems(
                Update,
                (hotbar::item_actions, crate::inventory::input).chain(),
            );
        if hot_bar {
            app.world_mut().resource_mut::<hotbar::Bindings>().0[0] = Some(hotbar::Action::Item {
                slot: PLACE,
                id: potion.details.id,
            });
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Digit1);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
        } else {
            app.world_mut()
                .spawn((crate::inventory::SlotButton(PLACE), Interaction::Hovered));
            let right = |app: &mut App, down: bool| {
                let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
                mouse.clear();
                if down {
                    mouse.press(MouseButton::Right);
                } else {
                    mouse.release(MouseButton::Right);
                }
                app.update();
            };
            right(&mut app, true);
            right(&mut app, false);
        }
        app.update();
        // Once, and not as the player's pet, though they have one.
        assert_eq!(
            told(&rx),
            [Told::Use(12), Told::Target(Some(12), None)],
            "hot bar {hot_bar}"
        );
        assert_eq!(world(&app).target().selected, Some(12));
    }
}

#[test]
fn a_song_sung_again_after_its_target_has_gone_names_none_where_it_needs_none() {
    const GONE: u16 = 77;
    let ours = messages::Messages::default();
    let again = |target: u16| {
        move |song: PressedGem| {
            GemIntent::Again(PressedGem {
                target: Some(target),
                ..song
            })
        }
    };
    for kind in ["3", "4", "6", "40", "41"] {
        let names = spells(&[(98, kind)]);
        assert_eq!(
            press(&names, &ours, None, again(GONE)).0,
            Some(0),
            "type {kind}"
        );
        // Still here, the one it had is named, whoever is chosen now.
        assert_eq!(
            press(&names, &ours, None, again(FOE)).0,
            Some(FOE),
            "type {kind}"
        );
    }
    // Any other kind keeps the one it had, for the session to refuse.
    let bolt = spells(&[(98, "5")]);
    assert_eq!(press(&bolt, &ours, None, again(GONE)).0, Some(GONE));
}

#[test]
fn a_sitting_player_stands_even_where_the_cast_is_refused_for_its_target() {
    use eq_client_core::{Posture, PostureState};
    let mut online = admitted();
    testing::news(
        &mut online,
        [WorldEvent::Posture {
            spawn_id: 12,
            posture: PostureState::Sitting,
        }],
    );
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let sent = press_gem(
        GemIntent::Cast(0),
        (
            &mut ChatState::default(),
            &mut online,
            &Outbox::new(Some(tx)),
        ),
        (
            &spells(&[(98, "5")]),
            &messages::Messages::default(),
            &crate::ViewerSettings::default(),
        ),
        (&crate::keys::KeyMap::default(), None),
        std::time::Instant::now(),
    );
    assert!(!sent);
    assert!(matches!(
        rx.try_recv(),
        Ok(ClientCommand::Posture(Stamped {
            command: PostureCommand::Set {
                spawn_id: 12,
                posture: Posture::Standing,
            },
            ..
        }))
    ));
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_gem_pressed_by_hand_while_a_song_is_sung_goes_out_whatever_its_target() {
    // Such a press only stops the song (0x4ecb56), so the target of its own
    // song refuses nothing. A press that follows a stop of its own casts,
    // and is refused where its song lacks a target.
    let names = spells(&[(98, "5")]);
    let ours = messages::Messages::default();
    let singing = |intent: fn(PressedGem) -> GemIntent| {
        let mut online = admitted();
        testing::spawns(&mut online, vec![testing::pet(FOE, 0)]);
        online.select_target(Some(FOE));
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let mut chat = ChatState::default();
        let mut press = |online: &mut OnlineState, intent: GemIntent| {
            press_gem(
                intent,
                (&mut chat, online, &Outbox::new(Some(tx.clone()))),
                (&names, &ours, &crate::ViewerSettings::default()),
                (&crate::keys::KeyMap::default(), None),
                std::time::Instant::now(),
            )
        };
        assert!(press(&mut online, GemIntent::Cast(0)));
        testing::news(
            &mut online,
            [WorldEvent::CastAnswer(Admitted {
                session_id: 7,
                event: CastAnswer::Singing { spell_id: Some(73) },
            })],
        );
        assert!(online.world().casting().gem_stops_song());
        online.select_target(None);
        let song = PressedGem {
            gem: 0,
            spell: 73,
            target: None,
        };
        let sent = press(&mut online, intent(song));
        let targets: Vec<_> = rx
            .try_iter()
            .filter_map(|command| match command {
                ClientCommand::Casting(Stamped {
                    command: CastCommand::Spell { target_id, .. },
                    ..
                }) => Some(target_id),
                _ => None,
            })
            .collect();
        (sent, targets, chat.newest())
    };
    let (sent, targets, said) = singing(cast);
    assert!(sent, "{said}");
    assert_eq!(targets, [FOE, 0]);
    assert!(!said.contains("needs a target"), "{said}");
    // A melody's step, and a song sung again after an item broke it off.
    let step: fn(PressedGem) -> GemIntent = |song| GemIntent::Step(song.gem);
    for after_a_stop in [step, GemIntent::Again] {
        let (sent, targets, said) = singing(after_a_stop);
        assert!(!sent);
        assert_eq!(targets, [FOE]);
        assert!(said.contains("That spell needs a target."), "{said}");
    }
}
