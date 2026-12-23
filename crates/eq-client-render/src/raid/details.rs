//! Native Raid details: requests remain separate from received server state.
use super::{RaidAction, RaidChoice};
use crate::chat::commands::{Handled, Line};
use crate::controls_base::Interaction;
use crate::keys::{Holder, Keyboard};
use crate::{
    online::OnlineState,
    outbox::Outbox,
    windows::{Shown, WindowId},
};
use bevy::{
    input_focus::{FocusCause, InputFocus},
    prelude::*,
    text::EditableText,
};
use eq_client_core::{
    Capability, ClientCommand,
    raid::{LootType, RaidCommand},
    world::ClientWorld,
};
use eq_client_state::{ask, asks::Asks};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Loot(LootType),
    Looter(bool),
    InvalidLoot { single_digit: bool },
}
impl Asked {
    /// Native slash handlers use the Raid-window selection.
    pub(crate) fn typed(input: &str) -> Option<Self> {
        let command = input.strip_prefix('/')?;
        let (name, words) = command
            .split_once(char::is_whitespace)
            .unwrap_or((command, ""));
        Some(match name.to_ascii_lowercase().as_str() {
            "setloottype" => match words.trim() {
                "1" => Self::Loot(LootType::Leader),
                "2" => Self::Loot(LootType::GroupLeaders),
                "3" => Self::Loot(LootType::Selected),
                word => Self::InvalidLoot {
                    single_digit: matches!(word.as_bytes(), [b'0'..=b'9']),
                },
            },
            "addraidlooter" => Self::Looter(true),
            "removeraidlooter" => Self::Looter(false),
            _ => return None,
        })
    }
}
pub(super) fn loot_feedback(
    world: &ClientWorld,
    chat: &mut crate::chat::ChatState,
    messages: Option<&super::Messages>,
    id: u32,
) {
    if world.raid().is_some()
        && world.can(Capability::Raiding)
        && let Some(text) = messages.and_then(|m| m.argument_free(id))
    {
        chat.history
            .push(crate::chat::system_line(crate::chat::Said::own(text)));
    }
}

/// Who may loot the raid's kills, which its leader chooses.
#[derive(Clone, Copy, Debug)]
pub(super) struct LootRule;

impl LootRule {
    /// The rule at this place in the list.
    fn at(index: usize) -> Option<LootType> {
        [LootType::Leader, LootType::GroupLeaders, LootType::Selected]
            .get(index)
            .copied()
    }
}

impl crate::skinned::Chooses for LootRule {
    /// The skin's words for the three rules, or their numbers.
    fn listed(&self, authored: &[String]) -> Vec<String> {
        ["1", "2", "3"]
            .into_iter()
            .enumerate()
            .map(|(index, number)| {
                authored
                    .get(index)
                    .filter(|label| !label.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| number.to_owned())
            })
            .collect()
    }

    fn choose(&self, world: &mut World, index: usize, _choice: &str) {
        if let Some(rule) = Self::at(index) {
            world.resource_mut::<Asks>().ask(Asked::Loot(rule));
        }
    }

    fn chosen(&self, world: &World, drop_down: &crate::skinned::DropDown) -> Option<String> {
        loot_label(
            world.get_resource::<OnlineState>()?.world().raid()?,
            drop_down.choices(),
        )
    }

    fn mark(&self, drop_down: &mut EntityCommands) {
        drop_down.insert(crate::outbox::Needs::RaidLeader);
    }
}

/// The rule asked for, or the raid's.
fn loot_label(raid: &eq_client_core::world::Raid, choices: &[String]) -> Option<String> {
    let mode = raid
        .requested_loot_type
        .map(LootType::value)
        .or(raid.loot_type)?;
    let index = usize::try_from(mode.checked_sub(1)?).ok()?;
    choices.get(index).cloned()
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditAction {
    Motd,
    Note,
}
#[derive(Component)]
#[require(crate::inventory::cursor::TextCursor)]
pub(crate) struct Field(pub(crate) EditAction);
#[derive(Component, Default)]
pub(crate) struct Identity {
    admission: Option<u64>,
    revision: u64,
    member: Option<String>,
    received: Option<String>,
}
#[derive(Component)]
pub(crate) struct Viewer;
/// The whole authored MOTD control, including its border and scrollbar.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MotdSurface {
    Editor,
    Viewer,
}
#[derive(Component, Clone, Debug)]
pub(crate) struct Mode;
fn member<'a>(
    field: EditAction,
    choice: &'a RaidChoice,
    world: &'a ClientWorld,
) -> Option<&'a str> {
    (field == EditAction::Note)
        .then_some(choice.0.as_deref())
        .flatten()
        .and_then(|name| world.raid()?.members.iter().find(|m| m.name == name))
        .map(|m| m.name.as_str())
}
fn received<'a>(field: EditAction, name: Option<&str>, world: &'a ClientWorld) -> Option<&'a str> {
    let raid = world.raid()?;
    match field {
        EditAction::Motd => raid.motd.as_deref(),
        EditAction::Note => raid.note(name?),
    }
}
fn available(field: EditAction, name: Option<&str>, world: &ClientWorld, shown: &Shown) -> bool {
    shown.displayed(WindowId::Raid)
        && world.can(Capability::Raiding)
        && world.leads_raid()
        && (field == EditAction::Motd || name.is_some())
}
fn current(
    identity: &Identity,
    field: EditAction,
    choice: &RaidChoice,
    world: &ClientWorld,
) -> bool {
    identity.admission == world.session_id()
        && identity.admission.is_some()
        && identity.revision == world.raid_revision()
        && identity.member.as_deref() == member(field, choice, world)
}
fn limit(field: EditAction) -> usize {
    match field {
        EditAction::Motd => 1023,
        EditAction::Note => 63,
    }
}
fn valid(field: EditAction, text: &str) -> bool {
    text.len() <= limit(field) && !text.contains('\0')
}
/// Use a real editable-text control in the authored field area.
pub(crate) fn field(parent: &mut ChildSpawnerCommands, field: EditAction, area: Node, id: &str) {
    let mut entity = parent.spawn((
        Field(field),
        Identity::default(),
        crate::skinned::SkinId {
            window: WindowId::Raid,
            id: id.into(),
        },
        Interaction::default(),
        crate::windows::KeepsPress,
        bevy::ui_widgets::TextInput,
        EditableText {
            max_characters: Some(limit(field)),
            allow_newlines: field == EditAction::Motd,
            visible_lines: Some(3.0),
            ..EditableText::new("")
        },
        bevy::text::TextCursorStyle::default(),
        crate::theme::font(crate::theme::Size::Body),
        TextColor(crate::theme::INK_BRIGHT),
        BackgroundColor(crate::theme::WELL),
        area,
    ));
    if field == EditAction::Motd {
        entity.insert(MotdSurface::Editor);
    }
}
pub(crate) fn of(owner: WindowId, id: Option<&str>) -> Option<EditAction> {
    if owner != WindowId::Raid {
        return None;
    }
    match id {
        Some("MOTDInput" | "RAID_MOTDInput") => Some(EditAction::Motd),
        Some("NoteEdit" | "RAID_NoteEdit") => Some(EditAction::Note),
        _ => None,
    }
}
fn follow(
    online: Res<OnlineState>,
    choice: Res<RaidChoice>,
    shown: Res<Shown>,
    mut editors: Query<(&Field, &mut Identity, &mut EditableText)>,
) {
    let world = online.world();
    for (field, mut identity, mut edit) in &mut editors {
        let name = member(field.0, &choice, world);
        let value = received(field.0, name, world);
        let reset =
            !current(&identity, field.0, &choice, world) || !shown.displayed(WindowId::Raid);
        let draft = edit.value().to_string();
        if reset
            || (identity.received.as_deref() != value
                && draft == identity.received.as_deref().unwrap_or_default())
        {
            edit.editor_mut().set_text(value.unwrap_or_default());
        }
        identity.admission = world.session_id();
        identity.revision = world.raid_revision();
        identity.member = name.map(str::to_owned);
        identity.received = value.map(str::to_owned);
    }
}
pub(crate) fn focus(
    mut typing: ResMut<crate::keys::Typing>,
    mut focus: ResMut<InputFocus>,
    fields: Query<(Entity, &Field, &Identity, &Interaction)>,
    (online, choice, shown): (Res<OnlineState>, Res<RaidChoice>, Res<Shown>),
    mouse: Res<ButtonInput<MouseButton>>,
    frames: Query<(&WindowId, &crate::windows::Frame)>,
) {
    let world = online.world();
    let allowed = frames
        .iter()
        .any(|(id, f)| *id == WindowId::Raid && !f.minimized())
        && !typing.has(Holder::Rebinding)
        && !typing.has(Holder::Login)
        && !typing.has(Holder::CharacterCreate)
        && !typing.has(Holder::Script);
    let ours = focus.get().is_some_and(|e| fields.contains(e));
    let active = |field: &Field, identity: &Identity| {
        allowed
            && current(identity, field.0, &choice, world)
            && available(field.0, identity.member.as_deref(), world, &shown)
    };
    if ours
        && focus
            .get()
            .and_then(|e| fields.get(e).ok())
            .is_none_or(|(_, f, i, _)| !active(f, i))
    {
        focus.clear();
    }
    if mouse.just_pressed(MouseButton::Left) {
        if let Some((e, _, _, _)) = fields
            .iter()
            .find(|(_, f, i, press)| **press == Interaction::Pressed && active(f, i))
        {
            focus.set(e, FocusCause::Pressed);
        } else if ours {
            focus.clear();
        }
    }
    typing.set(
        Holder::Raid,
        focus.get().is_some_and(|e| fields.contains(e)),
    );
    if typing.has(Holder::Raid) {
        typing.composing = false;
        typing.set(Holder::Quantity, false);
    }
}
fn buttons(
    (online, outbox): (Res<OnlineState>, ResMut<Outbox>),
    choice: Res<RaidChoice>,
    shown: Res<Shown>,
    actions: crate::clicks::Clicks<EditAction>,
    editors: Query<(&Field, &Identity, &EditableText)>,
    (mut chat, mut asks): (ResMut<crate::chat::ChatState>, ResMut<Asks>),
    messages: Option<Res<super::Messages>>,
) {
    let world = online.world();
    if let Some(asked) = asks.take::<Asked>()
        && world.raid().is_some()
    {
        match asked {
            Asked::Loot(choice) => {
                let _ = outbox.post(world, |stamp| {
                    ClientCommand::Raid(stamp.on(RaidCommand::SetLootType { choice }))
                });
            }
            Asked::Looter(allowed) => RaidAction::Looter(allowed).submit(
                choice.0.as_deref(),
                world,
                &outbox,
                Some(&mut chat),
                messages.as_deref(),
            ),
            Asked::InvalidLoot { single_digit } => {
                if !single_digit || !world.leads_raid() {
                    loot_feedback(world, &mut chat, messages.as_deref(), 5094);
                }
            }
        }
    }
    for action in actions.iter() {
        let Some((_, identity, edit)) = editors.iter().find(|(field, _, _)| field.0 == *action)
        else {
            continue;
        };
        if !current(identity, *action, &choice, world)
            || !available(*action, identity.member.as_deref(), world, &shown)
        {
            continue;
        }
        let text = edit.value().to_string();
        // Native Update controls require a changed draft.
        if text == identity.received.as_deref().unwrap_or_default() {
            continue;
        }
        if !valid(*action, &text) {
            continue;
        }
        let command = match action {
            EditAction::Motd => RaidCommand::SetMotd { text },
            EditAction::Note => RaidCommand::SetNote {
                name: identity.member.clone().unwrap_or_default(),
                text,
            },
        };
        let _ = outbox.post(world, |stamp| ClientCommand::Raid(stamp.on(command)));
    }
}
type RaidLabels<'w, 's> =
    Query<'w, 's, (&'static mut Text, Has<Mode>), Or<(With<Mode>, With<Viewer>)>>;

fn show(online: Res<OnlineState>, mut words: RaidLabels) {
    let raid = online.world().raid();
    for (mut text, mode) in &mut words {
        let value = if mode {
            raid.and_then(|r| r.loot_type)
                .map(|v| v.to_string())
                .unwrap_or_default()
        } else {
            raid.and_then(|r| r.motd.clone()).unwrap_or_default()
        };
        if text.0 != value {
            text.0 = value;
        }
    }
}

/// Titanium shows the leader's editor or the member's viewer, never both.
fn motd_surface(online: Res<OnlineState>, mut surfaces: Query<(&MotdSurface, &mut Node)>) {
    let editor = surfaces
        .iter()
        .any(|(surface, _)| *surface == MotdSurface::Editor);
    let viewer = surfaces
        .iter()
        .any(|(surface, _)| *surface == MotdSurface::Viewer);
    let leader = online.world().leads_raid();
    for (surface, mut node) in &mut surfaces {
        // A custom skin with only one control retains a readable MOTD. The
        // existing authority checks still prevent a member editing or sending.
        let visible = match surface {
            MotdSurface::Editor => leader || !viewer,
            MotdSurface::Viewer => !leader || !editor,
        };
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
pub(crate) type Editors<'w, 's> = Query<
    'w,
    's,
    (&'static Field, &'static Identity, &'static mut EditableText),
    Without<crate::dialogs::note::Field>,
>;

/// Fill the actual editor; sending still requires the native Update button.
pub(crate) fn set(
    online: &OnlineState,
    shown: &Shown,
    admission: u64,
    member: Option<&str>,
    text: &str,
    editors: &mut Editors,
) -> Result<(), &'static str> {
    let field = if member.is_some() {
        EditAction::Note
    } else {
        EditAction::Motd
    };
    let world = online.world();
    if world.session_id() != Some(admission)
        || !available(field, member, world, shown)
        || !valid(field, text)
    {
        return Err("Open your raid as its leader and use the current admission and bounded text");
    }
    let (_, identity, mut edit) = editors
        .iter_mut()
        .find(|(f, _, _)| f.0 == field)
        .ok_or("Raid editor is unavailable")?;
    if identity.admission != Some(admission)
        || identity.revision != world.raid_revision()
        || identity.member.as_deref() != member
    {
        return Err("The selected raid member or roster changed");
    }
    edit.editor_mut().set_text(text);
    Ok(())
}
/// Current editor eligibility, shared by the authored button's appearance.
pub(super) fn update_enabled(
    field: EditAction,
    identity: &Identity,
    text: &str,
    choice: &RaidChoice,
    world: &ClientWorld,
    shown: &Shown,
) -> bool {
    current(identity, field, choice, world)
        && available(field, identity.member.as_deref(), world, shown)
        && valid(field, text)
        && text != identity.received.as_deref().unwrap_or_default()
}

pub(crate) fn install(app: &mut App) {
    super::controls::install(app);
    app.init_resource::<InputFocus>();
    app.add_systems(Update, focus.in_set(Keyboard::Claims(Holder::Raid)))
        .add_systems(
            Update,
            (buttons, follow)
                .chain()
                .after(super::buttons)
                .in_set(crate::Slot::Buttons),
        )
        .add_systems(Update, (show, motd_surface).in_set(crate::Slot::Fill));
}

ask!(Asked, Replaces, SessionEnds, TheirWorld);

/// The raid loot commands.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let asked = Asked::typed(line.text)?;
    Some(line.ask(asked))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls_base::Button;
    use crate::online::testing;
    use bevy::ecs::system::RunSystemOnce;
    use eq_client_core::{
        WorldEvent,
        raid::{RaidMember, RaidUpdate},
    };

    fn setup() -> (App, std::sync::mpsc::Receiver<ClientCommand>, Entity) {
        let mut app = crate::testing::app();
        let (send, recv) = std::sync::mpsc::sync_channel(16);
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
                    group: None,
                    class: 2,
                    level: 10,
                    group_leader: false,
                })),
            ],
        );
        let revision = online.world().raid_revision();
        app.insert_resource(online)
            .insert_resource(Outbox::new(Some(send)))
            .init_resource::<Shown>()
            .init_resource::<crate::chat::ChatState>()
            .init_resource::<eq_client_state::asks::Asks>()
            .insert_resource(RaidChoice(Some("Friend".into()), Some((Some(1), revision))))
            .add_systems(Update, (buttons, follow).chain());
        app.world_mut().resource_mut::<Shown>().open(WindowId::Raid);
        app.world_mut().spawn((
            Field(EditAction::Motd),
            Identity::default(),
            EditableText::new(""),
        ));
        app.world_mut().spawn((
            Field(EditAction::Note),
            Identity::default(),
            EditableText::new(""),
        ));
        let update = app
            .world_mut()
            .spawn((Button, Interaction::None, EditAction::Note))
            .id();
        app.update();
        (app, recv, update)
    }
    fn fill(
        app: &mut App,
        admission: u64,
        member: Option<&str>,
        text: &str,
    ) -> Result<(), &'static str> {
        let member = member.map(str::to_owned);
        let text = text.to_owned();
        app.world_mut()
            .run_system_once(
                move |online: Res<OnlineState>, shown: Res<Shown>, mut fields: Editors| {
                    set(
                        &online,
                        &shown,
                        admission,
                        member.as_deref(),
                        &text,
                        &mut fields,
                    )
                },
            )
            .unwrap()
    }
    #[test]
    fn native_raid_loot_slash_commands_use_the_selected_row_not_arguments() {
        assert_eq!(
            Asked::typed("/setloottype 3"),
            Some(Asked::Loot(LootType::Selected))
        );
        for invalid in [
            "/setloottype",
            "/setloottype 4",
            "/setloottype 03",
            "/setloottype 1 extra",
        ] {
            assert!(matches!(
                Asked::typed(invalid),
                Some(Asked::InvalidLoot { .. })
            ));
        }
        let (mut app, recv, _) = setup();
        crate::chat::commands::testing::request_in(&mut app, "/addraidlooter Other")
            .unwrap()
            .unwrap();
        app.update();
        assert!(
            matches!(recv.try_recv(), Ok(ClientCommand::Raid(s)) if s.command == RaidCommand::SetLooter { name: "Friend".into(), allowed: true })
        );
        assert_eq!(LootRule::at(0), Some(LootType::Leader));
        assert_eq!(LootRule::at(2), Some(LootType::Selected));
        assert_eq!(LootRule::at(3), None);
    }
    #[test]
    fn raid_loot_menu_preserves_authored_labels_and_keeps_unknown_received_modes_unselected() {
        use crate::skinned::Chooses;
        let labels = LootRule.listed(&[
            "First".into(),
            "Second".into(),
            "Third".into(),
            "Extra".into(),
        ]);
        assert_eq!(labels, ["First", "Second", "Third"]);
        assert_eq!(
            LootRule.listed(&["Custom".into(), " ".into()]),
            ["Custom", "2", "3"]
        );
        let mut raid = eq_client_core::world::Raid::default();
        assert_eq!(loot_label(&raid, &labels), None);
        for mode in [0, 4, u32::MAX] {
            raid.loot_type = Some(mode);
            assert_eq!(loot_label(&raid, &labels), None);
        }
        raid.loot_type = Some(2);
        assert_eq!(loot_label(&raid, &labels).as_deref(), Some("Second"));
        raid.requested_loot_type = Some(LootType::Selected);
        assert_eq!(loot_label(&raid, &labels).as_deref(), Some("Third"));
        assert_eq!(raid.loot_type, Some(2));
    }

    #[test]
    fn missing_looter_buttons_do_not_enqueue_an_empty_member_or_invent_words() {
        use crate::chat::ChatState;
        use eq_client_core::chat::ChatTab;
        let (mut app, recv, _) = setup();
        app.world_mut().resource_mut::<RaidChoice>().0 = None;
        app.add_systems(Update, super::super::buttons.before(buttons));
        let add = app
            .world_mut()
            .spawn((Button, Interaction::None, RaidAction::Looter(true)))
            .id();
        let remove = app
            .world_mut()
            .spawn((Button, Interaction::None, RaidAction::Looter(false)))
            .id();
        app.update();
        crate::clicks::testing::click(&mut app, add);
        app.insert_resource(super::super::Messages::parse(
            "EQST0002\n0 2\n5095 add\n5096 remove\n",
        ));
        crate::clicks::testing::click(&mut app, add);
        crate::clicks::testing::click(&mut app, remove);
        let chat = app.world().resource::<ChatState>();
        let lines = chat
            .history
            .lines(ChatTab::System)
            .into_iter()
            .map(|(_, line)| line.message.text.as_str())
            .collect::<Vec<_>>();
        assert_eq!(lines, ["add", "remove"]);
        assert!(recv.try_recv().is_err());
    }

    #[test]
    fn missing_looters_and_invalid_modes_give_only_the_installed_local_feedback() {
        use crate::chat::ChatState;
        use eq_client_core::chat::ChatTab;
        let (mut app, recv, _) = setup();
        app.insert_resource(super::super::Messages::parse(
            "EQST0002\n0 3\n5094 mode\n5095 add\n5096 remove\n",
        ));
        app.world_mut().resource_mut::<RaidChoice>().0 = None;
        let ask = |app: &mut App, line: &str| {
            crate::chat::commands::testing::request_in(app, line)
                .unwrap()
                .unwrap();
            app.update();
        };
        for line in [
            "/addraidlooter Friend",
            "/removeraidlooter",
            "/setloottype",
            "/setloottype x",
            "/setloottype 03",
            "/setloottype 4",
            "/setloottype 0",
        ] {
            ask(&mut app, line);
        }
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Raid(RaidUpdate::Leader {
                name: "Friend".into(),
            })],
        );
        ask(&mut app, "/setloottype 4");
        testing::enter_with(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            2,
            testing::player(7),
            None,
            Vec::new(),
        );
        ask(&mut app, "/setloottype x");
        ask(&mut app, "/removeraidlooter");
        assert!(recv.try_recv().is_err());
        let chat = app.world().resource::<ChatState>();
        let lines = chat
            .history
            .lines(ChatTab::System)
            .into_iter()
            .map(|(_, line)| line.message.text.as_str())
            .collect::<Vec<_>>();
        assert_eq!(lines, ["add", "remove", "mode", "mode", "mode", "mode"]);
    }

    #[test]
    fn raid_editor_fill_is_a_draft_until_the_real_update_button_is_pressed() {
        let (mut app, recv, update) = setup();
        fill(&mut app, 1, Some("Friend"), "Healer").unwrap();
        app.update();
        assert!(recv.try_recv().is_err());
        crate::clicks::testing::click(&mut app, update);
        assert!(
            matches!(recv.try_recv(), Ok(ClientCommand::Raid(s)) if s.command == RaidCommand::SetNote { name: "Friend".into(), text: "Healer".into() })
        );
        assert_eq!(
            app.world()
                .resource::<OnlineState>()
                .world()
                .raid()
                .unwrap()
                .note("Friend"),
            None
        );
    }
    #[test]
    fn raid_editors_refuse_stale_admission_wrong_member_and_native_byte_overflow() {
        let (mut app, recv, _) = setup();
        for (admission, member, text) in [
            (2, Some("Friend"), "Text"),
            (1, Some("Other"), "Text"),
            (1, Some("Friend"), "bad\0text"),
        ] {
            assert!(fill(&mut app, admission, member, text).is_err());
        }
        assert!(fill(&mut app, 1, Some("Friend"), &"é".repeat(32)).is_err());
        assert!(fill(&mut app, 1, None, &"x".repeat(1024)).is_err());
        fill(&mut app, 1, None, &"x".repeat(1023)).unwrap();
        assert!(recv.try_recv().is_err());
    }
    #[test]
    fn a_replaced_roster_cannot_send_the_previous_notes_pending_click() {
        let (mut app, recv, update) = setup();
        fill(&mut app, 1, Some("Friend"), "Old note").unwrap();
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Raid(RaidUpdate::Created {
                leader: "Example".into(),
            })],
        );
        assert!(fill(&mut app, 1, Some("Friend"), "Stale").is_err());
        crate::clicks::testing::click(&mut app, update);
        assert!(recv.try_recv().is_err());
        assert_eq!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .history
                .lines(eq_client_core::chat::ChatTab::System)
                .len(),
            0
        );
    }
    #[test]
    fn raid_editing_requires_current_leader_and_offered_raid_capability() {
        let (mut app, recv, update) = setup();
        testing::news(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            [WorldEvent::Raid(RaidUpdate::Leader {
                name: "Friend".into(),
            })],
        );
        assert!(fill(&mut app, 1, None, "Not leader").is_err());
        assert!(
            !crate::outbox::Needs::RaidLeader
                .offered(app.world().resource::<OnlineState>().world())
        );
        testing::enter_with(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            2,
            testing::player(7),
            None,
            Vec::new(),
        );
        assert!(fill(&mut app, 2, None, "Held").is_err());
        crate::clicks::testing::click(&mut app, update);
        assert!(recv.try_recv().is_err());
        assert_eq!(
            app.world()
                .resource::<crate::chat::ChatState>()
                .history
                .lines(eq_client_core::chat::ChatTab::System)
                .len(),
            0
        );
        let mut typing = crate::keys::Typing::default();
        typing.set(Holder::Raid, true);
        assert!(!typing.gameplay_available());
    }
}
