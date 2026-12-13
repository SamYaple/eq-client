//! Engine-free Raid Disband intent and the ordinary press/release route.
use super::*;
use crate::{
    clicks::testing::{click, press, release},
    online::testing,
};
use eq_client_core::{
    WorldEvent,
    raid::{RaidUpdate, delegation::Update as Assignment},
};
use std::sync::mpsc;

fn member(name: &str, group_leader: bool) -> RaidUpdate {
    RaidUpdate::Listed(RaidMember {
        name: name.into(),
        group: group_leader.then_some(0),
        class: 1,
        level: 20,
        group_leader,
    })
}

fn news(app: &mut App, updates: impl IntoIterator<Item = RaidUpdate>) {
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        updates.into_iter().map(WorldEvent::Raid),
    );
    app.update();
}

fn fixture(leader: &str, selected: Option<&str>) -> (App, Entity, mpsc::Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [
            WorldEvent::Raid(RaidUpdate::Created {
                leader: leader.into(),
            }),
            WorldEvent::Raid(member("Example", false)),
            WorldEvent::Raid(member("Friend", false)),
        ],
    );
    let (sender, receiver) = mpsc::sync_channel(8);
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(sender)))
        .init_resource::<RaidChoice>()
        .add_systems(Update, buttons);
    let button = app
        .world_mut()
        .spawn((Button, Interaction::None, RaidAction::Disband))
        .id();
    app.update();
    app.world_mut().resource_mut::<RaidChoice>().0 = selected.map(str::to_owned);
    app.update();
    (app, button, receiver)
}

fn exactly(receiver: &mpsc::Receiver<ClientCommand>, expected: &RaidCommand) {
    assert!(
        matches!(receiver.try_recv(), Ok(ClientCommand::Raid(stamped)) if &stamped.command == expected)
    );
    assert!(
        receiver.try_recv().is_err(),
        "only one deliberate release may submit"
    );
}

#[test]
fn raid_disband_member_with_another_selected_leaves_without_predicting_membership() {
    // Baseline-compatible witness: native intent is Leave, not Remove(Friend).
    let (mut app, button, receiver) = fixture("Friend", Some("Friend"));
    let before = app
        .world()
        .resource::<OnlineState>()
        .world()
        .raid()
        .cloned();
    click(&mut app, button);
    exactly(&receiver, &RaidCommand::Leave);
    assert_eq!(
        app.world().resource::<OnlineState>().world().raid(),
        before.as_ref()
    );
}

#[test]
fn raid_disband_group_leader_and_assist_remain_members_for_disband() {
    for assist in [false, true] {
        let (mut app, button, receiver) = fixture("Friend", Some("Friend"));
        if assist {
            news(
                &mut app,
                [RaidUpdate::Delegation(Assignment {
                    ability: Role::MainAssist.ability(),
                    slot: 0,
                    action: 0,
                    entity_id: 7,
                    name: "Example".into(),
                    unknown: [0; 3],
                })],
            );
        } else {
            news(&mut app, [member("Example", true)]);
        }
        assert!(!app.world().resource::<OnlineState>().world().leads_raid());
        click(&mut app, button);
        exactly(&receiver, &RaidCommand::Leave);
    }
}

#[test]
fn raid_disband_leader_removes_another_but_self_or_no_selection_leaves() {
    for (leader, selected, expected) in [
        (
            "Example",
            Some("Friend"),
            RaidCommand::Remove {
                name: "Friend".into(),
            },
        ),
        ("Example", Some("Example"), RaidCommand::Leave),
        ("Example", None, RaidCommand::Leave),
        ("Friend", Some("Example"), RaidCommand::Leave),
        ("Friend", None, RaidCommand::Leave),
    ] {
        let (mut app, button, receiver) = fixture(leader, selected);
        click(&mut app, button);
        exactly(&receiver, &expected);
        release(&mut app, Some(button));
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn raid_disband_removed_selection_or_membership_cancels_without_self_leave() {
    for name in ["Friend", "Example"] {
        let (mut app, button, receiver) = fixture("Example", Some("Friend"));
        press(&mut app, Some(button));
        news(
            &mut app,
            [RaidUpdate::Removed {
                member: name.into(),
            }],
        );
        release(&mut app, Some(button));
        assert!(
            receiver.try_recv().is_err(),
            "removed {name} must cancel the armed click"
        );
    }
}

#[test]
fn raid_disband_role_changes_cancel_the_press_and_fresh_click_uses_current_role() {
    for (initial, next, expected) in [
        ("Example", "Friend", RaidCommand::Leave),
        (
            "Friend",
            "Example",
            RaidCommand::Remove {
                name: "Friend".into(),
            },
        ),
    ] {
        let (mut app, button, receiver) = fixture(initial, Some("Friend"));
        press(&mut app, Some(button));
        news(&mut app, [RaidUpdate::Leader { name: next.into() }]);
        release(&mut app, Some(button));
        assert!(
            receiver.try_recv().is_err(),
            "a held click must not change intent with the role"
        );
        click(&mut app, button);
        exactly(&receiver, &expected);
    }
}

#[test]
fn raid_disband_restored_role_or_selection_does_not_rearm_a_held_press() {
    for change_role in [false, true] {
        let (mut app, button, receiver) = fixture("Example", Some("Friend"));
        press(&mut app, Some(button));
        if change_role {
            news(
                &mut app,
                [RaidUpdate::Leader {
                    name: "Friend".into(),
                }],
            );
            news(
                &mut app,
                [RaidUpdate::Leader {
                    name: "Example".into(),
                }],
            );
        } else {
            app.world_mut().resource_mut::<RaidChoice>().0 = Some("Example".into());
            app.update();
            app.world_mut().resource_mut::<RaidChoice>().0 = Some("Friend".into());
            app.update();
        }
        release(&mut app, Some(button));
        assert!(receiver.try_recv().is_err());
        click(&mut app, button);
        exactly(
            &receiver,
            &RaidCommand::Remove {
                name: "Friend".into(),
            },
        );
    }
}

#[test]
fn raid_disband_replacement_or_admission_change_cancels_the_armed_click() {
    for readmission in [false, true] {
        let (mut app, button, receiver) = fixture("Example", Some("Friend"));
        press(&mut app, Some(button));
        if readmission {
            testing::admit(
                &mut app.world_mut().resource_mut::<OnlineState>(),
                2,
                testing::player(7),
            );
        }
        news(
            &mut app,
            [
                RaidUpdate::Created {
                    leader: "Example".into(),
                },
                member("Example", false),
                member("Friend", false),
            ],
        );
        release(&mut app, Some(button));
        assert!(receiver.try_recv().is_err());
        click(&mut app, button);
        exactly(&receiver, &RaidCommand::Leave);
    }
}

#[test]
fn raid_disband_missing_selection_is_not_converted_to_a_fresh_leave() {
    let (mut app, button, receiver) = fixture("Example", Some("Friend"));
    app.world_mut().resource_mut::<RaidChoice>().0 = Some("NotInRoster".into());
    click(&mut app, button);
    assert!(receiver.try_recv().is_err());
    click(&mut app, button);
    exactly(&receiver, &RaidCommand::Leave);
}
