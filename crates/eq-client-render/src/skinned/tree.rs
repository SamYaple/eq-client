//! Builds the installed skin's window, page, tab and scrolling-container trees.
//! Widget behavior and live values remain with the skin owner and presentation module.
use super::{
    Context, Owner, Place, ScrolledText, ScrolledView, Shows, SkinPage, SkinTab, TabFace, TabWords,
    WORD_TAB_HEIGHT, at, border, border_insets, button, controls, drop_downs, frame, frame_tab,
    gauge, label, looks, reflow::Geometry, rgb, scrollbar, title, to_f32,
};
use crate::controls_base::{Button, Interaction};
use crate::theme::{self, Size};
use bevy::prelude::*;
use eq_client_assets::{
    sidl::{Element, Screen},
    ui::Area,
};

/// A template's background, tiled over its node.
pub(super) fn background(
    art: &mut crate::sheets::Art,
    template: &eq_client_assets::sidl::WindowTemplate,
) -> Option<ImageNode> {
    Some(ImageNode {
        image: art.texture(template.background.as_deref()?)?,
        image_mode: NodeImageMode::Tiled {
            tile_x: true,
            tile_y: true,
            stretch_value: 1.0,
        },
        ..default()
    })
}

/// The frame's background, border and title bar, then the pieces inside it;
/// the bottom of its title bar, where it has one, to minimize it to.
pub(super) fn draw(
    window: &mut ChildSpawnerCommands,
    screen: &Screen,
    art: &mut crate::sheets::Art,
    context: &Context,
) -> Option<f32> {
    let (width, height) = (screen.area.width, screen.area.height);
    // A window the skin sizes to nothing, as Velious hides its casting and
    // short effects windows, shows nothing, not even its frame.
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let mut inside = Area {
        x: 0.0,
        y: 0.0,
        width,
        height,
    };
    let insets = screen
        .template
        .as_ref()
        .filter(|_| screen.border)
        .map_or_else(frame::Insets::default, |template| {
            border_insets(&template.border)
        });
    // The window's background: the skin's texture, which the character's
    // saved look tints and fades, or a flat colour of that look's instead. A
    // window the skin makes transparent has none, so what lies behind shows
    // between its pieces, and a look saved for it has nothing to tint or fade:
    // the skin's setting wins (inferred, as is what the setting means).
    // Reserve the first child so the frame still paints over its background.
    let backdrop = (!screen.transparent).then(|| {
        let mut backdrop = window.spawn(looks::Backdrop(context.owner.id));
        context.owner.skin.backdrop(&mut backdrop);
        if let Some(image) = screen
            .template
            .as_ref()
            .and_then(|template| background(art, template))
        {
            backdrop.insert(image);
        }
        backdrop.id()
    });
    if let Some(template) = &screen.template {
        if screen.border {
            inside = border(window, art, &template.border, (width, height));
        }
        if let Some(bar) = screen.title_bar {
            title(
                window,
                art,
                (screen, template, bar),
                &mut inside,
                context.owner,
            );
        }
    }
    // Use the same interior the title leaves for the client, before any
    // window-specific controls. Clear title pixels then show the scene.
    if let Some(backdrop) = backdrop {
        window.commands().entity(backdrop).insert((
            at(inside.x, inside.y, inside.width, inside.height),
            Geometry::inset(inside.x, inside.y, insets.right, insets.bottom),
        ));
    }
    let authored_title = screen.title_bar.is_some()
        && screen
            .template
            .as_ref()
            .is_some_and(|template| template.title[1].is_some());
    if context.owner.skin.always_closes(context.owner.id) && !authored_title {
        let tall = 18.0;
        super::plain_close_box(
            window,
            (&inside, tall, Vec2::new(width, height)),
            context.owner,
        );
        inside.y += tall;
        inside.height = (inside.height - tall).max(0.0);
    }
    let title_bottom = (inside.y > 0.0 && screen.title_bar.is_some()).then_some(inside.y);
    // As in the official client, nothing shows outside the client area: the
    // skin parks pieces there that only some windows use, such as a
    // container's augment labels.
    let client = Area {
        x: 0.0,
        y: 0.0,
        width: inside.width,
        height: inside.height,
    };
    let mut area = window.spawn((
        Node {
            overflow: Overflow::clip(),
            ..at(inside.x, inside.y, inside.width, inside.height)
        },
        Geometry::inset(inside.x, inside.y, insets.right, insets.bottom),
    ));
    if let Some(grid) = super::reflow::SlotGrid::from_screen(context.owner, screen) {
        area.insert(grid);
    }
    context.owner.skin.client(&mut area);
    area.with_children(|area| pieces(area, art, &screen.pieces, &client, context));
    title_bottom
}

/// Pieces of a window or page, inside this area, in drawing order: first its
/// pictures, then its controls. So a picture lies under every bar, word and
/// button, wherever the skin lists it, as the program draws them (0x5a3230,
/// then the target and attack boxes and the controls in 0x5a1070).
pub(super) fn pieces(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    pieces: &[(String, Element)],
    inside: &Area,
    context: &Context,
) {
    let inside = *inside;
    let skin = context.owner.skin;
    let drawn = || {
        pieces
            .iter()
            .filter(|(name, element)| !skin.leaves_out_piece(name, element))
    };
    for (_, element) in drawn() {
        own_picture(window, art, element, &inside, context.owner);
    }
    for (name, element) in drawn() {
        match element {
            Element::Gauge(gauge) if let Some(shows) = skin.gauge(name) => {
                super::gauge_showing(
                    window,
                    art,
                    gauge,
                    &inside,
                    (shows, |frame| {
                        skin.gauge_frame(name, frame);
                    }),
                );
            }
            Element::Gauge(gauge) => self::gauge(window, art, gauge, &inside, context.owner),
            Element::Label(label) if skin.draws_label(window, label, &inside) => {}
            Element::Label(label) => self::label(window, name, label, &inside, context.owner),
            Element::SpellGem(gem) => skin.spell_gem(window, art, gem, &inside),
            Element::Button(button) => {
                self::button(window, art, button, &inside, context.owner, pieces);
            }
            Element::InvSlot(slot) => {
                (context.owner.slots)(window, art, slot, &inside, context.owner);
            }
            Element::Slider(slider) => {
                controls::slider(window, art, slider, &inside, context.owner);
            }
            Element::Combobox(combobox) => {
                drop_downs::combobox(window, art, combobox, &inside, context.owner);
            }
            Element::Listbox(list) => controls::listbox(window, art, list, &inside, context.owner),
            Element::TextBox(text) => {
                let place = Place {
                    inside: &inside,
                    pieces,
                    tab_frame: context.tab_frame,
                };
                if !skin.draws_text_box(context.owner.id, window, art, text, &place) {
                    text_box(window, art, text, &inside, context.owner);
                }
            }
            Element::Tabs(tabs) if skin.tabs().is_some() => {
                // A tab box the skin places sits there; one it stretches
                // fills its container.
                let at = tabs.area.map_or(inside, |at| Area {
                    x: inside.x + at.x,
                    y: inside.y + at.y,
                    width: at.width,
                    height: at.height,
                });
                tabbed(window, art, tabs, &at, context);
            }
            // The first page shows; the client has nothing for the others yet.
            Element::Tabs(tabs) => first_page(window, art, tabs, &inside, context),
            Element::View(view) if skin.draws_view(window, view, &inside) => {}
            // The map draws in its render area, over the skin's parchment.
            Element::View(view) if skin.draws_in(&view.name) => {
                canvas(window, view, &inside, context.owner);
            }
            Element::View(view) if !view.pieces.is_empty() => {
                self::view(window, art, view, &inside, context);
            }
            Element::Image { .. } | Element::View(_) | Element::Other(_) => (),
        }
    }
}

/// A picture of the window's. A grid's place has no picture until the
/// window picks a cell (R29 (d) for the cursor attachment; inferred for any
/// other, checklist 6.464).
fn own_picture(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    element: &Element,
    inside: &Area,
    owner: Owner,
) {
    let Element::Image { id, area, piece } = element else {
        return;
    };
    let Some(piece) = piece else {
        return;
    };
    let Some(image) = art.cut(piece) else {
        return;
    };
    let own_size = Area {
        x: 0.0,
        y: 0.0,
        width: to_f32(piece.width),
        height: to_f32(piece.height),
    };
    // These two lie at the corner at their picture's own size. The program
    // doesn't read the place and size the skin gives them (0x544ea0, 0x55b98c).
    let (area, shows) = match id.as_deref() {
        Some("A_AttackIndicatorAnim") => (own_size, Some(Shows::Attacking)),
        Some("A_TargetBoxStaticAnim") => (own_size, Some(Shows::Targeting)),
        _ => (*area, None),
    };
    let mut picture = window.spawn((
        image,
        at(
            inside.x + area.x,
            inside.y + area.y,
            area.width,
            area.height,
        ),
    ));
    owner.skin.picture(id.as_deref(), &mut picture);
    if let Some(shows) = shows {
        picture.insert((shows, Visibility::Hidden));
    }
}

/// The empty view a window draws in itself, over the skin's pieces.
fn canvas(
    window: &mut ChildSpawnerCommands,
    view: &eq_client_assets::sidl::View,
    inside: &Area,
    owner: Owner,
) {
    let area = view.anchors.map_or(view.area, |anchors| {
        anchors.within(inside.width, inside.height)
    });
    let mut canvas = window.spawn((
        view.anchors.map_or_else(
            || {
                Geometry::from_area(
                    area,
                    Vec2::new(inside.width, inside.height),
                    super::reflow::Axis::Stretch,
                    super::reflow::Axis::Stretch,
                )
            },
            Geometry,
        ),
        crate::windows::KeepsPress,
        ImageNode::default(),
        ZIndex(1),
        Node {
            overflow: Overflow::clip(),
            ..at(
                inside.x + area.x,
                inside.y + area.y,
                area.width,
                area.height,
            )
        },
    ));
    owner.skin.canvas(&mut canvas);
}

/// A text box paints its own template inside the border, beneath the words.
/// Even a fully transparent border can reserve space around the picture.
fn text_client(
    frame: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    template: Option<&eq_client_assets::sidl::WindowTemplate>,
    area: Area,
) -> Area {
    let Some(template) = template else {
        return Area {
            x: 0.0,
            y: 0.0,
            ..area
        };
    };
    let client = border(frame, art, &template.border, (area.width, area.height));
    if let Some(image) = background(art, template) {
        let inset = border_insets(&template.border);
        frame.spawn((
            at(client.x, client.y, client.width, client.height),
            Geometry::inset(inset.left, inset.top, inset.right, inset.bottom),
            image,
            bevy::ui::FocusPolicy::Pass,
        ));
    }
    client
}

/// A box of text the client fills: the confirmation dialog's question,
/// wrapped inside the box's frame, or the quantity window's number, which a
/// click on the box lets the player type. Words longer than the box scroll
/// in it, with the skin's scrollbar beside them where it gives one.
pub(super) fn text_box(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    text: &eq_client_assets::sidl::TextBox,
    inside: &Area,
    owner: Owner,
) {
    let area = text.anchors.map_or(text.area, |anchors| {
        anchors.within(inside.width, inside.height)
    });
    let Owner {
        id: window_id,
        skin,
        ..
    } = owner;
    let id = text.id.as_deref();
    if skin.text_field(
        id,
        window_id,
        window,
        at(
            inside.x + area.x,
            inside.y + area.y,
            area.width,
            area.height,
        ),
    ) {
        return;
    }
    let mut boxed = window.spawn(at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    ));
    // Where the window resizes, the box and its words follow their edges.
    let size = Vec2::new(area.width, area.height);
    let follows = super::reflow::retains_geometry(owner);
    if follows {
        boxed.insert(text.anchors.map_or_else(
            || {
                Geometry::from_area(
                    area,
                    Vec2::new(inside.width, inside.height),
                    super::reflow::Axis::Start,
                    super::reflow::Axis::Start,
                )
            },
            Geometry,
        ));
    }
    skin.text_box(id, window_id, &mut boxed);
    // Wait for the skin's binding so only controls that already take clicks
    // gain a script target. Keep any identity supplied by the editor itself.
    if let Some(id) = id.filter(|id| !id.is_empty()) {
        let id = id.to_owned();
        boxed.queue(move |mut field: EntityWorldMut| {
            if field.contains::<Interaction>() && !field.contains::<super::SkinId>() {
                field.insert(super::SkinId {
                    window: window_id,
                    id,
                });
            }
        });
    }
    boxed.with_children(|frame| {
        let client = text_client(frame, art, text.template.as_ref(), area);
        let ink = text.color.map_or(theme::INK_BRIGHT, rgb);
        if skin.text_line(id, window_id, frame, client, ink) {
            return;
        }
        let bar = text.scrollbar.as_ref();
        let bar_width = bar.map_or(0.0, scrollbar::width);
        let (viewport, words_node, linebreak) = text_view(client, bar_width, text.single_line);
        // Keep the existing scroll owner, including explicitly authored bars.
        let mut scroller = frame.spawn((
            viewport,
            ScrollPosition::default(),
            ScrolledText,
            crate::windows::pointer::TakesWheel,
        ));
        if follows {
            scroller.insert(Geometry::inset(
                client.x + 4.0,
                client.y + if text.single_line { 0.0 } else { 4.0 },
                size.x - client.x - client.width + 4.0 + bar_width,
                size.y - client.y - client.height + if text.single_line { 0.0 } else { 4.0 },
            ));
        }
        let words_box = scroller.id();
        scroller.with_children(|scroller| {
            let mut words = scroller.spawn((
                theme::text("", Size::Body, ink),
                TextLayout::new(Justify::Left, linebreak),
                words_node,
            ));
            skin.text_words(id, window_id, &mut words);
        });
        if let Some(look) = bar {
            let target = (words_box, Some(window_id));
            if follows {
                scrollbar::retained(frame, art, look, &client, target, size);
            } else {
                scrollbar::spawn(frame, art, look, &client, target);
            }
        }
    });
}

/// Single-line edits use the complete authored client height. Wrapping text
/// retains its existing padding, width and vertical scrolling.
fn text_view(client: Area, bar_width: f32, single_line: bool) -> (Node, Node, LineBreak) {
    let width = client.width - 8.0 - bar_width;
    if single_line {
        (
            Node {
                align_items: AlignItems::Center,
                // These local fields edit at the end. A natural-width line
                // keeps that end accessible; a short line fills the viewport
                // and its left-justified text still begins at the left edge.
                justify_content: JustifyContent::FlexEnd,
                overflow: Overflow::scroll(),
                ..at(client.x + 4.0, client.y, width, client.height)
            },
            Node {
                min_width: percent(100),
                flex_shrink: 0.0,
                ..default()
            },
            LineBreak::NoWrap,
        )
    } else {
        (
            Node {
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                ..at(client.x + 4.0, client.y + 4.0, width, client.height - 8.0)
            },
            Node {
                width: percent(100),
                flex_shrink: 0.0,
                ..default()
            },
            LineBreak::WordBoundary,
        )
    }
}

/// A window within the window, such as the pet window's buffs: its frame,
/// then its pieces, clipped to what lies inside its border. It stretches
/// with the window where the skin anchors it.
pub(super) fn view(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    view: &eq_client_assets::sidl::View,
    inside: &Area,
    context: &Context,
) {
    let area = view.anchors.map_or(view.area, |anchors| {
        anchors.within(inside.width, inside.height)
    });
    let mut outer = window.spawn(at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    ));
    if super::reflow::retains_geometry(context.owner) {
        outer.insert(Geometry(view.anchors.unwrap_or(
            eq_client_assets::sidl::Anchors {
                left: eq_client_assets::sidl::Anchor::Start(area.x),
                top: eq_client_assets::sidl::Anchor::Start(area.y),
                right: eq_client_assets::sidl::Anchor::Start(area.x + area.width),
                bottom: eq_client_assets::sidl::Anchor::Start(area.y + area.height),
            },
        )));
    }
    outer.with_children(|frame| {
        let insets = view
            .template
            .as_ref()
            .filter(|_| view.border)
            .map_or_else(frame::Insets::default, |template| {
                border_insets(&template.border)
            });
        let mut client = Area {
            x: 0.0,
            y: 0.0,
            width: area.width,
            height: area.height,
        };
        if let Some(template) = view.template.as_ref().filter(|_| view.border) {
            client = border(frame, art, &template.border, (area.width, area.height));
        }
        // One the skin gives a scrollbar scrolls its pieces beside it, as
        // the loot window's slots do.
        let bar = view.scrollbar.as_ref();
        let width = client.width - bar.map_or(0.0, scrollbar::width);
        let mut clipped = frame.spawn((
            Node {
                overflow: if bar.is_some() {
                    Overflow::scroll_y()
                } else {
                    Overflow::clip()
                },
                ..at(client.x, client.y, width.max(0.0), client.height)
            },
            Geometry::inset(
                client.x,
                client.y,
                insets.right + bar.map_or(0.0, scrollbar::width),
                insets.bottom,
            ),
        ));
        if bar.is_some() {
            clipped.insert((
                ScrollPosition::default(),
                ScrolledView,
                crate::windows::pointer::TakesWheel,
            ));
        }
        let scrolled = clipped.id();
        clipped.with_children(|clipped| {
            let origin = Area {
                x: 0.0,
                y: 0.0,
                width,
                height: client.height,
            };
            pieces(clipped, art, &view.pieces, &origin, context);
            if bar.is_some() {
                // As tall as its lowest piece, so all of them scroll into
                // view.
                let bottom = view
                    .pieces
                    .iter()
                    .filter_map(|(_, element)| placed_area(element))
                    .map(|area| area.y + area.height)
                    .fold(0.0, f32::max);
                clipped.spawn(Node {
                    width: px(1),
                    height: px(bottom),
                    flex_shrink: 0.0,
                    ..default()
                });
            }
        });
        if let Some(look) = bar {
            let scrolls = (scrolled, Some(context.owner.id));
            if super::reflow::retains_geometry(context.owner) {
                let size = Vec2::new(area.width, area.height);
                scrollbar::retained(frame, art, look, &client, scrolls, size);
            } else {
                scrollbar::spawn(frame, art, look, &client, scrolls);
            }
        }
    });
}

/// How far down these pieces reach.
pub(crate) fn pieces_bottom(pieces: &[(String, Element)]) -> f32 {
    pieces
        .iter()
        .filter_map(|(_, e)| placed(e))
        .map(|a| a.y + a.height)
        .fold(0.0, f32::max)
}

/// Where the skin places a piece in its page, unless it only stretches.
pub(crate) const fn placed(element: &Element) -> Option<Area> {
    match element {
        Element::Tabs(t) => t.area,
        Element::Listbox(l) => l.area,
        Element::View(v) => Some(v.area),
        Element::Combobox(c) => Some(c.area),
        Element::Slider(s) => Some(s.area),
        Element::TextBox(t) => Some(t.area),
        Element::SpellGem(g) => Some(g.area),
        _ => placed_area(element),
    }
}

/// Where a piece sits in its container, when the skin places it.
pub(crate) const fn placed_area(element: &Element) -> Option<Area> {
    match element {
        Element::InvSlot(slot) => Some(slot.area),
        Element::Button(button) => Some(button.area),
        Element::Label(label) => Some(label.area),
        Element::Gauge(gauge) => Some(gauge.area),
        Element::Image { area, .. } => Some(*area),
        _ => None,
    }
}

/// Draws the first authored page where the window has no tab-selection UI.
fn first_page(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    tabs: &eq_client_assets::sidl::TabBox,
    inside: &Area,
    context: &Context,
) {
    let Some(page) = tabs.pages.first() else {
        return;
    };
    let at = page.area.unwrap_or(Area {
        x: 0.0,
        y: 0.0,
        width: inside.width,
        height: inside.height,
    });
    let page_inside = Area {
        x: inside.x + at.x,
        y: inside.y + at.y,
        width: at.width,
        height: at.height,
    };
    if super::reflow::retains_geometry(context.owner) {
        let stretches = context.owner.skin.stretches_pages();
        let axis = if page.area.is_some() && !stretches {
            super::reflow::Axis::Start
        } else {
            super::reflow::Axis::Stretch
        };
        window
            .spawn((
                super::at(
                    page_inside.x,
                    page_inside.y,
                    page_inside.width,
                    page_inside.height,
                ),
                Geometry::from_area(at, Vec2::new(inside.width, inside.height), axis, axis),
            ))
            .with_children(|page_area| {
                self::pieces(
                    page_area,
                    art,
                    &page.pieces,
                    &Area {
                        x: 0.0,
                        y: 0.0,
                        ..page_inside
                    },
                    context,
                );
            });
    } else {
        self::pieces(window, art, &page.pieces, &page_inside, context);
    }
}

/// A tab box with every page: a row of tabs, each with its page's picture
/// or its words, across the top, and the chosen page below. A tab of words
/// is as wide as the font lays them out.
pub(super) fn tabbed(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    tabs: &eq_client_assets::sidl::TabBox,
    inside: &Area,
    context: &Context,
) {
    let skin = context.owner.skin;
    let how = skin.tabs().unwrap_or_default();
    let own = (context.depth == 0)
        .then(|| skin.pages(tabs, Vec2::new(inside.width, inside.height)))
        .flatten();
    let pages = own.map_or_else(
        || std::borrow::Cow::Borrowed(tabs.pages.as_slice()),
        std::borrow::Cow::Owned,
    );
    let pages = pages.as_ref();
    if how.wraps {
        // Added client pages can exceed the skin's single row. As with chat's
        // tabs, let the row wrap at its measured intrinsic widths. Its height
        // participates in layout so no tab overlaps the page below it.
        let mut column = at(inside.x, inside.y, inside.width, inside.height);
        column.flex_direction = FlexDirection::Column;
        // A tab box the skin stretches follows the window's client area, or
        // the page it lies on. One the skin places keeps its bounds.
        let stretched = tabs.area.is_none();
        if stretched && context.depth == 0 {
            column.width = percent(100);
            column.height = percent(100);
        }
        let mut column = window.spawn(column);
        if stretched && context.depth > 0 {
            column.insert(Geometry::inset(0.0, 0.0, 0.0, 0.0));
        }
        column.with_children(|column| {
            let origin = Area {
                x: 0.0,
                y: 0.0,
                ..*inside
            };
            tabbed_pages(column, art, tabs, pages, &origin, context);
        });
    } else {
        tabbed_pages(window, art, tabs, pages, inside, context);
    }
}

/// Where the row of tabs stands: in the flow of a window that wraps them, or
/// across the top of the tab box.
fn tab_row(wrapping: bool, inside: &Area, strip: f32) -> Node {
    if wrapping {
        Node {
            min_height: px(strip - 2.0),
            flex_wrap: FlexWrap::Wrap,
            flex_shrink: 0.0,
            row_gap: px(2),
            align_self: AlignSelf::Stretch,
            margin: UiRect::axes(px(2), px(1)),
            ..default()
        }
    } else {
        at(
            inside.x + 2.0,
            inside.y + 1.0,
            inside.width - 4.0,
            strip - 1.0,
        )
    }
}

/// Builds the tabs and pages, under a strip that wraps where the window's
/// tabs do.
fn tabbed_pages(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    tabs: &eq_client_assets::sidl::TabBox,
    pages: &[eq_client_assets::sidl::Page],
    inside: &Area,
    context: &Context,
) {
    let how = context.owner.skin.tabs().unwrap_or_default();
    let wrapping = how.wraps;
    let tab_box: std::sync::Arc<str> = tabs.name.as_str().into();
    let tab = |index| SkinTab {
        window: context.owner.id,
        tab_box: tab_box.clone(),
        depth: context.depth,
        index,
    };
    // Framed text tabs meet at their bottom corners. Keep the usual
    // spacing for strips with icons or unframed buttons.
    let framed = tabs.tab_frame.is_some()
        && pages
            .iter()
            .all(|page| page.icon[0].is_none() && page.title.is_some());
    let strip = tab_strip(pages.iter());
    let row = tab_row(wrapping, inside, strip);
    window
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::FlexStart,
            column_gap: px(if framed { 0 } else { 2 }),
            ..row
        })
        .with_children(|row| {
            for (index, page) in pages.iter().enumerate() {
                tab_cell(
                    row,
                    art,
                    (page, tabs.tab_frame.as_ref()),
                    (tab(index), how.named),
                );
            }
        });
    let area = Area {
        x: 0.0,
        y: 0.0,
        width: inside.width,
        height: inside.height - strip,
    };
    let within = Context {
        depth: context.depth + 1,
        ..*context
    };
    for (index, page) in pages.iter().enumerate() {
        let node = if wrapping {
            Node {
                width: percent(100),
                min_height: px(0),
                flex_basis: px(0),
                flex_grow: 1.0,
                overflow: Overflow::scroll_y(),
                ..default()
            }
        } else {
            Node {
                overflow: Overflow::clip(),
                ..at(inside.x, inside.y + strip, area.width, area.height)
            }
        };
        let mut viewport = window.spawn((
            SkinPage(tab(index)),
            super::PageName(page.name.clone()),
            Node {
                display: Display::None,
                ..node
            },
        ));
        tag_page(&mut viewport, context.owner, page);
        if wrapping {
            viewport.insert((
                ScrollPosition::default(),
                ScrolledView,
                crate::windows::pointer::TakesWheel,
            ));
        }
        viewport.with_children(|viewport| {
            tabbed_page_contents(viewport, art, tabs, page, area, &within);
            if wrapping {
                let fallback = eq_client_assets::sidl::ScrollbarLook::default();
                let look = page
                    .template
                    .as_ref()
                    .and_then(|template| template.scrollbar.as_ref())
                    .unwrap_or(&fallback);
                scrollbar::page(viewport, art, look, &area, context.owner.id);
            }
        });
    }
}

/// Attach page behavior by its authored identity, independently of tab order.
fn tag_page(viewport: &mut EntityCommands, owner: Owner, page: &eq_client_assets::sidl::Page) {
    owner.skin.page(page, viewport);
}

/// Keeps page coordinates intact beneath either kind of tab strip.
fn tabbed_page_contents(
    viewport: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    tabs: &eq_client_assets::sidl::TabBox,
    page: &eq_client_assets::sidl::Page,
    area: Area,
    context: &Context,
) {
    let original_height = area.height;
    let extension = context.owner.skin.page_additions(page);
    let pad = tabs
        .page_frame
        .as_ref()
        .map_or_else(frame::Insets::default, frame::insets);
    let extra_y = extension.map_or(0.0, |cut| {
        (original_height - pad.top - pad.bottom - pieces_bottom(&page.pieces[..cut])).max(0.0)
    });
    let generated = context.owner.skin.page_height(page);
    let area = if let Some(content) = generated {
        let insets = tabs
            .page_frame
            .as_ref()
            .map_or_else(frame::Insets::default, frame::insets);
        Area {
            height: insets.top + content + insets.bottom + extra_y,
            ..area
        }
    } else {
        area
    };
    let draw_page = |page_area: &mut ChildSpawnerCommands| {
        // The skin's page frame, where it names one, with the page's
        // pieces inside it.
        let inside = tabs.page_frame.as_ref().map_or(area, |look| {
            let insets = frame::around(page_area, art, look);
            Area {
                x: insets.left,
                y: insets.top,
                width: area.width - insets.left - insets.right,
                height: area.height - insets.top - insets.bottom,
            }
        });
        if let Some(cut) = extension {
            let authored = Area {
                height: (original_height - pad.top - pad.bottom).max(0.0),
                ..inside
            };
            pieces(page_area, art, &page.pieces[..cut], &authored, context);
            pieces(
                page_area,
                art,
                &page.pieces[cut + 1..],
                &Area {
                    y: inside.y + extra_y,
                    ..inside
                },
                context,
            );
        } else {
            pieces(page_area, art, &page.pieces, &inside, context);
        }
    };
    if !context.owner.skin.tabs().is_some_and(|tabs| tabs.wraps) {
        let mut draw_page = draw_page;
        draw_page(viewport);
        return;
    }
    if generated.is_some() {
        viewport
            .spawn(page_body(area.height))
            .with_children(draw_page);
    } else {
        fitted_page(viewport, art, (tabs, page), &area, context);
    }
}

/// A page fills what its wrapped tabs leave, and grows past it only when its
/// controls need more height.
fn page_body(least: f32) -> Node {
    Node {
        width: percent(100),
        min_height: px(least),
        align_self: AlignSelf::Stretch,
        flex_shrink: 0.0,
        ..default()
    }
}

/// One of the skin's own pages, whose pieces follow the height its wrapped
/// tabs leave. `area` is the page's under one row of tabs.
fn fitted_page(
    viewport: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    (tabs, page): (
        &eq_client_assets::sidl::TabBox,
        &eq_client_assets::sidl::Page,
    ),
    area: &Area,
    context: &Context,
) {
    let look = tabs.page_frame.as_ref();
    let insets = look.map_or_else(frame::Insets::default, frame::insets);
    let inside = Area {
        x: 0.0,
        y: 0.0,
        width: area.width - insets.left - insets.right,
        height: area.height - insets.top - insets.bottom,
    };
    let (pieces, least) = super::pages::following(&page.pieces, inside.height, context.owner);
    let page = viewport.target_entity();
    viewport
        .spawn(page_body(insets.top + least + insets.bottom))
        .with_children(|body| {
            if let Some(look) = look {
                frame::around(body, art, look);
            }
            body.spawn((
                super::pages::Inside {
                    page,
                    insets,
                    least,
                },
                at(insets.left, insets.top, inside.width, inside.height),
            ))
            .with_children(|page_area| {
                self::pieces(page_area, art, &pieces, &inside, context);
            });
        });
}

/// How tall a tab box's row of tabs is: its tallest tab, each showing its
/// page's picture or else its words, and a little room.
pub(crate) fn tab_strip<'a>(pages: impl Iterator<Item = &'a eq_client_assets::sidl::Page>) -> f32 {
    let height = |page: &eq_client_assets::sidl::Page| match (&page.icon[0], &page.title) {
        (Some(piece), _) => to_f32(piece.height),
        (None, Some(_)) => WORD_TAB_HEIGHT,
        (None, None) => 24.0,
    };
    pages.map(height).fold(0.0, f32::max) + 2.0
}

/// One tab in a tab box's row: its page's picture, or its words in a box
/// as wide as they lay out, in the skin's tab frame where the tab box names
/// one.
pub(super) fn tab_cell(
    row: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    (page, tab_frame): (
        &eq_client_assets::sidl::Page,
        Option<&eq_client_assets::sidl::FrameLook>,
    ),
    (tab, named): (SkinTab, bool),
) {
    let mut cell = row.spawn((Button, tab.clone()));
    if named && tab.depth == 0 {
        cell.insert(super::SkinId {
            window: tab.window,
            id: page.name.clone(),
        });
    }
    if let Some(tooltip) = &page.tooltip {
        cell.insert(crate::tooltip::Tooltip(tooltip.clone()));
    }
    match (&page.icon[0], &page.title) {
        (Some(piece), _) => {
            let (width, height) = (to_f32(piece.width), to_f32(piece.height));
            cell.insert(Node {
                width: px(width),
                height: px(height),
                flex_shrink: 0.0,
                ..default()
            });
            cell.with_children(|cell| {
                for (face, piece) in page.icon.iter().enumerate() {
                    if let Some(image) = piece.as_ref().and_then(|piece| art.cut(piece)) {
                        cell.spawn((
                            image,
                            TabFace {
                                tab: tab.clone(),
                                active: face == 1,
                            },
                            at(0.0, 0.0, width, height),
                        ));
                    }
                }
            });
        }
        (None, Some(words)) => {
            let [rest, chosen] = page.title_colors;
            let colors = [
                rest.map_or(theme::INK, rgb),
                chosen.map_or(theme::INK_BRIGHT, rgb),
            ];
            let node = Node {
                height: px(WORD_TAB_HEIGHT),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            };
            match tab_frame {
                Some(look) => frame_tab(&mut cell, art, look, node),
                None => {
                    cell.insert((
                        BackgroundColor(theme::INSET),
                        BorderColor::all(theme::EDGE),
                        Node {
                            padding: UiRect::horizontal(px(5)),
                            border: UiRect::all(px(1)),
                            ..node
                        },
                    ));
                }
            }
            cell.with_child((
                TabWords { tab, colors },
                theme::text(words.as_str(), Size::Small, colors[0]),
                TextLayout::new(Justify::Center, LineBreak::NoWrap),
            ));
        }
        (None, None) => {
            cell.insert(Node {
                width: px(24),
                height: px(24),
                flex_shrink: 0.0,
                ..default()
            });
        }
    }
}
