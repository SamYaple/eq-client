//! Received rows for all skins, with local status on the fallback frame.
use super::{Action, Field, Filter, Form};
use crate::{
    online::OnlineState,
    skinned::{Greyed, SkinId, at},
    theme::{self, Size},
    windows::{self, Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_core::{
    Capability,
    bazaar::BazaarListing,
    world::{BazaarStatus, ClientWorld},
};

/// The original list draws at most one hundred rows; keep the SDK's larger
/// defensive receive bound separate and disclose any presentation truncation.
const VISIBLE_ROWS: usize = 100;
const WIDTHS: [f32; 4] = [210.0, 100.0, 120.0, 65.0];
const FOOTER_HEIGHT: f32 = 76.0;

#[derive(Component)]
pub(crate) struct Words(pub(crate) Field);

#[derive(Component)]
pub(crate) struct Frame;

#[derive(Component)]
pub(super) struct Summary;

/// No Debug/Serialize: received names stay in the UI, not diagnostic dumps.
#[derive(Component)]
pub(crate) struct Rows {
    columns: Vec<f32>,
    drawn: Option<Vec<[String; 4]>>,
    scope: Option<(u64, Option<u64>)>,
}

impl Rows {
    #[cfg(test)]
    pub(crate) fn columns(&self) -> &[f32] {
        &self.columns
    }

    pub(crate) const fn new(columns: Vec<f32>) -> Self {
        Self {
            columns,
            drawn: None,
            scope: None,
        }
    }
}

/// Integer coin decomposition preserves every received copper, including prices
/// above the UI's safe search-price bound. No floating point or truncation.
fn price(copper: u32) -> String {
    let mut left = copper;
    let mut parts = Vec::new();
    for (unit, name) in [(1000, "pp"), (100, "gp"), (10, "sp"), (1, "cp")] {
        let amount = left / unit;
        left %= unit;
        if amount != 0 {
            parts.push(format!("{amount}{name}"));
        }
    }
    if parts.is_empty() {
        "0cp".into()
    } else {
        parts.join(" ")
    }
}

fn row(world: &ClientWorld, index: usize, item: &BazaarListing) -> [String; 4] {
    [
        item.count.filter(|count| *count > 1).map_or_else(
            || item.name.clone(),
            |count| format!("{} ({count})", item.name),
        ),
        price(item.price),
        world
            .bazaar_seller_name(index)
            .map_or_else(String::new, eq_client_core::entities::display_name),
        item.stat.map_or_else(String::new, |stat| stat.to_string()),
    ]
}

fn status(world: &ClientWorld, form: &Form) -> String {
    if let Some(error) = &form.feedback {
        return error.clone();
    }
    if !world.in_world() {
        return "Read-only search is unavailable outside an admitted zone.".into();
    }
    if !world.bazaar_ui_supported() || !world.can(Capability::BazaarSearching) {
        return "Read-only search is not offered by this session.".into();
    }
    if world.zone() != "bazaar" {
        return "Search requests are available only in the Bazaar.".into();
    }
    let search = world.bazaar();
    match search.status() {
        BazaarStatus::Waiting => "Request queued locally; waiting for received completion.".into(),
        BazaarStatus::Expired => {
            "Request expired without completion. Partial rows discarded; retry explicitly.".into()
        }
        BazaarStatus::Refused => search
            .refusal()
            .unwrap_or("The session refused the request.")
            .into(),
        BazaarStatus::Received => {
            if search.counts().is_some() {
                // Keep the numeric Welcome facts in the explicit report. A
                // native on-screen greeting has not been established here.
                "Received Welcome response.".into()
            } else {
                let shown = search.rows().len().min(VISIBLE_ROWS);
                let limited = search.limited() || search.rows().len() > VISIBLE_ROWS;
                format!(
                    "Received search end; {shown} rows shown{}. Query also waits at least 3 seconds.",
                    if limited { " (limited)" } else { "" }
                )
            }
        }
        BazaarStatus::Idle if world.bazaar_traders().is_empty() => {
            "No known received trader signs; Query is unavailable.".into()
        }
        BazaarStatus::Idle => form.criteria().err().map_or_else(
            || "Choose a criterion, then Query. Opening sends nothing.".into(),
            |error| error.to_string(),
        ),
    }
}

/// Additional local status belongs to the fallback frame's own footer.
fn labels(parent: &mut ChildSpawnerCommands, width: f32, height: f32) {
    parent.spawn((
        Node { flex_direction:FlexDirection::Column, padding:UiRect::all(px(4)), ..at(0.0,height,width,FOOTER_HEIGHT) },
        BackgroundColor(theme::PANEL),
    )).with_children(|footer| {
        footer.spawn((Summary,theme::text("",Size::Small,theme::INK_BRIGHT)));
        footer.spawn(theme::text("Empty/0 max price = no limit (client default differs from Titanium). Default max level: 70.",Size::Small,theme::INK_DIM));
    });
}

#[allow(clippy::needless_pass_by_value)]
pub(crate) fn window(
    mut commands: Commands,
    online: Res<OnlineState>,
    mut shown: ResMut<Shown>,
    frames: Query<Entity, With<Frame>>,
) {
    if !online.world().in_world() || !online.world().bazaar_ui_supported() {
        shown.close(WindowId::BazaarSearch);
    }
    if !shown.displayed(WindowId::BazaarSearch) {
        for frame in &frames {
            commands.entity(frame).despawn();
        }
        return;
    }
    if !frames.is_empty() {
        return;
    }
    let (width, height) = (530.0, 440.0);
    let frame = windows::frame(
        &mut commands,
        WindowId::BazaarSearch,
        Node {
            width: px(width),
            height: px(height + FOOTER_HEIGHT),
            overflow: Overflow::clip(),
            ..default()
        },
    );
    commands
        .entity(frame)
        .insert(Frame)
        .with_children(|window| {
            labels(window, width, height);
            fallback_fields(window);
            fallback_filters(window);
            fallback_buttons(window);
            fallback_list(window, height);
        });
}

fn fallback_fields(window: &mut ChildSpawnerCommands) {
    for (index, field) in Field::ALL.into_iter().enumerate() {
        let (x, y, w) = if field == Field::Name {
            (8.0, 48.0, 510.0)
        } else {
            (
                8.0 + f32::from(u16::try_from(index - 1).unwrap_or_default()) * 130.0,
                92.0,
                120.0,
            )
        };
        let caption = match field {
            Field::Name => "Item name",
            Field::MinPrice => "Min price (pp)",
            Field::MaxPrice => "Max price (pp)",
            Field::MinLevel => "Min level",
            Field::MaxLevel => "Max level",
        };
        window.spawn((
            at(x, y - 18.0, w, 18.0),
            theme::text(caption, Size::Small, theme::INK_DIM),
        ));
        window
            .spawn((
                Button,
                field,
                SkinId {
                    window: WindowId::BazaarSearch,
                    id: field.id().into(),
                },
                at(x, y, w, 22.0),
                BackgroundColor(theme::INSET),
            ))
            .with_children(|parent| {
                super::editor::spawn(
                    parent,
                    field,
                    at(4.0, 0.0, w - 8.0, 22.0),
                    theme::font(Size::Small),
                    theme::INK_BRIGHT,
                );
            });
    }
}

fn fallback_filters(window: &mut ChildSpawnerCommands) {
    for (index, filter) in Filter::ALL.into_iter().enumerate() {
        let x = 8.0 + f32::from(u16::try_from(index % 3).unwrap_or_default()) * 174.0;
        let y = 124.0 + f32::from(u16::try_from(index / 3).unwrap_or_default()) * 30.0;
        crate::skinned::bazaar_combo(window, filter, at(x, y, 165.0, 24.0));
    }
}

fn fallback_buttons(window: &mut ChildSpawnerCommands) {
    for (index, (action, id, caption)) in [
        (Action::Query, "BZR_QueryButton", "Query"),
        (Action::Welcome, "BZR_WelcomeButton", "Welcome"),
        (
            Action::RefreshTraders,
            "BZR_UpdatePlayerButton",
            "Refresh Traders",
        ),
        (Action::Reset, "BZR_Default", "Reset"),
    ]
    .into_iter()
    .enumerate()
    {
        window
            .spawn((
                Button,
                action,
                SkinId {
                    window: WindowId::BazaarSearch,
                    id: id.into(),
                },
                at(
                    8.0 + f32::from(u16::try_from(index).unwrap_or_default()) * 130.0,
                    190.0,
                    120.0,
                    24.0,
                ),
                BackgroundColor(theme::BUTTON),
            ))
            .with_child(theme::text(caption, Size::Small, theme::INK_BRIGHT));
    }
}

fn fallback_list(window: &mut ChildSpawnerCommands, height: f32) {
    window
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                ..at(8.0, 225.0, 510.0, 20.0)
            },
            windows::KeepsPress,
        ))
        .with_children(|line| {
            for (words, width) in ["Item", "Price", "Seller", "Stat"].into_iter().zip(WIDTHS) {
                cell(line, words, width);
            }
        });
    window.spawn((
        Rows::new(WIDTHS.to_vec()),
        windows::KeepsPress,
        windows::pointer::TakesWheel,
        ScrollPosition::default(),
        Node {
            flex_direction: FlexDirection::Column,
            overflow: Overflow::scroll_y(),
            ..at(8.0, 245.0, 510.0, height - 253.0)
        },
    ));
}

fn cell(parent: &mut ChildSpawnerCommands, words: &str, width: f32) {
    parent.spawn((
        theme::text(words, Size::Small, theme::INK_BRIGHT),
        TextLayout::new(Justify::Left, LineBreak::NoWrap),
        Node {
            width: px(width),
            flex_shrink: 0.0,
            overflow: Overflow::clip(),
            ..default()
        },
    ));
}

#[allow(clippy::needless_pass_by_value, clippy::type_complexity)]
pub(super) fn fill(
    mut commands: Commands,
    online: Res<OnlineState>,
    form: Res<Form>,
    mut lists: Query<(Entity, &mut Rows)>,
    mut text: Query<(&mut Text, Option<&Words>), Or<(With<Words>, With<Summary>)>>,
    mut buttons: Query<(&Interaction, Has<Greyed>, &mut BackgroundColor), With<Action>>,
) {
    let world = online.world();
    let summary = status(world, &form);
    for (mut text, field) in &mut text {
        let value = field.map_or(summary.as_str(), |Words(field)| form.words(*field));
        if text.0 != value {
            text.0 = value.into();
        }
    }
    for (interaction, greyed, mut color) in &mut buttons {
        color.set_if_neq(BackgroundColor(if greyed {
            theme::INSET
        } else if *interaction == Interaction::None {
            theme::BUTTON
        } else {
            theme::BUTTON_ON
        }));
    }
    if lists.is_empty() {
        return;
    }
    let rows: Vec<_> = world
        .bazaar()
        .rows()
        .iter()
        .take(VISIBLE_ROWS)
        .enumerate()
        .map(|(index, item)| row(world, index, item))
        .collect();
    let scope = Some((online.connection_revision, world.session_id()));
    for (entity, mut list) in &mut lists {
        if list.drawn.as_ref() == Some(&rows) && list.scope == scope {
            continue;
        }
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|list_ui| {
                for row in &rows {
                    list_ui
                        .spawn((
                            Node {
                                height: px(18),
                                flex_shrink: 0.0,
                                flex_direction: FlexDirection::Row,
                                ..default()
                            },
                            windows::KeepsPress,
                        ))
                        .with_children(|line| {
                            for (words, width) in row.iter().zip(&list.columns) {
                                cell(line, words, *width);
                            }
                        });
                }
            });
        list.drawn = Some(rows.clone());
        list.scope = scope;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bazaar_prices_preserve_every_received_copper() {
        for (value, expected) in [
            (0, "0cp"),
            (1, "1cp"),
            (1001, "1pp 1cp"),
            (1234, "1pp 2gp 3sp 4cp"),
            (u32::MAX, "4294967pp 2gp 9sp 5cp"),
        ] {
            assert_eq!(price(value), expected);
        }
    }
}
