use super::*;
use crate::online::testing;
use eq_client_core::{
    ClientCommand, PostureState, WorldEvent,
    group::{GroupCommand, GroupUpdate, InvitationId, InvitationKind},
};

fn admitted() -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 7, testing::player(1));
    testing::spawn_entry(
        &mut online,
        2,
        eq_client_core::SpawnState {
            kind: SpawnKind::Player,
            name: "Friend".into(),
            ..testing::pet(2, 0)
        },
    );
    testing::spawn_entry(&mut online, 3, testing::pet(3, 1));
    online
}

#[test]
fn invite_needs_another_player_and_a_group_leader_with_a_free_slot() {
    let mut online = admitted();
    assert!(Button::Invite.shown(online.world(), false, false));
    assert!(!Button::Follow.shown(online.world(), false, false));
    assert!(!Button::Disband.enabled(online.world(), None, false));
    for (target, wanted) in [
        (None, false),
        (Some(1), false),
        (Some(3), false),
        (Some(2), true),
    ] {
        online.select_target(target);
        assert_eq!(Button::Invite.enabled(online.world(), None, false), wanted);
    }
    for (leader, groupsize, wanted) in [
        ("Friend", 1, false),
        ("Example", 5, false),
        ("Example", 4, true),
    ] {
        testing::news(
            &mut online,
            [WorldEvent::Group(GroupUpdate::Members {
                leader: leader.into(),
                members: (0..groupsize)
                    .map(|index| format!("Member{index}"))
                    .collect(),
            })],
        );
        assert_eq!(Button::Invite.enabled(online.world(), None, false), wanted);
        assert!(Button::Disband.enabled(online.world(), None, false));
        assert!(!Button::Follow.enabled(online.world(), None, false));
    }
}

fn group_control(app: &mut App, id: &str) -> Entity {
    use crate::{
        skinned::{Site, bound},
        windows::WindowId,
    };
    use eq_client_assets::{sidl, ui::Area};
    let area = Area {
        x: 0.0,
        y: 0.0,
        width: 52.0,
        height: 22.0,
    };
    let button = sidl::Button {
        id: Some(id.into()),
        area,
        placed: true,
        anchors: None,
        look: sidl::ButtonLook::default(),
        checkbox: false,
        text: None,
        text_color: None,
        font: None,
        decal: None,
        decal_area: None,
        decal_grid: None,
        tooltip: None,
    };
    let owner = WindowId::Group;
    let binding = bound(id, owner).unwrap();
    let entity = app
        .world_mut()
        .spawn((
            Interaction::None,
            Visibility::Inherited,
            binding.twin.unwrap(),
        ))
        .id();
    binding.attach(
        &mut app.world_mut().commands().entity(entity),
        &Site {
            button: &button,
            area,
            owner,
        },
    );
    app.world_mut().flush();
    entity
}

#[test]
fn ungrouped_window_keeps_both_controls_and_applies_the_actions_gate_on_release() {
    use crate::windows::{Shown, WindowId};
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let mut app = App::new();
    crate::clicks::testing::install(&mut app);
    app.insert_resource(admitted())
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<ChatState>()
        .init_resource::<Shown>()
        .add_systems(Update, (show, super::super::slash).chain());
    let invite = group_control(&mut app, "InviteButton");
    let disband = group_control(&mut app, "DisbandButton");
    assert!(app.world().resource::<Shown>().displayed(WindowId::Group));
    for (entity, action) in [(invite, Button::Invite), (disband, Button::Disband)] {
        crate::clicks::testing::click(&mut app, entity);
        assert!(rx.try_recv().is_err());
        assert_eq!(app.world().get::<Button>(entity), Some(&action));
        assert!(!action.enabled(app.world().resource::<OnlineState>().world(), None, false));
        assert_eq!(
            app.world().get::<Visibility>(entity),
            Some(&Visibility::Inherited)
        );
    }
    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(2));
    crate::clicks::testing::click(&mut app, invite);
    let ClientCommand::Group(invitation) = rx.try_recv().unwrap() else {
        panic!("expected an invitation")
    };
    assert_eq!(invitation.stamp.session_id, 7);
    assert_eq!(
        invitation.command,
        GroupCommand::Invite {
            name: "Friend".into()
        }
    );
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Group(GroupUpdate::Members {
            leader: "Friend".into(),
            members: vec!["Friend".into()],
        })],
    );
    crate::clicks::testing::click(&mut app, disband);
    let ClientCommand::Group(leave) = rx.try_recv().unwrap() else {
        panic!("expected disband")
    };
    assert_eq!(leave.stamp.session_id, 7);
    assert_eq!(leave.command, GroupCommand::Disband);
    assert!(rx.try_recv().is_err());
    // Only the invitation twin system owns this control's visibility.
    app.world_mut()
        .entity_mut(disband)
        .insert(Visibility::Hidden);
    app.update();
    assert_eq!(
        app.world().get::<Visibility>(disband),
        Some(&Visibility::Hidden)
    );
}

#[test]
fn a_waiting_invitation_selects_follow_and_binds_both_answers_to_the_inviter() {
    let mut online = admitted();
    let id = InvitationId::new(12);
    testing::news(
        &mut online,
        [WorldEvent::Group(GroupUpdate::Invited {
            inviter: "Leader".into(),
            player: "Example".into(),
            kind: InvitationKind::Initial,
            id,
        })],
    );
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    let outbox = Outbox::new(Some(tx));
    let mut chat = ChatState::default();
    let qol = eq_client_core::qol::Settings::default();
    for target in [None, Some(2), Some(3)] {
        online.select_target(target);
        assert!(!Button::Invite.shown(online.world(), false, false));
        assert!(!Button::Invite.enabled(online.world(), None, false));
        assert!(Button::Follow.shown(online.world(), false, false));
        assert!(Button::Follow.enabled(online.world(), None, false));
        assert!(Button::Disband.enabled(online.world(), None, false));
    }
    assert_eq!(
        crate::hud::hotbar::command(eq_client_core::hotbar::Binding::Follow),
        Some("/follow")
    );
    for button in [Button::Invite, Button::Follow, Button::Disband] {
        activate(button, &mut online, &outbox, &mut chat, &qol, (None, None));
    }
    let ClientCommand::Group(follow) = rx.try_recv().unwrap() else {
        panic!("expected a group acceptance");
    };
    let ClientCommand::Group(decline) = rx.try_recv().unwrap() else {
        panic!("expected a group decline");
    };
    assert_eq!(follow.stamp.session_id, 7);
    assert_eq!(
        follow.command,
        GroupCommand::Follow {
            inviter: "Leader".into(),
            invitation_id: id
        }
    );
    assert_eq!(decline.stamp.session_id, 7);
    assert_eq!(
        decline.command,
        GroupCommand::Decline {
            inviter: "Leader".into(),
            invitation_id: id
        }
    );
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
}

#[test]
fn the_actions_window_changes_the_existing_pace_while_seated_without_a_send() {
    let mut online = admitted();
    testing::news(
        &mut online,
        [WorldEvent::Posture {
            spawn_id: 1,
            posture: PostureState::Sitting,
        }],
    );
    let mut controls = Controls::default();
    controls.granted.walk_speed = Some(10.0);
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let outbox = Outbox::new(Some(tx));
    let mut chat = ChatState::default();
    let qol = eq_client_core::qol::Settings::default();
    for walking in [true, false] {
        let pace = Button::Pace { walking };
        assert!(pace.shown(online.world(), controls.choices.walking, false));
        assert!(pace.enabled(online.world(), Some(&controls), false));
        activate(
            pace,
            &mut online,
            &outbox,
            &mut chat,
            &qol,
            (Some(&mut controls), None),
        );
        assert_eq!(controls.choices.walking, walking);
        assert!(!pace.shown(online.world(), controls.choices.walking, false));
        assert_eq!(online.world().posture(1), Some(PostureState::Sitting));
    }
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
}

#[test]
fn an_actions_invite_click_uses_the_ordinary_command_and_ineligible_clicks_send_nothing() {
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let mut app = App::new();
    crate::clicks::testing::install(&mut app);
    app.insert_resource(admitted())
        .insert_resource(Outbox::new(Some(tx)))
        .init_resource::<ChatState>()
        .add_systems(Update, (show, super::super::slash).chain());
    let invite = app
        .world_mut()
        .spawn((Interaction::None, Visibility::Hidden, Button::Invite))
        .id();
    crate::clicks::testing::click(&mut app, invite);
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );

    app.world_mut()
        .resource_mut::<OnlineState>()
        .select_target(Some(2));
    crate::clicks::testing::click(&mut app, invite);
    let ClientCommand::Group(invite) = rx.try_recv().unwrap() else {
        panic!("expected an invitation");
    };
    assert_eq!(invite.stamp.session_id, 7);
    assert_eq!(
        invite.command,
        GroupCommand::Invite {
            name: "Friend".into()
        }
    );
    assert_eq!(
        rx.try_recv().err(),
        Some(std::sync::mpsc::TryRecvError::Empty)
    );
}
