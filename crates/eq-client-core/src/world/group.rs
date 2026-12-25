//! The player's group, as the server describes it, and the invitation
//! waiting for the player's answer. The server sends no line with its group
//! news, nor with the requests the session sends for the player, so the
//! official client words each itself (inferred from its strings); the world
//! says which happened. [`Groups`] owns what the world keeps of groups and
//! follows their news itself.
use super::{ClientWorld, Party};
use crate::{PlayerState, group::GroupUpdate};

/// The player's group, as the server described it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    /// Its leader, once the server has named them.
    pub leader: Option<String>,
    /// The other members: as the server last listed them, and then in the
    /// order they joined.
    pub members: Vec<String>,
}

/// What news of groups tells the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupNotice {
    /// The player invited someone to their group.
    Inviting(String),
    /// Someone invited the player to their group.
    Invited(String),
    /// The player agreed to join the inviter's group.
    Following(String),
    /// The player declined the inviter's invitation.
    Declining(String),
    /// The one the player invited declined.
    Declined(String),
    /// The first to join formed a group with the player, who leads it.
    Formed,
    /// The player, or someone else, joined the player's group.
    Joined(Party),
    /// The player, or someone else, left the player's group or was removed.
    Left(Party),
    /// The player's group has a new leader.
    Leader(Party),
    /// The player's group was disbanded.
    Disbanded,
}

/// What the world keeps of groups: the player's group, the invitation that
/// waits for their answer, and a join on the way.
#[derive(Default)]
pub(super) struct Groups {
    /// The player's group, while they are in one.
    group: Option<Group>,
    /// Effective Health of Target's Target rank for this roster only.
    targets_target_rank: Option<u32>,
    /// Who invited the player to their group, with the invitation's local
    /// identity, until the player answers or is in one.
    invitation: Option<(String, crate::group::InvitationId)>,
    /// The player agreed to join a group, and its list has not come yet.
    joining: bool,
}

/// Whether a name is the player's.
pub(super) fn named(player: Option<&PlayerState>, name: &str) -> bool {
    player.is_some_and(|player| player.name.eq_ignore_ascii_case(name))
}

/// Who a name in group or raid news is: the player, or another by name.
pub(super) fn party(player: Option<&PlayerState>, name: &str) -> Party {
    if named(player, name) {
        Party::Player
    } else {
        Party::Named(name.to_owned())
    }
}

impl ClientWorld {
    /// Whether the corresponding leadership ability can open the target's
    /// target window. Neither receiving a target nor hiding the window needs
    /// this grant.
    #[must_use]
    pub fn can_show_target_of_target(&self, ability: u8) -> bool {
        if !self.in_world()
            || !crate::generations::dialect(self.generation).target_of_target_health
            || !self
                .player()
                .and_then(|player| player.titanium_profile_expansions)
                .is_some_and(|mask| mask.includes(7))
        {
            return false;
        }
        let positive = |rank: Option<u32>| rank.is_some_and(|value| value.cast_signed() > 0);
        match ability {
            // The group list excludes the player and already deduplicates names.
            14 => {
                positive(self.groups.targets_target_rank)
                    && self.group().is_some_and(|group| {
                        group
                            .members
                            .iter()
                            .filter(|name| !name.is_empty() && !self.is_named(name))
                            .nth(1)
                            .is_some()
                    })
            }
            // A raid lists the player as one of its members.
            29 => {
                positive(self.raids.targets_target_rank)
                    && self.raid().is_some_and(|raid| {
                        // This is queried each frame while the row is selected.
                        // Count distinct names only up to the threshold.
                        raid.members.len() >= 18
                            && raid
                                .members
                                .iter()
                                .any(|member| self.is_named(&member.name))
                            && raid
                                .members
                                .iter()
                                .enumerate()
                                .filter(|(i, member)| {
                                    !member.name.is_empty()
                                        && !raid.members[..*i].iter().any(|other| {
                                            other.name.eq_ignore_ascii_case(&member.name)
                                        })
                                })
                                .nth(17)
                                .is_some()
                    })
            }
            _ => false,
        }
    }

    /// The player's group, while they are in one.
    #[must_use]
    pub const fn group(&self) -> Option<&Group> {
        self.groups.group.as_ref()
    }

    /// Who invited the player to their group, while the invitation waits
    /// for an answer.
    #[must_use]
    pub fn group_invitation(&self) -> Option<&str> {
        self.groups
            .invitation
            .as_ref()
            .map(|(name, _)| name.as_str())
    }

    /// Session-local generation of the displayed invitation. This is not
    /// a server identifier; together with admission and inviter it binds consent.
    #[must_use]
    pub fn group_invitation_id(&self) -> Option<crate::group::InvitationId> {
        self.groups.invitation.as_ref().map(|(_, id)| *id)
    }

    /// Whether the player leads their group.
    #[must_use]
    pub fn leads_group(&self) -> bool {
        self.group()
            .and_then(|group| group.leader.as_deref())
            .is_some_and(|leader| self.is_named(leader))
    }

    /// A group member in the zone, by name; None for one elsewhere.
    #[must_use]
    pub fn group_member(&self, name: &str) -> Option<&super::Spawn> {
        self.zone.spawns.values().find(|spawn| {
            spawn.state.kind == crate::SpawnKind::Player
                && spawn.state.name.eq_ignore_ascii_case(name)
        })
    }

    /// The other member in a place of the player's group, counted from 0.
    #[must_use]
    pub fn group_place(&self, place: usize) -> Option<&str> {
        self.group()?.members.get(place).map(String::as_str)
    }

    /// The health in percent of the member in a place of the player's
    /// group, while they are in view and it has been reported.
    #[must_use]
    pub fn group_health(&self, place: usize) -> Option<u8> {
        let member = self.group_member(self.group_place(place)?)?;
        self.health(member.state.spawn_id)
    }

    /// The pet of the member in a place of the player's group, while both
    /// are in view.
    #[must_use]
    pub fn group_pet(&self, place: usize) -> Option<&super::Spawn> {
        let member = self.group_member(self.group_place(place)?)?;
        self.pet_of(member.state.spawn_id)
    }

    /// Whether a name is the player's.
    pub(super) fn is_named(&self, name: &str) -> bool {
        named(self.player.as_ref(), name)
    }
}

/// The group a list from the server describes: its members but the player,
/// each once, or none where it names no one.
fn listed(leader: &str, members: &[String], player: Option<&PlayerState>) -> Option<Group> {
    let mut listed = Vec::<String>::new();
    for member in members {
        if !member.is_empty()
            && !named(player, member)
            && !listed.iter().any(|name| name.eq_ignore_ascii_case(member))
        {
            listed.push(member.clone());
        }
    }
    (!leader.is_empty() || !listed.is_empty()).then(|| Group {
        leader: (!leader.is_empty()).then(|| leader.to_owned()),
        members: listed,
    })
}

impl Groups {
    fn withdraw_replaced_rank(&mut self, update: &GroupUpdate) {
        // The replacement rank follows these roster updates separately.
        // An input frame between the two must not use the previous bank.
        if matches!(
            update,
            GroupUpdate::Formed { .. }
                | GroupUpdate::Members { .. }
                | GroupUpdate::Left { .. }
                | GroupUpdate::Leader { .. }
                | GroupUpdate::Disbanded
        ) {
            self.targets_target_rank = None;
        }
    }

    /// Follows news of groups, and says what it tells the player.
    pub(super) fn apply(
        &mut self,
        update: &GroupUpdate,
        player: Option<&PlayerState>,
    ) -> Option<GroupNotice> {
        self.withdraw_replaced_rank(update);
        let notice = match update {
            GroupUpdate::TargetsTargetRank { rank } => {
                self.targets_target_rank = self.group.as_ref().and(*rank);
                return None;
            }
            GroupUpdate::Inviting { player } => Some(GroupNotice::Inviting(player.clone())),
            GroupUpdate::Following { inviter } => {
                self.invitation = None;
                self.joining = true;
                Some(GroupNotice::Following(inviter.clone()))
            }
            GroupUpdate::Declining { inviter } => {
                self.invitation = None;
                Some(GroupNotice::Declining(inviter.clone()))
            }
            GroupUpdate::Invited {
                inviter,
                player: invited,
                id: Some(id),
                ..
            } => {
                // The session holds others back for 10 seconds after an
                // accepted one, or until it comes to something. The Titanium
                // program seems to have no limit there (labelled departure
                // `group-join-limit`).
                if !named(player, invited) || self.group.is_some() || self.invitation.is_some() {
                    None
                } else {
                    self.invitation = Some((inviter.clone(), *id));
                    Some(GroupNotice::Invited(inviter.clone()))
                }
            }
            // An invitation needs an identity; an accepted member's preceding
            // join already supplies its update.
            GroupUpdate::Invited { id: None, .. } | GroupUpdate::Accepted { .. } => None,
            GroupUpdate::Declined { member, .. } => Some(GroupNotice::Declined(member.clone())),
            GroupUpdate::Formed { leader } => {
                self.group.get_or_insert_with(Group::default).leader =
                    (!leader.is_empty()).then(|| leader.clone());
                Some(GroupNotice::Formed)
            }
            GroupUpdate::Joined { member } => {
                let party = party(player, member);
                let members = &mut self.group.get_or_insert_with(Group::default).members;
                if party != Party::Player
                    && !members.iter().any(|name| name.eq_ignore_ascii_case(member))
                {
                    members.push(member.clone());
                }
                Some(GroupNotice::Joined(party))
            }
            GroupUpdate::Left { member } => {
                let party = party(player, member);
                if party == Party::Player {
                    self.group = None;
                    self.invitation = None;
                } else if let Some(group) = self.group.as_mut() {
                    group
                        .members
                        .retain(|name| !name.eq_ignore_ascii_case(member));
                    if group
                        .leader
                        .as_ref()
                        .is_some_and(|name| name.eq_ignore_ascii_case(member))
                    {
                        group.leader = None;
                    }
                }
                Some(GroupNotice::Left(party))
            }
            // The list the server sends a player who joined, and again after
            // each zone's admission; only joining says so. A list naming no
            // leader leaves the leader unknown.
            GroupUpdate::Members { leader, members } => {
                self.group = listed(leader, members, player);
                self.invitation = None;
                (std::mem::take(&mut self.joining) && self.group.is_some())
                    .then_some(GroupNotice::Joined(Party::Player))
            }
            // Only a change of leader says so. A leader named for a group
            // whose leader was unknown is learned quietly: TAKP names it
            // after each zone's admission, the profile having listed the
            // group without it, and nothing prints when the group comes
            // again on zoning elsewhere (inferred: what the official client
            // shows then is unrecorded).
            GroupUpdate::Leader { name } => {
                let before = self
                    .group
                    .as_mut()
                    .and_then(|group| group.leader.replace(name.clone()));
                before
                    .is_some_and(|before| !before.eq_ignore_ascii_case(name))
                    .then(|| GroupNotice::Leader(party(player, name)))
            }
            // The server ends a group the player is not in as they leave a
            // raid: that says nothing.
            GroupUpdate::Disbanded => {
                self.invitation = None;
                self.group.take().map(|_| GroupNotice::Disbanded)
            }
        };
        // Being in a group answers any invitation, and leaving one ends any
        // joining.
        if self.group.is_some() {
            self.invitation = None;
            self.joining = false;
        } else if matches!(update, GroupUpdate::Left { .. } | GroupUpdate::Disbanded) {
            self.joining = false;
        }
        notice
    }

    /// Forgets the group, its invitation and a join on the way.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }

    /// Puts the player in a group, as a list from the server would.
    #[cfg(test)]
    pub(super) fn list(&mut self, group: Group) {
        self.group = Some(group);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::tests::{entered, game};
    use crate::{
        GameDialect, WorldEvent,
        raid::{RaidMember, RaidUpdate},
        rules::Expansions,
    };

    fn enter(world: &mut ClientWorld, session: u64, mask: Option<u32>) {
        let mut admission = entered(session);
        let WorldEvent::Entered { player, .. } = &mut admission else {
            unreachable!()
        };
        player.titanium_profile_expansions = mask.map(Expansions);
        game(world, admission);
        world.connection(true, false);
    }

    fn group(world: &mut ClientWorld, update: GroupUpdate) {
        game(world, WorldEvent::Group(update));
    }

    fn raid(world: &mut ClientWorld, update: RaidUpdate) {
        game(world, WorldEvent::Raid(update));
    }

    fn roster() -> GroupUpdate {
        GroupUpdate::Members {
            leader: "Leader".into(),
            members: vec!["Leader".into(), "Friend".into()],
        }
    }

    #[test]
    fn target_of_target_health_requires_the_effective_group_rank_and_profile() {
        let mut world = ClientWorld::default();
        let grant = GroupUpdate::TargetsTargetRank { rank: Some(1) };
        for (session, mask) in [(1, None), (2, Some(0x20))] {
            enter(&mut world, session, mask);
            group(&mut world, roster());
            group(&mut world, grant.clone());
            assert!(!world.can_show_target_of_target(14));
        }
        enter(&mut world, 3, Some(0x40));
        group(&mut world, grant.clone());
        group(
            &mut world,
            GroupUpdate::Joined {
                member: "Leader".into(),
            },
        );
        group(
            &mut world,
            GroupUpdate::Joined {
                member: "Friend".into(),
            },
        );
        assert!(!world.can_show_target_of_target(14));
        group(
            &mut world,
            GroupUpdate::Members {
                leader: "Leader".into(),
                members: vec!["Leader".into(), "LEADER".into(), "Example".into()],
            },
        );
        group(&mut world, grant.clone());
        assert!(!world.can_show_target_of_target(14));
        group(
            &mut world,
            GroupUpdate::Joined {
                member: "Friend".into(),
            },
        );
        assert!(world.can_show_target_of_target(14));
        assert!(!world.can_show_target_of_target(29));
        assert!(!world.can_show_target_of_target(13));
        for rank in [Some(0), Some(u32::MAX), None] {
            group(&mut world, GroupUpdate::TargetsTargetRank { rank });
            assert!(!world.can_show_target_of_target(14));
            group(&mut world, grant.clone());
            assert!(world.can_show_target_of_target(14));
        }
        for dialect in [GameDialect::EqMac, GameDialect::Rof2] {
            world.carry_as(dialect);
            assert!(!world.can_show_target_of_target(14));
        }
    }

    #[test]
    fn target_of_target_health_drops_the_group_rank_before_replacement() {
        let mut world = ClientWorld::default();
        enter(&mut world, 1, Some(0x40));
        for change in [
            roster(),
            GroupUpdate::Leader {
                name: "Friend".into(),
            },
            GroupUpdate::Formed {
                leader: "Leader".into(),
            },
            GroupUpdate::Left {
                member: "Friend".into(),
            },
            GroupUpdate::Left {
                member: "Example".into(),
            },
            GroupUpdate::Disbanded,
        ] {
            group(&mut world, roster());
            group(&mut world, GroupUpdate::TargetsTargetRank { rank: Some(1) });
            assert!(world.can_show_target_of_target(14));
            group(&mut world, change);
            for member in ["Friend", "Leader"] {
                group(
                    &mut world,
                    GroupUpdate::Joined {
                        member: member.into(),
                    },
                );
            }
            assert!(!world.can_show_target_of_target(14));
        }
    }

    fn list(world: &mut ClientWorld, name: &str) {
        raid(
            world,
            RaidUpdate::Listed(RaidMember {
                name: name.into(),
                group: None,
                class: 1,
                level: 10,
                group_leader: false,
            }),
        );
    }

    #[test]
    fn target_of_target_health_requires_eighteen_including_self_and_current_raid_rank() {
        let mut world = ClientWorld::default();
        enter(&mut world, 1, Some(0x40));
        let grant = RaidUpdate::TargetsTargetRank { rank: Some(1) };
        raid(&mut world, grant.clone());
        for index in 1..=17 {
            list(&mut world, &format!("Member{index}"));
        }
        list(&mut world, "Example");
        assert!(!world.can_show_target_of_target(29));
        raid(&mut world, grant.clone());
        assert!(world.can_show_target_of_target(29));
        assert!(!world.can_show_target_of_target(14));
        raid(
            &mut world,
            RaidUpdate::Removed {
                member: "Member17".into(),
            },
        );
        list(&mut world, "MEMBER1");
        list(&mut world, "");
        assert!(!world.can_show_target_of_target(29));
        list(&mut world, "Member17");
        assert!(world.can_show_target_of_target(29));
        for replacement in [
            RaidUpdate::Leadership { ranks: None },
            RaidUpdate::Leader {
                name: "Member1".into(),
            },
            RaidUpdate::DelegationExpansion {
                enabled: Some(true),
            },
            RaidUpdate::TargetsTargetRank { rank: None },
            RaidUpdate::TargetsTargetRank { rank: Some(0) },
            RaidUpdate::TargetsTargetRank {
                rank: Some(u32::MAX),
            },
        ] {
            raid(&mut world, replacement);
            assert!(!world.can_show_target_of_target(29));
            raid(&mut world, grant.clone());
            assert!(world.can_show_target_of_target(29));
        }
        for reset in [
            RaidUpdate::Removed {
                member: "Example".into(),
            },
            RaidUpdate::Created {
                leader: "Leader".into(),
            },
            RaidUpdate::Disbanded,
        ] {
            raid(&mut world, reset);
            for index in 1..=18 {
                list(&mut world, &format!("Member{index}"));
            }
            list(&mut world, "Example");
            assert!(!world.can_show_target_of_target(29));
            raid(&mut world, grant.clone());
            assert!(world.can_show_target_of_target(29));
        }
        enter(&mut world, 2, Some(0x40));
        for index in 1..=18 {
            list(&mut world, &format!("Member{index}"));
        }
        raid(&mut world, grant);
        assert!(!world.can_show_target_of_target(29));
    }
}
