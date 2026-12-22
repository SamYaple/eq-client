use super::*;
use crate::online::{OnlineState, testing};
use eq_client_core::{SpawnState, WorldEvent, group::GroupUpdate};

/// A player named Friend with this spawn ID, this far north of the
/// origin.
fn friend(spawn_id: u16, y: f32) -> SpawnState {
    SpawnState {
        body_type: None,
        name: "Friend".into(),
        kind: SpawnKind::Player,
        race: 1,
        size: 6.0,
        pet_owner: None,
        position: WorldPosition {
            y,
            ..WorldPosition::default()
        },
        ..testing::pet(spawn_id, 0)
    }
}

/// The player at the origin with Friend as spawn 5, `y` away, grouped
/// or not, and targeted.
fn world(y: f32, grouped: bool) -> OnlineState {
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(1));
    testing::spawn_entry(&mut online, 5, friend(5, y));
    if grouped {
        testing::news(
            &mut online,
            [WorldEvent::Group(GroupUpdate::Members {
                leader: "Friend".into(),
                members: vec!["Friend".into()],
            })],
        );
    }
    online.select_target(Some(5));
    online
}

#[test]
fn follow_starts_only_on_a_standing_player_with_a_group_member_targeted() {
    let messages = crate::hud::messages::Messages::default();
    let grouped = world(50.0, true);
    let following = start(grouped.world(), true).expect("follows");
    assert_eq!(following.name(), "Friend");
    // Not in the group, the player cannot move, or the player targeted.
    let refused = |online: &OnlineState, can_move| {
        start(online.world(), can_move)
            .err()
            .flatten()
            .and_then(|notice| messages.notice(notice))
            .map(|said| said.words.text)
    };
    assert_eq!(
        refused(&world(50.0, false), true).as_deref(),
        Some("You can only follow a member of your group.")
    );
    assert_eq!(
        refused(&grouped, false).as_deref(),
        Some("You cannot move.")
    );
    let mut alone = world(50.0, true);
    alone.select_target(Some(1));
    assert_eq!(
        refused(&alone, true).as_deref(),
        Some("You cannot follow yourself.")
    );
    // No target says nothing.
    alone.select_target(None);
    assert_eq!(start(alone.world(), true).err(), Some(None));
}
