//! The editable message on the local player's inspection.
use super::{OnlineState, Outbox, Shown, WindowId};
use crate::controls_base::Interaction;
use crate::keys::Holder;
use crate::profile_files::{CharacterProfile, Profile, Store, exact_name};
use bevy::{input_focus::InputFocus, prelude::*, text::EditableText};
use eq_client_core::{Capability, ClientCommand, inspection::InspectCommand};
use std::time::Instant;

const LIMIT: usize = 255;

#[derive(Component)]
#[require(crate::inventory::cursor::TextCursor)]
pub(crate) struct Field(pub u64);

pub(crate) fn field(parent: &mut ChildSpawnerCommands, admission: u64, value: &str) {
    parent.spawn((
        Field(admission),
        crate::skinned::SkinId {
            window: WindowId::PlayerInspection,
            id: "INSW_Edit".into(),
        },
        Interaction::default(),
        crate::windows::KeepsPress,
        bevy::ui_widgets::TextInput,
        EditableText {
            max_characters: Some(LIMIT),
            allow_newlines: true,
            visible_lines: Some(3.0),
            ..EditableText::new(value)
        },
        bevy::text::TextCursorStyle::default(),
        crate::theme::font(crate::theme::Size::Body),
        TextColor(crate::theme::INK_BRIGHT),
        BackgroundColor(crate::theme::WELL),
        Node {
            width: percent(100),
            min_height: px(55),
            padding: UiRect::all(px(4)),
            ..default()
        },
    ));
}

/// The wire field includes a terminating zero. Keep whole UTF-8 characters.
fn bounded(text: &str) -> &str {
    let text = text.split('\0').next().unwrap_or_default();
    text.split_at(text.floor_char_boundary(text.len().min(LIMIT)))
        .0
}

#[derive(Resource, Default)]
pub(crate) struct Notes {
    admission: Option<u64>,
    store: Store,
    saved: Option<String>,
    draft: Option<String>,
    told: bool,
}

impl AsMut<crate::profile_files::Store> for Notes {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.store
    }
}

impl Notes {
    fn load(
        &mut self,
        admission: u64,
        profile: Option<&CharacterProfile>,
        fallback: impl FnOnce() -> Option<String>,
        titanium: bool,
    ) {
        if self.admission == Some(admission) && self.store.profile.as_ref() == profile {
            return;
        }
        self.admission = Some(admission);
        self.store.profile = profile.cloned();
        self.draft = None;
        self.saved = self
            .store
            .profile
            .as_ref()
            .map(|profile| exact_name("inspect", profile))
            .and_then(|name| self.store.load(&name).ok().flatten())
            .or_else(fallback)
            .or_else(|| titanium.then(String::new))
            .map(|text| bounded(&text).to_owned());
        self.store
            .loaded_text(self.saved.clone().unwrap_or_default());
        self.told = false;
    }

    fn close(&mut self, now: Instant) {
        if let Some(text) = self.draft.take() {
            if let Some(profile) = &self.store.profile {
                self.store
                    .save(exact_name("inspect", profile), text.clone(), now);
            }
            if self.saved.as_ref() != Some(&text) {
                self.saved = Some(text);
                self.told = false;
            }
        }
    }
}

/// Load the saved note and tell each newly admitted session, including an empty Titanium note.
pub(crate) fn sync(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    (profile, settings): (Res<Profile>, Res<crate::ViewerSettings>),
    shown: Res<Shown>,
    mut editors: Query<(&Field, &mut EditableText), Changed<EditableText>>,
    mut notes: ResMut<Notes>,
    clock: crate::real_clock::RealClock,
) {
    let world = online.world();
    let now = clock.now();
    if !notes.store.loaded {
        notes.store.open(settings.0.settings_directory.as_ref());
    }
    notes.store.retry(now);
    let own = world
        .player_inspection()
        .filter(|v| world.is_player(v.report.player_id));
    if let Ok((field, mut edit)) = editors.single_mut()
        && Some(field.0) == notes.admission
    {
        let value = edit.value().to_string();
        let text = bounded(&value);
        if text != value {
            edit.editor_mut().set_text(text);
        }
        notes.draft = Some(text.to_owned());
    }
    if !shown.is_open(WindowId::PlayerInspection)
        || own.is_none_or(|v| Some(v.session_id) != notes.admission)
        || notes.store.profile.as_ref() != profile.key_ref()
    {
        notes.close(now);
    }
    let Some(admission) = world.session_id() else {
        return;
    };
    if !world.in_world() || !world.can(Capability::InspectAnswer) {
        return;
    }
    let titanium = crate::generations::dialect(world.generation()).inspect_note_read;
    notes.load(
        admission,
        profile.key_ref(),
        || {
            let (name, server) = profile.names()?;
            settings.0.official_settings()?.inspect_text(name, server)
        },
        titanium,
    );
    if !notes.told
        && let Some(note) = notes.saved.clone()
        && outbox
            .try_post(world, |stamp| {
                ClientCommand::Inspect(stamp.on(InspectCommand::SetNote { note: Some(note) }))
            })
            .is_ok()
    {
        notes.told = true;
    }
}

pub(crate) fn focus(
    mut typing: ResMut<crate::keys::Typing>,
    mut focus: ResMut<InputFocus>,
    fields: Query<(Entity, &Interaction), With<Field>>,
    shown: Res<Shown>,
    mouse: Res<ButtonInput<MouseButton>>,
) {
    let ours = focus.get().is_some_and(|e| fields.contains(e));
    if !shown.displayed(WindowId::PlayerInspection) {
        if ours {
            focus.clear();
        }
    } else if mouse.just_pressed(MouseButton::Left) {
        if let Some((e, _)) = fields.iter().find(|(_, i)| **i == Interaction::Pressed) {
            focus.set(e, bevy::input_focus::FocusCause::Pressed);
        } else if ours {
            focus.clear();
        }
    }
    typing.set(
        Holder::Inspect,
        focus.get().is_some_and(|e| fields.contains(e)),
    );
    if typing.has(Holder::Inspect) {
        typing.composing = false;
        typing.set(Holder::Quantity, false);
    }
}

pub(crate) fn set(
    online: &OnlineState,
    shown: &Shown,
    admission: u64,
    text: &str,
    editors: &mut Query<(&Field, &mut EditableText)>,
) -> Result<(), &'static str> {
    let world = online.world();
    if world.session_id() != Some(admission)
        || !shown.displayed(WindowId::PlayerInspection)
        || !world
            .player_inspection()
            .is_some_and(|v| v.session_id == admission && world.is_player(v.report.player_id))
    {
        return Err("Inspect your own character first");
    }
    let (field, mut edit) = editors
        .single_mut()
        .map_err(|_| "The inspection editor is unavailable")?;
    if field.0 != admission || bounded(text) != text {
        return Err("Invalid inspect message or admission");
    }
    edit.editor_mut().set_text(text);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(name: &str) -> CharacterProfile {
        CharacterProfile {
            character: name.into(),
            world: "Example".into(),
        }
    }

    #[test]
    fn missing_titanium_note_supplies_an_empty_reply_and_rearms_on_zone_entry() {
        let mut notes = Notes::default();
        notes.load(2, Some(&identity("One")), || None, true);
        assert_eq!(notes.saved.as_deref(), Some(""));
        notes.told = true;
        notes.load(
            2,
            Some(&identity("One")),
            || panic!("same admission reloaded"),
            true,
        );
        assert!(notes.told);
        notes.load(3, Some(&identity("One")), || None, true);
        assert!(!notes.told);
        assert_eq!(notes.saved.as_deref(), Some(""));
        notes.load(4, Some(&identity("One")), || None, false);
        assert_eq!(notes.saved, None);
    }

    #[test]
    fn close_persists_a_scoped_note_and_an_explicit_clear_overrides_import() {
        let directory =
            std::env::temp_dir().join(format!("eq-inspect-notes-{}", std::process::id()));
        let one = identity("One");
        let two = identity("Two");
        let now = Instant::now();
        let mut notes = Notes::default();
        notes.store.open(Some(&directory));
        notes.load(1, Some(&one), || Some("Original".into()), true);
        notes.draft = Some("Edited".into());
        assert_eq!(notes.saved.as_deref(), Some("Original"));
        notes.close(now);
        assert_eq!(
            std::fs::read_to_string(directory.join(exact_name("inspect", &one))).unwrap(),
            "Edited"
        );
        notes.load(2, Some(&two), || Some("Other".into()), true);
        assert_eq!(notes.saved.as_deref(), Some("Other"));
        notes.load(3, Some(&one), || Some("Original".into()), true);
        assert_eq!(notes.saved.as_deref(), Some("Edited"));
        notes.draft = Some(String::new());
        notes.close(now);
        let mut restarted = Notes::default();
        restarted.store.open(Some(&directory));
        restarted.load(4, Some(&one), || Some("Original".into()), true);
        assert_eq!(restarted.saved.as_deref(), Some(""));
        assert!(!directory.join(exact_name("inspect", &two)).exists());
        std::fs::remove_file(directory.join(exact_name("inspect", &one))).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn message_limit_keeps_utf8_whole_and_terminates_at_nul() {
        let ascii = "x".repeat(254);
        assert_eq!(bounded(&(ascii.clone() + "é")), ascii);
        assert_eq!(bounded("hello\0other"), "hello");
    }
}
