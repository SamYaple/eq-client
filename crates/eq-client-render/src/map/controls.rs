//! Map search and watch controls share normal keyboard, click and scrolling rules.
use super::{
    MapView, entities, landmarks,
    panel::{OpenPanel, Panel},
    travel,
    watch::WatchState,
};
use crate::changes::Show;
use crate::controls_base::{Button, Interaction};
use crate::keys::Holder;
use crate::{
    keys::{Typing, search},
    online::OnlineState,
    theme,
    tooltip::Tooltip,
    windows::{self, Shown, WindowId},
};
use bevy::{
    clipboard::{Clipboard, ClipboardRead},
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};

#[derive(Component)]
pub(crate) enum Control {
    ClearSearch,
    WatchQuery,
    WatchSelected,
    ToggleList,
    Pack { id: String, admission: Option<u64> },
    Remove(String),
}

#[derive(Component)]
pub(crate) enum Label {
    Search,
    Watches,
    Alert,
    SelectedWatch,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearchBox {
    Names,
    Landmark,
    Zones,
}

#[derive(Component)]
pub(crate) struct WatchList;

/// Claim text input before chat sees the same frame's keys. Clicking elsewhere
/// or closing the map releases it.
pub(crate) fn focus(
    mouse: Res<ButtonInput<MouseButton>>,
    shown: Res<Shown>,
    boxes: Query<(&Interaction, &SearchBox)>,
    mut view: ResMut<MapView>,
    mut typing: ResMut<Typing>,
) {
    if !shown.displayed(WindowId::Map) || boxes.is_empty() {
        typing.set(Holder::MapSearch, false);
        return;
    }
    if mouse.any_just_pressed([MouseButton::Left, MouseButton::Right]) {
        let field = boxes.iter().find_map(|(interaction, field)| {
            (*interaction == Interaction::Pressed).then_some(*field)
        });
        typing.set(Holder::MapSearch, field.is_some());
        if let Some(field) = field {
            view.field = field;
            typing.composing = false;
            typing.set(Holder::Quantity, false);
        }
    }
}

/// Edits only the local search; Enter leaves it visible, Escape leaves typing.
pub(crate) fn input(
    mut keyboard: MessageReader<KeyboardInput>,
    mut typing: ResMut<Typing>,
    mut view: ResMut<MapView>,
    (mut landmarks, mut travel): (ResMut<landmarks::Landmarks>, ResMut<travel::Travel>),
    keys: Res<ButtonInput<Key>>,
    mut clipboard: Option<ResMut<Clipboard>>,
    mut pending: Local<(Option<SearchBox>, Option<ClipboardRead>)>,
) {
    if !typing.has(Holder::MapSearch) || typing.spell_search_claimed {
        keyboard.clear();
        *pending = default();
        return;
    }
    if pending.0 != Some(view.field) {
        *pending = (Some(view.field), None);
    }
    let events: Vec<_> = keyboard
        .read_with_id()
        .filter(|(_, id)| !typing.spell_search_captured(*id))
        .map(|(event, _)| event.clone())
        .collect();
    let field = match view.field {
        SearchBox::Names => &mut view.query,
        SearchBox::Landmark => &mut landmarks.draft,
        SearchBox::Zones => &mut travel.query,
    };
    if let Some(finish) = search::edit(
        field,
        &events,
        &keys,
        clipboard.as_deref_mut(),
        &mut pending.1,
    ) {
        typing.set(Holder::MapSearch, false);
        typing.take_escape_if(finish == search::Finish::Escape);
    }
}

/// Search and watch buttons never use the game outbox.
pub(crate) fn actions(
    clicks: crate::clicks::Clicks<Control>,
    mut view: ResMut<MapView>,
    online: Res<OnlineState>,
    mut watches: ResMut<WatchState>,
    mut open: ResMut<OpenPanel>,
) {
    for action in clicks.iter() {
        match action {
            Control::ClearSearch => view.query.clear(),
            Control::WatchQuery => watches.add(&view.query),
            Control::WatchSelected => {
                if let Some(entity) = entities::selected(online.world(), &view) {
                    if watches.names.contains(entity.name) {
                        watches.remove(entity.name);
                    } else {
                        watches.add(entity.name);
                    }
                }
            }
            Control::ToggleList => open.toggle(Panel::Tracked),
            Control::Pack { id, admission } => {
                if open.is(Panel::Tracked)
                    && *admission == view.admission
                    && *admission == online.world().session_id()
                {
                    view.toggle_pack(id);
                }
            }
            Control::Remove(name) => watches.remove(name),
        }
    }
}

pub(crate) struct DrawnList {
    entity: Entity,
    names: eq_client_core::maps::Watches,
    admission: Option<u64>,
    zone: Option<String>,
    hidden: std::collections::BTreeSet<String>,
}

/// Update compact labels and rebuild the shared list only when its contents change.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(crate) fn update(
    mut commands: Commands,
    view: Res<MapView>,
    (watches, open): (Res<WatchState>, Res<OpenPanel>),
    online: Res<OnlineState>,
    typing: Res<Typing>,
    mut labels: Query<(&Label, &mut Text, &mut Node)>,
    mut lists: Query<(Entity, &mut Node), (With<WatchList>, Without<Label>)>,
    mut drawn: Local<Option<DrawnList>>,
) {
    for (kind, mut text, mut node) in &mut labels {
        let wanted = match kind {
            Label::Search => {
                let active = typing.has(Holder::MapSearch) && view.field == SearchBox::Names;
                if view.query.is_empty() && !active {
                    "Search names...".to_owned()
                } else {
                    format!("{}{}", view.query, if active { "|" } else { "" })
                }
            }
            Label::Watches if view.pack_ids().next().is_some() => "Packs + Tracked".into(),
            Label::Watches => format!("Tracked ({})", watches.names.names().count()),
            Label::Alert => watches.last_alert.clone(),
            Label::SelectedWatch => if entities::selected(online.world(), &view)
                .is_some_and(|entity| watches.names.contains(entity.name))
            {
                "Untrack"
            } else {
                "Track"
            }
            .to_owned(),
        };
        if text.0 != wanted {
            text.0 = wanted;
        }
        if matches!(kind, Label::Alert) {
            let display = if text.0.is_empty() {
                Display::None
            } else {
                Display::Flex
            };
            if node.display != display {
                node.display = display;
            }
        }
    }
    let Ok((list, mut node)) = lists.single_mut() else {
        return;
    };
    node.show(open.is(Panel::Tracked));
    if drawn.as_ref().is_some_and(|old| {
        old.entity == list
            && old.names == watches.names
            && old.admission == view.admission
            && old.zone.as_ref() == view.zone.as_ref().map(|(name, _)| name)
            && old.hidden == view.hidden_packs
    }) {
        return;
    }
    commands
        .entity(list)
        .despawn_children()
        .with_children(|panel| {
            for id in view.pack_ids() {
                let action = if view.hidden_packs.contains(id) {
                    "Show"
                } else {
                    "Hide"
                };
                panel.spawn((
                    Control::Pack {
                        id: id.to_owned(),
                        admission: view.admission,
                    },
                    button(&format!("{action} {id}")),
                ));
            }
            panel.spawn(theme::text(
                "Exact names · click to remove",
                theme::Size::Small,
                theme::INK,
            ));
            if watches.names.names().next().is_none() {
                panel.spawn(theme::text(
                    "Inspect an entity and choose Track,\nor type a full name and Track name.",
                    theme::Size::Small,
                    theme::INK,
                ));
            }
            for name in watches.names.names() {
                panel.spawn((
                    Control::Remove(name.to_owned()),
                    button(&format!("× {name}")),
                ));
            }
        });
    *drawn = Some(DrawnList {
        entity: list,
        names: watches.names.clone(),
        admission: view.admission,
        hidden: view.hidden_packs.clone(),
        zone: view.zone.as_ref().map(|(name, _)| name.clone()),
    });
}

pub(super) fn button(label: &str) -> impl Bundle {
    (
        Button,
        theme::text(label, theme::Size::Small, theme::INK_BRIGHT),
        Node {
            padding: UiRect::axes(px(6), px(4)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(theme::BUTTON),
    )
}

pub(crate) fn chrome(parent: &mut ChildSpawnerCommands) {
    super::presentation::chrome(parent);
    landmarks::chrome(parent);
    travel::chrome(parent);
    parent.spawn((Node { position_type: PositionType::Absolute, left: px(6), right: px(6), top: px(6),
        column_gap: px(4), padding: UiRect::all(px(4)), ..default() },
        windows::KeepsPress, BackgroundColor(theme::SCRIM), ZIndex(10))).with_children(|row| {
        row.spawn((SearchBox::Names, Label::Search, button("Search names..."),
            Tooltip("Case-insensitive name search. Non-matches are dimmed. Enter finishes; Delete clears.".into())))
            .insert(Node { flex_grow: 1.0, min_width: px(40), padding: UiRect::all(px(4)), overflow: Overflow::clip(), ..default() });
        row.spawn((Control::ClearSearch, button("Clear")));
        row.spawn((Control::WatchQuery, button("Track name"), Tooltip("Track this exact displayed name and alert on appearances, even when currently absent.".into())));
        row.spawn((Control::ToggleList, Label::Watches, button("Tracked (0)")));
        super::presentation::outline_button(row);
    });
    parent.spawn((
        WatchList,
        windows::KeepsPress,
        windows::pointer::TakesWheel,
        ScrollPosition::default(),
        Node {
            position_type: PositionType::Absolute,
            right: px(6),
            top: px(74),
            width: px(260),
            max_height: percent(50),
            flex_direction: FlexDirection::Column,
            row_gap: px(3),
            padding: UiRect::all(px(6)),
            overflow: Overflow::scroll_y(),
            display: Display::None,
            ..default()
        },
        BackgroundColor(theme::SCRIM),
        ZIndex(15),
    ));
    parent.spawn((
        Label::Alert,
        BackgroundColor(theme::SCRIM),
        theme::text("", theme::Size::Small, theme::INK_WARM),
        Node {
            position_type: PositionType::Absolute,
            left: px(6),
            right: px(6),
            top: px(122),
            padding: UiRect::all(px(3)),
            ..default()
        },
        ZIndex(10),
        bevy::ui::FocusPolicy::Pass,
    ));
    parent
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(6),
                top: px(107),
                column_gap: px(6),
                ..default()
            },
            BackgroundColor(theme::SCRIM),
            ZIndex(10),
            bevy::ui::FocusPolicy::Pass,
        ))
        .with_children(|row| {
            row.spawn(theme::text("PC", theme::Size::Small, entities::PLAYER));
            for (name, con) in [
                ("NPC: green", eq_client_core::combat::ConColor::Green),
                ("blue", eq_client_core::combat::ConColor::Blue),
                ("white", eq_client_core::combat::ConColor::White),
                ("yellow", eq_client_core::combat::ConColor::Yellow),
                ("red", eq_client_core::combat::ConColor::Red),
            ] {
                row.spawn(theme::text(name, theme::Size::Small, theme::con(Some(con))));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_frame_paste_shortcut_never_inserts_a_literal_v() {
        use bevy::input::ButtonState;
        let mut app = crate::testing::app();
        app.add_message::<KeyboardInput>()
            .init_resource::<ButtonInput<Key>>()
            .add_systems(Update, input);
        app.world_mut()
            .resource_mut::<Typing>()
            .set(Holder::MapSearch, true);
        for (logical_key, state, text) in [
            (Key::Control, ButtonState::Pressed, None),
            (Key::Character("v".into()), ButtonState::Pressed, Some("v")),
            (Key::Control, ButtonState::Released, None),
        ] {
            app.world_mut().write_message(KeyboardInput {
                logical_key,
                state,
                text: text.map(Into::into),
                key_code: KeyCode::KeyV,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        app.update();
        assert_eq!(app.world().resource::<MapView>().query, "");
        let mut query = "x".repeat(126);
        search::append(&mut query, "\n\ré雪");
        assert_eq!(query.len(), 128);
        assert!(query.ends_with('é'));
    }

    #[test]
    fn search_owns_text_and_escape_without_starting_chat_or_game_actions() {
        let mut app = crate::testing::app();
        app.add_message::<KeyboardInput>()
            .init_resource::<ButtonInput<Key>>()
            .add_systems(
                Update,
                (
                    crate::chat::input.in_set(crate::keys::Keyboard::Line),
                    input,
                )
                    .chain(),
            );
        app.world_mut()
            .resource_mut::<Typing>()
            .set(Holder::MapSearch, true);
        let event = |logical_key, text: Option<&str>| KeyboardInput {
            key_code: KeyCode::KeyG,
            logical_key,
            text: text.map(Into::into),
            state: bevy::input::ButtonState::Pressed,
            repeat: false,
            window: Entity::PLACEHOLDER,
        };
        app.world_mut()
            .write_message(event(Key::Character("guard".into()), Some("guard")));
        app.update();
        assert_eq!(app.world().resource::<MapView>().query, "guard");
        assert!(!app.world().resource::<Typing>().composing);
        assert_eq!(app.world().resource::<crate::chat::ChatState>().draft(), "");
        app.world_mut().write_message(event(Key::Escape, None));
        app.update();
        let typing = app.world().resource::<Typing>();
        assert!(!typing.has(Holder::MapSearch) && typing.escape_taken());
        assert_eq!(app.world().resource::<MapView>().query, "guard");
    }

    #[test]
    fn each_search_box_takes_the_words_typed_in_it() {
        // An app: the keyboard's events, read into the box that has the focus.
        let mut app = crate::testing::app();
        app.add_message::<KeyboardInput>()
            .init_resource::<ButtonInput<Key>>()
            .add_systems(Update, input);
        app.world_mut()
            .resource_mut::<Typing>()
            .set(Holder::MapSearch, true);
        for (field, words) in [
            (SearchBox::Names, "guard"),
            (SearchBox::Landmark, "camp"),
            (SearchBox::Zones, "west"),
        ] {
            app.world_mut().resource_mut::<MapView>().field = field;
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::KeyG,
                logical_key: Key::Character(words.into()),
                text: Some(words.into()),
                state: bevy::input::ButtonState::Pressed,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
            app.update();
        }
        let world = app.world();
        assert_eq!(world.resource::<MapView>().query, "guard");
        assert_eq!(world.resource::<landmarks::Landmarks>().draft, "camp");
        assert_eq!(world.resource::<travel::Travel>().query, "west");
    }

    #[test]
    fn watch_buttons_add_exact_absent_names_and_remove_them() {
        let mut app = crate::testing::app();
        app.add_systems(Update, actions);
        app.world_mut().resource_mut::<MapView>().query = "a rare guard".into();
        let add = app
            .world_mut()
            .spawn((Control::WatchQuery, Interaction::None))
            .id();
        crate::clicks::testing::click(&mut app, add);
        assert!(
            app.world()
                .resource::<WatchState>()
                .names
                .contains("a_rare_guard001")
        );
        let remove = app
            .world_mut()
            .spawn((Control::Remove("a rare guard".into()), Interaction::None))
            .id();
        crate::clicks::testing::click(&mut app, remove);
        assert!(
            !app.world()
                .resource::<WatchState>()
                .names
                .contains("a_rare_guard002")
        );
    }
}
