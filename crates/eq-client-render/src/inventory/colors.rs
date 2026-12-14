//! Per-storage-slot bag tints; presentation choices never send inventory commands.
use super::InventoryState;
use crate::theme::{self, Size};
use bevy::{prelude::*, window::PrimaryWindow};
use eq_client_core::inventory::InventorySlot;
use std::collections::BTreeMap;

/// The tip on an empty place past a bag's size. The place still takes items:
/// the original client reaches it with skins that name bag slots directly.
pub(crate) const EXTRA_SLOT_HELP: &str = "Past this bag's size";

pub(crate) fn warning_tint([r, g, b]: [u8; 3]) -> BackgroundColor {
    BackgroundColor(Color::srgba_u8(r, g, b, 150))
}

const PALETTE: [[f32; 3]; 8] = [
    [0.065, 0.080, 0.095],
    [0.105, 0.120, 0.135],
    [0.075, 0.13, 0.20],
    [0.075, 0.16, 0.12],
    [0.18, 0.13, 0.065],
    [0.17, 0.08, 0.09],
    [0.135, 0.09, 0.18],
    [0.065, 0.16, 0.17],
];

#[derive(Default)]
pub(super) struct Colors {
    slots: BTreeMap<InventorySlot, usize>,
    picker: Option<InventorySlot>,
}

impl Colors {
    pub fn tint(&self, slot: InventorySlot) -> Color {
        let default = usize::from(slot.0.rem_euclid(2) != 0);
        let index = self.slots.get(&slot).copied().unwrap_or(default);
        let [r, g, b] = PALETTE[index];
        Color::srgb(r, g, b)
    }
}

#[derive(Component)]
pub(crate) enum Action {
    Toggle(InventorySlot),
    Set(InventorySlot, usize),
}

/// Adds a swatch button and its compact palette beside the bag icon.
pub(super) fn controls(parent: &mut ChildSpawnerCommands, colors: &Colors, slot: InventorySlot) {
    parent
        .spawn((
            Button,
            Action::Toggle(slot),
            Node {
                width: px(22),
                height: px(22),
                border: UiRect::all(px(1)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(colors.tint(slot)),
            BorderColor::all(theme::EDGE_LIGHT),
        ))
        .with_children(|button| {
            theme::label(button, "+", Size::Label);
            if colors.picker != Some(slot) {
                return;
            }
            button
                .spawn((
                    GlobalZIndex(50),
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(0),
                        top: px(26),
                        display: Display::Grid,
                        grid_template_columns: RepeatedGridTrack::px(4, 24.0),
                        padding: UiRect::all(px(5)),
                        column_gap: px(4),
                        row_gap: px(4),
                        ..default()
                    },
                    BackgroundColor(theme::PANEL),
                ))
                .with_children(|palette| {
                    for (index, [r, g, b]) in PALETTE.iter().copied().enumerate() {
                        palette.spawn((
                            Button,
                            Action::Set(slot, index),
                            Node {
                                width: px(24),
                                height: px(24),
                                border: UiRect::all(px(1)),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(r, g, b)),
                            BorderColor::all(theme::EDGE_LIGHT),
                        ));
                    }
                });
        });
}

/// Changes only the selected bag group's visual tint and invalidates its layout.
pub(crate) fn input(
    mut state: ResMut<InventoryState>,
    shown: Res<crate::windows::Shown>,
    actions: crate::clicks::Clicks<Action>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    if !shown.is_open(crate::windows::WindowId::Inventory)
        || !windows.single().is_ok_and(|window| window.focused)
    {
        return;
    }
    // Resolve a swatch before its parent toggle if both report a click.
    let pressed: Vec<_> = actions.iter().collect();
    let action = pressed
        .iter()
        .find(|action| matches!(action, Action::Set(..)))
        .copied()
        .or_else(|| pressed.first().copied());
    if let Some(action) = action {
        match *action {
            Action::Toggle(slot) => {
                state.colors.picker = (state.colors.picker != Some(slot)).then_some(slot);
            }
            Action::Set(slot, index) if index < PALETTE.len() => {
                state.colors.slots.insert(slot, index);
                state.colors.picker = None;
            }
            Action::Set(..) => return,
        }
        state.revision = state.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_press_changes_only_its_group_and_closes_popup() {
        let mut app = App::new();
        app.init_resource::<InventoryState>()
            .init_resource::<crate::windows::Shown>()
            .add_systems(Update, input);
        crate::clicks::testing::install(&mut app);
        app.world_mut()
            .resource_mut::<crate::windows::Shown>()
            .open(crate::windows::WindowId::Inventory);
        app.world_mut().spawn((
            Window {
                focused: true,
                ..default()
            },
            PrimaryWindow,
        ));
        let slot = InventorySlot(22);
        let toggle = app
            .world_mut()
            .spawn((Interaction::None, Action::Toggle(slot)))
            .id();
        crate::clicks::testing::click(&mut app, toggle);
        let original_other = app
            .world()
            .resource::<InventoryState>()
            .colors
            .tint(InventorySlot(23));
        assert_eq!(
            app.world().resource::<InventoryState>().colors.picker,
            Some(slot)
        );
        let swatch = app
            .world_mut()
            .spawn((Interaction::None, Action::Set(slot, 3)))
            .id();
        crate::clicks::testing::click(&mut app, swatch);
        let state = app.world().resource::<InventoryState>();
        assert_eq!(state.colors.picker, None);
        assert_eq!(state.colors.tint(slot), Color::srgb(0.075, 0.16, 0.12));
        assert_eq!(state.colors.tint(InventorySlot(23)), original_other);
    }
}
