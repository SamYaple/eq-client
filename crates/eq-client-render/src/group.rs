//! The Group window is the player's to show and close: its key does either
//! whatever the group, and neither a group nor an invitation opens it, as
//! in the official client (eqgame.exe 0x4619cd, key command 0x98). It starts
//! open (see [`crate::windows::Shown`]).
use crate::controls_base::Button;
use bevy::prelude::*;
use eq_client_core::ClientCommand;
use eq_client_core::{group::GroupCommand, stamp::Stamp};

/// The group window's Follow button, shown while an invitation waits: it
/// joins that group, as the official client's group-window buttons accept
/// directly (program read R6), while `/follow` follows a player.
#[derive(Component)]
pub(crate) struct JoinButton;

/// Joins the group the player was invited to when Follow is pressed.
pub(super) fn join(
    online: Res<super::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    buttons: crate::clicks::Clicks<JoinButton>,
) {
    if !buttons.any() {
        return;
    }
    accept(online.world(), &outbox);
}

/// Accepts the current invitation from a Group or Actions button or hotbutton.
pub(crate) fn accept(world: &eq_client_core::world::ClientWorld, outbox: &crate::outbox::Outbox) {
    if world.group_invitation().is_some() {
        let _ = outbox.post(world, |stamp| joining(world, stamp.session_id));
    }
}

/// Joining the group of whoever invited the player last, bound to the
/// invitation shown.
pub(crate) fn joining(
    world: &eq_client_core::world::ClientWorld,
    session_id: u64,
) -> ClientCommand {
    ClientCommand::Group(Stamp::now(session_id).on(GroupCommand::Follow {
        inviter: world.group_invitation().unwrap_or_default().to_owned(),
        invitation_id: world.group_invitation_id(),
    }))
}

/// Registers the group window's Follow button, which joins.
pub(crate) struct GroupPlugin;

impl Plugin for GroupPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, join.in_set(crate::Slot::Answers));
    }
}

/// How the group window binds its skin's buttons. Follow and Decline are
/// kept in Invite's and Disband's places and show only while an invitation
/// waits: Decline disbands, which with an invitation waiting declines it,
/// as the installed string for an invitation says. The skin parks Looking
/// For Group at a pixel's size, so it is left out.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn client_controls(
        &self,
        frame: Entity,
        area: &mut ChildSpawnerCommands,
        pieces: &[(String, eq_client_assets::sidl::Element)],
    ) {
        for member in 0..5 {
            crate::target::health::draw(frame, area, pieces, Some(member));
        }
    }

    fn label(
        &self,
        name: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        name.strip_prefix("GW_HPPercLabel")
            .and_then(|place| place.parse::<usize>().ok())
            .filter(|place| (1..=5).contains(place))
            .map(|place| {
                crate::skinned::Labelled::carries(crate::skinned::Shows::MemberPercent(place - 1))
            })
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        use crate::skinned::{Bound, Shows, SkinButton};
        use eq_client_core::hotbar::Binding;
        let (binding, answers) = match id {
            "InviteButton" => (Binding::Invite, false),
            "FollowButton" => (Binding::Follow, true),
            "DisbandButton" => (Binding::Disband, false),
            "DeclineButton" => (Binding::Disband, true),
            _ => return Some(Bound::nothing()),
        };
        let bound = if binding == Binding::Follow {
            Bound::new("Follow", |drawn, site| {
                drawn.insert((Button, JoinButton, SkinButton(site.button.look.clone())));
            })
        } else {
            let command = crate::hud::hotbar::command(binding).unwrap_or_default();
            // The ordinary pair shares Actions' disabled art and release checks.
            // Decline still answers the outstanding invitation.
            match (binding, answers) {
                (Binding::Invite, false) => {
                    Bound::makes(command, || crate::actions_window::Button::Invite)
                }
                (Binding::Disband, false) => {
                    Bound::makes(command, || crate::actions_window::Button::Disband)
                }
                _ => crate::skinned::runs(command),
            }
        };
        Some(
            bound
                .and(crate::outbox::Needs::Capability(
                    eq_client_core::Capability::Grouping,
                ))
                .twin(Some(Shows::WhileInvited(answers))),
        )
    }

    fn leaves_out(&self, id: &str) -> bool {
        id == "LFGButton"
    }
}

#[cfg(test)]
mod tests {
    use super::super::windows::WindowId;
    use crate::online::{OnlineState, testing};
    use bevy::prelude::*;
    use eq_client_core::{WorldEvent, group::GroupUpdate};

    fn group_frames(app: &mut App) -> usize {
        let mut frames = app.world_mut().query::<&WindowId>();
        frames
            .iter(app.world())
            .filter(|id| **id == WindowId::Group)
            .count()
    }

    fn news(app: &mut App, update: GroupUpdate) {
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Group(update)],
        );
        app.update();
    }

    #[test]
    fn a_group_or_an_invitation_neither_opens_nor_closes_the_group_window() {
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some("installation".into());
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        app.insert_resource(online)
            .add_systems(Update, (super::join, crate::item_slots::frames).chain());
        app.update();
        // Shown with no group and no invitation.
        assert_eq!(group_frames(&mut app), 1);
        let updates = || {
            [
                GroupUpdate::Invited {
                    inviter: "Leader".into(),
                    player: "Example".into(),
                    kind: eq_client_core::group::InvitationKind::Initial,
                    id: eq_client_core::group::InvitationId::new(1),
                },
                // Declining leaves no group and no invitation.
                GroupUpdate::Declining {
                    inviter: "Leader".into(),
                },
                GroupUpdate::Formed {
                    leader: "Example".into(),
                },
                GroupUpdate::Disbanded,
            ]
        };
        for update in updates() {
            news(&mut app, update);
            assert_eq!(group_frames(&mut app), 1);
        }
        app.world_mut()
            .resource_mut::<crate::windows::Shown>()
            .close(WindowId::Group);
        app.update();
        assert_eq!(group_frames(&mut app), 0);
        for update in updates() {
            news(&mut app, update);
            assert_eq!(group_frames(&mut app), 0);
        }
    }
}
