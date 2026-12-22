//! The text cells of the skin's lists.
use crate::theme::{self, Size};
use bevy::prelude::*;

/// How a list's box shows its rows: they scroll up and down, and one wider
/// than the box ends at its edge, where the scrollbar begins. A box that only
/// scrolls lets its rows run on under the scrollbar and past it.
pub(crate) const ROWS: Overflow = Overflow {
    x: OverflowAxis::Clip,
    y: OverflowAxis::Scroll,
};

/// Appends non-wrapping cells using the skin's column widths, each cut at its
/// column's edge. Row behavior and optional icon columns stay with the feature
/// that owns the list.
pub(crate) fn text(
    commands: &mut Commands,
    row: Entity,
    cells: impl IntoIterator<Item = String>,
    widths: impl IntoIterator<Item = f32>,
) {
    colored(commands, row, cells, widths, theme::INK_BRIGHT);
}

/// [`text`] in this ink.
pub(crate) fn colored(
    commands: &mut Commands,
    row: Entity,
    cells: impl IntoIterator<Item = String>,
    widths: impl IntoIterator<Item = f32>,
    ink: Color,
) {
    for (words, width) in cells.into_iter().zip(widths) {
        commands.spawn((cell(words, ink, width, ()), ChildOf(row)));
    }
}

/// One cell this wide, its words on one line and cut at its edge. `words` go
/// on a node of their own with `also`, since a node cuts what lies in it and
/// not its own text.
pub(crate) fn cell(
    words: impl Into<String>,
    ink: Color,
    width: f32,
    also: impl Bundle,
) -> impl Bundle {
    (
        Node {
            width: px(width),
            flex_shrink: 0.0,
            overflow: Overflow::clip(),
            ..default()
        },
        children![(
            theme::text(words, Size::Small, ink),
            TextLayout::new(Justify::Left, LineBreak::NoWrap),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            also,
        )],
    )
}

/// What a [`cell`] says.
#[cfg(test)]
pub(crate) fn words(world: &World, cell: Entity) -> String {
    let words = world.get::<Children>(cell).unwrap()[0];
    world.get::<Text>(words).unwrap().0.clone()
}
