//! The chat windows drawn from the skin: the client's own tabs and lines in
//! the skin's output box, and its input line in the skin's input box.
use super::{CloseGroup, divider, skinned_input, skinned_output};
use crate::{
    sheets::Art,
    skinned::{Geometry, Insets, Place, SkinWindow, at, border, border_insets, scrollbar},
    windows::WindowId,
};
use bevy::{ecs::system::EntityCommands, prelude::*};
use eq_client_assets::{
    sidl::{Element, Screen, TextBox},
    ui::Area,
};

/// How a chat window binds what its skin draws.
pub(crate) struct Skin;

impl SkinWindow for Skin {
    fn draws_text_box(
        &self,
        owner: WindowId,
        window: &mut ChildSpawnerCommands<'_>,
        art: &mut Art,
        text: &TextBox,
        place: &Place<'_>,
    ) -> bool {
        if text.id.as_deref() == Some("CWChatInput") && needs_divider(art, text, place.pieces) {
            chat_divider(window, text, place.inside);
        }
        chat_box(window, art, text, (place.inside, place.tab_frame), owner);
        true
    }

    fn follows_size(&self) -> bool {
        true
    }

    /// The chat always shows, in the default skin where the player's hides
    /// it.
    fn always_drawn(&self) -> bool {
        true
    }

    /// Keeps the client's own chat if neither skin gives it a size.
    fn adapt(&self, screen: &mut Screen) -> bool {
        screen.area.width > 0.0 && screen.area.height > 0.0
    }

    fn always_closes(&self, owner: WindowId) -> bool {
        matches!(owner, WindowId::ChatGroup(_))
    }

    /// Closing a detached window returns its tabs to the main one.
    fn close(&self, owner: WindowId, drawn: &mut EntityCommands<'_>) -> bool {
        let detached = self.always_closes(owner);
        if detached {
            drawn.insert(CloseGroup(owner));
        }
        detached
    }
}

/// A skin's input top or adjacent transcript bottom already separates the
/// two boxes when the skin supplies a drawable edge there.
fn needs_divider(art: &mut Art, input: &TextBox, pieces: &[(String, Element)]) -> bool {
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
pub(crate) struct ChatDivider;

/// The line between the chat's lines and the input box, along the input's
/// top edge and across the window's whole client width, so it meets the
/// window's frame on both sides however the skin insets the input.
fn chat_divider(window: &mut ChildSpawnerCommands, input: &TextBox, inside: &Area) {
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
        BackgroundColor(divider()),
        ChatDivider,
    ));
}

/// One of the chat window's boxes, filled with the client's chat: its tabs
/// and lines in the output box, and the line the player types in the input
/// box.
fn chat_box(
    window: &mut ChildSpawnerCommands,
    art: &mut Art,
    text: &TextBox,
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
                .map_or_else(Insets::default, |template| border_insets(&template.border));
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
                            let lines = skinned_output(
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
                        Some("CWChatInput") => skinned_input(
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
