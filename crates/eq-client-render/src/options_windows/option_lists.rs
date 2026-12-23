//! The stock Options lists retain the coordinates, columns and scrollbar supplied by the skin.
use super::{
    color_picker::{Binding, Swatch},
    colors,
};
use crate::controls_base::{Button, Interaction};
use crate::{online::OnlineState, options::OptionsState, theme};
use bevy::prelude::*;
use eq_client_core::{
    GameDialect,
    chat_filters::{ChatFilters, kind_words, mode_words},
    filters::FilterCategory,
};

#[derive(Resource)]
pub(crate) struct Selection {
    pub(super) filter: FilterCategory,
    /// The filter whose choices the page's drop-down last opened with, which
    /// a choice from them sets.
    opened: Option<FilterCategory>,
    color: u8,
}

impl Selection {
    /// Opens the choices of the filter selected, and says which it is.
    pub(super) fn open_modes(&mut self) -> FilterCategory {
        self.opened = Some(self.filter);
        self.filter
    }

    /// The filter whose choices are open.
    pub(super) fn modes_filter(&self) -> FilterCategory {
        self.opened.unwrap_or(self.filter)
    }
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            filter: FilterCategory::Ooc,
            opened: None,
            color: 1,
        }
    }
}

#[derive(Component, Default)]
pub(crate) struct FilterRows(Option<GameDialect>, f32);
impl FilterRows {
    pub(super) fn new(columns: &[f32]) -> Self {
        Self(None, columns.first().copied().unwrap_or(150.0))
    }
}
#[derive(Component)]
pub(crate) struct FilterValue(FilterCategory);
#[derive(Component)]
pub(crate) struct ColorRows;
#[derive(Component)]
pub(crate) struct ColorSample(pub(crate) u8);
#[derive(Component)]
pub(crate) struct ChangeColor;

#[derive(Component, Clone, Copy)]
pub(crate) enum Row {
    Filter(FilterCategory),
    Color(u8),
}

fn row() -> Node {
    Node {
        width: percent(100),
        min_height: px(21),
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        column_gap: px(5),
        ..default()
    }
}

pub(crate) fn chat_rows(rows: &mut EntityCommands, columns: &[f32]) {
    rows.with_children(|list| {
        for (kind, name) in colors::chat_names() {
            list.spawn((
                Button,
                Row::Color(kind),
                Swatch::chat(kind),
                Node {
                    height: px(21),
                    ..row()
                },
                BackgroundColor(Color::NONE),
            ))
            .with_children(|ui| {
                ui.spawn((
                    theme::text(name, theme::Size::Small, theme::INK_BRIGHT),
                    TextLayout::no_wrap(),
                    bevy::ui::FocusPolicy::Pass,
                    Node {
                        width: px(columns.first().copied().unwrap_or(150.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                ));
                ui.spawn((
                    ColorSample(kind),
                    bevy::ui::FocusPolicy::Pass,
                    Node {
                        width: px(18),
                        height: px(18),
                        flex_shrink: 0.0,
                        border: UiRect::all(px(1)),
                        ..default()
                    },
                    BorderColor::all(theme::EDGE_LIGHT),
                    BackgroundColor(Color::BLACK),
                ));
            });
        }
    });
}

pub(crate) fn update(
    mut commands: Commands,
    (online, options): (Res<OnlineState>, Res<OptionsState>),
    mut selected: ResMut<Selection>,
    mut lists: Query<(Entity, &mut FilterRows)>,
    mut rows: Query<(&Row, &Interaction, &mut BackgroundColor)>,
    mut change: Query<&mut Swatch, With<ChangeColor>>,
    mut values: Query<(&FilterValue, &mut Text)>,
) {
    let dialect = online.world().generation();
    for (entity, mut last) in &mut lists {
        if last.0 == Some(dialect) {
            continue;
        }
        last.0 = Some(dialect);
        let mut list = commands.entity(entity);
        list.despawn_children();
        list.with_children(|list| {
            for (category, _) in ChatFilters::kinds(dialect) {
                list.spawn((
                    Button,
                    Row::Filter(category),
                    row(),
                    BackgroundColor(Color::NONE),
                ))
                .with_children(|ui| {
                    ui.spawn((
                        theme::text(kind_words(category), theme::Size::Small, theme::INK_BRIGHT),
                        Node {
                            width: px(last.1),
                            flex_shrink: 0.0,
                            ..default()
                        },
                    ));
                    ui.spawn((
                        FilterValue(category),
                        theme::text("", theme::Size::Small, theme::INK_BRIGHT),
                    ));
                });
            }
        });
    }
    for (row, interaction, _) in &mut rows {
        if *interaction == Interaction::Pressed {
            match row {
                Row::Color(n) => selected.color = *n,
                Row::Filter(c) => selected.filter = *c,
            }
        }
    }
    for (row, _, mut bg) in &mut rows {
        let on = match row {
            Row::Color(n) => selected.color == *n,
            Row::Filter(c) => selected.filter == *c,
        };
        bg.set_if_neq(BackgroundColor(if on { theme::INSET } else { Color::NONE }));
    }
    for (category, mut text) in &mut values {
        let label = mode_words(options.options.chat_filters.get(category.0));
        if text.0 != label {
            label.clone_into(&mut text.0);
        }
    }
    for mut field in &mut change {
        field.select(Binding::Chat(selected.color));
    }
}
