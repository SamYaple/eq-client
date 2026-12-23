use super::*;
use crate::online::testing;
use eq_client_core::{
    WorldEvent,
    raid::{RaidMember, RaidUpdate},
};

#[test]
fn native_raid_roles_keep_member_lock_visible_and_reserve_management_for_the_leader() {
    for locked in [false, true] {
        // These roles have identical native privileges without raid leadership.
        for role in ["member", "group leader", "assist"] {
            let member = Context {
                member: true,
                locked,
                ..Context::default()
            };
            assert_eq!(member.state(Kind::Lock, false), (false, true), "{role}");
            assert_eq!(member.state(Kind::Unlock, false), (false, false), "{role}");
            for kind in [
                Kind::Invite,
                Kind::MakeLeader,
                Kind::Group,
                Kind::Looter,
                Kind::Delegate,
            ] {
                assert!(!member.state(kind, false).0, "{role} {kind:?}");
            }
            for kind in [Kind::Options, Kind::Disband, Kind::Find] {
                assert_eq!(member.state(kind, false), (true, true), "{role} {kind:?}");
            }
            assert_eq!(
                member.state(Kind::Update(details::EditAction::Motd), true),
                (false, false)
            );
        }
        let leader = Context {
            member: true,
            leader: true,
            locked,
            other_player: true,
            ..Context::default()
        };
        assert_eq!(leader.state(Kind::Lock, false), (!locked, !locked));
        assert_eq!(leader.state(Kind::Unlock, false), (locked, locked));
        assert_eq!(leader.state(Kind::Group, false), (locked, true));
        assert_eq!(leader.state(Kind::MakeLeader, false), (!locked, true));
        assert_eq!(leader.state(Kind::Invite, false), (!locked, true));
        assert_eq!(
            leader.state(Kind::Update(details::EditAction::Motd), false),
            (false, true)
        );
        assert_eq!(
            leader.state(Kind::Update(details::EditAction::Motd), true),
            (true, true)
        );
    }
}

#[test]
fn native_raid_invitation_target_and_capacity_boundaries_do_not_grant_leadership() {
    let mut context = Context::default();
    assert_eq!(context.state(Kind::Invite, false), (false, true));
    context.other_player = true;
    assert_eq!(context.state(Kind::Invite, false), (true, true));
    assert_eq!(context.state(Kind::MakeLeader, false), (false, true));
    context.invited = true;
    assert_eq!(context.state(Kind::Invite, false), (false, false));
    assert_eq!(context.state(Kind::Disband, false), (false, false));
    assert_eq!(context.state(Kind::Answer, false), (true, true));
    context.locked = true;
    assert_eq!(context.state(Kind::Answer, false), (false, true));
    context = Context {
        member: true,
        leader: true,
        other_player: true,
        count: 71,
        ..Context::default()
    };
    assert_eq!(context.state(Kind::Invite, false), (true, true));
    context.count = 72;
    assert_eq!(context.state(Kind::Invite, false), (false, true));
    assert_eq!(context.state(Kind::MakeLeader, false), (true, true));
    context.other_player = false;
    assert_eq!(context.state(Kind::MakeLeader, false), (false, true));
    for kind in [
        Kind::Options,
        Kind::Disband,
        Kind::Group,
        Kind::Looter,
        Kind::Delegate,
        Kind::Find,
    ] {
        assert!(!Context::default().state(kind, false).0, "{kind:?}");
    }
    assert_eq!(Context::default().state(Kind::Dump, false), (true, true));
}

#[test]
fn native_raid_button_mapping_covers_all_groups_and_both_motd_spellings() {
    for group in 1..=12 {
        assert_eq!(
            Control::of(&format!("RAID_Group{group}Button"))
                .unwrap()
                .kind,
            Kind::Group
        );
    }
    for id in [
        "RAID_Group0Button",
        "RAID_Group13Button",
        "OtherWindowButton",
    ] {
        assert!(Control::of(id).is_none());
    }
    for id in ["UpdateMOTDButton", "RAID_UpdateMOTDButton"] {
        let control = Control::of(id).unwrap();
        assert_eq!(control.kind, Kind::Update(details::EditAction::Motd));
        assert!(!crate::clicks::Enabled::default().0);
    }
}

#[test]
fn native_raid_invite_paint_requires_a_current_other_player_not_self_npc_or_missing() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    for (id, kind) in [(8, SpawnKind::Player), (9, SpawnKind::Npc)] {
        testing::spawns(
            &mut online,
            vec![eq_client_core::SpawnState {
                name: format!("Other{id}"),
                kind,
                pet_owner: None,
                ..testing::pet(id, 0)
            }],
        );
    }
    for (target, expected) in [
        (None, false),
        (Some(7), false),
        (Some(8), true),
        (Some(9), false),
        (Some(99), false),
    ] {
        online.select_target(target);
        let context = Context::world(online.world());
        assert_eq!(context.other_player, expected, "{target:?}");
        assert_eq!(context.state(Kind::Invite, false).0, expected);
    }
}

#[test]
fn native_raid_context_does_not_treat_group_leadership_as_raid_leadership() {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [
            WorldEvent::Raid(RaidUpdate::Created {
                leader: "Friend".into(),
            }),
            WorldEvent::Raid(RaidUpdate::Listed(RaidMember {
                name: "Example".into(),
                group: Some(0),
                class: 1,
                level: 20,
                group_leader: true,
            })),
            WorldEvent::Raid(RaidUpdate::Locked {
                locked: true,
                by: "Friend".into(),
            }),
        ],
    );
    let context = Context::world(online.world());
    assert!(context.member && context.locked);
    assert!(!context.leader);
    assert_eq!(context.state(Kind::Group, false), (false, true));
}

#[test]
fn native_raid_assist_assignment_does_not_enable_leader_controls() {
    use eq_client_core::raid::delegation::{Role, Update as Assignment};
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::news(
        &mut online,
        [
            WorldEvent::Raid(RaidUpdate::Created {
                leader: "Friend".into(),
            }),
            WorldEvent::Raid(RaidUpdate::Delegation(Assignment {
                ability: Role::MainAssist.ability(),
                slot: 0,
                action: 0,
                entity_id: 7,
                name: "Example".into(),
                unknown: [0; 3],
            })),
            WorldEvent::Raid(RaidUpdate::Locked {
                locked: true,
                by: "Friend".into(),
            }),
        ],
    );
    assert!(
        online
            .world()
            .raid()
            .unwrap()
            .roles
            .for_member(Role::MainAssist, "Example")
            .is_some()
    );
    let context = Context::world(online.world());
    assert!(!context.leader);
    assert_eq!(context.state(Kind::Lock, false), (false, true));
    assert_eq!(context.state(Kind::Unlock, false), (false, false));
    assert_eq!(context.state(Kind::Group, false), (false, true));
}
