//! Titanium Raid-window presentation, separate from the session's command gates.
use super::{RaidChoice, details};
use crate::{Slot, Stage, online::OnlineState, outbox::Needs, windows::Shown};
use bevy::{prelude::*, text::EditableText};
use eq_client_core::{SpawnKind, world::ClientWorld};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Invite,
    Answer,
    Disband,
    Options,
    Lock,
    Unlock,
    Group,
    MakeLeader,
    Looter,
    Delegate,
    Find,
    Dump,
    Update(details::EditAction),
}

/// Attached only to authored Raid buttons. The normal and script click paths
/// consult the same refreshed state; this never grants session authority.
#[derive(Component, Clone, Copy)]
pub(crate) struct Control {
    kind: Kind,
    enabled: bool,
}

impl Control {
    pub(crate) fn of(id: &str) -> Option<Self> {
        let kind = match id {
            "RAID_InviteButton" => Kind::Invite,
            "RAID_AcceptButton" | "RAID_DeclineButton" => Kind::Answer,
            "RAID_DisbandButton" => Kind::Disband,
            "RAID_OptionsButton" => Kind::Options,
            "RAID_LockButton" => Kind::Lock,
            "RAID_UnlockButton" => Kind::Unlock,
            "RAID_NoGroupButton" | "RAID_RemoveLeaderButton" => Kind::Group,
            "RAID_MakeLeaderButton" => Kind::MakeLeader,
            "RAID_AddLooterButton" | "RAID_RemoveLooterButton" => Kind::Looter,
            "RAID_MainAssistButton" | "RAID_MarkNPCButton" => Kind::Delegate,
            "RAID_FindPCButton" => Kind::Find,
            "RAID_DumpButton" => Kind::Dump,
            "RAID_UpdateMOTDButton" | "UpdateMOTDButton" => Kind::Update(details::EditAction::Motd),
            "RAID_NoteUpdateButton" | "NoteUpdateButton" => Kind::Update(details::EditAction::Note),
            _ if id
                .strip_prefix("RAID_Group")
                .and_then(|id| id.strip_suffix("Button"))
                .and_then(|id| id.parse::<u8>().ok())
                .is_some_and(|group| (1..=12).contains(&group)) =>
            {
                Kind::Group
            }
            _ => return None,
        };
        Some(Self {
            kind,
            enabled: false,
        })
    }

    pub(crate) const fn enabled(self) -> bool {
        self.enabled
    }
}

#[derive(Clone, Copy, Default)]
#[allow(clippy::struct_excessive_bools)] // Independent predicates in the native refresh.
struct Context {
    member: bool,
    leader: bool,
    locked: bool,
    invited: bool,
    other_player: bool,
    count: usize,
}

impl Context {
    fn world(world: &ClientWorld) -> Self {
        let other_player = world.target().selected.is_some_and(|id| {
            !world.is_player(id)
                && !world.target_stale()
                && world.spawns().get(&id).is_some_and(|spawn| {
                    spawn.state.kind == SpawnKind::Player && world.can_see(&spawn.state)
                })
        });
        Self {
            member: world.raid().is_some(),
            leader: world.leads_raid(),
            locked: world.raid().is_some_and(|raid| raid.locked),
            invited: world.raid_invitation().is_some(),
            other_player,
            count: world.raid().map_or(0, |raid| raid.members.len()),
        }
    }

    /// Original eqgame.exe refresh distinguishes only raid leadership here;
    /// group leaders and assists follow the ordinary member branch.
    const fn state(self, kind: Kind, changed: bool) -> (bool, bool) {
        let leader = self.member && self.leader;
        let locked_leader = leader && self.locked;
        match kind {
            Kind::Invite => (
                !self.invited
                    && !self.locked
                    && self.other_player
                    && (!self.member || (leader && self.count < 72)),
                !self.invited,
            ),
            Kind::Answer => (self.invited && !self.locked, self.invited),
            Kind::Disband => (self.member && !self.invited, !self.invited),
            Kind::Options | Kind::Find => (self.member, true),
            Kind::Lock => (leader && !self.locked, !locked_leader),
            Kind::Unlock => (locked_leader, locked_leader),
            Kind::Group => (locked_leader, true),
            Kind::MakeLeader => (leader && !self.locked && self.other_player, true),
            Kind::Looter | Kind::Delegate => (leader, true),
            Kind::Dump => (true, true),
            Kind::Update(details::EditAction::Motd) => (leader && changed, leader),
            Kind::Update(details::EditAction::Note) => (leader && changed, true),
        }
    }
}

type Editors<'w, 's> = Query<
    'w,
    's,
    (
        &'static details::Field,
        &'static details::Identity,
        &'static EditableText,
    ),
>;
type Controls<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Control,
        &'static mut Node,
        Option<&'static Needs>,
        Has<crate::skinned::Greyed>,
    ),
>;

#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
fn refresh(
    mut commands: Commands,
    online: Res<OnlineState>,
    choice: Res<RaidChoice>,
    shown: Res<Shown>,
    editors: Editors,
    mut controls: Controls,
) {
    let world = online.world();
    let context = Context::world(world);
    for (entity, mut control, mut node, needs, greyed) in &mut controls {
        let changed = if let Kind::Update(action) = control.kind {
            editors.iter().any(|(field, identity, edit)| {
                field.0 == action
                    && details::update_enabled(
                        action,
                        identity,
                        &edit.value().to_string(),
                        &choice,
                        world,
                        &shown,
                    )
            })
        } else {
            false
        };
        let (native, visible) = context.state(control.kind, changed);
        // Keep stricter dialect/capability/rank/selected-loot-mode gates.
        control.enabled = native && visible && needs.is_none_or(|need| need.offered(world));
        if greyed == control.enabled {
            if control.enabled {
                commands.entity(entity).remove::<crate::skinned::Greyed>();
            } else {
                commands.entity(entity).insert(crate::skinned::Greyed);
            }
        }
        let display = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

pub(super) fn install(app: &mut App) {
    // Before every real/script button release, including leadership/target changes
    // received in this frame. Repeat after authored controls are constructed so
    // their first drawn frame already has native artwork and visibility.
    app.add_systems(
        Update,
        refresh
            .in_set(Stage::Input)
            .after(Slot::Answers)
            .before(Slot::Buttons),
    );
    app.add_systems(
        Update,
        refresh
            .in_set(Stage::Present)
            .after(crate::skinned::show)
            .before(crate::skinned::buttons),
    );
}

#[cfg(test)]
mod tests;
