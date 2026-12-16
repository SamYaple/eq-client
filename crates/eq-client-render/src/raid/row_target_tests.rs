//! Scheduled row producer controls through the existing target owner.
use super::*;
use crate::{
    clicks::testing::{click, press, release},
    online::testing,
};
use eq_client_core::{SpawnKind, WorldEvent, raid::RaidUpdate, targets::TargetCommand};
use std::sync::mpsc;

type Change = Box<dyn FnOnce(&mut World) + Send + Sync>;

#[derive(Resource)]
struct Intervene(Option<Change>);

// An explicit same-frame boundary, not an assumed whole frame of deferral.
fn intervene(world: &mut World) {
    let change = world
        .get_resource_mut::<Intervene>()
        .and_then(|mut next| next.0.take());
    if let Some(change) = change {
        change(world);
    }
}

fn before_dispatch(app: &mut App, change: impl FnOnce(&mut World) + Send + Sync + 'static) {
    app.insert_resource(Intervene(Some(Box::new(change))));
}

fn unstarted(list: RaidList) -> (App, Entity, mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = eq_client_assets::ui::InstalledClient::Titanium;
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [
            WorldEvent::Raid(RaidUpdate::Created {
                leader: "Example".into(),
            }),
            WorldEvent::Raid(RaidUpdate::Listed(RaidMember {
                name: "Friend".into(),
                group: (list != RaidList::Ungrouped).then_some(0),
                class: 2,
                level: 10,
                group_leader: false,
            })),
        ],
    );
    let mut actor = testing::pet(8, 0);
    actor.name = "Friend".into();
    actor.kind = SpawnKind::Player;
    testing::spawn_entry(&mut online, 8, actor);
    let identity = (online.world().session_id(), online.world().raid_revision());
    let (sender, receiver) = mpsc::sync_channel(8);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(sender)))
        .add_systems(
            Update,
            (capture_target, intervene, crate::target::input, buttons).chain(),
        );
    let row = app
        .world_mut()
        .spawn((
            Button,
            Interaction::None,
            RaidRow {
                list,
                index: 0,
                name: "Friend".into(),
                identity,
            },
        ))
        .id();
    (app, row, receiver)
}

fn fixture(list: RaidList) -> (App, Entity, mpsc::Receiver<ClientCommand>) {
    let (mut app, row, receiver) = unstarted(list);
    app.update();
    (app, row, receiver)
}

fn exactly_target(receiver: &mpsc::Receiver<ClientCommand>) {
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Target(stamped))
        if matches!(stamped.command, TargetCommand::Select { spawn_id: Some(8), .. }))
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_row_left_press_requests_the_ordinary_target_in_members_and_notes() {
    // Failing-first witness: the old row callback changes RaidChoice only.
    for list in [RaidList::Grouped, RaidList::Ungrouped, RaidList::Notes] {
        let (mut app, row, receiver) = fixture(list);
        click(&mut app, row);
        exactly_target(&receiver);
        assert_eq!(
            app.world().resource::<RaidChoice>().0.as_deref(),
            Some("Friend")
        );
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            Some(8)
        );
        click(&mut app, row);
        assert!(
            receiver.try_recv().is_err(),
            "ordinary current-target deduplication stays intact"
        );
    }
}

#[test]
fn raid_row_visual_selection_and_alternate_press_do_not_target() {
    for button in [None, Some(MouseButton::Right)] {
        let (mut app, row, receiver) = fixture(RaidList::Grouped);
        if let Some(button) = button {
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(button);
        }
        *app.world_mut().get_mut::<Interaction>(row).unwrap() = Interaction::Pressed;
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<RaidChoice>().0.as_deref(),
            Some("Friend")
        );
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            None
        );
    }
}

#[test]
fn raid_row_looters_blank_and_nonmember_do_not_request_a_target() {
    for (list, name) in [
        (RaidList::Looters, "Friend"),
        (RaidList::Grouped, ""),
        (RaidList::Notes, "Missing"),
    ] {
        let (mut app, row, receiver) = fixture(list);
        app.world_mut().get_mut::<RaidRow>(row).unwrap().name = name.into();
        click(&mut app, row);
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            None
        );
    }
}

#[test]
fn raid_row_pending_request_rejects_changed_roster_or_recycled_actor() {
    for replace_actor in [false, true] {
        let (mut app, row, receiver) = fixture(RaidList::Grouped);
        before_dispatch(&mut app, move |world| {
            let mut online = world.resource_mut::<OnlineState>();
            if replace_actor {
                let incarnation = online.world().spawn(8).unwrap().incarnation;
                let actor = online.world().spawn(8).unwrap().state.clone();
                testing::spawn_entry(&mut online, 8, actor);
                assert_ne!(online.world().spawn(8).unwrap().incarnation, incarnation);
            } else {
                testing::news(
                    &mut online,
                    [WorldEvent::Raid(RaidUpdate::Removed {
                        member: "Friend".into(),
                    })],
                );
            }
        });
        click(&mut app, row);
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            None
        );
    }
}

#[test]
fn raid_row_old_admission_or_row_revision_cannot_target() {
    for admission in [false, true] {
        let (mut app, row, receiver) = fixture(RaidList::Grouped);
        if admission {
            before_dispatch(&mut app, |world| {
                testing::admit(
                    &mut world.resource_mut::<OnlineState>(),
                    2,
                    testing::player(7),
                );
            });
        } else {
            app.world_mut().get_mut::<RaidRow>(row).unwrap().identity.1 += 1;
        }
        click(&mut app, row);
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .target()
                .selected,
            None
        );
    }
}

#[test]
fn raid_row_cast_or_safe_lock_discards_instead_of_replaying() {
    for locked in [false, true] {
        let (mut app, row, receiver) = fixture(RaidList::Grouped);
        before_dispatch(&mut app, move |world| {
            if locked {
                world.insert_resource(crate::safe_lock::SafeLocked(true));
            } else {
                testing::pending_cast(&mut world.resource_mut::<OnlineState>(), Some(10));
                assert!(
                    world
                        .resource::<OnlineState>()
                        .world()
                        .casting()
                        .holds_actions()
                );
            }
        });
        click(&mut app, row);
        assert!(receiver.try_recv().is_err());
        app.insert_resource(crate::safe_lock::SafeLocked(false));
        testing::pending_cast(&mut app.world_mut().resource_mut::<OnlineState>(), None);
        app.update();
        assert!(receiver.try_recv().is_err());
        click(&mut app, row);
        exactly_target(&receiver);
    }
}

#[test]
fn raid_row_courtesy_targets_once_but_keeps_unacknowledged_casts_held() {
    for list in [RaidList::Grouped, RaidList::Ungrouped, RaidList::Notes] {
        let (mut app, row, receiver) = fixture(list);
        {
            let mut online = app.world_mut().resource_mut::<OnlineState>();
            testing::spell(
                &mut online,
                eq_client_core::SpellUpdate::Began {
                    caster_id: 7,
                    spell_id: 42,
                    duration_ms: 1000,
                },
            );
            testing::casting_options(&mut online, true);
            testing::pending_cast(&mut online, Some(43));
        }
        click(&mut app, row);
        assert!(receiver.try_recv().is_err());
        testing::pending_cast(&mut app.world_mut().resource_mut::<OnlineState>(), None);
        app.update();
        assert!(receiver.try_recv().is_err(), "refused input was consumed");
        click(&mut app, row);
        exactly_target(&receiver);
    }
}

#[test]
fn raid_row_queue_refusal_keeps_target_and_does_not_replay() {
    let (mut app, row, old_receiver) = fixture(RaidList::Grouped);
    let (sender, receiver) = mpsc::sync_channel(0);
    app.insert_resource(Outbox::new(Some(sender)));
    click(&mut app, row);
    assert!(receiver.try_recv().is_err());
    assert!(old_receiver.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        None
    );
    app.update();
    assert!(receiver.try_recv().is_err());
}

mod pointer;

#[test]
fn raid_row_marker_without_current_script_origin_fails_closed() {
    let (mut app, row, receiver) = fixture(RaidList::Grouped);
    app.world_mut()
        .entity_mut(row)
        .insert(crate::tooltip::ScriptPressed);
    click(&mut app, row);
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        app.world().resource::<RaidChoice>().0.as_deref(),
        Some("Friend")
    );
}

#[test]
fn raid_row_confirmation_at_capture_or_consume_discards_the_request() {
    for at_capture in [false, true] {
        let (mut app, row, receiver) = fixture(RaidList::Grouped);
        let ask = |world: &mut World| {
            assert!(
                world
                    .resource_mut::<crate::confirm::Asked>()
                    .ask(crate::confirm::Question::DeleteSpell { slot: 0, spell: 1 })
            );
        };
        if at_capture {
            ask(app.world_mut());
        } else {
            before_dispatch(&mut app, ask);
        }
        press(&mut app, Some(row));
        assert!(receiver.try_recv().is_err());
        app.insert_resource(crate::confirm::Asked::default());
        release(&mut app, Some(row));
        app.update();
        assert!(
            receiver.try_recv().is_err(),
            "a blocked row action cannot return after the question"
        );
        click(&mut app, row);
        exactly_target(&receiver);
    }
}

#[test]
fn raid_row_stun_before_dispatch_discards_without_later_replay() {
    use eq_client_core::{
        control::{ControlAnswer, StunState},
        stamp::Admitted,
    };
    let (mut app, row, receiver) = fixture(RaidList::Grouped);
    before_dispatch(&mut app, |world| {
        testing::news(
            &mut world.resource_mut::<OnlineState>(),
            [WorldEvent::ControlAnswer(Admitted {
                session_id: 1,
                event: ControlAnswer::Stun {
                    revision: 1,
                    state: StunState::Stunned,
                },
            })],
        );
        assert!(world.resource::<OnlineState>().world().is_stunned());
    });
    click(&mut app, row);
    assert!(receiver.try_recv().is_err());
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::ControlAnswer(Admitted {
            session_id: 1,
            event: ControlAnswer::Stun {
                revision: 2,
                state: StunState::Clear,
            },
        })],
    );
    app.update();
    assert!(receiver.try_recv().is_err());
    click(&mut app, row);
    exactly_target(&receiver);
}

#[test]
fn raid_row_ordinary_name_miss_preserves_the_normal_clear_request() {
    let (mut app, row, receiver) = fixture(RaidList::Grouped);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Despawn(8)],
    );
    let mut other = testing::pet(9, 0);
    other.name = "Other".into();
    other.kind = SpawnKind::Player;
    testing::spawn_entry(&mut app.world_mut().resource_mut::<OnlineState>(), 9, other);
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(9));
    click(&mut app, row);
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Target(stamped))
        if matches!(stamped.command, TargetCommand::Select { spawn_id: None, .. }))
    );
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        None
    );
}

#[test]
fn raid_row_typed_target_has_precedence_and_does_not_replay_the_row() {
    let (mut app, row, receiver) = fixture(RaidList::Grouped);
    let mut other = testing::pet(9, 0);
    other.name = "Other".into();
    other.kind = SpawnKind::Player;
    testing::spawn_entry(&mut app.world_mut().resource_mut::<OnlineState>(), 9, other);
    app.world_mut()
        .resource_mut::<crate::chat::ChatState>()
        .requested_target = Some("Other".into());
    click(&mut app, row);
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Target(stamped))
        if matches!(stamped.command, TargetCommand::Select { spawn_id: Some(9), .. }))
    );
    app.update();
    assert!(receiver.try_recv().is_err());
}

#[test]
fn raid_row_programmatic_choice_change_sends_no_target() {
    let (mut app, _, receiver) = fixture(RaidList::Grouped);
    app.world_mut().resource_mut::<RaidChoice>().0 = Some("Friend".into());
    app.update();
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .target()
            .selected,
        None
    );
}
