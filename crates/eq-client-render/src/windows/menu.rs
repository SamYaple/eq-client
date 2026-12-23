//! A persistent corner launcher and the menu it opens, laid out as the
//! original's: a column of pictures and names, some of which open a submenu
//! beside it. Its entries use the same window toggles as keys. The frame, the
//! pictures and the main button come from the installed skin, never bundled
//! textures; without one the menu is plain.

use crate::changes::Show;
use crate::controls_base::{Button, Interaction};
use bevy::prelude::*;
use eq_client_assets::{
    sidl::{Element, Piece},
    ui::DEFAULT_SKIN,
};

use super::{Shown, Toggle, WindowId, pointer::TakesWheel};
use crate::online::OnlineState;
use crate::script::control::Bridge;
use crate::theme::{self, Size};
use rows::{Group, ROWS};
use std::time::Duration;

mod dress;
mod rows;

/// How tall the skins' rows are, how wide the menu's and the submenus' are
/// (`CascadeSubmenuItemWnd`, `CascadeCommandItemWnd`), and how tall its line
/// is (`CascadeSeparatorItemWnd`).
const ROW: f32 = 24.0;
const WIDTH: f32 = 160.0;
const SUBMENU_WIDTH: f32 = 150.0;
const LINE: f32 = 6.0;

/// How long the pointer stays on another row before that row's submenu takes
/// the place of the one that shows. On its way into a submenu the pointer
/// crosses the rows between, quicker than this.
const REST: Duration = Duration::from_millis(150);

/// A row's words at rest, and under the pointer or with its submenu open, as
/// the original colours them.
const INK: Color = Color::WHITE;
const INK_LIT: Color = Color::srgb(1.0, 1.0, 0.0);

#[derive(Resource, Default)]
pub(crate) struct Menu {
    pub(crate) open: bool,
    /// The submenu that shows while the menu is open.
    submenu: Option<Group>,
}

impl Menu {
    /// Opens or closes the menu, with no submenu showing.
    const fn show(&mut self, open: bool) {
        self.open = open;
        self.submenu = None;
    }

    /// The menu open where a window's entry shows.
    #[cfg(test)]
    pub(crate) fn showing(window: WindowId) -> Self {
        Self {
            open: true,
            submenu: Group::of(window),
        }
    }

    /// The button to press next on the way to a window's entry; None once
    /// the entry shows.
    pub(crate) fn opener(&self, window: WindowId) -> Option<&'static str> {
        if !self.open {
            return Some("EQButton");
        }
        Group::of(window)
            .filter(|group| self.submenu != Some(*group))
            .map(Group::button)
    }
}

#[derive(Component)]
pub(super) struct Launcher;
#[derive(Component)]
struct Fallback;
/// The menu.
#[derive(Component)]
struct Panel;
/// The submenu a row opens.
#[derive(Component)]
struct Submenu(Group);
#[derive(Component)]
struct Dismiss;
#[derive(Component)]
pub(super) struct Entry(WindowId);
/// A window's name in the menu, which its tooltip gives with its key.
#[derive(Component)]
struct Named(WindowId, &'static str);
/// A row of the menu itself, not of a submenu.
#[derive(Component)]
struct TopRow;
/// The row that opens a submenu.
#[derive(Component)]
struct Opens(Group);
#[derive(Component)]
struct CampAndQuit;
/// A row's words, which light with the row.
#[derive(Component)]
struct Words;
/// The tick beside a window that is open.
#[derive(Component)]
struct Mark(WindowId);

/// Keep the launcher alive across HUD rebuilds. It shows only in a world (Adam,
/// 12-23): its windows are of no use before.
pub(crate) fn install(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(
            Update,
            input
                .after(super::stack::toggle)
                .in_set(crate::Stage::Route),
        )
        .add_systems(
            Update,
            (present, words, dress::dress, artwork)
                .chain()
                .in_set(crate::Slot::Ahead),
        );
}

/// Build a corner button and a menu whose outside-click shield prevents fallthrough.
pub(super) fn spawn(mut commands: Commands, control: Option<Res<Bridge>>) {
    let has_runbook = control.is_some();
    commands.spawn((
        Button,
        Dismiss,
        Name::new("EQ menu outside-click shield"),
        TakesWheel,
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        GlobalZIndex(850),
    ));
    commands
        .spawn((
            Panel,
            Name::new("EQ menu panel"),
            dress::Framed,
            super::KeepsPress,
            TakesWheel,
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                right: px(12),
                bottom: px(58),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            GlobalZIndex(851),
        ))
        .with_children(|panel| {
            for row in ROWS {
                top_row(panel, row, has_runbook);
            }
        });
    commands
        .spawn((
            Button,
            Launcher,
            crate::skinned::SkinId {
                window: WindowId::Selector,
                id: "EQButton".into(),
            },
            TakesWheel,
            crate::tooltip::Tooltip("Windows: scripts, map, options and more".into()),
            super::placed(
                WindowId::Selector,
                Node {
                    width: px(42),
                    height: px(42),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
            ),
            BackgroundColor(theme::BUTTON),
            GlobalZIndex(LAUNCHER_LAYER),
        ))
        .with_child((Fallback, theme::text("EQ", Size::Label, theme::INK_BRIGHT)));
}

/// One row of the menu itself.
fn top_row(panel: &mut ChildSpawnerCommands, row: rows::Row, has_runbook: bool) {
    match row {
        rows::Row::Line => {
            panel.spawn((
                dress::Line,
                Node {
                    height: px(2),
                    margin: UiRect::vertical(px((LINE - 2.0) / 2.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
        }
        rows::Row::Window(picture, (id, name)) => {
            let mut entry = panel.spawn((TopRow, row_node(WIDTH)));
            window_row(&mut entry, id, name);
            entry.with_children(|entry| {
                entry.spawn(dress::icon(picture));
                entry.spawn(words_of(name));
                entry.spawn(tick(id));
            });
        }
        rows::Row::CampAndQuit => {
            panel
                .spawn((
                    Button,
                    TopRow,
                    CampAndQuit,
                    crate::skinned::SlashButton("/camp desktop"),
                    crate::skinned::SkinId {
                        window: WindowId::Selector,
                        id: "EQM_CampAndQuit".into(),
                    },
                    row_node(WIDTH),
                    crate::tooltip::Tooltip("Camp & Quit".into()),
                    crate::tooltip::Original,
                ))
                .with_children(|entry| {
                    entry.spawn(dress::icon(rows::Picture::Gate));
                    entry.spawn(words_of("Camp & Quit"));
                });
        }
        rows::Row::Group(group) => {
            // The submenu lies beside its row, not in it, so that the pointer
            // on the one is not on the other.
            panel.spawn(Node::default()).with_children(|slot| {
                slot.spawn((
                    Button,
                    TopRow,
                    Opens(group),
                    crate::skinned::SkinId {
                        window: WindowId::Selector,
                        id: group.button().into(),
                    },
                    row_node(WIDTH),
                    crate::tooltip::Tooltip(group.name().into()),
                    crate::tooltip::Original,
                ))
                .with_children(|row| {
                    row.spawn(dress::icon(group.picture()));
                    row.spawn(words_of(group.name()));
                    row.spawn(dress::arrow());
                });
                submenu(slot, group, has_runbook);
            });
        }
    }
}

/// The submenu beside a row, on the side away from the window's edge.
fn submenu(slot: &mut ChildSpawnerCommands, group: Group, has_runbook: bool) {
    slot.spawn((
        Submenu(group),
        dress::Framed,
        super::KeepsPress,
        TakesWheel,
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            right: percent(100),
            top: px(0),
            flex_direction: FlexDirection::Column,
            ..default()
        },
    ))
    .with_children(|panel| {
        for (id, name) in group
            .entries()
            .iter()
            .filter(|(id, _)| *id != WindowId::Runbook || has_runbook)
        {
            let mut entry = panel.spawn(row_node(SUBMENU_WIDTH));
            window_row(&mut entry, *id, name);
            entry.with_children(|entry| {
                // The original leaves the pictures' column blank here.
                entry
                    .spawn(Node {
                        width: px(ROW),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .with_child(tick(*id));
                entry.spawn(words_of(name));
            });
        }
    });
}

fn row_node(width: f32) -> Node {
    Node {
        min_width: px(width),
        height: px(ROW),
        column_gap: px(4),
        padding: UiRect::right(px(4)),
        align_items: AlignItems::Center,
        flex_grow: 1.0,
        flex_shrink: 0.0,
        ..default()
    }
}

/// What makes a row a window's: its toggle, and what the window needs.
fn window_row(entry: &mut EntityCommands, id: WindowId, name: &'static str) {
    entry.insert((
        Button,
        super::SelectorButton(id),
        Entry(id),
        Named(id, name),
        crate::tooltip::Tooltip(name.into()),
        crate::tooltip::Original,
    ));
    if let Some(gate) = super::selector::Gate::for_target(id) {
        entry.insert((
            crate::outbox::Needs::Selector(gate),
            crate::outbox::Unveiled,
            crate::skinned::SkinId {
                window: WindowId::Selector,
                id: gate.screen_id().into(),
            },
        ));
    }
}

fn words_of(name: &'static str) -> impl Bundle {
    (Words, theme::text(name, Size::Label, INK))
}

/// A tick: the corner of a box, turned. The client's font may hold none.
fn tick(id: WindowId) -> impl Bundle {
    (
        Mark(id),
        Visibility::Hidden,
        Node {
            width: px(5),
            height: px(9),
            border: UiRect {
                right: px(2),
                bottom: px(2),
                ..default()
            },
            margin: UiRect::bottom(px(2)),
            flex_shrink: 0.0,
            ..default()
        },
        BorderColor::all(theme::EDGE_HOVER),
        UiTransform::from_rotation(Rot2::degrees(45.0)),
    )
}

/// What `input` reads of the menu's own rows.
type TopRows<'w, 's> =
    Query<'w, 's, (Entity, Ref<'static, Interaction>, Option<&'static Opens>), With<TopRow>>;

/// Close after choosing an entry, clicking outside, or consuming this layer's Escape.
/// The pointer coming onto a row of the menu shows that row's submenu and no
/// other's: at once where none shows or on a click, and else after `REST`. One
/// at rest changes nothing more, so a script's row stays open.
#[allow(clippy::too_many_arguments)]
fn input(
    keys: crate::keys::Keys,
    launcher: crate::clicks::Clicks<Launcher>,
    outside: crate::clicks::Clicks<Dismiss>,
    entries: crate::clicks::Clicks<Entry>,
    camp: crate::clicks::Clicks<CampAndQuit>,
    opens: crate::clicks::Clicks<Opens>,
    rows: TopRows,
    (online, escape, time): (
        Res<crate::online::OnlineState>,
        Res<crate::escape::Escape>,
        Res<Time<Real>>,
    ),
    mut menu: ResMut<Menu>,
    mut entered: Local<Option<(Entity, Duration)>>,
) {
    if !online.shows_world() {
        // Left open, it would be there again in the next world.
        if menu.open {
            menu.show(false);
        }
    } else if launcher.any() || keys.pressed(crate::keys::Act::Toggle(WindowId::Selector)) {
        let open = !menu.open;
        menu.show(open);
    } else if outside.any()
        || camp.any()
        || entries
            .iter()
            .any(|Entry(id)| super::selector::allowed(*id, online.world()))
        || *escape == crate::escape::Escape::Close(WindowId::Selector)
    {
        menu.show(false);
    }
    if !menu.open {
        *entered = None;
        return;
    }
    let on = |interaction: &Interaction| *interaction != Interaction::None;
    if let Some((row, ..)) = rows.iter().find(|(row, interaction, _)| {
        interaction.is_changed()
            && on(interaction)
            && entered.is_none_or(|(entered, _)| entered != *row)
    }) {
        *entered = Some((row, time.elapsed()));
    }
    let wanted = if let Some(Opens(group)) = opens.iter().next() {
        Some(*group)
    } else if let Some((row, since)) = *entered
        && let Ok((_, interaction, row)) = rows.get(row)
        && on(&interaction)
    {
        if menu.submenu.is_some() && time.elapsed().saturating_sub(since) < REST {
            return;
        }
        row.map(|Opens(group)| *group)
    } else {
        *entered = None;
        return;
    };
    *entered = None;
    if menu.submenu != wanted {
        menu.submenu = wanted;
    }
}

/// Whether the EQ menu shows an entry for this window now: what a script's
/// `click window` can reach through it.
pub(crate) fn lists(id: WindowId, online: &OnlineState, shown: &Shown) -> bool {
    id.describe().toggle != Toggle::Never && available(id, online, shown)
}

/// Windows are listed only in-world, and the Bandolier only where the server
/// has one, as the original's menu leaves it out elsewhere.
fn available(id: WindowId, online: &OnlineState, shown: &Shown) -> bool {
    online.shows_world()
        && (id != WindowId::Bandolier || super::selector::has(id, online.world()))
        && (id.describe().toggle != Toggle::Hides || shown.is_open(id))
}

/// Below movable HUD windows.
const LAUNCHER_LAYER: i32 = super::Layer::Hud.base() - 1;

const fn opacity(interaction: Interaction) -> f32 {
    if matches!(interaction, Interaction::None) {
        0.65
    } else {
        0.85
    }
}

/// Every node of the button and its menu that comes and goes.
type Parts<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Node,
        AnyOf<(
            &'static Panel,
            &'static Dismiss,
            &'static Submenu,
            &'static Entry,
            &'static Opens,
            &'static Launcher,
        )>,
    ),
>;

fn present(
    menu: Res<Menu>,
    shown: Res<Shown>,
    online: Res<crate::online::OnlineState>,
    mut parts: Parts,
    mut marks: Query<(&Mark, &mut Visibility)>,
) {
    let in_world = online.shows_world();
    let listed = |id| available(id, &online, &shown);
    for (mut node, part) in &mut parts {
        node.show(match part {
            (Some(_), ..) | (_, Some(_), ..) => menu.open,
            (_, _, Some(Submenu(group)), ..) => menu.open && menu.submenu == Some(*group),
            (_, _, _, Some(Entry(id)), ..) => listed(*id),
            (.., Some(Opens(group)), _) => group.entries().iter().any(|(id, _)| listed(*id)),
            _ => in_world,
        });
    }
    for (Mark(id), mut visibility) in &mut marks {
        visibility.set_if_neq(if shown.displayed(*id) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Every row, of the menu and of its submenus.
type Rows<'w, 's> = Query<
    'w,
    's,
    (
        &'static Interaction,
        &'static Children,
        Option<&'static Entry>,
        Option<&'static Opens>,
    ),
    Or<(With<Entry>, With<TopRow>)>,
>;

/// Lights the words of the row under the pointer and of the one whose submenu
/// shows, greys those of a window not offered, and names each window's key in
/// its tooltip.
fn words(
    menu: Res<Menu>,
    online: Res<crate::online::OnlineState>,
    map: Res<crate::keys::KeyMap>,
    rows: Rows,
    mut words: Query<&mut TextColor, With<Words>>,
    mut tips: Query<(&Named, &mut crate::tooltip::Tooltip)>,
) {
    for (interaction, children, entry, opens) in &rows {
        let color = if entry.is_some_and(|Entry(id)| !super::selector::allowed(*id, online.world()))
        {
            theme::INK_DIM
        } else if *interaction != Interaction::None
            || opens.is_some_and(|Opens(group)| menu.submenu == Some(*group))
        {
            INK_LIT
        } else {
            INK
        };
        for child in children {
            if let Ok(mut ink) = words.get_mut(*child) {
                ink.set_if_neq(TextColor(color));
            }
        }
    }
    for (Named(id, name), mut tip) in &mut tips {
        let wanted = map.named(crate::keys::Act::Toggle(*id), name);
        if tip.0 != wanted {
            tip.0 = wanted;
        }
    }
}

/// The main button's pictures as one skin names them, the state's own first.
fn button_pictures(
    screens: &mut crate::skinned::Screens,
    (directory, skin): (&std::path::Path, &str),
    (down, over): (bool, bool),
) -> Option<[Option<Piece>; 2]> {
    let look = screens
        .screen(directory, skin, ("EQUI_EQMainWnd.xml", "EQMainWnd"))?
        .pieces
        .iter()
        .find_map(|(_, element)| match element {
            Element::Button(button) if button.id.as_deref() == Some("EQButton") => {
                Some(&button.look)
            }
            _ => None,
        })?;
    let state = match (down, over) {
        (true, true) => look.pressed_flyby.as_ref().or(look.pressed.as_ref()),
        (true, false) => look.pressed.as_ref(),
        (false, true) => look.flyby.as_ref(),
        (false, false) => None,
    };
    Some([state.cloned(), look.normal.clone()])
}

/// Draws the main button in each of its states, from the player's skin. Where
/// that names no picture for it, as Velious does not, the default skin's
/// stands in, so the plain button is left only without an installation.
#[allow(clippy::too_many_arguments)]
fn artwork(
    mut commands: Commands,
    menu: Res<Menu>,
    settings: Res<crate::ViewerSettings>,
    skin: Res<crate::skin::UiSkin>,
    mut screens: ResMut<crate::skinned::Screens>,
    mut art: crate::sheets::Art,
    launchers: Query<(Entity, Ref<Interaction>), With<Launcher>>,
    mut fallbacks: Query<(&mut Visibility, &mut TextColor), With<Fallback>>,
) {
    if !menu.is_changed()
        && !settings.is_changed()
        && !skin.is_changed()
        && launchers
            .iter()
            .all(|(_, interaction)| !interaction.is_changed())
    {
        return;
    }
    for (entity, interaction) in &launchers {
        let state = (
            menu.open || *interaction == Interaction::Pressed,
            *interaction != Interaction::None,
        );
        let image = settings.0.eq_directory.as_deref().and_then(|directory| {
            [skin.0.as_str(), DEFAULT_SKIN]
                .into_iter()
                .find_map(|from| {
                    let pictures = button_pictures(&mut screens, (directory, from), state)?;
                    art.draw_in(Some(from.into()));
                    let image = pictures
                        .iter()
                        .flatten()
                        .find_map(|piece| art.visible_cut(piece));
                    art.draw_in(None);
                    image
                })
        });
        let has_image = image.is_some();
        let alpha = opacity(*interaction);
        if let Some(mut image) = image {
            image.color.set_alpha(alpha);
            commands
                .entity(entity)
                .insert((image, BackgroundColor(Color::NONE)));
        } else {
            commands.entity(entity).remove::<ImageNode>();
            commands.entity(entity).insert(BackgroundColor(
                theme::button(true, menu.open, *interaction).with_alpha(alpha),
            ));
        }
        for (mut visible, mut color) in &mut fallbacks {
            color.0.set_alpha(alpha);
            *visible = if has_image {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
        }
    }
}

#[cfg(test)]
mod tests;
