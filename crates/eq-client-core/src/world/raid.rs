//! The player's raid, as the server describes it, and the invitation
//! waiting for the player's answer. The server sends no line with its raid
//! news, nor with the requests the session sends for the player, so the
//! official client words each itself (inferred from its strings); the world
//! says which happened.
//!
//! The server lists every member as the player joins, enters a zone or
//! moves, which the session tells apart from a member who joins
//! (`RaidUpdate::Listed`): only a member who joins says so. A member moved
//! between raid groups says nothing (inferred), nor does the leader named
//! again. Locking and unlocking say so as the leader
//! does it, not as the server tells a member who joins or enters a zone
//! while the raid is locked (inferred: the line names the leader): the
//! server's word names the leader as they lock it and the member as they
//! enter, and the leader's own answer follows their request. [`Raids`] owns
//! what the world keeps of raids and follows their news itself.
use super::{
    Changes, ClientWorld, Ignored, Notice, Party,
    group::{named, party},
};
use crate::PlayerState;
use crate::raid::delegation::{self, Ranks, Role, Roles};
use crate::{
    raid::{LootType, RaidMember, RaidRefusal, RaidUpdate},
    stamp::Admitted,
};

/// The player's raid, as the server described it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Raid {
    /// Its leader, once the server has named them.
    pub leader: Option<String>,
    /// Its members, the player among them, in the order the server added
    /// them.
    pub members: Vec<RaidMember>,
    /// Whether it is locked, so that its leader may move members between
    /// raid groups.
    pub locked: bool,
    /// The last loot mode explicitly received; unknown modes remain representable.
    pub loot_type: Option<u32>,
    /// A locally queued selection, separate from received server state.
    pub requested_loot_type: Option<LootType>,
    /// Early looters explicitly reported by the server.
    pub looters: Vec<String>,
    /// The last received raid message, if the server sent one.
    pub motd: Option<String>,
    /// Received member notes, keyed by the current roster's canonical names.
    pub notes: Vec<(String, String)>,
    /// Effective raid ranks from the current leader's bank, when received.
    pub leadership: Option<Ranks>,
    /// Effective Find PC rank in the received raid leadership bank.
    pub find_pc_rank: Option<u32>,
    /// Server assignments only. A submitted command does not predict a role.
    pub roles: Roles,
}

/// A member's rank in the raid, as the official client's notes on raids
/// (`raidsdoc.txt`) list the ranks: the raid's leader, a raid group's
/// leader, or a member without a rank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaidRank {
    /// Leads the raid, whether or not they lead a raid group too.
    Leader,
    /// Leads a raid group.
    GroupLeader,
    /// Neither.
    Member,
}

impl Raid {
    /// A current member's received note, matched without case.
    #[must_use]
    pub fn note(&self, name: &str) -> Option<&str> {
        self.notes
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, text)| text.as_str())
    }

    /// Follows detail updates without treating a queued request as a server result.
    fn details(&mut self, update: &RaidUpdate) {
        match update {
            RaidUpdate::FindPcRank { rank } => self.find_pc_rank = *rank,
            RaidUpdate::Leadership { ranks } => {
                self.find_pc_rank = None;
                self.leadership = *ranks;
                if ranks.is_none() {
                    self.roles.clear();
                }
            }
            RaidUpdate::Delegation(update) => self.roles.receive(update),
            RaidUpdate::LootType { value } => {
                self.loot_type = Some(*value);
                self.requested_loot_type = None;
                if matches!(*value, 1 | 2) {
                    self.looters.clear();
                }
            }
            RaidUpdate::LootTypeRequested { choice } => self.requested_loot_type = Some(*choice),
            RaidUpdate::Looter { name, allowed } => {
                self.looters
                    .retain(|known| !known.eq_ignore_ascii_case(name));
                if *allowed && self.looters.len() < crate::raid::MAX_LOOTERS {
                    self.looters.push(name.clone());
                }
            }
            RaidUpdate::Motd { text } => self.motd = Some(text.clone()),
            RaidUpdate::Note { name, text } => {
                if let Some(member) = self
                    .members
                    .iter()
                    .find(|member| member.name.eq_ignore_ascii_case(name))
                {
                    let name = member.name.clone();
                    self.notes
                        .retain(|(known, _)| !known.eq_ignore_ascii_case(&name));
                    self.notes.push((name, text.clone()));
                }
            }
            // Queuing a looter request supplies no received list entry.
            _ => {}
        }
    }
    /// The members in a raid group, by group from the first, each group's
    /// in the order the server added them. In what order the official
    /// client lists them is not checked yet.
    #[must_use]
    pub fn grouped(&self) -> Vec<&RaidMember> {
        let mut grouped: Vec<&RaidMember> = self
            .members
            .iter()
            .filter(|member| member.group.is_some())
            .collect();
        grouped.sort_by_key(|member| member.group);
        grouped
    }

    /// The members in no raid group, in the order the server added them.
    pub fn ungrouped(&self) -> impl Iterator<Item = &RaidMember> {
        self.members.iter().filter(|member| member.group.is_none())
    }

    /// The members' average level, rounded down (inferred); None for a raid
    /// the server has listed no one in yet.
    #[must_use]
    pub fn level_average(&self) -> Option<u32> {
        let count = u32::try_from(self.members.len())
            .ok()
            .filter(|count| *count > 0)?;
        let levels: u32 = self
            .members
            .iter()
            .map(|member| u32::from(member.level))
            .sum();
        Some(levels / count)
    }

    /// A member's rank: the raid's leader ranks above a raid group's.
    #[must_use]
    pub fn rank(&self, member: &RaidMember) -> RaidRank {
        if self.leader.as_deref() == Some(member.name.as_str()) {
            RaidRank::Leader
        } else if member.group_leader {
            RaidRank::GroupLeader
        } else {
            RaidRank::Member
        }
    }
}

/// What news of raids tells the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RaidNotice {
    /// The player invited someone to their raid.
    Inviting(String),
    /// Someone invited the player to their raid.
    Invited(String),
    /// The player agreed to join the inviter's raid.
    Accepting(String),
    /// The player declined the inviter's invitation.
    Declining(String),
    /// The first to join formed a raid with the player, who leads it.
    Formed,
    /// The player, or someone else, joined the player's raid.
    Joined(Party),
    /// The player, or someone else, left the player's raid or was removed.
    Left(Party),
    /// The player's raid has a new leader.
    Leader(Party),
    /// The player is out of their raid as it ended.
    Disbanded,
    /// The raid's leader locked the raid (true) or unlocked it.
    Locked(bool),
}

/// What the world remembers of raid news on the way: an invitation the
/// player sent or accepted, and a lock they asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct RaidFlow {
    /// The player invited someone, and no raid has formed since.
    inviting: bool,
    /// The player accepted an invitation, and no raid has come since.
    joining: bool,
    /// The player asked to lock the raid (true) or unlock it, and the server
    /// has not answered yet.
    locking: Option<bool>,
}

/// What the world keeps of raids: the player's raid, the invitation that
/// waits for their answer, and the news on the way.
#[derive(Default)]
pub(super) struct Raids {
    /// The player's raid, while they are in one. The server lists it again
    /// after each admission.
    raid: Option<Raid>,
    /// Effective Health of Target's Target rank for this roster only.
    pub(super) targets_target_rank: Option<u32>,
    // Admission fact. It can arrive before a roster and survive disbanding.
    delegation_expansion: Option<bool>,
    /// Who invited the player to their raid, until the player answers or is
    /// in one; the session forgets it with the admission.
    invitation: Option<String>,
    /// Raid news on the way: an invitation sent or accepted, and the list
    /// the server is sending.
    flow: RaidFlow,
    /// Local roster incarnation; a received replacement invalidates editors.
    revision: u64,
}

impl ClientWorld {
    /// Whether the current roster and received grants permit delegating this role.
    /// The session independently validates the selection and command stamp.
    #[must_use]
    pub fn can_delegate_raid_role(&self, role: Role) -> bool {
        let (Some(raid), Some(player)) = (self.raid(), self.player()) else {
            return false;
        };
        delegation::eligibility(
            role,
            &player.name,
            raid.leader.as_deref(),
            raid.members.iter().map(|member| member.name.as_str()),
            self.raids.delegation_expansion,
            raid.leadership,
        )
        .is_ok()
    }

    /// Effective raid Find PC is a member ability. The session checks the
    /// selected player, admission and current entity again before sending.
    #[must_use]
    pub fn can_find_raid_member(&self) -> bool {
        self.raid().is_some_and(|raid| {
            crate::raid::find_pc::eligibility(
                raid.members.iter().map(|member| member.name.as_str()),
                self.raids.delegation_expansion,
                raid.find_pc_rank,
            )
            .is_ok()
        })
    }

    /// Local incarnation of the received raid roster, scoped to this admission.
    #[must_use]
    pub const fn raid_revision(&self) -> u64 {
        self.raids.revision
    }

    /// The player's raid, while they are in one.
    #[must_use]
    pub const fn raid(&self) -> Option<&Raid> {
        self.raids.raid.as_ref()
    }

    /// Who invited the player to their raid, while the invitation waits for
    /// an answer.
    #[must_use]
    pub fn raid_invitation(&self) -> Option<&str> {
        self.raids.invitation.as_deref()
    }

    /// Whether the player leads their raid.
    #[must_use]
    pub fn leads_raid(&self) -> bool {
        self.raids
            .raid
            .as_ref()
            .and_then(|raid| raid.leader.as_deref())
            .is_some_and(|leader| self.is_named(leader))
    }

    /// A raid request the session would not send, told where it answers
    /// the current admission; one for an earlier admission is ignored.
    pub(super) fn raid_refused(&self, refused: &Admitted<RaidRefusal>, news: &mut Changes) {
        if self.session_id == Some(refused.session_id) {
            let RaidRefusal {
                reason,
                string_id,
                arguments,
            } = &refused.event;
            news.notices.push(Notice::RaidRefused {
                reason: reason.clone(),
                string_id: *string_id,
                arguments: arguments.clone(),
            });
        } else {
            news.ignore(
                self.out_of_admission(refused.session_id)
                    .unwrap_or(Ignored::Unexpected),
            );
        }
    }
}

impl Raids {
    fn withdraw_replaced_rank(&mut self, update: &RaidUpdate) {
        // Bank and leader replacements precede their supplemental rank.
        if matches!(
            update,
            RaidUpdate::DelegationExpansion { .. }
                | RaidUpdate::Created { .. }
                | RaidUpdate::Leader { .. }
                | RaidUpdate::Leadership { .. }
                | RaidUpdate::Disbanded
        ) {
            self.targets_target_rank = None;
        }
    }

    /// Follows news of raids, and says what it tells the player.
    pub(super) fn apply(
        &mut self,
        update: &RaidUpdate,
        player: Option<&PlayerState>,
    ) -> Option<RaidNotice> {
        self.withdraw_replaced_rank(update);
        let notice = match update {
            RaidUpdate::TargetsTargetRank { rank } => {
                self.targets_target_rank = self.raid.as_ref().and(*rank);
                return None;
            }
            RaidUpdate::Inviting { player } => {
                self.flow.inviting = true;
                Some(RaidNotice::Inviting(player.clone()))
            }
            RaidUpdate::Accepting { inviter } => {
                self.invitation = None;
                self.flow.joining = true;
                Some(RaidNotice::Accepting(inviter.clone()))
            }
            RaidUpdate::Declining { inviter } => {
                self.invitation = None;
                Some(RaidNotice::Declining(inviter.clone()))
            }
            // The server's answer says what came of it.
            RaidUpdate::Leaving => None,
            RaidUpdate::Invited { inviter } => {
                self.invitation = Some(inviter.clone());
                Some(RaidNotice::Invited(inviter.clone()))
            }
            RaidUpdate::DelegationExpansion { enabled } => {
                self.delegation_expansion = *enabled;
                if let Some(raid) = &mut self.raid {
                    raid.leadership = None;
                    raid.find_pc_rank = None;
                    raid.roles.clear();
                }
                None
            }
            RaidUpdate::FindPcRank { .. }
            | RaidUpdate::Leadership { .. }
            | RaidUpdate::Delegation(_)
            | RaidUpdate::LootType { .. }
            | RaidUpdate::LootTypeRequested { .. }
            | RaidUpdate::Looter { .. }
            | RaidUpdate::LooterRequested { .. }
            | RaidUpdate::Motd { .. }
            | RaidUpdate::Note { .. } => {
                if let Some(raid) = self.raid.as_mut() {
                    raid.details(update);
                }
                None
            }
            RaidUpdate::Created { leader } => self.created(leader, player),
            RaidUpdate::Added(member) => self.added(member, false, player),
            RaidUpdate::Listed(member) => self.added(member, true, player),
            RaidUpdate::Removed { member } => Some(self.removed(member, player)),
            // The end of a raid the player already left says nothing more.
            RaidUpdate::Disbanded => {
                self.invitation = None;
                self.flow = RaidFlow::default();
                self.raid.take().map(|_| RaidNotice::Disbanded)
            }
            RaidUpdate::Leader { name } => {
                let before = self.raid.as_mut().and_then(|raid| {
                    raid.leadership = None;
                    raid.find_pc_rank = None;
                    raid.leader.replace(name.clone())
                });
                // The leader named again, as every list names them, says
                // nothing.
                (before.as_ref() != Some(name)).then(|| RaidNotice::Leader(party(player, name)))
            }
            // A member moved takes their new place; one the roster does not
            // hold joins it without a word, as the session's own roster
            // does (no EQEmu order sends one).
            RaidUpdate::Moved(member) => {
                let members = &mut self.raid.get_or_insert_with(Raid::default).members;
                match members.iter_mut().find(|known| known.name == member.name) {
                    Some(known) => known.clone_from(member),
                    None => members.push(member.clone()),
                }
                None
            }
            RaidUpdate::Locking { locked } => {
                self.flow.locking = Some(*locked);
                None
            }
            RaidUpdate::Locked { locked, by } => {
                let asked = self.flow.locking.take() == Some(*locked);
                let named_player = named(player, by);
                self.raid.as_mut().and_then(|raid| {
                    let changed = raid.locked != *locked;
                    raid.locked = *locked;
                    // The leader's word to every member, or the answer to the
                    // player's own request; not the word on entering a zone.
                    let told = asked || (!named_player && raid.leader.as_ref() == Some(by));
                    (changed && told).then_some(RaidNotice::Locked(*locked))
                })
            }
        };
        // Being in a raid answers any invitation.
        if self.raid.is_some() {
            self.invitation = None;
        }
        notice
    }

    /// A member left the player's raid, or the player did, which ends it.
    fn removed(&mut self, member: &str, player: Option<&PlayerState>) -> RaidNotice {
        let party = party(player, member);
        if party == Party::Player {
            self.targets_target_rank = None;
            self.raid = None;
            self.invitation = None;
            self.flow = RaidFlow::default();
        } else if let Some(raid) = self.raid.as_mut() {
            raid.members.retain(|known| known.name != member);
            raid.roles.remove_member(member);
            raid.looters
                .retain(|known| !known.eq_ignore_ascii_case(member));
            raid.notes
                .retain(|(known, _)| !known.eq_ignore_ascii_case(member));
        }
        RaidNotice::Left(party)
    }

    /// The player is in a raid: one they formed by inviting, one they
    /// joined, or theirs again as they enter a zone or move, whose members
    /// follow. A raid listed again as the player moves stays as locked as it
    /// was.
    fn created(&mut self, leader: &str, player: Option<&PlayerState>) -> Option<RaidNotice> {
        self.revision = self.revision.wrapping_add(1);
        let locked = self.raid.as_ref().is_some_and(|raid| raid.locked);
        self.raid = Some(Raid {
            leader: Some(leader.to_owned()),
            locked,
            ..Raid::default()
        });
        let flow = std::mem::take(&mut self.flow);
        if flow.inviting && named(player, leader) {
            return Some(RaidNotice::Formed);
        }
        flow.joining.then_some(RaidNotice::Joined(Party::Player))
    }

    /// A member in the player's raid: one who joined, or one the server
    /// lists, who says nothing.
    fn added(
        &mut self,
        member: &RaidMember,
        listing: bool,
        player: Option<&PlayerState>,
    ) -> Option<RaidNotice> {
        let party = party(player, &member.name);
        let members = &mut self.raid.get_or_insert_with(Raid::default).members;
        let known = members.iter().position(|known| known.name == member.name);
        match known {
            Some(place) => members[place] = member.clone(),
            None => members.push(member.clone()),
        }
        (known.is_none() && !listing && party != Party::Player).then_some(RaidNotice::Joined(party))
    }

    /// Forgets the raid, its invitation and the news on the way.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn created() -> Raids {
        let mut raids = Raids::default();
        raids.apply(
            &RaidUpdate::Created {
                leader: "Leader".into(),
            },
            None,
        );
        raids.apply(
            &RaidUpdate::Listed(RaidMember {
                name: "Member".into(),
                group: None,
                class: 1,
                level: 10,
                group_leader: false,
            }),
            None,
        );
        raids
    }

    #[test]
    fn raid_delegation_follows_received_assignments_and_grant_lifetimes() {
        let mut raids = Raids::default();
        let expansion = RaidUpdate::DelegationExpansion {
            enabled: Some(true),
        };
        let bank = RaidUpdate::Leadership {
            ranks: Some(Ranks {
                main_assist: 1,
                mark_npc: 1,
            }),
        };
        let assignment = RaidUpdate::Delegation(delegation::Update {
            ability: Role::MainAssist.ability(),
            slot: 1,
            action: 0,
            entity_id: 7,
            name: "Member".into(),
            unknown: [0; 3],
        });
        let assigned = |state: &Raids| {
            state
                .raid
                .as_ref()
                .is_some_and(|raid| raid.roles.for_member(Role::MainAssist, "member").is_some())
        };
        let granted = |state: &Raids| {
            state
                .raid
                .as_ref()
                .is_some_and(|raid| raid.leadership.is_some())
        };
        raids.apply(&expansion, None);
        raids.apply(&bank, None);
        raids.apply(
            &RaidUpdate::Created {
                leader: "Leader".into(),
            },
            None,
        );
        assert_eq!(raids.delegation_expansion, Some(true));
        assert!(!granted(&raids));
        raids.apply(&bank, None);
        assert!(granted(&raids));
        assert!(!assigned(&raids));
        raids.apply(&assignment, None);
        assert!(assigned(&raids));
        raids.apply(
            &RaidUpdate::Leader {
                name: "Next".into(),
            },
            None,
        );
        assert!(!granted(&raids));
        assert!(assigned(&raids));
        raids.apply(
            &RaidUpdate::Removed {
                member: "Member".into(),
            },
            None,
        );
        assert!(!assigned(&raids));
        raids.apply(&assignment, None);
        raids.apply(&RaidUpdate::Leadership { ranks: None }, None);
        assert!(!assigned(&raids));
        raids.apply(&bank, None);
        raids.apply(&assignment, None);
        raids.apply(&expansion, None);
        assert!(!granted(&raids));
        assert!(!assigned(&raids));
        raids.apply(&RaidUpdate::Disbanded, None);
        assert_eq!(raids.delegation_expansion, Some(true));
        raids.forget();
        assert_eq!(raids.delegation_expansion, None);
    }

    #[test]
    fn raid_detail_requests_do_not_invent_received_loot_or_text() {
        let mut raids = created();
        raids.apply(
            &RaidUpdate::LootTypeRequested {
                choice: LootType::Selected,
            },
            None,
        );
        raids.apply(
            &RaidUpdate::LooterRequested {
                name: "Member".into(),
                allowed: true,
            },
            None,
        );
        let raid = raids.raid.as_ref().unwrap();
        assert_eq!(raid.loot_type, None);
        assert_eq!(raid.requested_loot_type, Some(LootType::Selected));
        assert_eq!(raid.looters, Vec::<String>::new());
        assert_eq!(raid.motd, None);
        assert_eq!(raid.notes, Vec::<(String, String)>::new());
        raids.apply(&RaidUpdate::LootType { value: 4 }, None);
        let raid = raids.raid.as_ref().unwrap();
        assert_eq!(raid.loot_type, Some(4));
        assert_eq!(raid.requested_loot_type, None);
        raids.apply(
            &RaidUpdate::Created {
                leader: "Other".into(),
            },
            None,
        );
        let raid = raids.raid.as_ref().unwrap();
        assert_eq!(raid.loot_type, None);
        assert_eq!(raid.requested_loot_type, None);
    }

    #[test]
    fn received_raid_details_follow_membership_and_replacement() {
        let mut raids = created();
        for name in ["Member", "mEmBeR"] {
            raids.apply(
                &RaidUpdate::Looter {
                    name: name.into(),
                    allowed: true,
                },
                None,
            );
        }
        raids.apply(
            &RaidUpdate::Motd {
                text: "Assemble".into(),
            },
            None,
        );
        raids.apply(
            &RaidUpdate::Note {
                name: "member".into(),
                text: "Healer".into(),
            },
            None,
        );
        raids.apply(
            &RaidUpdate::Note {
                name: "Missing".into(),
                text: "Stale".into(),
            },
            None,
        );
        let raid = raids.raid.as_ref().unwrap();
        assert_eq!(raid.looters, ["mEmBeR"]);
        assert_eq!(raid.motd.as_deref(), Some("Assemble"));
        assert_eq!(raid.note("MEMBER"), Some("Healer"));
        assert_eq!(
            raid.notes,
            [(String::from("Member"), String::from("Healer"))]
        );
        raids.apply(
            &RaidUpdate::Removed {
                member: "Member".into(),
            },
            None,
        );
        let raid = raids.raid.as_ref().unwrap();
        assert_eq!(raid.looters, Vec::<String>::new());
        assert_eq!(raid.note("Member"), None);
        raids.apply(
            &RaidUpdate::Created {
                leader: "Other".into(),
            },
            None,
        );
        assert_eq!(raids.raid.as_ref().unwrap().motd, None);
        raids.forget();
        assert_eq!(raids.raid, None);
    }
}
