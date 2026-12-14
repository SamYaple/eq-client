//! The skin's Raid window: the members of the player's raid, those in a
//! raid group in one list and the rest in the other, each with their raid
//! group, level, class and rank, and how many there are and their average
//! level. A click on a row chooses that member, as the official client's
//! notes on raids (`raidsdoc.txt`) describe the window's target. Its buttons
//! (`skinned::raid_button`) invite, accept and decline; Disband removes the
//! member chosen for the raid leader, or leaves self; and the leader's lock
//! and unlock the raid, move the member chosen between raid groups and hand them the lead. Alt+R
//! and `/raidwindow` open and close it, as those notes say, as the window
//! stack toggles any window, and a raid invitation opens it (inferred: the
//! installed line for one points the player to its Accept button).
pub(crate) mod colors;
pub(crate) mod controls;
pub(crate) mod details;
pub(crate) mod find_pc;
mod find_player;

use super::{
    Slot,
    hud::messages::Messages,
    online::OnlineState,
    outbox::Outbox,
    theme::{self, Size},
    windows::{Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_core::{
    ClientCommand,
    raid::{RaidCommand, RaidMember, delegation::Role},
    world::{ClientWorld, Raid, RaidRank},
};

/// Which of the Raid window's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RaidList {
    /// The members in a raid group.
    Grouped,
    /// The members in none.
    Ungrouped,
    /// Current members with their received notes.
    Notes,
    /// Received early looters, without invented defaults.
    Looters,
}

/// A list of the Raid window, which the client fills from the player's
/// raid.
#[derive(Component, Clone, Debug)]
pub(crate) struct RaidRows {
    list: RaidList,
    /// Each column's width, from the left.
    columns: Vec<f32>,
    /// The rows last drawn, to redraw only when one changes.
    drawn: Option<Vec<Line>>,
}

/// The member chosen in the Raid window, by the name the server gave them:
/// the one Disband, the group buttons and Make Leader act on.
#[derive(Resource, Default)]
pub(crate) struct RaidChoice(pub(crate) Option<String>, Option<(Option<u64>, u64)>);

/// The Raid window's state, without its systems.
pub(crate) fn state(app: &mut App) {
    app.init_resource::<RaidChoice>()
        .init_resource::<crate::target::raid_row::Pending>();
}

/// Registers the Raid window: an invitation opens it, its buttons act, and
/// its lists are filled while it shows.
pub(crate) struct RaidPlugin;

impl Plugin for RaidPlugin {
    fn build(&self, app: &mut App) {
        state(app);
        details::install(app);
        colors::install(app);
        crate::find_path::register(app);
        find_pc::install(app);
        app.add_systems(
            Update,
            find_player::snapshot
                .in_set(crate::Stage::Present)
                .before(crate::find_path::PresentationSet),
        );
        app.add_systems(
            Update,
            (
                window.in_set(Slot::Answers),
                capture_target
                    .in_set(crate::Stage::Input)
                    .before(crate::target::input),
                buttons.in_set(Slot::Buttons),
                dump.in_set(Slot::Buttons),
                fill.in_set(Slot::Fill),
            ),
        );
    }
}

/// The authored Dump button uses the same local request as `/outputfile raid`.
#[derive(Component)]
pub(crate) struct DumpButton;

#[allow(clippy::needless_pass_by_value)] // Bevy system parameters.
pub(crate) fn dump(
    clicks: crate::clicks::Clicks<DumpButton>,
    mut chat: ResMut<crate::chat::ChatState>,
) {
    if clicks.any() {
        chat.output_file_asked = Some(crate::output_file::Asked::Write(
            crate::output_file::Dump::Raid,
            None,
        ));
    }
}

/// A row of a Raid window list, which a click chooses: the member it shows,
/// and its list and place from the top.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) struct RaidRow {
    pub(crate) list: RaidList,
    pub(crate) index: usize,
    name: String,
    identity: (Option<u64>, u64),
}

/// What a Raid window button does that no slash command does.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RaidAction {
    /// Removes the leader's chosen member, or leaves the player's raid.
    Disband,
    /// Locks the raid (true) or unlocks it.
    Lock(bool),
    /// Moves the member chosen into a raid group, 0 to 11, or out of every
    /// group.
    Move(Option<u8>),
    /// Hands the member chosen the lead.
    MakeLeader,
    /// Add or remove the current Raid-window selection.
    Looter(bool),
    /// Toggle a delegation on the selected current raid member.
    Delegate(Role),
}

impl RaidAction {
    /// Missing looter selections have their own local feedback.
    fn command(self, chosen: Option<&str>) -> Result<RaidCommand, u32> {
        let name = || chosen.unwrap_or_default().to_owned();
        Ok(match self {
            Self::Disband => match chosen {
                Some(name) => RaidCommand::Remove {
                    name: name.to_owned(),
                },
                None => RaidCommand::Leave,
            },
            Self::Lock(locked) => RaidCommand::Lock { locked },
            Self::Move(group) => RaidCommand::Move {
                name: name(),
                group,
            },
            Self::MakeLeader => RaidCommand::MakeLeader { name: name() },
            Self::Delegate(role) => RaidCommand::Delegate { role, name: name() },
            Self::Looter(allowed) => RaidCommand::SetLooter {
                name: chosen
                    .filter(|s| !s.is_empty())
                    .ok_or(if allowed { 5095_u32 } else { 5096_u32 })?
                    .to_owned(),
                allowed,
            },
        })
    }

    fn submit(
        self,
        chosen: Option<&str>,
        world: &ClientWorld,
        outbox: &Outbox,
        chat: Option<&mut crate::chat::ChatState>,
        messages: Option<&Messages>,
    ) {
        if matches!(self, Self::Looter(_)) && world.raid().is_none() {
            return;
        }
        if let Self::Delegate(role) = self {
            let selected = chosen.is_some_and(|name| {
                !name.is_empty()
                    && world
                        .raid()
                        .is_some_and(|raid| raid.members.iter().any(|member| member.name == name))
            });
            if !selected || !crate::outbox::Needs::RaidDelegate(role).offered(world) {
                return;
            }
        }
        let chosen = if self == Self::Disband {
            let Some(raid) = world.raid() else {
                return;
            };
            if chosen.is_some_and(|name| !raid.members.iter().any(|member| member.name == name)) {
                return;
            }
            let Some(player) = world.player() else {
                return;
            };
            // Native Disband removes a selection only for the raid leader.
            // Members (including group leaders/assists) always leave self.
            chosen.filter(|name| world.leads_raid() && !player.name.eq_ignore_ascii_case(name))
        } else {
            chosen
        };
        match self.command(chosen) {
            Ok(command) => {
                let _ = outbox.post(world, |stamp| ClientCommand::Raid(stamp.on(command)));
            }
            Err(id) => {
                if let Some(chat) = chat {
                    details::loot_feedback(world, chat, messages, id);
                }
            }
        }
    }
}

impl RaidRows {
    pub(crate) const fn new(list: RaidList, columns: Vec<f32>) -> Self {
        Self {
            list,
            columns,
            drawn: None,
        }
    }
}

/// A row's words, by the skin's columns: raid group, name, level, class,
/// role and rank.
type Row = [String; 6];

/// A row as drawn: the member, their words, and whether they are chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    name: String,
    row: Row,
    class: Option<u8>,
    chosen: bool,
}

/// The installed strings that name the ranks, with this client's words for
/// an installation without them. That the official client's rank column
/// shows them is inferred from what they say.
const RAID_LEADER: (u32, &str) = (8657, "Leads raid");
const GROUP_LEADER: (u32, &str) = (8656, "Leads group");

/// A member's row: their raid group counted from one, as the window's group
/// buttons count them (inferred), their name, level and class, received
/// roles using the letters from the skin tooltips, and their rank,
/// left empty for a member without one.
fn row(raid: &Raid, member: &RaidMember, messages: &Messages) -> Row {
    [
        member
            .group
            .map(|group| (u32::from(group) + 1).to_string())
            .unwrap_or_default(),
        member.name.clone(),
        member.level.to_string(),
        eq_client_core::classes::class_name(u32::from(member.class))
            .map_or_else(|| member.class.to_string(), str::to_owned),
        [(Role::MainAssist, 'A'), (Role::MarkNpc, 'M')]
            .into_iter()
            .filter_map(|(role, letter)| raid.roles.for_member(role, &member.name).map(|_| letter))
            .collect(),
        rank_words(raid.rank(member), messages),
    ]
}

/// A rank's words in the rank column, empty for a member without one.
pub(crate) fn rank_words(rank: RaidRank, messages: &Messages) -> String {
    let rank = match rank {
        RaidRank::Leader => Some(RAID_LEADER),
        RaidRank::GroupLeader => Some(GROUP_LEADER),
        RaidRank::Member => None,
    };
    rank.map(|(id, fallback)| messages.said_or(id, &[], fallback).words.text)
        .unwrap_or_default()
}

/// A list's rows: the members of the player's raid it holds, none outside
/// a raid, and which is chosen.
fn lines(
    world: &ClientWorld,
    list: RaidList,
    chosen: Option<&str>,
    messages: &Messages,
) -> Vec<Line> {
    let Some(raid) = world.raid() else {
        return Vec::new();
    };
    let members: Vec<&RaidMember> = match list {
        RaidList::Grouped => raid.grouped(),
        RaidList::Ungrouped => raid.ungrouped().collect(),
        RaidList::Notes => raid.members.iter().collect(),
        RaidList::Looters => {
            return raid
                .looters
                .iter()
                .map(|name| Line {
                    name: name.clone(),
                    row: [
                        name.clone(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                    ],
                    class: None,
                    chosen: false,
                })
                .collect();
        }
    };
    members
        .into_iter()
        .map(|member| Line {
            name: member.name.clone(),
            row: if list == RaidList::Notes {
                [
                    member
                        .group
                        .map(|group| (u32::from(group) + 1).to_string())
                        .unwrap_or_default(),
                    member.name.clone(),
                    raid.note(&member.name).unwrap_or_default().to_owned(),
                    String::new(),
                    String::new(),
                    String::new(),
                ]
            } else {
                row(raid, member, messages)
            },
            class: matches!(list, RaidList::Grouped | RaidList::Ungrouped).then_some(member.class),
            chosen: chosen == Some(member.name.as_str()),
        })
        .collect()
}

/// A list's rows' words.
#[cfg(test)]
fn rows(world: &ClientWorld, list: RaidList, messages: &Messages) -> Vec<Row> {
    lines(world, list, None, messages)
        .into_iter()
        .map(|line| line.row)
        .collect()
}

/// The height of a row of a list.
const ROW_HEIGHT: f32 = 16.0;

/// Fills the Raid window's lists again whenever the raid or the choice
/// changes, the member chosen lit.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn fill(
    mut commands: Commands,
    (online, choice): (Res<OnlineState>, Res<RaidChoice>),
    messages: Option<Res<Messages>>,
    mut lists: Query<(Entity, &mut RaidRows, Option<&Children>)>,
) {
    let empty = Messages::default();
    let messages = messages.as_deref().unwrap_or(&empty);
    for (entity, mut list, children) in &mut lists {
        let wanted = lines(online.world(), list.list, choice.0.as_deref(), messages);
        if list.drawn.as_ref() == Some(&wanted) {
            continue;
        }
        if let Some(children) = children {
            for child in children {
                commands.entity(*child).despawn();
            }
        }
        for (index, wanted) in wanted.iter().enumerate() {
            let line = commands
                .spawn((
                    Button,
                    RaidRow {
                        list: list.list,
                        index,
                        name: wanted.name.clone(),
                        identity: (online.world().session_id(), online.world().raid_revision()),
                    },
                    Node {
                        height: px(ROW_HEIGHT),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(if wanted.chosen {
                        theme::BUTTON
                    } else {
                        Color::NONE
                    }),
                    ChildOf(entity),
                ))
                .id();
            for (column, (words, width)) in wanted.row.iter().zip(&list.columns).enumerate() {
                let mut cell = commands.spawn((
                    theme::text(words.as_str(), Size::Small, theme::INK_BRIGHT),
                    TextLayout::new(Justify::Left, LineBreak::NoWrap),
                    Node {
                        width: px(*width),
                        flex_shrink: 0.0,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    ChildOf(line),
                ));
                if column == 3
                    && let Some(class) = wanted.class
                {
                    cell.insert(colors::ClassText(class));
                }
            }
        }
        list.drawn = Some(wanted);
    }
}

/// The received context in which a Disband press began. A roster replacement,
/// leadership/selection change or missing member cancels it instead of turning
/// a stale removal into a self-leave. Ordinary clicks still require release.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct DisbandPress {
    session: u64,
    revision: u64,
    player: String,
    leader: Option<String>,
    chosen: Option<String>,
}

impl DisbandPress {
    fn current(world: &ClientWorld, chosen: Option<&str>) -> Option<Self> {
        let raid = world.raid()?;
        if chosen.is_some_and(|name| !raid.members.iter().any(|member| member.name == name)) {
            return None;
        }
        Some(Self {
            session: world.session_id()?,
            revision: world.raid_revision(),
            player: world.player()?.name.clone(),
            leader: raid.leader.clone(),
            chosen: chosen.map(str::to_owned),
        })
    }
}

type RowInputs<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Interaction,
        &'static RaidRow,
        Has<crate::tooltip::ScriptPressed>,
    ),
    Changed<Interaction>,
>;

type DisbandInput<'w, 's> = (
    Option<Res<'w, Messages>>,
    Res<'w, ButtonInput<MouseButton>>,
    Local<'s, Option<DisbandPress>>,
);

/// Captures the accepted press after world/scope updates and before the
/// ordinary target owner, so a following script step sees this frame's intent.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn capture_target(
    online: Res<OnlineState>,
    mouse: Res<ButtonInput<MouseButton>>,
    rows: RowInputs<'_, '_>,
    mut targeting: crate::target::raid_row::Input,
) {
    let world = online.world();
    let identity = (world.session_id(), world.raid_revision());
    for (entity, interaction, row, scripted) in &rows {
        if row.identity == identity
            && row.list != RaidList::Looters
            && *interaction == Interaction::Pressed
            && targeting.left_press(entity, scripted, &mouse)
        {
            targeting.queue(&online, &row.name);
        }
    }
}

/// Chooses the member whose row is clicked, forgets one no longer in the
/// raid, and sends what a pressed button asks for the member chosen.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn buttons(
    (online, outbox): (Res<OnlineState>, ResMut<Outbox>),
    mut choice: ResMut<RaidChoice>,
    rows: Query<(&Interaction, &RaidRow), Changed<Interaction>>,
    actions: crate::clicks::Clicks<RaidAction>,
    mut find: Option<ResMut<find_pc::Inbox>>,
    mut chat: Option<ResMut<crate::chat::ChatState>>,
    (messages, mouse, mut disband): DisbandInput<'_, '_>,
) {
    let world = online.world();
    let identity = (world.session_id(), world.raid_revision());
    let replaced_selection = choice.1 != Some(identity) && choice.0.is_some();
    if choice.1 != Some(identity) {
        choice.0 = None;
        choice.1 = Some(identity);
        if let Some(find) = find.as_deref_mut() {
            find.clear_selection();
        }
    }
    for (interaction, row) in &rows {
        if row.identity == identity
            && row.list != RaidList::Looters
            && *interaction == Interaction::Pressed
        {
            if let Some(find) = find.as_deref_mut() {
                find.select(world, &row.name);
            }
            choice.0 = Some(row.name.clone());
        }
    }
    let gone = choice.0.as_ref().is_some_and(|name| {
        !world
            .raid()
            .is_some_and(|raid| raid.members.iter().any(|member| member.name == *name))
    });
    if gone {
        if let Some(find) = find.as_deref_mut() {
            find.clear_selection();
        }
        choice.0 = None;
    }
    let current = if mouse.pressed(MouseButton::Left) || mouse.just_released(MouseButton::Left) {
        DisbandPress::current(world, choice.0.as_deref())
    } else {
        None
    };
    if *disband != current || replaced_selection || gone {
        *disband = None;
    }
    if mouse.just_pressed(MouseButton::Left) && !replaced_selection && !gone {
        (*disband).clone_from(&current);
    }
    for action in actions.iter() {
        if *action == RaidAction::Disband && (disband.is_none() || *disband != current) {
            continue;
        }
        action.submit(
            choice.0.as_deref(),
            world,
            &outbox,
            chat.as_deref_mut(),
            messages.as_deref(),
        );
    }
    if mouse.just_released(MouseButton::Left) || !mouse.pressed(MouseButton::Left) {
        *disband = None;
    }
}

/// Opens the Raid window as a raid invitation comes.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(super) fn window(online: Res<OnlineState>, mut shown: ResMut<Shown>, mut invited: Local<bool>) {
    let waiting = online.world().raid_invitation().is_some();
    if waiting && !*invited {
        shown.open(WindowId::Raid);
    }
    *invited = waiting;
}

/// How the Raid window binds its skin's buttons: Invite, Accept and Decline
/// run the raid slash commands; Disband, Lock and Unlock, the twelve group
/// buttons, No Group and Make Leader act for the member chosen. Accept and
/// Decline are kept in Invite's and Disband's places, and Unlock in Lock's:
/// one of each pair shows. Taking a group leader's mark is offered by no
/// server type. Loot, options and text controls use the native
/// leader/selection paths. Dump uses the existing local roster writer;
/// Assist and Mark depend on received effective raid ranks.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn tabs(&self) -> Option<crate::skinned::TabRules> {
        Some(crate::skinned::TabRules::default())
    }

    fn text_box(
        &self,
        id: Option<&str>,
        _owner: crate::windows::WindowId,
        boxed: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if matches!(id, Some("MOTDViewer" | "RAID_MOTDViewer")) {
            boxed.insert(details::MotdSurface::Viewer);
        }
    }
    fn text_words(
        &self,
        id: Option<&str>,
        _owner: crate::windows::WindowId,
        words: &mut bevy::ecs::system::EntityCommands<'_>,
    ) {
        if matches!(id, Some("MOTDViewer" | "RAID_MOTDViewer")) {
            words.insert(details::Viewer);
        }
    }
    fn text_field(
        &self,
        id: Option<&str>,
        owner: crate::windows::WindowId,
        window: &mut ChildSpawnerCommands<'_>,
        node: Node,
    ) -> bool {
        let Some(field) = details::of(owner, id) else {
            return false;
        };
        details::field(window, field, node, id.unwrap_or_default());
        true
    }

    fn list(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Listing> {
        use crate::skinned::Listing;
        match id {
            "RAID_PlayerList" => Some(Listing::Raid(RaidList::Grouped)),
            "RAID_NoteList" => Some(Listing::Raid(RaidList::Notes)),
            "RAID_NotInGroupPlayerList" => Some(Listing::Raid(RaidList::Ungrouped)),
            _ => None,
        }
    }

    fn label(
        &self,
        name: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        use crate::skinned::{Labelled, Shows};
        match name {
            "RAID_PlayerCountLabel" => Some(Labelled::carries(Shows::RaidCount)),
            "RAID_LevelAverageLabel" => Some(Labelled::carries(Shows::RaidLevel)),
            _ => None,
        }
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        use crate::outbox::Needs;
        use crate::skinned::{Bound, Shows, SkinButton};
        use eq_client_core::{Capability, raid::delegation::Role};
        let raiding = Needs::Capability(Capability::Raiding);
        let acts = |action: RaidAction| {
            Bound::carries(action)
                .and(match action {
                    RaidAction::Looter(_) => Needs::RaidLooter,
                    RaidAction::Delegate(role) => Needs::RaidDelegate(role),
                    _ => raiding,
                })
                .twin(match action {
                    RaidAction::Disband => Some(Shows::WhileRaidInvited(false)),
                    RaidAction::Lock(lock) => Some(Shows::WhileRaidLocked(!lock)),
                    _ => None,
                })
        };
        let runs = |command: &'static str, answers: bool| {
            crate::skinned::runs(command)
                .and(raiding)
                .twin(Some(Shows::WhileRaidInvited(answers)))
        };
        let text = |action: details::EditAction| Bound::carries(action).and(Needs::RaidLeader);
        let bound = match id {
            "RAID_MainAssistButton" => acts(RaidAction::Delegate(Role::MainAssist)),
            "RAID_MarkNPCButton" => acts(RaidAction::Delegate(Role::MarkNpc)),
            // Invite invites the target, as `/raidinvite` with no name does.
            "RAID_InviteButton" => runs("/raidinvite", false),
            "RAID_AcceptButton" => runs("/raidaccept", true),
            "RAID_DeclineButton" => runs("/raiddecline", true),
            "RAID_DisbandButton" => acts(RaidAction::Disband),
            "RAID_LockButton" => acts(RaidAction::Lock(true)),
            "RAID_UnlockButton" => acts(RaidAction::Lock(false)),
            "RAID_NoGroupButton" => acts(RaidAction::Move(None)),
            "RAID_MakeLeaderButton" => acts(RaidAction::MakeLeader),
            "RAID_AddLooterButton" => acts(RaidAction::Looter(true)),
            "RAID_RemoveLooterButton" => acts(RaidAction::Looter(false)),
            "RAID_OptionsButton" => {
                crate::skinned::toggles(crate::windows::WindowId::RaidOptions).and(raiding)
            }
            "RAID_FindPCButton" => Bound::new("RaidFind", |drawn, site| {
                drawn.insert((
                    Button,
                    find_pc::FindButton,
                    SkinButton(site.button.look.clone()),
                    Needs::RaidFind,
                ));
            }),
            "RAID_DumpButton" => Bound::new("RaidDump", |drawn, site| {
                drawn.insert((Button, DumpButton, SkinButton(site.button.look.clone())));
            }),
            "RAID_UpdateMOTDButton" | "UpdateMOTDButton" => text(details::EditAction::Motd),
            "RAID_NoteUpdateButton" | "NoteUpdateButton" => text(details::EditAction::Note),
            "RAID_RemoveLeaderButton" => crate::skinned::unoffered(Capability::RaidGroupLeaders),
            _ => group_button(id)
                .map_or_else(Bound::nothing, |group| acts(RaidAction::Move(Some(group)))),
        };
        // What a member control is, whatever it does, for the rules that
        // enable it.
        Some(match controls::Control::of(id) {
            Some(control) => bound.and(control),
            None => bound,
        })
    }
}

/// The raid group a Raid window group button moves into, from 0: its
/// `RAID_Group1Button` to `RAID_Group12Button`.
pub(crate) fn group_button(id: &str) -> Option<u8> {
    id.strip_prefix("RAID_Group")?
        .strip_suffix("Button")?
        .parse::<u8>()
        .ok()
        .filter(|number| (1..=12).contains(number))
        .map(|number| number - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::testing;
    use eq_client_core::{WorldEvent, raid::RaidUpdate};

    fn news(online: &mut OnlineState, updates: impl IntoIterator<Item = RaidUpdate>) {
        testing::news(online, updates.into_iter().map(WorldEvent::Raid));
    }

    fn member(name: &str, group: Option<u8>, class: u8, group_leader: bool) -> RaidUpdate {
        RaidUpdate::Added(RaidMember {
            name: name.into(),
            group,
            class,
            level: 20,
            group_leader,
        })
    }

    #[test]
    fn the_lists_show_each_member_by_raid_group_with_their_rank() {
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        let messages = Messages::parse("EQST0002\n0 1\n8657 Raid chief\n");
        assert_eq!(
            rows(online.world(), RaidList::Grouped, &messages),
            Vec::<Row>::new()
        );
        news(
            &mut online,
            [
                RaidUpdate::Created {
                    leader: "Leader".into(),
                },
                member("Leader", None, 1, false),
                member("Second", Some(3), 2, true),
                member("First", Some(0), 5, false),
                RaidUpdate::Leader {
                    name: "Leader".into(),
                },
            ],
        );
        let text = |rows: Vec<Row>| {
            rows.into_iter()
                .map(|row| row.join("|"))
                .collect::<Vec<_>>()
        };
        // Raid groups count from one; a group leader's rank is this
        // client's words where the installation lacks the string.
        assert_eq!(
            text(rows(online.world(), RaidList::Grouped, &messages)),
            [
                "1|First|20|Shadow Knight||",
                "4|Second|20|Cleric||Leads group"
            ]
        );
        assert_eq!(
            text(rows(online.world(), RaidList::Ungrouped, &messages)),
            ["|Leader|20|Warrior||Raid chief"]
        );
    }

    #[test]
    fn raid_delegation_rechecks_the_grant_and_selection_without_predicting_assignments() {
        use eq_client_core::raid::delegation::{Ranks, Update as Assignment};
        let (queue, received) = std::sync::mpsc::sync_channel(8);
        let outbox = Outbox::new(Some(queue));
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        news(
            &mut online,
            [
                RaidUpdate::DelegationExpansion {
                    enabled: Some(true),
                },
                RaidUpdate::Created {
                    leader: "Example".into(),
                },
                member("Example", None, 1, false),
                member("Friend", None, 2, false),
            ],
        );
        let press = |state: &OnlineState, role, chosen: Option<&str>| {
            RaidAction::Delegate(role).submit(chosen, state.world(), &outbox, None, None);
        };
        let assist = Role::MainAssist;
        let mark = Role::MarkNpc;
        let friend = Some("Friend");
        let grant = |mark_npc| RaidUpdate::Leadership {
            ranks: Some(Ranks {
                main_assist: 1,
                mark_npc,
            }),
        };
        news(
            &mut online,
            (0..15).map(|i| member(&format!("Other{i}"), None, 1, false)),
        );
        news(&mut online, [grant(0)]);
        press(&online, assist, friend);
        news(&mut online, [member("Eighteen", None, 1, false)]);
        press(&online, mark, friend);
        press(&online, assist, None);
        press(&online, assist, Some("Gone"));
        assert!(received.try_recv().is_err());
        press(&online, assist, friend);
        news(&mut online, [grant(1)]);
        press(&online, mark, friend);
        for role in [assist, mark] {
            assert!(
                matches!(received.try_recv(), Ok(ClientCommand::Raid(stamped))
                if stamped.command == RaidCommand::Delegate { role, name: "Friend".into() })
            );
        }
        let messages = Messages::parse("EQST0002\n0 1\n8657 Raid chief\n");
        let displayed =
            |state: &OnlineState| rows(state.world(), RaidList::Ungrouped, &messages)[1][4].clone();
        assert_eq!(displayed(&online), "");
        let update = |role: Role, action| {
            RaidUpdate::Delegation(Assignment {
                ability: role.ability(),
                slot: 0,
                action,
                entity_id: 10,
                name: "Friend".into(),
                unknown: [0; 3],
            })
        };
        news(&mut online, [update(assist, 0), update(mark, 0)]);
        assert_eq!(displayed(&online), "AM");
        news(&mut online, [update(assist, 1)]);
        assert_eq!(displayed(&online), "M");
        news(
            &mut online,
            [
                RaidUpdate::Leader {
                    name: "Friend".into(),
                },
                grant(1),
            ],
        );
        press(&online, mark, friend);
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn the_leaders_buttons_act_for_the_member_chosen() {
        let (queue, received) = std::sync::mpsc::sync_channel(8);
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        news(
            &mut online,
            [
                RaidUpdate::Created {
                    leader: "Example".into(),
                },
                member("Example", None, 1, false),
                member("Friend", None, 2, false),
            ],
        );
        app.insert_resource(online)
            .insert_resource(Outbox::new(Some(queue)))
            .add_systems(Update, buttons);
        let mut spawn = |bundle| {
            app.world_mut()
                .spawn((Button, Interaction::None, bundle))
                .id()
        };
        let disband = spawn(RaidAction::Disband);
        let first_group = spawn(RaidAction::Move(Some(0)));
        let identity = {
            let online = app.world().resource::<OnlineState>();
            (online.world().session_id(), online.world().raid_revision())
        };
        let row = app
            .world_mut()
            .spawn((
                Button,
                Interaction::None,
                RaidRow {
                    list: RaidList::Ungrouped,
                    index: 1,
                    name: "Friend".into(),
                    identity,
                },
            ))
            .id();
        let press = |app: &mut App, control| crate::clicks::testing::click(app, control);
        // With no one chosen, Disband leaves.
        press(&mut app, disband);
        assert!(matches!(
            received.try_recv(),
            Ok(ClientCommand::Raid(stamped)) if stamped.command == RaidCommand::Leave
        ));
        press(&mut app, row);
        assert_eq!(
            app.world().resource::<RaidChoice>().0.as_deref(),
            Some("Friend")
        );
        press(&mut app, first_group);
        assert!(matches!(
            received.try_recv(),
            Ok(ClientCommand::Raid(stamped))
                if stamped.command == RaidCommand::Move { name: "Friend".into(), group: Some(0) }
        ));
        press(&mut app, disband);
        assert!(matches!(
            received.try_recv(),
            Ok(ClientCommand::Raid(stamped))
                if stamped.command == RaidCommand::Remove { name: "Friend".into() }
        ));
        // A member who left is no longer chosen.
        news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [RaidUpdate::Removed {
                member: "Friend".into(),
            }],
        );
        app.update();
        assert_eq!(app.world().resource::<RaidChoice>().0, None);
    }

    #[test]
    fn an_invitation_or_raidwindow_opens_the_window() {
        let mut app = crate::testing::app();
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        app.insert_resource(online)
            .add_systems(Update, (super::window, crate::windows::toggle));
        let open = |app: &App| app.world().resource::<Shown>().is_open(WindowId::Raid);
        app.update();
        assert!(!open(&app));
        news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [RaidUpdate::Invited {
                inviter: "Leader".into(),
            }],
        );
        app.update();
        assert!(open(&app));
        // The player closes it while the invitation waits: it stays shut.
        app.world_mut()
            .resource_mut::<Shown>()
            .close(WindowId::Raid);
        app.update();
        assert!(!open(&app));
        // `/raidwindow` opens and closes it.
        for wanted in [true, false] {
            let mut chat = app.world_mut().resource_mut::<crate::chat::ChatState>();
            assert_eq!(
                crate::chat::client_request("/raidwindow", &mut chat),
                Some(Ok(()))
            );
            app.update();
            assert_eq!(open(&app), wanted);
        }
    }
}

#[cfg(test)]
mod disband_tests;

#[cfg(test)]
mod row_target_tests;
