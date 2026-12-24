//! The login form over the live scene: the skin's own controls at the
//! window's right under its logo ([`super::panel`]), where the scene darkens
//! gently, with no frame or plate round them; the login server picker over
//! them, the navmesh batch under them, and what else the skin's screen says,
//! its trademark lines, at the window's bottom left. Ours, laid out as Adam
//! chose (12-22) and with the soft edges asked for after (12-23).
use super::{
    Area, CACHE_HEIGHT, Context, Element, Justify, LOGIN_STATUS, LoginRoot, PICKER, PICKER_NAME,
    Screen, Tools, at, hint, picker, pieces, place, size, status, still, whole_picture, words_at,
};
use crate::{
    controls_base::Button,
    navmesh_prebuild::{self, NavmeshPrebuild},
    skinned, theme,
};
use bevy::prelude::*;

/// The smallest window the form stands beside the scene in; a smaller one
/// shows the login screen as it is without the scene.
const SMALLEST: (f32, f32) = (800.0, 600.0);

/// How far the form keeps from the window's right, as a share of the
/// window's width, and at the least.
const MARGIN: (f32, f32) = (0.05, 16.0);

/// The form's room to each side of its middle.
const SIDE: f32 = 189.0;

/// How far the skin's other words keep from the window's bottom left, and
/// each one's height.
const CORNER: f32 = 16.0;
const LINE: f32 = 16.0;

/// The gap between the logo and the picker over it, and the form's last line
/// and the navmesh batch's under it.
const GAP: f32 = 8.0;

/// The navmesh batch's line, small, as it is no part of logging in.
const PREBUILD_HEIGHT: f32 = 18.0;
const PREBUILD_INK: Color = Color::srgb(0.75, 0.75, 0.75);

/// How dark the scene is made behind the form, and in what colour.
const DARK: f32 = 0.74;
const NIGHT: Srgba = Srgba::rgb(0.02, 0.024, 0.035);

/// How far the scene takes to darken, at the most and as a share of a
/// narrower window, and how far left of the form's middle it is darkest.
const FADE: (f32, f32) = (560.0, 0.3);
const DARKEST: f32 = 80.0;

/// Where everything stands, from the window's top left, in whole units: one
/// is a pixel of the screen here ([`crate::device_pixels`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Beside {
    /// The top left corner the login screen's own places count from.
    pub(super) origin: Vec2,
    /// The login server picker's button; its name stands over it.
    pub(super) picker: Area,
    /// The navmesh batch's line.
    pub(super) prebuild: Area,
    /// Where the scene begins to darken.
    pub(super) darkens: f32,
    /// Where the checkbox stands when the disk cache is offered.
    pub(super) cache: Option<Area>,
    /// Under where the last of the skin's other words stands.
    pub(super) words: Vec2,
}

/// The middle of the form in a window this wide.
fn middle(width: f32) -> f32 {
    (width - (width * MARGIN.0).max(MARGIN.1) - SIDE).floor()
}

/// The share of a window, from its left, that the form leaves to the scene.
pub(crate) fn free_share((width, height): (f32, f32)) -> f32 {
    if fits((width, height)) {
        (middle(width) - SIDE) / width
    } else {
        1.0
    }
}

fn fits((width, height): (f32, f32)) -> bool {
    width >= SMALLEST.0 && height >= SMALLEST.1
}

impl Beside {
    /// Where everything stands in a window of this size, as the UI lays out,
    /// round a form whose logo and controls fill this box of the login
    /// screen; None in a window too small.
    pub(super) fn in_window(
        (width, height): (f32, f32),
        form: &Area,
        batch: bool,
        cache: bool,
    ) -> Option<Self> {
        if !fits((width, height)) {
            return None;
        }
        let middle = middle(width);
        let over = PICKER_NAME + PICKER.height + GAP;
        let offset = if batch { PREBUILD_HEIGHT + 2.0 } else { 0.0 };
        let footer = if cache {
            offset + CACHE_HEIGHT
        } else {
            PREBUILD_HEIGHT
        };
        let tall = over + form.height + GAP + footer;
        let top = ((height - tall) / 2.0).max(0.0).floor();
        let origin = Vec2::new(
            (middle - form.x - form.width / 2.0).floor(),
            (top + over - form.y).floor(),
        );
        let prebuild = Area {
            x: middle - SIDE,
            y: (origin.y + form.y + form.height + GAP).floor(),
            width: 2.0 * SIDE,
            height: PREBUILD_HEIGHT,
        };
        Some(Self {
            origin,
            picker: Area {
                x: middle - PICKER.width / 2.0,
                y: top + PICKER_NAME,
                ..PICKER
            },
            prebuild,
            cache: cache.then_some(Area {
                y: prebuild.y + offset,
                height: CACHE_HEIGHT,
                ..prebuild
            }),
            darkens: (middle - DARKEST - FADE.0.min(width * FADE.1)).floor(),
            words: Vec2::new(CORNER, height - CORNER),
        })
    }
}

/// The box round what the player uses on the login screen: its buttons and
/// its boxes. None for a screen with neither.
pub(super) fn controls(screen: &Screen) -> Option<Area> {
    let inside = whole(screen);
    screen
        .pieces
        .iter()
        .filter_map(|(_, element)| match element {
            Element::Button(button) => Some(place(button.area, button.anchors, &inside)),
            Element::TextBox(text) => Some(place(text.area, text.anchors, &inside)),
            _ => None,
        })
        .reduce(|all, area| around(&all, &area))
}

/// The box round the whole form, from its logo's letters or its first words
/// to its last line.
pub(super) fn form_box(screen: &Screen, controls: &Area, letters: Option<&Area>) -> Area {
    let inside = whole(screen);
    let rows = |area: &Area| Area {
        x: controls.x,
        width: controls.width,
        ..*area
    };
    let own = screen
        .pieces
        .iter()
        .filter_map(|(_, element)| match element {
            Element::Label(label) if !elsewhere(element, &inside, controls) => {
                Some(rows(&place(label.area, label.anchors, &inside)))
            }
            _ => None,
        });
    own.chain(letters.map(rows))
        .chain([rows(&LOGIN_STATUS)])
        .fold(*controls, |all, area| around(&all, &area))
}

/// The box round two.
fn around(one: &Area, other: &Area) -> Area {
    let (x, y) = (one.x.min(other.x), one.y.min(other.y));
    Area {
        x,
        y,
        width: (one.x + one.width).max(other.x + other.width) - x,
        height: (one.y + one.height).max(other.y + other.height) - y,
    }
}

/// Whether an element of the login screen stands to one side of its form, on
/// the part of the skin's picture the scene takes the place of.
fn elsewhere(element: &Element, screen: &Area, controls: &Area) -> bool {
    let (area, anchors) = match element {
        Element::Label(label) => (label.area, label.anchors),
        Element::View(view) => (view.area, view.anchors),
        _ => return false,
    };
    let area = place(area, anchors, screen);
    let middle = area.x + area.width / 2.0;
    !(controls.x..=controls.x + controls.width).contains(&middle)
}

/// The login screen's own box.
fn whole(screen: &Screen) -> Area {
    let (width, height) = size(screen);
    Area {
        x: 0.0,
        y: 0.0,
        width,
        height,
    }
}

/// The scene's darkening behind the form: from nothing, evenly at both ends,
/// to [`DARK`].
fn darkness() -> Vec<ColorStop> {
    const STEPS: u8 = 12;
    (0..=STEPS)
        .map(|step| {
            let along = f32::from(step) / f32::from(STEPS);
            let share = DARK * along * along * (3.0 - 2.0 * along);
            ColorStop::auto(NIGHT.with_alpha(share))
        })
        .collect()
}

/// Draws the login screen over the live scene.
pub(super) fn draw(
    commands: &mut Commands,
    art: &mut crate::sheets::Art,
    (screen, logo, controls): (&Screen, Option<&(Handle<Image>, Area)>, &Area),
    stands: &Beside,
    (context, tools): (Context, &Tools),
) {
    let inside = whole(screen);
    let front = context.front;
    let ends = stands.picker.x + stands.picker.width / 2.0 - DARKEST;
    super::super::cover(commands, LoginRoot)
        .insert(BackgroundColor(Color::NONE))
        .with_children(|window| {
            window.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(stands.darkens),
                    width: px(ends - stands.darkens),
                    height: percent(100),
                    ..default()
                },
                BackgroundGradient::from(LinearGradient::to_right(darkness())),
            ));
            window.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(ends),
                    right: px(0),
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(NIGHT.with_alpha(DARK).into()),
            ));
            let said = screen
                .pieces
                .iter()
                .filter(|(_, element)| elsewhere(element, &inside, controls));
            other_words(window, said, stands.words, stands.cache);
            if front.chosen().is_some() {
                picker(window, art, (screen, stands.picker), front);
            }
            if let Some(prebuild) = tools.prebuild.as_deref() {
                prebuild_line(window, stands.prebuild, prebuild);
            }
            if let Some(cache) = stands.cache {
                tools.cache_row(
                    window,
                    Node {
                        justify_content: JustifyContent::Center,
                        ..at(cache.x, cache.y, cache.width, cache.height)
                    },
                );
            }
            window
                .spawn(at(
                    stands.origin.x,
                    stands.origin.y,
                    inside.width,
                    inside.height,
                ))
                .with_children(|stage| {
                    if let Some((image, area)) = logo {
                        whole_picture(stage, image.clone(), *area);
                    }
                    let own = screen.pieces.iter().filter(|(_, element)| {
                        !still(element) && !elsewhere(element, &inside, controls)
                    });
                    pieces(stage, art, own, &inside, context);
                    status(stage, LOGIN_STATUS, hint(front), Justify::Center);
                });
        })
        // Words read over any scene.
        .insert_recursive::<Children>(TextShadow {
            offset: Vec2::splat(1.0),
            color: Color::BLACK,
        });
}

/// Keep the skin's words to the left of the controls. In a narrow window
/// the long trademark lines wrap up from the corner.
fn other_words<'a>(
    window: &mut ChildSpawnerCommands,
    said: impl Iterator<Item = &'a (String, Element)>,
    foot: Vec2,
    cache: Option<Area>,
) {
    let said: Vec<_> = said
        .filter_map(|(_, element)| match element {
            Element::Label(label) => {
                let words = label.text.split_whitespace().collect::<Vec<_>>().join(" ");
                (!words.is_empty()).then_some((words, label))
            }
            _ => None,
        })
        .collect();
    let Some(cache) = cache.filter(|area| area.x < foot.x + SMALLEST.0) else {
        let mut y = foot.y - LINE * f32::from(u8::try_from(said.len()).unwrap_or(u8::MAX));
        for (words, label) in said {
            let area = Area {
                x: foot.x,
                y,
                width: SMALLEST.0,
                height: LINE,
            };
            let ink = label.color.map_or(theme::INK_BRIGHT, skinned::rgb);
            words_at(
                window,
                area,
                (words, label.font, ink),
                (Justify::Left, false),
            );
            y += LINE;
        }
        return;
    };
    window
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: px(CORNER),
            bottom: px(CORNER),
            width: px(cache.x - 2.0 * CORNER),
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .with_children(|column| {
            for (words, label) in said {
                let ink = label.color.map_or(theme::INK_BRIGHT, skinned::rgb);
                column.spawn((
                    theme::text(words, skinned::font(label.font), ink),
                    Node {
                        min_height: px(LINE),
                        ..default()
                    },
                ));
            }
        });
}

/// The navmesh batch on one line: what a press does, underlined, and how far
/// the batch is.
fn prebuild_line(window: &mut ChildSpawnerCommands, area: Area, prebuild: &NavmeshPrebuild) {
    let line = prebuild.line();
    let line = line.strip_prefix("Navmeshes: ").unwrap_or(&line).to_owned();
    let size = skinned::font(Some(2));
    window
        .spawn(Node {
            justify_content: JustifyContent::Center,
            overflow: Overflow::clip(),
            ..at(area.x, area.y, area.width, area.height)
        })
        .with_children(|row| {
            let mut pressed = row.spawn((
                Button,
                navmesh_prebuild::Toggle,
                Node {
                    column_gap: px(8),
                    flex_shrink: 0.0,
                    ..default()
                },
                crate::tooltip::Tooltip(super::PREBUILD_TIP.to_owned()),
            ));
            if !prebuild.usable() {
                pressed.insert(skinned::Greyed);
            }
            pressed.with_children(|words| {
                let still = TextLayout::new(Justify::Left, LineBreak::NoWrap);
                let mut does =
                    words.spawn((theme::text(prebuild.label(), size, PREBUILD_INK), still));
                if prebuild.usable() {
                    does.insert(bevy::text::Underline);
                }
                words.spawn((theme::text(line, size, PREBUILD_INK), still));
            });
        });
}

#[cfg(test)]
#[path = "beside_tests.rs"]
mod tests;
