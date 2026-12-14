//! The installation's own login screens, drawn from the skin's login set
//! (`EQLSUI.xml`) as the official client draws them: its login screen
//! (`connect`) and its list of the login server's worlds (`serverselect`),
//! at the skin's size, 640 by 480 of the screen's own pixels, unscaled and
//! centred on black, as a screenshot of the official client at 2560 by 1600
//! shows (10-19; [`crate::device_pixels`] keeps them in device pixels on a
//! scaled desktop).
//!
//! The keys and presses are the front end's own ([`super::form`],
//! [`super::worlds`]): each control carries the action of the client's own
//! windows, which show instead where the installation has no login set. The
//! skin's words are read from the installation; the login server picker
//! and the status lines are this client's, in its own words.
use super::{Availability, Field, FrontEnd, Screen as Showing, form, worlds};
use crate::{
    navmesh_prebuild::{self, NavmeshPrebuild},
    online::OnlineState,
    skinned::{self, at},
    theme,
    windows::pointer::TakesWheel,
};
use bevy::prelude::*;
use eq_client_assets::{
    sidl::{
        Align, Anchors, Button as SkinnedButton, Element, InterfaceSet, LOGIN_SET, Label, Listbox,
        Screen, TextBox, View, WindowTemplate,
    },
    ui::Area,
};
use eq_client_core::world::ServerList;
use std::{collections::HashMap, path::Path, sync::Arc};

/// The skin's login screen: its file, and the screen's name there.
const LOGIN: (&str, &str) = ("EQLSUI_ConnectWnd.xml", "connect");

/// The skin's list of worlds: its file, and the screen's name there.
const WORLDS: (&str, &str) = ("EQLSUI_ServerSelectWnd.xml", "serverselect");

/// The official client's size for its login screens, where the skin gives
/// a screen none.
const SIZE: (f32, f32) = (640.0, 480.0);

/// Where the login server picker sits on the login screen in a window too
/// short to hold it above the screen ([`picker_place`]): above the account
/// box. Ours.
const PICKER: Area = Area {
    x: 325.0,
    y: 100.0,
    width: 244.0,
    height: 31.0,
};

/// The room the picker's name takes over it: its line, then a gap. Ours.
const PICKER_NAME: f32 = 18.0;

/// The gap between the picker and the screen's top edge, where the picker
/// sits above the screen. Ours.
const PICKER_GAP: f32 = 6.0;

/// Where the login screen says what is happening, under its Cancel button.
/// Ours.
const LOGIN_STATUS: Area = Area {
    x: 325.0,
    y: 440.0,
    width: 250.0,
    height: 36.0,
};

/// Where the navmesh batch's button sits on the login screen in a window
/// too short to hold it under the screen ([`prebuild_place`]): in the
/// screen's bottom left corner, its line under it. Ours.
const PREBUILD: Area = Area {
    x: 20.0,
    y: 434.0,
    width: 160.0,
    height: 24.0,
};

/// The room the navmesh batch's line takes under its button. Ours.
const PREBUILD_LINE: f32 = 18.0;

/// Where the list of worlds says what is happening, along the screen's
/// foot. Ours.
const WORLDS_STATUS: Area = Area {
    x: 40.0,
    y: 458.0,
    width: 560.0,
    height: 20.0,
};

/// The highlighted world's row. Ours: the skin gives a list no highlight.
const HIGHLIGHT: Color = Color::srgba(1.0, 0.86, 0.38, 0.28);

/// The skin's login screens.
pub(crate) struct Screens {
    /// The login screen.
    login: Screen,
    /// The list of worlds.
    worlds: Screen,
}

/// The login screens of the skin the windows follow, if it has them. Each
/// skin's are read once a run; a skin whose set cannot be read, or that
/// lacks either screen, is remembered as having none, and the client's own
/// windows show.
#[derive(Resource, Default)]
pub(crate) struct LoginLook {
    read: HashMap<String, Option<Arc<Screens>>>,
    current: Option<Arc<Screens>>,
}

impl LoginLook {
    /// Whether the skin's screens show, rather than the client's own
    /// windows.
    pub(crate) const fn official(&self) -> bool {
        self.current.is_some()
    }

    /// Whether one of the skin's screens is drawn: its login screen, or its
    /// list of worlds once the login server has sent one. The screens' own
    /// drawing and the interface's scale for them both ask this.
    pub(crate) fn drawn(&self, front: &FrontEnd, online: &OnlineState) -> bool {
        self.official()
            && match front.screen(online) {
                Showing::Login => front.has_login(),
                Showing::Servers => online.world().servers().is_some(),
                Showing::Characters | Showing::World => false,
            }
    }
}

/// Reads the login screens of the skin the windows follow, once for each
/// skin, while the run has a login screen.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn read(
    front: Res<FrontEnd>,
    settings: Res<crate::ViewerSettings>,
    skin: Res<crate::skin::UiSkin>,
    mut look: ResMut<LoginLook>,
) {
    let directory = settings.0.eq_directory.as_deref();
    let wanted = directory
        .filter(|_| front.has_login())
        .and_then(|directory| {
            if let Some(known) = look.read.get(&skin.0) {
                return known.clone();
            }
            let loaded = load(directory, &skin.0);
            look.read.insert(skin.0.clone(), loaded.clone());
            loaded
        });
    let same = match (&look.current, &wanted) {
        (Some(current), Some(wanted)) => Arc::ptr_eq(current, wanted),
        (current, wanted) => current.is_none() && wanted.is_none(),
    };
    if !same {
        look.current = wanted;
    }
}

/// The skin's login screens, if its login set defines both.
fn load(directory: &Path, skin: &str) -> Option<Arc<Screens>> {
    let set = InterfaceSet::read(directory, skin, LOGIN_SET)
        .inspect_err(|error| info!("Skin {skin} has no login screens: {error}"))
        .ok()?;
    let screen = |(file, name): (&str, &str)| {
        set.screen(file, name)
            .inspect_err(|error| warn!("Skin {skin} draws no {name}: {error}"))
            .ok()
    };
    Some(Arc::new(Screens {
        login: screen(LOGIN)?,
        worlds: screen(WORLDS)?,
    }))
}

/// The skin's login screen's root.
#[derive(Component)]
pub(crate) struct LoginRoot;

/// The skin's list of worlds' root.
#[derive(Component)]
pub(crate) struct WorldsRoot;

/// What a login screen shows: the front end, and on the list of worlds the
/// login server's list.
#[derive(Clone, Copy)]
struct Context<'a> {
    front: &'a FrontEnd,
    list: Option<&'a ServerList>,
}

/// Draws the skin's login screen while it shows, and again when what it
/// shows changes, or where the login server picker sits.
pub(crate) fn login_screen(
    mut commands: Commands,
    (front, online, look): (Res<FrontEnd>, Res<OnlineState>, Res<LoginLook>),
    (windows, scale): (
        Query<&Window, With<bevy::window::PrimaryWindow>>,
        Option<Res<UiScale>>,
    ),
    mut art: crate::sheets::Art,
    (roots, prebuild): (Query<Entity, With<LoginRoot>>, Option<Res<NavmeshPrebuild>>),
    mut previous: Local<Option<String>>,
) {
    let screens = look
        .current
        .as_ref()
        .filter(|_| front.screen(&online) == Showing::Login && look.drawn(&front, &online));
    // The window's height as the UI lays out, which places the picker.
    let factor = scale.as_ref().map_or(1.0, |scale| scale.0);
    let height = windows.single().ok().map(|window| window.height() / factor);
    let shown = screens.map(|screens| (screens, picker_place(height, size(&screens.login).1)));
    let prebuild = prebuild.as_deref();
    let signature = shown.map(|(screens, place)| {
        format!(
            "{:p}:{}:{}:{}",
            Arc::as_ptr(screens),
            form::appearance(&front),
            place.y,
            prebuild
                .map(NavmeshPrebuild::appearance)
                .unwrap_or_default()
        )
    });
    if *previous == signature {
        return;
    }
    *previous = signature;
    for root in &roots {
        commands.entity(root).despawn();
    }
    let Some((screens, place)) = shown else {
        return;
    };
    let context = Context {
        front: &front,
        list: None,
    };
    let frame = stage(&mut commands, LoginRoot, &screens.login, |stage, inside| {
        pieces(stage, &mut art, &screens.login.pieces, &inside, context);
        status(stage, LOGIN_STATUS, form::guidance(&front), Justify::Center);
    });
    let screen_height = size(&screens.login).1;
    commands.entity(frame).with_children(|frame| {
        picker(frame, &mut art, (&screens.login, place), &front);
        if let Some(prebuild) = prebuild {
            let place = prebuild_place(height, screen_height);
            prebuild_control(frame, &mut art, (&screens.login, place), prebuild);
        }
    });
}

/// Where the navmesh batch's button sits, from the screen's top left: on
/// the black under the screen, at the screen's left edge, where the window,
/// as the UI lays out, has the room there for it, its line and a gap; else
/// inside, in the screen's bottom left corner ([`PREBUILD`]). Ours.
fn prebuild_place(window_height: Option<f32>, screen_height: f32) -> Area {
    let room = window_height.map_or(0.0, |height| (height - screen_height) / 2.0);
    if room >= PICKER_GAP + PREBUILD.height + PREBUILD_LINE {
        Area {
            x: 0.0,
            y: screen_height + PICKER_GAP,
            ..PREBUILD
        }
    } else {
        PREBUILD
    }
}

/// The navmesh batch's button, styled as the screen's Connect button, and
/// its line under it.
fn prebuild_control(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    (screen, area): (&Screen, Area),
    prebuild: &NavmeshPrebuild,
) {
    let connect = screen.pieces.iter().find_map(|(_, element)| match element {
        Element::Button(button) if button.id.as_deref() == Some("ConnectButton") => Some(button),
        _ => None,
    });
    let usable = prebuild.usable();
    let mut drawn = parent.spawn((
        Button,
        navmesh_prebuild::Toggle,
        at(area.x, area.y, area.width, area.height),
        crate::tooltip::Tooltip(
            "Builds the navigation meshes of the installed zones not built yet, one at a time. \
             Connecting to a world stops it; the next press carries on."
                .to_owned(),
        ),
    ));
    if let Some(look) = connect.map(|button| &button.look) {
        drawn.insert(skinned::SkinButton(look.clone()));
        let piece = if usable {
            look.normal.as_ref()
        } else {
            look.disabled.as_ref().or(look.normal.as_ref())
        };
        if let Some(image) = piece.and_then(|piece| art.cut(piece)) {
            drawn.insert(image);
        }
    }
    if !usable {
        drawn.insert(skinned::Greyed);
    }
    let ink = if usable {
        connect
            .and_then(|button| button.text_color)
            .map_or(theme::INK_BRIGHT, skinned::rgb)
    } else {
        theme::INK_DIM
    };
    let typeface = connect.and_then(|button| button.font);
    drawn.with_children(|inner| {
        centred(inner, area, (prebuild.label().to_owned(), typeface, ink));
    });
    words_at(
        parent,
        Area {
            y: area.y + area.height + 2.0,
            width: 320.0,
            height: 16.0,
            ..area
        },
        (prebuild.line(), Some(2), theme::INK_BRIGHT),
        (Justify::Left, false),
    );
}

/// Where the login server picker sits, from the screen's top left: on the
/// black above the screen, lined up with its boxes, so that it covers none
/// of the skin's art, where the window, as the UI lays out, has the room
/// there for its name, itself and a gap; else inside, above the account box
/// ([`PICKER`]). Ours.
fn picker_place(window_height: Option<f32>, screen_height: f32) -> Area {
    let room = window_height.map_or(0.0, |height| (height - screen_height) / 2.0);
    if room >= PICKER_NAME + PICKER.height + PICKER_GAP {
        Area {
            y: -(PICKER.height + PICKER_GAP),
            ..PICKER
        }
    } else {
        PICKER
    }
}

/// Draws the skin's list of worlds while it shows, and again when what it
/// shows changes; the same list, drawn again, keeps its place.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn worlds_screen(
    mut commands: Commands,
    (front, online, look): (Res<FrontEnd>, Res<OnlineState>, Res<LoginLook>),
    strings: Option<Res<worlds::LoginStrings>>,
    mut art: crate::sheets::Art,
    roots: Query<Entity, With<WorldsRoot>>,
    rows: Query<&ScrollPosition, With<worlds::Rows>>,
    (mut previous, mut built): (Local<Option<String>>, Local<Option<u64>>),
) {
    let list = online.world().servers();
    let shown = look
        .current
        .as_ref()
        .filter(|_| front.screen(&online) == Showing::Servers && look.drawn(&front, &online))
        .zip(list);
    let signature = shown.map(|(screens, list)| {
        format!(
            "{:p}:{}",
            Arc::as_ptr(screens),
            worlds::appearance(Some(list), &front)
        )
    });
    if *previous == signature {
        return;
    }
    *previous = signature;
    let same = shown.is_some_and(|(_, list)| *built == Some(list.selection_id));
    let offset = rows
        .iter()
        .next()
        .filter(|_| same)
        .map_or(0.0, |position| position.y);
    for root in &roots {
        commands.entity(root).despawn();
    }
    *built = None;
    let Some((screens, list)) = shown else {
        return;
    };
    let context = Context {
        front: &front,
        list: Some(list),
    };
    let strings = strings.as_deref().map(|strings| &strings.0);
    stage(
        &mut commands,
        WorldsRoot,
        &screens.worlds,
        |stage, inside| {
            pieces(stage, &mut art, &screens.worlds.pieces, &inside, context);
            status(
                stage,
                WORLDS_STATUS,
                worlds::guidance(list, &front, strings),
                Justify::Center,
            );
        },
    );
    if offset > 0.0 {
        commands.queue(move |world: &mut World| keep_place(world, offset));
    }
    *built = Some(list.selection_id);
}

/// Puts the list just drawn where the one it replaces was scrolled to.
fn keep_place(world: &mut World, offset: f32) {
    let mut rows = world.query_filtered::<&mut ScrollPosition, With<worlds::Rows>>();
    for mut position in rows.iter_mut(world) {
        position.y = offset;
    }
}

/// The screen's size: the skin's, else the official client's for its login
/// screens.
fn size(screen: &Screen) -> (f32, f32) {
    if screen.area.width > 0.0 && screen.area.height > 0.0 {
        (screen.area.width, screen.area.height)
    } else {
        SIZE
    }
}

/// A screen-filling black cover with the skin's screen in its middle, at
/// the skin's size; nothing of the screen draws outside it. Gives the
/// screen's frame, where this client's own pieces can reach past its edges.
fn stage(
    commands: &mut Commands,
    root: impl Bundle,
    screen: &Screen,
    draw: impl FnOnce(&mut ChildSpawnerCommands, Area),
) -> Entity {
    let (width, height) = size(screen);
    let mut frame = Entity::PLACEHOLDER;
    super::cover(commands, root)
        .insert(BackgroundColor(Color::BLACK))
        .with_children(|cover| {
            frame = cover
                .spawn(Node {
                    width: px(width),
                    height: px(height),
                    flex_shrink: 0.0,
                    ..default()
                })
                .with_children(|within| {
                    within
                        .spawn(Node {
                            width: percent(100),
                            height: percent(100),
                            overflow: Overflow::clip(),
                            ..default()
                        })
                        .with_children(|stage| {
                            draw(
                                stage,
                                Area {
                                    x: 0.0,
                                    y: 0.0,
                                    width,
                                    height,
                                },
                            );
                        });
                })
                .id();
        });
    frame
}

/// Where a piece sits inside its container: where the skin places it, or
/// where its anchors keep it as the container stretches.
fn place(area: Area, anchors: Option<Anchors>, inside: &Area) -> Area {
    let area = anchors.map_or(area, |anchors| anchors.within(inside.width, inside.height));
    Area {
        x: inside.x + area.x,
        y: inside.y + area.y,
        ..area
    }
}

/// A screen's pieces, inside this area, in drawing order.
fn pieces(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    pieces: &[(String, Element)],
    inside: &Area,
    context: Context,
) {
    for (name, element) in pieces {
        match element {
            Element::Image {
                area,
                piece: Some(piece),
                ..
            } => {
                let area = place(*area, None, inside);
                skinned::picture(
                    parent,
                    art,
                    piece,
                    at(area.x, area.y, area.width, area.height),
                );
            }
            Element::Label(label) => self::label(parent, name, label, inside, context),
            Element::Button(button) => self::button(parent, art, button, inside, context),
            Element::TextBox(text) => self::text_box(parent, art, text, inside, context),
            Element::Listbox(list) => self::list(parent, art, list, inside, context),
            Element::View(view) => self::view(parent, art, view, inside, context),
            _ => (),
        }
    }
}

/// A label: the skin's words, or what the client fills in. The world
/// Quick Connect and Play Last Server play on is the one last played on
/// this login server; the account's expansions, which the session does not
/// report, stay blank.
fn label(
    parent: &mut ChildSpawnerCommands,
    name: &str,
    label: &Label,
    inside: &Area,
    context: Context,
) {
    let words = match name {
        "LOGIN_QuickConnectToLabel" | "SERVERSELECT_LastServerLabel" => context
            .front
            .remembered_world()
            .unwrap_or_default()
            .to_owned(),
        "SERVERSELECT_ExpansionsLabel" => String::new(),
        _ => label.text.clone(),
    };
    let justify = match label.align {
        Align::Left => Justify::Left,
        Align::Center => Justify::Center,
        Align::Right => Justify::Right,
    };
    let area = place(label.area, label.anchors, inside);
    let ink = label.color.map_or(theme::INK_BRIGHT, skinned::rgb);
    words_at(
        parent,
        area,
        (words, label.font, ink),
        (justify, label.wraps),
    );
}

/// Words in a box, set as the skin sets them: on one line, or wrapping
/// where it lets them.
fn words_at(
    parent: &mut ChildSpawnerCommands,
    area: Area,
    (words, font, ink): (String, Option<u8>, Color),
    (justify, wraps): (Justify, bool),
) {
    let line_break = if wraps {
        LineBreak::WordBoundary
    } else {
        LineBreak::NoWrap
    };
    parent
        .spawn(Node {
            overflow: Overflow::clip(),
            ..at(area.x, area.y, area.width, area.height)
        })
        .with_child((
            theme::text(words, skinned::font(font), ink),
            TextLayout::new(justify, line_break),
            Node {
                width: percent(100),
                ..default()
            },
        ));
}

/// What a login screen's button does.
#[derive(Clone, Copy)]
enum Does {
    /// What the login screen's control of this action does.
    Login(form::Action),
    /// What the list of worlds' control of this action does.
    Worlds(worlds::Action),
}

/// What a button the skin names does on this screen, and whether it does
/// it now; none for a button this client has nothing for yet, as the login
/// chat, the news, the credits and ordering an expansion.
fn does(id: Option<&str>, context: Context) -> Option<(Does, bool)> {
    let front = context.front;
    let idle = !front.running();
    let availability = front.chosen().map(|server| &server.availability);
    let here = availability == Some(&Availability::Here);
    match (context.list, id?) {
        (None, "ConnectButton") => Some((
            Does::Login(form::Action::Connect),
            idle && !matches!(availability, None | Some(Availability::Unavailable(_))),
        )),
        // Quick Connect plays on a world, so it needs one remembered here.
        (None, "QuickConnectButton") => Some((
            Does::Login(form::Action::QuickConnect),
            idle && here && front.remembered_world().is_some(),
        )),
        (None, "CancelButton") => Some((Does::Login(form::Action::Cancel), true)),
        (Some(list), "PlayButton") => Some((
            Does::Worlds(worlds::Action::Play),
            list.asked.is_none() && front.highlighted.is_some(),
        )),
        (Some(list), "PlayLastServerButton") => Some((
            Does::Worlds(worlds::Action::PlayLast),
            list.asked.is_none()
                && list.servers.iter().any(|server| {
                    server.status.open()
                        && front
                            .remembered_world()
                            .is_some_and(|last| server.name.eq_ignore_ascii_case(last))
                }),
        )),
        // Exit leaves the list for the login screen (inferred: the official
        // client's leads back to a main menu this client does not draw).
        (Some(_), "ExitButton") => Some((Does::Worlds(worlds::Action::Back), true)),
        _ => None,
    }
}

/// A button: the skin's pictures and words, lit as the pointer moves over
/// it, greyed while it does nothing, and greyed for good, with the reason
/// on hover, where this client has nothing for it.
fn button(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    button: &SkinnedButton,
    inside: &Area,
    context: Context,
) {
    let area = place(button.area, button.anchors, inside);
    let does = does(button.id.as_deref(), context);
    let usable = does.is_some_and(|(_, usable)| usable);
    let mut drawn = parent.spawn((
        Button,
        skinned::SkinButton(button.look.clone()),
        at(area.x, area.y, area.width, area.height),
    ));
    let look = if usable {
        button.look.normal.as_ref()
    } else {
        button
            .look
            .disabled
            .as_ref()
            .or(button.look.normal.as_ref())
    };
    if let Some(image) = look.and_then(|piece| art.cut(piece)) {
        drawn.insert(image);
    }
    match does {
        Some((Does::Login(action), _)) => drawn.insert(action),
        Some((Does::Worlds(action), _)) => drawn.insert(action),
        None => drawn.insert(crate::outbox::Needs::Missing),
    };
    if !usable {
        drawn.insert(skinned::Greyed);
    }
    let Some(text) = &button.text else {
        return;
    };
    let ink = if usable {
        button.text_color.map_or(theme::INK_BRIGHT, skinned::rgb)
    } else {
        theme::INK_DIM
    };
    drawn.with_children(|inner| {
        centred(inner, area, (text.clone(), button.font, ink));
    });
}

/// Words in the middle of a box this size.
fn centred(
    parent: &mut ChildSpawnerCommands,
    area: Area,
    (words, font, ink): (String, Option<u8>, Color),
) {
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            overflow: Overflow::clip(),
            ..at(0.0, 0.0, area.width, area.height)
        })
        .with_child((
            theme::text(words, skinned::font(font), ink),
            TextLayout::new(Justify::Center, LineBreak::NoWrap),
        ));
}

/// The background and border a template draws over a box this size; what
/// lies inside the border.
fn chrome(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    (template, border): (Option<&WindowTemplate>, bool),
    (width, height): (f32, f32),
) -> Area {
    let whole = Area {
        x: 0.0,
        y: 0.0,
        width,
        height,
    };
    let Some(template) = template else {
        return whole;
    };
    if let Some(image) = template
        .background
        .as_deref()
        .and_then(|file| art.texture(file))
    {
        parent.spawn((
            ImageNode {
                image,
                image_mode: NodeImageMode::Tiled {
                    tile_x: true,
                    tile_y: true,
                    stretch_value: 1.0,
                },
                ..default()
            },
            at(0.0, 0.0, width, height),
        ));
    }
    if border {
        skinned::border(parent, art, &template.border, (width, height))
    } else {
        whole
    }
}

/// A box of text: the account box, and the password box, which shows a
/// star for each letter. A click on one types there.
fn text_box(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    text: &TextBox,
    inside: &Area,
    context: Context,
) {
    let front = context.front;
    let area = place(text.area, text.anchors, inside);
    let filled = match (context.list, text.id.as_deref()) {
        (None, Some("UsernameEdit")) => {
            Some((form::Action::Account, front.account.clone(), Field::Account))
        }
        (None, Some("PasswordEdit")) => Some((
            form::Action::Password,
            "*".repeat(front.password.chars().count()),
            Field::Password,
        )),
        _ => None,
    };
    let mut drawn = parent.spawn(at(area.x, area.y, area.width, area.height));
    if let Some((action, ..)) = &filled {
        // A box takes the typing as the press begins.
        drawn.insert((Button, *action, crate::clicks::OnPress));
    }
    drawn.with_children(|frame| {
        let inner = chrome(
            frame,
            art,
            (text.template.as_ref(), true),
            (area.width, area.height),
        );
        let Some((_, words, field)) = filled else {
            return;
        };
        // A caret shows where typing goes, while the box takes it.
        let typing = front.field == field && !front.running();
        let words = if typing { format!("{words}_") } else { words };
        let ink = if front.running() {
            theme::INK_DIM
        } else {
            text.color.map_or(theme::INK_BRIGHT, skinned::rgb)
        };
        frame
            .spawn(Node {
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                padding: UiRect::horizontal(px(4)),
                ..at(inner.x, inner.y, inner.width, inner.height)
            })
            .with_child((
                theme::text(words, skinned::font(text.font), ink),
                TextLayout::new(Justify::Left, LineBreak::NoWrap),
            ));
    });
}

/// The list of worlds, in the skin's columns: each world's name, then how
/// many play there or that it is down or locked, with the highlighted world
/// lit; it scrolls, with the skin's scrollbar where the skin gives one.
fn list(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    list: &Listbox,
    inside: &Area,
    context: Context,
) {
    let Some(worlds) = context.list else {
        return;
    };
    let area = list
        .anchors
        .map(|anchors| anchors.within(inside.width, inside.height))
        .or(list.area)
        .map_or(*inside, |area| place(area, None, inside));
    let asked = worlds.asked.is_some();
    let size = skinned::font(list.font);
    let row_height = size.px() + 5.0;
    parent
        .spawn((
            Node {
                overflow: Overflow::clip(),
                ..at(area.x, area.y, area.width, area.height)
            },
            crate::windows::KeepsPress,
        ))
        .with_children(|frame| {
            let inner = chrome(
                frame,
                art,
                (list.template.as_ref(), true),
                (area.width, area.height),
            );
            let heading = skinned::headings(frame, art, list, (&inner, theme::INK_BRIGHT));
            let bar = list.scrollbar.as_ref();
            let bar_width = bar.map_or(0.0, skinned::scrollbar::width);
            let widths: Vec<f32> = list.columns.iter().map(|column| column.width).collect();
            let rows = frame
                .spawn((
                    worlds::Rows,
                    TakesWheel,
                    ScrollPosition::default(),
                    Node {
                        flex_direction: FlexDirection::Column,
                        overflow: Overflow::scroll_y(),
                        ..at(
                            inner.x + 2.0,
                            inner.y + heading + 2.0,
                            (inner.width - 4.0 - bar_width).max(0.0),
                            (inner.height - heading - 4.0).max(0.0),
                        )
                    },
                ))
                .with_children(|rows| {
                    for (index, server) in worlds.servers.iter().enumerate() {
                        let open = server.status.open();
                        let ink = if open && !asked {
                            theme::INK_BRIGHT
                        } else {
                            theme::INK_DIM
                        };
                        let highlighted = context.front.highlighted == Some(index);
                        let mut row = rows.spawn((
                            Button,
                            worlds::Action::World(index),
                            // A row is chosen as the press begins.
                            crate::clicks::OnPress,
                            Node {
                                flex_shrink: 0.0,
                                height: px(row_height),
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(if highlighted { HIGHLIGHT } else { Color::NONE }),
                        ));
                        if !open {
                            row.insert(crate::tooltip::Tooltip(
                                "This world takes no players now".to_owned(),
                            ));
                        }
                        row.with_children(|cells| {
                            let texts = [server.name.clone(), worlds::detail(server)];
                            for (index, words) in texts.into_iter().enumerate() {
                                let width = widths.get(index).copied().unwrap_or(100.0);
                                cells
                                    .spawn(Node {
                                        width: px(width),
                                        flex_shrink: 0.0,
                                        overflow: Overflow::clip(),
                                        padding: UiRect::horizontal(px(2)),
                                        ..default()
                                    })
                                    .with_child((
                                        theme::text(words, size, ink),
                                        TextLayout::new(Justify::Left, LineBreak::NoWrap),
                                    ));
                            }
                        });
                    }
                })
                .id();
            if let Some(look) = bar {
                skinned::scrollbar::spawn(frame, art, look, &inner, (rows, None));
            }
        });
}

/// A window within the screen, as the box of the account's expansions and
/// the list's backdrop: its template's background and, where it has one,
/// its border, then its pieces.
fn view(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    view: &View,
    inside: &Area,
    context: Context,
) {
    let area = place(view.area, view.anchors, inside);
    parent
        .spawn(Node {
            overflow: Overflow::clip(),
            ..at(area.x, area.y, area.width, area.height)
        })
        .with_children(|frame| {
            let inner = chrome(
                frame,
                art,
                (view.template.as_ref(), view.border),
                (area.width, area.height),
            );
            pieces(frame, art, &view.pieces, &inner, context);
        });
}

/// The login server picker, at its place ([`picker_place`]): its name over
/// a button, drawn as the skin draws its Connect button, that shows the
/// login server chosen and chooses the next one; hovering it says what
/// Connect does there. Ours: the official client logs in only where
/// `eqhost.txt` says.
fn picker(
    parent: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    (screen, area): (&Screen, Area),
    front: &FrontEnd,
) {
    let Some(server) = front.chosen() else {
        return;
    };
    let connect = screen.pieces.iter().find_map(|(_, element)| match element {
        Element::Button(button) if button.id.as_deref() == Some("ConnectButton") => Some(button),
        _ => None,
    });
    let typeface = connect.and_then(|button| button.font);
    words_at(
        parent,
        Area {
            y: area.y - PICKER_NAME,
            height: 16.0,
            ..area
        },
        ("Login server".to_owned(), Some(2), theme::INK_BRIGHT),
        (Justify::Center, false),
    );
    let idle = !front.running();
    let mut drawn = parent.spawn((
        Button,
        form::Action::NextServer,
        at(area.x, area.y, area.width, area.height),
    ));
    if let Some(look) = connect.map(|button| &button.look) {
        drawn.insert(skinned::SkinButton(look.clone()));
        let piece = if idle {
            look.normal.as_ref()
        } else {
            look.disabled.as_ref().or(look.normal.as_ref())
        };
        if let Some(image) = piece.and_then(|piece| art.cut(piece)) {
            drawn.insert(image);
        }
    }
    if !idle {
        drawn.insert(skinned::Greyed);
    }
    let note = match &server.availability {
        Availability::Here => String::new(),
        Availability::Reopens(folder) => form::reopens(folder),
        Availability::Unavailable(reason) => reason.clone(),
    };
    let tip = if front.servers.len() > 1 {
        format!("Click for the next login server. {note}")
    } else {
        note
    };
    drawn.insert(crate::tooltip::Tooltip(tip.trim().to_owned()));
    let ink = match (&server.availability, idle) {
        (Availability::Unavailable(_), _) | (_, false) => theme::INK_DIM,
        _ => connect
            .and_then(|button| button.text_color)
            .map_or(theme::INK_BRIGHT, skinned::rgb),
    };
    drawn.with_children(|inner| centred(inner, area, (server.name.clone(), typeface, ink)));
}

/// A line of this client's own, saying what is happening.
fn status(parent: &mut ChildSpawnerCommands, area: Area, words: String, justify: Justify) {
    words_at(
        parent,
        area,
        (words, Some(2), theme::INK_BRIGHT),
        (justify, true),
    );
}

#[cfg(test)]
mod tests;
