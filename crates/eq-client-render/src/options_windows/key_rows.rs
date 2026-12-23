//! The Keyboard page's list of key assignments, which its drop-down filters.
use super::KeyFilter;
use crate::{
    controls_base::Button,
    keys::{Chord, KeyGroup, KeyMap},
    skinned::LIST_ROW_HEIGHT,
    theme,
};
use bevy::prelude::*;

/// The Keyboard page's list of key assignments, and the drop-down that
/// filters it.
pub(crate) const KEY_LIST: &str = "OKP_KeyboardAssignmentList";
pub(crate) const KEY_FILTER: &str = "OKP_KeyboardFilterCombobox";

/// The key list's rows, which follow the key filter.
#[derive(Component, Clone, Debug)]
pub(crate) struct KeyRows {
    /// Each column's width, from the left.
    columns: Vec<f32>,
    /// Whether the rows were filled yet.
    filled: bool,
    /// The key filter the rows were last filled for.
    filter: Option<String>,
}

impl KeyRows {
    pub(crate) const fn new(columns: Vec<f32>) -> Self {
        Self {
            columns,
            filled: false,
            filter: None,
        }
    }
}

/// Fills the key list with the keys the filter chooses, again whenever they
/// change.
pub(crate) fn fill(
    mut commands: Commands,
    filter: Res<KeyFilter>,
    keys: Res<KeyMap>,
    bindings: Res<crate::keys::bindings::Bindings>,
    messages: Option<Res<crate::hud::messages::Messages>>,
    mut lists: Query<(Entity, &mut KeyRows, Option<&Children>)>,
) {
    for (entity, mut rows, children) in &mut lists {
        let wanted = filter.0.clone();
        if rows.filled && rows.filter == wanted && !keys.is_changed() && !bindings.is_changed() {
            continue;
        }
        if let Some(children) = children {
            for child in children {
                commands.entity(*child).despawn();
            }
        }
        let group = wanted.as_deref().and_then(KeyGroup::named);
        for (act, chords) in keys.assignments() {
            if group.is_some_and(|group| act.group() != group) {
                continue;
            }
            let cells = [
                act.command_label(messages.as_deref()),
                chords[0].map(Chord::label).unwrap_or_default(),
                chords[1].map(Chord::label).unwrap_or_default(),
            ];
            let row = commands
                .spawn((
                    Node {
                        height: px(LIST_ROW_HEIGHT),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ChildOf(entity),
                ))
                .id();
            for (column, (mut words, width)) in cells.into_iter().zip(&rows.columns).enumerate() {
                let assignment = crate::keys::bindings::Assignment {
                    act,
                    slot: column.saturating_sub(1),
                };
                if column > 0 && bindings.active == Some(assignment) {
                    "Press key...".clone_into(&mut words);
                }
                let mut cell = commands.spawn((
                    crate::list_cells::cell(words, theme::INK_BRIGHT, *width, ()),
                    ChildOf(row),
                ));
                if column > 0 {
                    cell.insert((
                        Button,
                        assignment,
                        crate::tooltip::Tooltip(
                            "Click to assign a key. Escape cancels; Delete clears.".to_owned(),
                        ),
                    ));
                }
            }
        }
        rows.filled = true;
        rows.filter = wanted;
    }
}

impl KeyGroup {
    /// The group a key filter's choice names; None for "All" and for a
    /// name the client has no group for.
    pub(crate) fn named(choice: &str) -> Option<Self> {
        Some(match choice {
            "Movement" => Self::Movement,
            "Commands" => Self::Commands,
            "Spell casting" => Self::SpellCasting,
            "Target" => Self::Target,
            "Camera" => Self::Camera,
            "Chat" => Self::Chat,
            "UI" => Self::Ui,
            "Hotbar 1" => Self::Hotbar(1),
            "Hotbar 2" => Self::Hotbar(2),
            "Hotbar 3" => Self::Hotbar(3),
            "Hotbar 4" => Self::Hotbar(4),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests;
