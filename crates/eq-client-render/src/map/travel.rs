//! The map's zone picker: every zone a known way leads to, found by its full
//! name. It only chooses where to go; the walk is [`super::walk`]'s.
use super::{
    MapView,
    controls::{self, SearchBox},
    panel::{OpenPanel, Panel},
    walk::{self, Goal, MapWalk},
};
use crate::changes::Show;
use crate::{
    keys::{Holder, Typing},
    online::OnlineState,
    options::OptionsState,
    script::{ClickTarget, MapTravel, Named},
    theme,
    tooltip::Tooltip,
    windows,
    zone_ways::ZoneWays,
};
use bevy::prelude::*;
use eq_client_core::{
    atlas::{self, Atlas, Ways},
    zones,
};
use std::collections::{BTreeMap, BTreeSet};

const PROMPT: &str = "Search zones...";

/// What the player looks for and has picked.
#[derive(Resource, Default)]
pub(crate) struct Travel {
    pub(super) query: String,
    selected: Option<u16>,
}

/// One of the picker's buttons.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Opens or closes the picker.
    Toggle,
    /// Selects this zone.
    Zone(u16),
    /// Starts the walk to the selected zone.
    Start,
}

impl Action {
    /// The button's name in a script.
    const fn named(self) -> Named {
        Named(ClickTarget::MapTravel(match self {
            Self::Toggle => MapTravel::Toggle,
            Self::Zone(zone) => MapTravel::Zone(zone),
            Self::Start => MapTravel::Start,
        }))
    }
}

#[derive(Component)]
pub(crate) struct Frame;

#[derive(Component)]
pub(crate) struct List;

#[derive(Component)]
pub(crate) enum Label {
    Search,
    Status,
}

/// The toolbar's button that opens the picker, hidden while the option is off.
pub(super) fn opener() -> impl Bundle {
    (
        Action::Toggle,
        Action::Toggle.named(),
        walk::Optional,
        controls::button("Travel to..."),
        Tooltip("Pick a zone and walk there by yourself.".into()),
    )
}

/// A button of the picker's own.
pub(crate) fn button(action: Action, label: &str) -> impl Bundle {
    (action, action.named(), controls::button(label))
}

/// The picker, below the map's toolbar.
pub(super) fn chrome(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            Frame,
            windows::KeepsPress,
            Node {
                position_type: PositionType::Absolute,
                top: px(74),
                left: px(6),
                right: px(6),
                max_width: px(380),
                max_height: percent(75),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(6)),
                row_gap: px(4),
                display: Display::None,
                ..default()
            },
            BackgroundColor(theme::SCRIM),
            ZIndex(16),
        ))
        .with_children(|panel| {
            panel
                .spawn((
                    Label::Search,
                    SearchBox::Zones,
                    Named(ClickTarget::MapTravel(MapTravel::Search)),
                    controls::button(PROMPT),
                ))
                .insert(Node {
                    padding: UiRect::all(px(4)),
                    overflow: Overflow::clip(),
                    flex_shrink: 0.0,
                    ..default()
                });
            panel.spawn((
                List,
                windows::pointer::TakesWheel,
                ScrollPosition::default(),
                Node {
                    max_height: px(140),
                    min_height: px(0),
                    flex_direction: FlexDirection::Column,
                    overflow: Overflow::scroll_y(),
                    row_gap: px(3),
                    ..default()
                },
            ));
            panel
                .spawn((
                    Label::Status,
                    theme::text("", theme::Size::Small, theme::INK),
                ))
                .insert(Node {
                    flex_shrink: 0.0,
                    ..default()
                });
            panel
                .spawn((
                    button(Action::Start, "Walk there"),
                    Tooltip(
                        "You stop just inside the zone. Any movement key stops you before that."
                            .into(),
                    ),
                ))
                .insert(Node {
                    padding: UiRect::axes(px(6), px(4)),
                    flex_shrink: 0.0,
                    align_self: AlignSelf::FlexStart,
                    ..default()
                });
        });
}

/// Opens the picker, selects a zone or asks for the walk to it.
pub(crate) fn actions(
    clicks: crate::clicks::Clicks<Action>,
    mut state: ResMut<Travel>,
    mut open: ResMut<OpenPanel>,
    mut map: ResMut<MapWalk>,
) {
    for action in clicks.iter() {
        match action {
            Action::Toggle => open.toggle(Panel::Travel),
            Action::Zone(zone) => state.selected = Some(*zone),
            Action::Start => {
                if let Some(zone) = state.selected {
                    map.ask(Goal::Zone(zone));
                }
            }
        }
    }
}

/// A zone in the list.
#[derive(Debug, PartialEq, Eq)]
struct Row {
    zone: u16,
    label: String,
    /// Whether a known way leads there.
    known: bool,
}

/// The other zones to list for these words, those with a known way from `here`
/// first. Without words it lists only those.
fn rows(query: &str, here: u16, ways: &Ways, installed: &BTreeSet<u16>) -> Vec<Row> {
    // A zone and its remake share a name: their short names tell them apart.
    let mut shared: BTreeMap<String, usize> = BTreeMap::new();
    for zone in installed {
        *shared.entry(atlas::name(*zone)).or_default() += 1;
    }
    let mut rows: Vec<Row> = installed
        .iter()
        .filter(|zone| **zone != here)
        .map(|zone| {
            let name = atlas::name(*zone);
            Row {
                zone: *zone,
                label: match zones::short_name(u32::from(*zone)) {
                    Some(short) if shared[&name] > 1 => format!("{name} ({short})"),
                    _ => name,
                },
                known: ways.reach(*zone),
            }
        })
        .filter(|row| (row.known || !query.trim().is_empty()) && atlas::may_name(query, row.zone))
        .collect();
    // The names with the very words typed come before those with other forms.
    let typed = query.trim().to_lowercase();
    rows.sort_by_cached_key(|row| {
        let label = row.label.strip_prefix("The ").unwrap_or(&row.label);
        let exact = row.label.to_lowercase().contains(&typed);
        (!row.known, !exact, label.to_owned())
    });
    rows
}

/// What a player is told of a zone no known way leads to.
pub(super) fn unknown(zone: u16) -> String {
    format!(
        "No way to walk to {} is known from here. Boats and other players' teleports are not taken.",
        atlas::name(zone)
    )
}

/// What the picker says of the selected zone.
fn status(selected: Option<u16>, ways: &Ways) -> String {
    let Some(zone) = selected else {
        return "Pick a zone. You stop just inside it.".into();
    };
    let Some(way) = ways.to(zone) else {
        return unknown(zone);
    };
    let name = atlas::name(zone);
    match way.split_last() {
        None => format!("You are in {name}."),
        Some((_, [])) => format!("{name} is the next zone."),
        Some((_, through)) => {
            let through: Vec<String> = through.iter().copied().map(atlas::name).collect();
            format!("To {name}, through {}.", through.join(", "))
        }
    }
}

/// What the picker was last filled from.
#[derive(PartialEq)]
pub(crate) struct Filled {
    list: Entity,
    here: Option<u16>,
    /// What was known of the ways, once the installed maps are read.
    atlas: Option<Atlas>,
    query: String,
    selected: Option<u16>,
}

/// Shows the picker while it is open, and fills it anew when what it shows
/// changes.
pub(crate) fn present(
    mut commands: Commands,
    (mut state, open, view, typing): (ResMut<Travel>, Res<OpenPanel>, Res<MapView>, Res<Typing>),
    (online, options, mut ways): (
        Res<OnlineState>,
        Res<OptionsState>,
        Option<ResMut<ZoneWays>>,
    ),
    mut frames: Query<&mut Node, With<Frame>>,
    lists: Query<Entity, With<List>>,
    mut labels: Query<(&Label, &mut Text)>,
    mut filled: Local<Option<Filled>>,
) {
    let shown = open.is(Panel::Travel) && walk::allowed(&online, &options);
    for mut frame in &mut frames {
        frame.show(shown);
    }
    let (true, Some(ways), Ok(list)) = (shown, ways.as_mut(), lists.single()) else {
        return;
    };
    let ways = ways.bypass_change_detection();
    let read = ways.maps_read();
    let mut say = |wanted: &Label, words: String| {
        for (label, mut text) in &mut labels {
            if std::mem::discriminant(label) == std::mem::discriminant(wanted) && text.0 != words {
                text.0.clone_from(&words);
            }
        }
    };
    let focused = typing.has(Holder::MapSearch) && view.field == SearchBox::Zones;
    say(
        &Label::Search,
        if state.query.is_empty() && !focused {
            PROMPT.into()
        } else {
            format!("{}{}", state.query, if focused { "|" } else { "" })
        },
    );
    let here = online.world().zone_number();
    if filled.as_ref().is_some_and(|old| {
        old.list == list
            && old.here == here
            && old.atlas.as_ref() == read.then_some(&ways.atlas)
            && old.query == state.query
            && old.selected == state.selected
    }) {
        return;
    }
    let (known, rows) = match here.filter(|_| read) {
        Some(here) => {
            let known = ways.atlas.ways(here, &BTreeSet::new());
            let installed = atlas::zones_named()
                .filter(|zone| ways.atlas.installed(*zone))
                .collect();
            let rows = rows(&state.query, here, &known, &installed);
            // A zone that new words leave out is no longer picked.
            if state
                .selected
                .is_some_and(|zone| rows.iter().all(|row| row.zone != zone))
            {
                state.selected = None;
            }
            (known, rows)
        }
        None => (Ways::default(), Vec::new()),
    };
    *filled = Some(Filled {
        list,
        here,
        atlas: read.then(|| ways.atlas.clone()),
        query: state.query.clone(),
        selected: state.selected,
    });
    say(
        &Label::Status,
        if !read {
            "Reading the installed maps...".into()
        } else if rows.is_empty() && !state.query.is_empty() {
            "No installed zone has that name.".into()
        } else {
            status(state.selected, &known)
        },
    );
    commands
        .entity(list)
        .despawn_children()
        .with_children(|panel| {
            for row in rows {
                let mut button = panel.spawn(button(Action::Zone(row.zone), &row.label));
                if state.selected == Some(row.zone) {
                    button.insert(BackgroundColor(theme::BUTTON_ON));
                }
                if !row.known {
                    button.insert(TextColor(theme::INK_DIM));
                }
            }
        });
}

/// The picker open with the way to a zone on it, for the offline picture.
#[cfg(test)]
pub(super) fn preview(app: &mut App) {
    let number = |zone| zones::number(zone).unwrap();
    let mut atlas = Atlas::default();
    let way = [
        "qeytoqrg",
        "qey2hh1",
        "northkarana",
        "eastkarana",
        "highpass",
        "highkeep",
        "kithicor",
        "commons",
        "freportw",
        "freportn",
    ]
    .map(number);
    for pair in way.windows(2) {
        atlas.tell(pair[0], [pair[1]]);
    }
    let mut open = OpenPanel::default();
    open.toggle(Panel::Travel);
    app.insert_resource(open)
        .insert_resource(ZoneWays::holding(atlas))
        .insert_resource(Travel {
            query: String::new(),
            selected: Some(number("freportw")),
        });
}

#[cfg(test)]
mod tests;
