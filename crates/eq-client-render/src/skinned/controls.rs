//! The skin's sliders, drop-downs and lists, drawn with its own pieces and
//! tied to what the client keeps: the Options window's Far Clip Plane, Max
//! FPS, Mouselook Sensitivity and Sound Volume sliders, its key list with the filter above
//! it, and the quantity window's slider and number box. A control the client
//! keeps nothing for is drawn greyed out, as its buttons are.
use super::{Area, Owner, at, border, picture, to_f32};
use crate::controls_base::{Button, Interaction};
use crate::options::OptionsState;
use crate::theme::{self, Size};
use bevy::{prelude::*, ui::RelativeCursorPosition};
use eq_client_assets::sidl::{Listbox, Slider};
use eq_client_core::options::Level;

/// How tall a list's heading and each of its rows are.
pub(crate) const ROW_HEIGHT: f32 = 15.0;

/// What a skin's slider sets, as its window says.
pub(crate) enum Sets {
    /// One of the Options window's settings.
    Level(Level),
    /// Something of the window's own, which its systems set in [`Slid`].
    Own(Box<dyn Fn(&mut EntityCommands)>),
}

impl Sets {
    /// A slider that carries this, which the window's systems read.
    pub(crate) fn carries<C: Component + Clone>(component: C) -> Self {
        Self::Own(Box::new(move |slider| {
            slider.insert(component.clone());
        }))
    }

    const fn level(&self) -> Option<Level> {
        match self {
            Self::Level(level) => Some(*level),
            Self::Own(_) => None,
        }
    }
}

/// Where the windows' own systems take what a slider's press sets
/// ([`SkinSlider::pressed`]) and say where its thumb stands
/// ([`SkinSlider::stand`]): after [`slide`] and before [`show_sliders`].
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Slid;

/// What a slider's value label shows: the setting, if the client keeps one
/// for the slider, or nothing.
pub(crate) enum ValueLabel {
    Shows(Level),
    /// The mode of one kind of server filter, on the Filters page.
    Filter(eq_client_core::filters::FilterCategory),
    /// The Filters page's note on when a change reaches the server.
    FilterNote,
    Blank,
}

/// A slider the client keeps something for: pressing or dragging along it
/// sets it.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct SkinSlider {
    /// The setting it sets, or None for something of its window's own.
    pub(crate) level: Option<Level>,
    /// How far along it a press lies, for its window.
    pressed: Option<f32>,
    /// Where its window's own setting stands along it, from 0 to 1.
    stands: f32,
    /// The slider's width.
    width: f32,
    /// The thumb's width.
    thumb: f32,
    /// What a press chooses for a setting that rescales the layout
    /// ([`Level::rescales_layout`]), shown by the thumb and value label and
    /// set only once the press ends. A slider taken away mid-drag, with its
    /// window closed, takes its choice with it, and the setting stays.
    held: Option<u16>,
}

impl SkinSlider {
    /// A semantic channel target for scripts using the original option keys.
    pub(crate) const fn channel(level: Level) -> Self {
        Self {
            level: Some(level),
            pressed: None,
            stands: 0.0,
            width: 1.0,
            thumb: 0.0,
            held: None,
        }
    }

    #[cfg(test)]
    pub(crate) const fn test_level(level: Level) -> Self {
        Self::test(Some(level))
    }

    #[cfg(test)]
    pub(crate) const fn test(level: Option<Level>) -> Self {
        Self {
            level,
            pressed: None,
            stands: 0.0,
            width: 150.0,
            thumb: 15.0,
            held: None,
        }
    }

    /// How far along the slider a press lies this frame, from 0 to 1 and
    /// beyond either end, where the slider sets something of its window's own.
    pub(crate) const fn pressed(&self) -> Option<f32> {
        self.pressed
    }

    /// Puts the thumb this far along the slider, from 0 to 1.
    pub(crate) fn stand(slider: &mut Mut<Self>, along: f32) {
        if slider.stands.to_bits() != along.to_bits() {
            slider.stands = along;
        }
    }

    /// The setting's place along the slider for the pointer at this point
    /// across it, from -0.5 at its left edge to 0.5 at its right: the
    /// thumb's middle follows the pointer.
    fn fraction(&self, across: f32) -> f32 {
        let travel = (self.width - self.thumb).max(1.0);
        ((across + 0.5) * self.width - self.thumb / 2.0) / travel
    }

    /// Where across the slider the pointer puts the setting at this place
    /// along it, for a script's press.
    pub(crate) fn across(&self, fraction: f32) -> f32 {
        let travel = (self.width - self.thumb).max(1.0);
        (fraction * travel + self.thumb / 2.0) / self.width.max(1.0) - 0.5
    }
}

/// A slider's thumb, which sits where its setting does along the track.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct SliderThumb {
    /// How far the thumb travels from the track's left.
    travel: f32,
}

/// A label that shows a slider's setting.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct LevelValue(pub(crate) Level);

/// What a setting's slider says on hover, where its caption leaves more to
/// say.
const fn tip(level: Level) -> Option<&'static str> {
    match level {
        Level::RunSpeed => {
            Some("Scale forward running from 1.00x to 1.40x. Use 1.00x for ordinary speed.")
        }
        Level::UiScale => Some(
            "Draw this client's windows from 50 % to 200 % of the desktop's size. \
             The new size takes effect when you let go. Right-click for 100 %, \
             or type /uiscale 100.",
        ),
        _ => None,
    }
}

/// A slider: its track between its end caps, and its thumb where its
/// setting is.
pub(super) fn slider(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    slider: &Slider,
    inside: &Area,
    owner: Owner,
) {
    let area = slider.area;
    let look = &slider.look;
    let sets = slider
        .id
        .as_deref()
        .and_then(|id| owner.skin.slider(id, owner.id));
    let size = |piece: Option<&eq_client_assets::sidl::Piece>| {
        piece.map_or((0.0, 0.0), |piece| {
            (to_f32(piece.width), to_f32(piece.height))
        })
    };
    let thumb_piece = if sets.is_some() {
        look.thumb.normal.as_ref()
    } else {
        look.thumb.disabled.as_ref().or(look.thumb.normal.as_ref())
    };
    let (thumb_width, thumb_height) = size(thumb_piece);
    let travel = (area.width - thumb_width).max(0.0);
    let mut node = window.spawn(at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    ));
    if let Some(sets) = &sets {
        let level = sets.level();
        node.insert((
            Button,
            SkinSlider {
                level,
                pressed: None,
                stands: 0.0,
                width: area.width,
                thumb: thumb_width,
                held: None,
            },
            RelativeCursorPosition::default(),
        ));
        if let Sets::Own(carry) = sets {
            carry(&mut node);
        }
        if let Some(level) = level
            && let Some(capability) = level.needs()
        {
            node.insert(crate::outbox::Needs::Capability(capability));
        }
        if let Some(tip) = level.and_then(tip) {
            node.insert(crate::tooltip::Tooltip(tip.to_owned()));
        }
    } else {
        node.insert(super::missing());
    }
    node.with_children(|track| {
        let (left, left_height) = size(look.cap_left.as_ref());
        let (right, right_height) = size(look.cap_right.as_ref());
        let (_, height) = size(look.background.as_ref());
        let middle = |height: f32| (area.height - height) / 2.0;
        if let Some(piece) = &look.cap_left {
            picture(
                track,
                art,
                piece,
                at(0.0, middle(left_height), left, left_height),
            );
        }
        if let Some(piece) = &look.background {
            let width = (area.width - left - right).max(0.0);
            picture(track, art, piece, at(left, middle(height), width, height));
        }
        if let Some(piece) = &look.cap_right {
            picture(
                track,
                art,
                piece,
                at(
                    area.width - right,
                    middle(right_height),
                    right,
                    right_height,
                ),
            );
        }
        if let Some(image) = thumb_piece.and_then(|piece| art.cut(piece)) {
            let mut thumb = track.spawn((
                image,
                at(0.0, middle(thumb_height), thumb_width, thumb_height),
            ));
            if sets.is_some() {
                thumb.insert(SliderThumb { travel });
            }
        }
    });
}

type SliderInputs<'w, 's> = Query<
    'w,
    's,
    (
        &'static Interaction,
        &'static mut SkinSlider,
        &'static RelativeCursorPosition,
        Has<OnlyScripted>,
        Has<crate::tooltip::ScriptPressed>,
    ),
>;

/// A slider only a script's pointer sets, as one drawn over by a control of
/// the window's own.
#[derive(Component, Clone, Copy, Default)]
pub(crate) struct OnlyScripted;

/// Sets a slider's setting from where the pointer presses or drags it.
///
/// A setting that rescales the layout ([`Level::rescales_layout`]) is held
/// on the slider while the press lasts and set once as it ends, by the
/// mouse's release or a script's one-frame press. Set each frame, the new
/// scale would move the window and the slider under a pointer that holds
/// still, the pointer would then read near one end, and the scale would
/// swing between its ends frame after frame. A right-click on such a
/// slider returns the setting to its default.
pub(crate) fn slide(
    mut sliders: SliderInputs,
    online: Res<crate::online::OnlineState>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    mut state: ResMut<OptionsState>,
) {
    let down = |button| mouse.as_ref().is_some_and(|mouse| mouse.pressed(button));
    let left = down(MouseButton::Left);
    // A right-click that isn't part of a left drag.
    let right_click = !left
        && mouse
            .as_ref()
            .is_some_and(|mouse| mouse.just_pressed(MouseButton::Right));
    let right_held = !left && down(MouseButton::Right);
    for (interaction, mut slider, cursor, picker, scripted) in &mut sliders {
        if picker && !scripted {
            continue;
        }

        let pressed = (*interaction == Interaction::Pressed)
            .then_some(cursor.normalized)
            .flatten()
            .map(|at| slider.fraction(at.x));
        let Some(level) = slider.level else {
            if slider.pressed != pressed {
                slider.pressed = pressed;
            }
            continue;
        };
        if level
            .needs()
            .is_some_and(|capability| !crate::outbox::offered(online.world(), capability))
        {
            continue;
        }
        let value = if level.rescales_layout() {
            if right_click && *interaction != Interaction::None {
                if slider.held.is_some() {
                    slider.held = None;
                }
                Some(eq_client_core::options::Options::default().level(level))
            } else if *interaction == Interaction::Pressed && !right_held {
                if let Some(along) = pressed {
                    let value = level.at(along);
                    if slider.held != Some(value) {
                        slider.held = Some(value);
                    }
                }
                continue;
            } else if slider.held.is_some() && left {
                // The left button still holds the press the slider took.
                continue;
            } else if slider.held.is_some() {
                slider.held.take()
            } else {
                None
            }
        } else {
            pressed.map(|along| level.at(along))
        };
        if let Some(value) = value
            && state.options.level(level) != value
        {
            state.options.set_level(level, value);
        }
    }
}

/// Puts each slider's thumb where its setting is, and each value label's
/// words to it.
pub(crate) fn show_sliders(
    state: Res<OptionsState>,
    sliders: Query<&SkinSlider>,
    mut thumbs: Query<(&SliderThumb, &ChildOf, &mut Node)>,
    mut labels: Query<(&LevelValue, &mut Text)>,
) {
    // What a press holds shows in place of the setting, which waits for
    // the press to end.
    let shown = |level: Level| {
        sliders
            .iter()
            .find_map(|slider| slider.held.filter(|_| slider.level == Some(level)))
            .unwrap_or_else(|| state.options.level(level))
    };
    for (thumb, slider, mut node) in &mut thumbs {
        let Ok(slider) = sliders.get(slider.parent()) else {
            continue;
        };
        let along = slider
            .level
            .map_or(slider.stands, |level| level.fraction(shown(level)));
        let left = px(along * thumb.travel);
        if node.left != left {
            node.left = left;
        }
    }
    for (LevelValue(level), mut text) in &mut labels {
        let words = level.words(shown(*level));
        if text.0 != words {
            text.0 = words;
        }
    }
}

/// A list: its frame, its columns' headings, and its rows under them.
pub(super) fn listbox(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    list: &Listbox,
    inside: &Area,
    owner: Owner,
) {
    let area = list
        .anchors
        .map(|anchors| anchors.within(inside.width, inside.height))
        .or(list.area)
        .unwrap_or(Area {
            x: 0.0,
            y: 0.0,
            width: inside.width,
            height: inside.height,
        });
    let listing = list
        .id
        .as_deref()
        .and_then(|id| owner.skin.list(id, owner.id));
    // A press anywhere on the list stays on it, its rows and headings
    // included, rather than dragging its window. Nothing of it draws outside
    // its box, as columns wider than the skin makes it would.
    let mut drawn = window.spawn((
        Node {
            overflow: Overflow::clip(),
            ..at(
                inside.x + area.x,
                inside.y + area.y,
                area.width,
                area.height,
            )
        },
        BackgroundColor(theme::INSET),
        crate::windows::KeepsPress,
    ));
    if lists_follow(owner) {
        if let Some(anchors) = list.anchors {
            drawn.insert(super::reflow::Geometry(anchors));
        } else if list.area.is_none() {
            drawn.insert(super::reflow::Geometry::inset(0.0, 0.0, 0.0, 0.0));
        }
    }
    if listing.is_none() {
        drawn.insert(super::missing());
    }
    drawn.with_children(|frame| {
        let mut client = Area {
            x: 0.0,
            y: 0.0,
            width: area.width,
            height: area.height,
        };
        if let Some(template) = &list.template {
            client = border(frame, art, &template.border, (area.width, area.height));
        }
        let ink = if listing.is_some() {
            theme::INK_BRIGHT
        } else {
            theme::INK_DIM
        };
        // A list the client fills scrolls, with the skin's scrollbar down
        // its right where the skin gives it one.
        let bar = list.scrollbar.as_ref().filter(|_| listing.is_some());
        let bar_width = bar.map_or(0.0, super::scrollbar::width);
        let heading = headings(frame, art, list, (&client, ink));
        let mut rows = frame.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                overflow: crate::list_cells::ROWS,
                ..at(
                    client.x + 2.0,
                    client.y + heading + 2.0,
                    (client.width - 4.0 - bar_width).max(0.0),
                    (client.height - heading - 4.0).max(0.0),
                )
            },
            ScrollPosition::default(),
        ));
        if lists_follow(owner) {
            let insets = list
                .template
                .as_ref()
                .map_or_else(super::frame::Insets::default, |template| {
                    super::border_insets(&template.border)
                });
            rows.insert(super::reflow::Geometry::inset(
                client.x + 2.0,
                client.y + heading + 2.0,
                insets.right + 2.0 + bar_width,
                insets.bottom + 2.0,
            ));
        }
        let scrolled = rows.id();
        if let Some(listing) = listing {
            let columns = list.columns.iter().map(|column| column.width).collect();
            listing.fill(&mut rows, columns);
            // Whatever fills it, a list the client fills scrolls.
            rows.insert(crate::windows::pointer::TakesWheel);
        }
        if let Some(look) = bar {
            list_scrollbar(
                frame,
                art,
                look,
                &client,
                (scrolled, owner),
                Vec2::new(area.width, area.height),
            );
        }
    });
}

/// Whether a window's lists follow the size of what they lie in: the window,
/// or a page under tabs that wrap.
pub(super) fn lists_follow(owner: Owner) -> bool {
    let skin = owner.skin;
    skin.follows_size() || skin.resizes_lists() || skin.tabs().is_some_and(|tabs| tabs.wraps)
}

fn list_scrollbar(
    frame: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    look: &eq_client_assets::sidl::ScrollbarLook,
    client: &Area,
    (scrolled, owner): (Entity, Owner),
    size: Vec2,
) {
    if lists_follow(owner) {
        super::scrollbar::retained(frame, art, look, client, (scrolled, Some(owner.id)), size);
    } else {
        super::scrollbar::spawn(frame, art, look, client, (scrolled, Some(owner.id)));
    }
}

/// Each of a list's column headings across the top of its inside, on the
/// skin's heading frame where it has one; returns how high they are, which
/// is the frame's height.
pub(crate) fn headings(
    frame: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    list: &Listbox,
    (client, ink): (&Area, Color),
) -> f32 {
    let header = list.header.as_deref();
    let height = header
        .and_then(super::frame::heading_height)
        .unwrap_or(ROW_HEIGHT);
    let mut x = client.x;
    for column in &list.columns {
        frame
            .spawn(at(x, client.y, column.width, height))
            .with_children(|cell| {
                if let Some(look) = header {
                    super::frame::heading(cell, art, look);
                }
                // A column headed by a picture, as a price's coins are,
                // shows it in the middle of its heading.
                if let Some(piece) = column.header.as_ref().and_then(|look| look.middle.as_ref()) {
                    let (wide, tall) = (to_f32(piece.width), to_f32(piece.height));
                    picture(
                        cell,
                        art,
                        piece,
                        at(
                            ((column.width - wide) / 2.0).max(0.0),
                            ((height - tall) / 2.0).max(0.0),
                            wide.min(column.width),
                            tall.min(height),
                        ),
                    );
                    return;
                }
                cell.spawn((
                    theme::text(column.heading.as_str(), Size::Small, ink),
                    TextLayout::new(Justify::Left, LineBreak::NoWrap),
                    at(
                        2.0,
                        (height - ROW_HEIGHT) / 2.0 + 1.0,
                        column.width - 4.0,
                        ROW_HEIGHT,
                    ),
                ));
            });
        x += column.width;
    }
    height
}

#[cfg(test)]
mod tests;

/// The setting a slider sets, as its window says, for tests.
#[cfg(test)]
pub(crate) fn slider_level(id: Option<&str>, owner: crate::windows::WindowId) -> Option<Level> {
    let sets = crate::window_skins::owner(owner).skin.slider(id?, owner)?;
    sets.level()
}

/// What a label shows of a slider or setting, as its window says, for tests.
#[cfg(test)]
pub(crate) fn value_label(name: &str, owner: crate::windows::WindowId) -> Option<ValueLabel> {
    crate::window_skins::owner(owner).skin.value_label(name)
}

/// The option a drop-down chooses, as its window says, for tests.
#[cfg(test)]
fn choosing(
    id: Option<&str>,
    owner: crate::windows::WindowId,
) -> Option<crate::options_windows::OptionChoice> {
    let chooses = crate::window_skins::owner(owner)
        .skin
        .drop_down(id?, owner)?;
    (&*chooses as &dyn std::any::Any).downcast_ref().copied()
}

/// Whether the window keeps a choice for a drop-down, for tests.
#[cfg(test)]
fn drops_down(id: &str, owner: crate::windows::WindowId) -> bool {
    crate::window_skins::owner(owner)
        .skin
        .drop_down(id, owner)
        .is_some()
}

/// What a list shows, as its window says, for tests.
#[cfg(test)]
fn listed(id: Option<&str>, owner: crate::windows::WindowId) -> bool {
    crate::window_skins::owner(owner)
        .skin
        .list(id.unwrap_or_default(), owner)
        .is_some()
}
