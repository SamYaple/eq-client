//! Builds the installed skin's window, page, tab and scrolling-container trees.
//! Widget behavior and live values remain with the skin owner and presentation module.
use super::{
    Context, ScrolledText, ScrolledView, Shows, SkinPage, SkinTab, TABBED, TabFace, TabWords,
    WORD_TAB_HEIGHT, aligned, at, border, border_insets, button, controls, frame, frame_tab, gauge,
    items, label, looks, reflow::Geometry, rgb, scrollbar, spell_gem, title, to_f32,
};
use crate::{
    theme::{self, Size},
    windows::WindowId,
};
use bevy::prelude::*;
use eq_client_assets::{
    sidl::{Align, Element, Screen},
    ui::Area,
};

fn background(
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
    // The window's background: the skin's texture, which the character's
    // saved look tints and fades, or a flat colour of that look's instead. A
    // window the skin makes transparent has none, so what lies behind shows
    // between its pieces, and a look saved for it has nothing to tint or fade:
    // the skin's setting wins (inferred, as is what the setting means).
    if !screen.transparent {
        let mut backdrop = window.spawn((
            looks::Backdrop(context.id),
            at(0.0, 0.0, width, height),
            Geometry::inset(0.0, 0.0, 0.0, 0.0),
        ));
        if context.id == WindowId::Map {
            backdrop.insert(crate::map::Backdrop::Artwork);
        }
        if let Some(image) = screen
            .template
            .as_ref()
            .and_then(|template| background(art, template))
        {
            backdrop.insert(image);
        }
    }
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
                context.id,
            );
        }
    }
    let authored_title = screen.title_bar.is_some()
        && screen
            .template
            .as_ref()
            .is_some_and(|template| template.title[1].is_some());
    if matches!(context.id, WindowId::ChatGroup(_)) && !authored_title {
        let tall = 18.0;
        super::chat_close_box(
            window,
            (&inside, tall, Vec2::new(width, height)),
            context.id,
        );
        inside.y += tall;
        inside.height = (inside.height - tall).max(0.0);
    }
    let title_bottom = (inside.y > 0.0 && screen.title_bar.is_some()).then_some(inside.y);
    let insets = screen
        .template
        .as_ref()
        .filter(|_| screen.border)
        .map_or_else(frame::Insets::default, |template| {
            border_insets(&template.border)
        });
    // As in the official client, nothing shows outside the client area: the
    // skin parks pieces there that only some windows use, such as a
    // container's augment labels.
    let client = Area {
        x: 0.0,
        y: 0.0,
        width: inside.width,
        height: inside.height,
    };
    window
        .spawn((
            Node {
                overflow: Overflow::clip(),
                ..at(inside.x, inside.y, inside.width, inside.height)
            },
            Geometry::inset(inside.x, inside.y, insets.right, insets.bottom),
        ))
        .with_children(|area| pieces(area, art, &screen.pieces, &client, context));
    title_bottom
}

/// Pieces of a window or page, inside this area, in drawing order.
pub(super) fn pieces(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    pieces: &[(String, Element)],
    inside: &Area,
    context: &Context,
) {
    let inside = *inside;
    for (name, element) in pieces {
        if augment_section(context.id, name, element) {
            continue;
        }
        match element {
            Element::Gauge(gauge)
                if context.id == WindowId::MusicPlayer
                    && crate::music_player::is_song_timer(name) =>
            {
                super::gauge_showing(window, art, gauge, &inside, Shows::SongTime);
            }
            Element::Gauge(gauge) => self::gauge(window, art, gauge, &inside),
            Element::Label(label)
                if context.id == WindowId::AlternateAdvancement
                    && crate::purchases::aa_skin::label(window, label, &inside) => {}
            Element::Label(label) => self::label(window, name, label, &inside, context.id),
            Element::Image { id, area, piece } => {
                let node = at(
                    inside.x + area.x,
                    inside.y + area.y,
                    area.width,
                    area.height,
                );
                // A grid's place has no picture until the window picks a
                // cell (R29 (d) for the cursor attachment; inferred for any
                // other, checklist 6.464).
                if let Some(image) = piece.as_ref().and_then(|piece| art.cut(piece)) {
                    let mut picture = window.spawn((image, node));
                    tag_picture(&mut picture, context.id, id.as_deref());
                }
            }
            Element::SpellGem(gem) => spell_gem(window, art, gem, &inside),
            Element::Button(button) => {
                self::button(window, art, button, &inside, context.id, pieces);
            }
            Element::InvSlot(slot) => items::slot(window, art, slot, &inside, context.id),
            Element::Slider(slider) => controls::slider(window, art, slider, &inside, context.id),
            Element::Combobox(combobox) => {
                controls::combobox(window, art, combobox, &inside, context.id);
            }
            Element::Listbox(list) => controls::listbox(window, art, list, &inside, context.id),
            Element::TextBox(text) if context.id.is_chat() => {
                if text.id.as_deref() == Some("CWChatInput")
                    && chat_needs_divider(art, text, pieces)
                {
                    chat_divider(window, text, &inside);
                }
                chat_box(window, art, text, (&inside, context.tab_frame), context.id);
            }
            Element::TextBox(text) => text_box(window, art, text, &inside, context.id),
            Element::Tabs(tabs) if TABBED.contains(&context.id) => {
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
            Element::View(view) if view.name == "IW_CharacterView" => {
                items::figure(window, view, &inside, context.paperdoll);
            }
            // The map draws in its render area, over the skin's parchment.
            Element::View(view)
                if context.id == WindowId::Map && view.name == "MVW_MapRenderArea" =>
            {
                let area = view.anchors.map_or(view.area, |anchors| {
                    anchors.within(inside.width, inside.height)
                });
                window.spawn((
                    crate::map::MapCanvas,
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
            }
            Element::View(view) if !view.pieces.is_empty() => {
                self::view(window, art, view, &inside, context);
            }
            Element::View(_) | Element::Other(_) => (),
        }
    }
}

fn tag_picture(picture: &mut EntityCommands, owner: WindowId, id: Option<&str>) {
    if owner == WindowId::Compass
        && let Some(strip) = crate::compass::Strip::for_id(id)
    {
        picture.insert((strip, Visibility::Hidden));
    }
    if owner == WindowId::Map {
        picture.insert(crate::map::Backdrop::Artwork);
    }
    if id == Some("A_AttackIndicatorAnim") {
        picture.insert((Shows::Attacking, Visibility::Hidden));
    }
}

fn tag_client_box(boxed: &mut EntityCommands, owner: WindowId, id: Option<&str>) {
    if owner == WindowId::Raid && matches!(id, Some("MOTDViewer" | "RAID_MOTDViewer")) {
        boxed.insert(crate::raid::details::MotdSurface::Viewer);
    }
    if crate::map::label_box(owner, id) {
        boxed.insert((Button, crate::map::LabelBox));
    }
    if let Some(channel) = crate::map::picker_box(owner, id) {
        boxed.insert((Button, crate::map::PickerBox(channel)));
    }
    if let Some(field) = crate::alarm::Field::of(owner, id) {
        boxed.insert((Button, field));
    }
    if crate::player_notes::is_box(owner, id) {
        boxed.insert((Button, crate::player_notes::NotesBox));
    }
    if crate::file_window::is_box(owner, id) {
        boxed.insert((Button, crate::file_window::EntryBox));
    }
    crate::bazaar::bind_field(boxed, owner, id);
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
    owner: WindowId,
) {
    let area = text.anchors.map_or(text.area, |anchors| {
        anchors.within(inside.width, inside.height)
    });
    if let Some(field) = crate::raid::details::of(owner, text.id.as_deref()) {
        crate::raid::details::field(
            window,
            field,
            at(
                inside.x + area.x,
                inside.y + area.y,
                area.width,
                area.height,
            ),
            text.id.as_deref().unwrap_or_default(),
        );
        return;
    }
    let number = owner == WindowId::Quantity && text.id.as_deref() == Some(controls::AMOUNT_BOX);
    let mut boxed = window.spawn(at(
        inside.x + area.x,
        inside.y + area.y,
        area.width,
        area.height,
    ));
    if number {
        boxed.insert((Button, controls::AmountBox));
    }
    // A report window's box takes the keyboard when clicked.
    let report = crate::report_windows::ReportBox::of(text.id.as_deref(), owner);
    let social_field = crate::socials::editor::bind_field(owner, text.id.as_deref(), &mut boxed);
    if let Some(report) = report {
        boxed.insert((Button, report));
    }
    let contact = crate::contacts::window::bind_field(&mut boxed, owner, text.id.as_deref());
    tag_client_box(&mut boxed, owner, text.id.as_deref());
    boxed.with_children(|frame| {
        let client = text_client(frame, art, text.template.as_ref(), area);
        let ink = text.color.map_or(theme::INK_BRIGHT, rgb);
        // The number stays on one line, in the middle of the box's height.
        if number {
            let node = Node {
                align_items: AlignItems::Center,
                ..at(
                    client.x + 3.0,
                    client.y,
                    (client.width - 6.0).max(0.0),
                    client.height,
                )
            };
            let words = (controls::Amount, theme::text("", Size::Body, ink));
            aligned(frame, node, Align::Left, words);
            return;
        }
        if bazaar_number(frame, client, owner, text.id.as_deref(), ink) {
            return;
        }
        let bar = text.scrollbar.as_ref();
        let bar_width = bar.map_or(0.0, scrollbar::width);
        // The wheel scrolls the words even where the skin gives no bar.
        let mut scroller = frame.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                ..at(
                    client.x + 4.0,
                    client.y + 4.0,
                    client.width - 8.0 - bar_width,
                    client.height - 8.0,
                )
            },
            ScrollPosition::default(),
            ScrolledText,
            crate::windows::pointer::TakesWheel,
        ));
        let words_box = scroller.id();
        scroller.with_children(|scroller| {
            let mut words = scroller.spawn((
                theme::text("", Size::Body, ink),
                TextLayout::new(Justify::Left, LineBreak::WordBoundary),
                // As tall as its words, which scroll when the box is shorter.
                Node {
                    width: percent(100),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
            fill_words(
                &mut words,
                (owner, text.id.as_deref()),
                (social_field, contact, report),
            );
        });
        if let Some(look) = bar {
            scrollbar::spawn(frame, art, look, &client, (words_box, Some(owner)));
        }
    });
}

/// One line in the height left by the authored border. Keep horizontal
/// clipping and the existing local editor; omit multiline vertical padding.
fn bazaar_number(
    parent: &mut ChildSpawnerCommands,
    client: Area,
    owner: WindowId,
    id: Option<&str>,
    ink: Color,
) -> bool {
    let Some(field) =
        crate::bazaar::Field::of(owner, id).filter(|field| *field != crate::bazaar::Field::Name)
    else {
        return false;
    };
    aligned(
        parent,
        at(client.x + 4.0, client.y, client.width - 8.0, client.height),
        Align::Left,
        (
            crate::bazaar::Words(field),
            theme::text("", Size::Body, ink),
            Node {
                width: percent(100),
                min_width: px(0),
                flex_shrink: 0.0,
                ..default()
            },
        ),
    );
    true
}

/// Marks a client-filled box's words with what fills them: the dialog's
/// question, a note or book page, the item's description, or the words of a
/// box the player types in.
fn fill_words(
    words: &mut EntityCommands,
    (owner, id): (WindowId, Option<&str>),
    (social, contact, report): (
        Option<crate::socials::editor::Field>,
        Option<crate::contacts::window::Page>,
        Option<crate::report_windows::ReportBox>,
    ),
) {
    if let Some(field) = crate::bazaar::Field::of(owner, id) {
        words.insert(crate::bazaar::Words(field));
        return;
    }
    match (owner, id) {
        (WindowId::Confirmation, _) => {
            words.insert(crate::confirm::QuestionText);
        }
        (WindowId::Raid, Some("MOTDViewer" | "RAID_MOTDViewer")) => {
            words.insert(crate::raid::details::Viewer);
        }
        (WindowId::Note, _) => {
            words.insert(crate::reading::Text::Note);
        }
        (WindowId::Book, Some("Page0")) => {
            words.insert(crate::reading::Text::Page(0));
        }
        (WindowId::Book, Some("Page1")) => {
            words.insert(crate::reading::Text::Page(1));
        }
        (WindowId::AlternateAdvancement, Some("Description")) => {
            words.insert(crate::purchases::aa_skin::Words::Description);
        }
        (WindowId::Item, Some("ItemDescription")) => {
            words.insert(crate::items::ItemText);
        }
        (WindowId::EditLabel, Some("ELW_LabelTextEditbox")) => {
            words.insert(crate::map::LabelWords);
        }
        (WindowId::Help, Some("HPDisplay")) => {
            words.insert(crate::help::Page);
        }
        (WindowId::Tips, Some("Display")) => {
            words.insert(crate::tips::Display);
        }
        (WindowId::PlayerNotes, Some("PlayerNotesInput")) => {
            words.insert(crate::player_notes::NotesWords);
        }
        (WindowId::FileSelection, Some("Entry")) => {
            words.insert(crate::file_window::EntryWords);
        }
        (WindowId::Story, Some("Display")) => {
            words.insert(crate::story::Display);
        }
        _ if let Some(field) = crate::alarm::Field::of(owner, id) => {
            words.insert(crate::alarm::Words(field));
        }
        _ if let Some(channel) = crate::map::picker_box(owner, id) => {
            words.insert(crate::map::PickerWords(channel));
        }
        _ if let Some(field) = social => {
            words.insert(crate::socials::editor::Words(field));
        }
        _ if let Some(page) = contact => {
            words.insert(crate::contacts::window::Draft(page));
        }
        _ if let Some(crate::report_windows::ReportBox(report)) = report => {
            words.insert(crate::report_windows::ReportWords(report));
        }
        _ => (),
    }
}

/// A skin's input top or adjacent transcript bottom already separates the
/// two boxes when the skin supplies a drawable edge there.
fn chat_needs_divider(
    art: &mut crate::sheets::Art,
    input: &eq_client_assets::sidl::TextBox,
    pieces: &[(String, Element)],
) -> bool {
    let top = input
        .template
        .as_ref()
        .and_then(|frame| frame.border.top.as_ref());
    let bottom = pieces.iter().find_map(|(_, element)| match element {
        Element::TextBox(output) if output.id.as_deref() == Some("CWChatOutput") => output
            .template
            .as_ref()
            .and_then(|frame| frame.border.bottom.as_ref()),
        _ => None,
    });
    [top, bottom]
        .into_iter()
        .flatten()
        .all(|edge| art.cut(edge).is_none())
}

/// The line the client draws between the chat's lines and its input box.
#[derive(Component)]
pub(super) struct ChatDivider;

/// The line between the chat's lines and the input box, along the input's
/// top edge and across the window's whole client width, so it meets the
/// window's frame on both sides however the skin insets the input.
fn chat_divider(
    window: &mut ChildSpawnerCommands,
    input: &eq_client_assets::sidl::TextBox,
    inside: &Area,
) {
    use eq_client_assets::sidl::Anchor;
    let (top, bottom) = match input.anchors.map(|anchors| anchors.top) {
        Some(Anchor::End(offset)) => (Anchor::End(offset), Anchor::End(offset - 1.0)),
        Some(Anchor::Start(offset)) => (Anchor::Start(offset), Anchor::Start(offset + 1.0)),
        None => (
            Anchor::Start(input.area.y),
            Anchor::Start(input.area.y + 1.0),
        ),
    };
    let y = top.along(inside.height);
    window.spawn((
        at(inside.x, inside.y + y, inside.width, 1.0),
        Geometry(eq_client_assets::sidl::Anchors {
            left: Anchor::Start(inside.x),
            top,
            right: Anchor::End(0.0),
            bottom,
        }),
        BackgroundColor(crate::chat::divider()),
        ChatDivider,
    ));
}

/// One of the chat window's boxes, filled with the client's chat: its tabs
/// and lines in the output box, and the line the player types in the input
/// box.
pub(super) fn chat_box(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    text: &eq_client_assets::sidl::TextBox,
    (inside, tab_frame): (&Area, Option<&eq_client_assets::sidl::FrameLook>),
    group: WindowId,
) {
    let area = text.anchors.map_or(text.area, |anchors| {
        anchors.within(inside.width, inside.height)
    });
    window
        .spawn((
            at(
                inside.x + area.x,
                inside.y + area.y,
                area.width,
                area.height,
            ),
            Geometry(text.anchors.unwrap_or(eq_client_assets::sidl::Anchors {
                left: eq_client_assets::sidl::Anchor::Start(area.x),
                top: eq_client_assets::sidl::Anchor::Start(area.y),
                right: eq_client_assets::sidl::Anchor::Start(area.x + area.width),
                bottom: eq_client_assets::sidl::Anchor::Start(area.y + area.height),
            })),
        ))
        .with_children(|frame| {
            let insets = text
                .template
                .as_ref()
                .map_or_else(frame::Insets::default, |template| {
                    border_insets(&template.border)
                });
            let client = text.template.as_ref().map_or(
                Area {
                    x: 0.0,
                    y: 0.0,
                    width: area.width,
                    height: area.height,
                },
                |template| border(frame, art, &template.border, (area.width, area.height)),
            );
            // A dedicated client container makes every nested anchor relative
            // to the same clipped inset rectangle, including input and bar.
            frame
                .spawn((
                    at(client.x, client.y, client.width, client.height),
                    Geometry::inset(client.x, client.y, insets.right, insets.bottom),
                ))
                .with_children(|frame| {
                    let client = Area {
                        x: 0.0,
                        y: 0.0,
                        ..client
                    };
                    match text.id.as_deref() {
                        // The output scrolls, with the skin's scrollbar beside its
                        // lines where the skin gives it one.
                        Some("CWChatOutput") => {
                            let bar = text.scrollbar.as_ref();
                            let width = bar.map_or(0.0, scrollbar::width);
                            let lines = crate::chat::skinned_output(
                                frame,
                                Node {
                                    left: px(0),
                                    top: px(0),
                                    right: px(width),
                                    bottom: px(0),
                                    position_type: PositionType::Absolute,
                                    ..default()
                                },
                                (art, tab_frame),
                                group,
                            );
                            if let Some(look) = bar {
                                scrollbar::retained(
                                    frame,
                                    art,
                                    look,
                                    &client,
                                    (lines, Some(group)),
                                    Vec2::new(client.width, client.height),
                                );
                            }
                        }
                        Some("CWChatInput") => crate::chat::skinned_input(
                            frame,
                            Node {
                                left: px(0),
                                top: px(0),
                                right: px(0),
                                bottom: px(0),
                                position_type: PositionType::Absolute,
                                ..default()
                            },
                            group,
                        ),
                        _ => (),
                    }
                });
        });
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
    if super::reflow::retains_geometry(context.id) {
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
            if super::reflow::retains_geometry(context.id) {
                scrollbar::retained(
                    frame,
                    art,
                    look,
                    &client,
                    (scrolled, Some(context.id)),
                    Vec2::new(area.width, area.height),
                );
            } else {
                scrollbar::spawn(frame, art, look, &client, (scrolled, Some(context.id)));
            }
        }
    });
}

/// Whether a piece is part of a container window's augment section: its
/// list, its two labels (named by piece, as labels keep no `ScreenID`) and
/// its Insert, Remove and Delete buttons. The client does not augment, so
/// the section is not drawn at all rather than drawn greyed, as the project
/// owner asked; a skin parks it beside the slots, where a window fitted to
/// its bag ([`super::fit`]) would otherwise show its edge.
pub(super) fn augment_section(owner: WindowId, name: &str, element: &Element) -> bool {
    if !matches!(owner, WindowId::Bag(_) | WindowId::WorldContainer) {
        return false;
    }
    match element {
        Element::Button(button) => matches!(
            button.id.as_deref(),
            Some("InsertButton" | "RemoveButton" | "DeleteButton")
        ),
        Element::Listbox(list) => list.id.as_deref() == Some("AugmentList"),
        Element::Label(_) => matches!(name, "Augment_Label" | "AugmentInfoLabel"),
        _ => false,
    }
}

/// Where a piece sits in its container, when the skin places it.
pub(super) const fn placed_area(element: &Element) -> Option<Area> {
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
    if super::reflow::retains_geometry(context.id) {
        let axis = if page.area.is_some() && context.id != WindowId::Map {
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
    let pages = if context.id == WindowId::Options && context.depth == 0 {
        let pages = super::extensions::options_pages(tabs, Vec2::new(inside.width, inside.height));
        std::borrow::Cow::Owned(pages)
    } else {
        std::borrow::Cow::Borrowed(tabs.pages.as_slice())
    };
    let pages = pages.as_ref();
    if matches!(
        context.id,
        WindowId::Options | WindowId::AlternateAdvancement
    ) {
        // Added client pages can exceed the skin's single row. As with chat's
        // tabs, let the row wrap at its measured intrinsic widths. Its height
        // participates in layout so no tab overlaps the page below it.
        window
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                ..at(inside.x, inside.y, inside.width, inside.height)
            })
            .with_children(|column| {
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

/// Builds the tabs and pages; Options alone uses a wrapping, flowing strip.
fn tabbed_pages(
    window: &mut ChildSpawnerCommands,
    art: &mut crate::sheets::Art,
    tabs: &eq_client_assets::sidl::TabBox,
    pages: &[eq_client_assets::sidl::Page],
    inside: &Area,
    context: &Context,
) {
    let wrapping = matches!(
        context.id,
        WindowId::Options | WindowId::AlternateAdvancement
    );
    let tab_box: std::sync::Arc<str> = tabs.name.as_str().into();
    let tab = |index| SkinTab {
        window: context.id,
        tab_box: tab_box.clone(),
        depth: context.depth,
        index,
    };
    let strip = tab_strip(pages.iter());
    let row = if wrapping {
        Node {
            width: px((inside.width - 4.0).max(0.0)),
            min_height: px(strip - 2.0),
            flex_wrap: FlexWrap::Wrap,
            flex_shrink: 0.0,
            row_gap: px(2),
            align_self: AlignSelf::Center,
            margin: UiRect::vertical(px(1)),
            ..default()
        }
    } else {
        at(
            inside.x + 2.0,
            inside.y + 1.0,
            inside.width - 4.0,
            strip - 1.0,
        )
    };
    window
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::FlexStart,
            column_gap: px(2),
            ..row
        })
        .with_children(|row| {
            for (index, page) in pages.iter().enumerate() {
                tab_cell(row, art, (page, tabs.tab_frame.as_ref()), tab(index));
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
            Node {
                display: Display::None,
                ..node
            },
        ));
        tag_page(&mut viewport, context.id, page);
        if wrapping {
            viewport.insert((
                ScrollPosition::default(),
                ScrolledView,
                crate::windows::pointer::TakesWheel,
            ));
        }
        let scrolled = viewport.id();
        viewport.with_children(|viewport| {
            tabbed_page_contents(viewport, art, tabs, page, area, &within);
        });
        if wrapping {
            let fallback = eq_client_assets::sidl::ScrollbarLook::default();
            let look = page
                .template
                .as_ref()
                .and_then(|template| template.scrollbar.as_ref())
                .unwrap_or(&fallback);
            scrollbar::page(window, art, look, &area, scrolled);
        }
    }
}

/// Attach page behavior by its authored identity, independently of tab order.
fn tag_page(viewport: &mut EntityCommands, id: WindowId, page: &eq_client_assets::sidl::Page) {
    if id == WindowId::Help
        && let Some(page) = crate::help::TicketTab::of(&page.name)
    {
        viewport.insert(page);
    }
    if page.name == super::filters::PAGE || page.pieces.iter().any(|(_,e)| matches!(e, Element::Listbox(l) if matches!(l.id.as_deref(),Some("FilterList" | "OFP_FilterList")))) {
        viewport.insert(super::filters::FiltersPage);
    }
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
    let extension = page
        .pieces
        .iter()
        .position(|(id, _)| id == super::extensions::START);
    let pad = tabs
        .page_frame
        .as_ref()
        .map_or_else(frame::Insets::default, frame::insets);
    let extra_y = extension.map_or(0.0, |cut| {
        (original_height
            - pad.top
            - pad.bottom
            - super::extensions::pieces_bottom(&page.pieces[..cut]))
        .max(0.0)
    });
    let generated =
        super::qol::content_height(page).or_else(|| super::filters::content_height(page));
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
    if context.id == WindowId::Options {
        // A generated page fills the actual viewport and grows only when
        // its controls need more height. The authored page height assumes
        // one tab row and would add empty scroll range below a wrapped strip.
        let vertical = if generated.is_some() {
            Node {
                min_height: px(area.height),
                align_self: AlignSelf::Stretch,
                ..default()
            }
        } else {
            Node {
                height: px(area.height),
                ..default()
            }
        };
        viewport
            .spawn(Node {
                width: px(area.width),
                flex_shrink: 0.0,
                ..vertical
            })
            .with_children(draw_page);
    } else {
        let mut draw_page = draw_page;
        draw_page(viewport);
    }
}

/// How tall a tab box's row of tabs is: its tallest tab, each showing its
/// page's picture or else its words, and a little room.
pub(super) fn tab_strip<'a>(pages: impl Iterator<Item = &'a eq_client_assets::sidl::Page>) -> f32 {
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
    tab: SkinTab,
) {
    let mut cell = row.spawn((Button, tab.clone()));
    if matches!(tab.window, WindowId::ActionsWindow | WindowId::Friends) && tab.depth == 0 {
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
