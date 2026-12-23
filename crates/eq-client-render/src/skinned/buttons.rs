//! The skin's buttons, each drawn with its piece for how it stands. How one
//! stands, on or greyed out, is for what the button carries to say
//! ([`Stands`]).
use super::Greyed;
use crate::controls_base::Interaction;
use bevy::prelude::*;
use eq_client_assets::sidl::{ButtonLook, Element, Piece};

/// A button drawn from the skin, with its piece for each state.
#[derive(Component, Clone)]
#[require(Standing)]
pub(crate) struct SkinButton(pub(crate) ButtonLook);

/// How a button stands, besides the pointer's part and [`Greyed`].
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Standing {
    /// Shown pressed in, as a check box that is checked.
    pub(crate) on: bool,
    /// Shown greyed out, as one that would do nothing now.
    pub(crate) greyed: bool,
    /// Holds nothing, for a button with a picture for that.
    pub(crate) empty: bool,
}

impl Standing {
    /// A button that is on, or not.
    pub(crate) fn on(on: bool) -> Self {
        Self { on, ..default() }
    }
}

/// The skin's own picture over a button, such as a checkbox's box, with its
/// piece for each of the button's states (program read R29 (a)).
#[derive(Component)]
pub(crate) struct SkinDecal {
    look: ButtonLook,
    skin: Option<String>,
}

impl SkinDecal {
    /// Draws a decal at rest on a button being built; [`buttons`] draws its
    /// other states.
    pub(super) fn spawn(
        look: &ButtonLook,
        node: Node,
        button: &mut ChildSpawnerCommands,
        art: &mut crate::sheets::Art,
    ) {
        let rest = look.normal.as_ref().and_then(|piece| art.cut(piece));
        let decal = Self {
            look: look.clone(),
            skin: art.drawing_skin(),
        };
        let unseen = || ImageNode::default().with_color(Color::WHITE.with_alpha(0.0));
        button.spawn((
            decal,
            rest.unwrap_or_else(unseen),
            node,
            bevy::ui::FocusPolicy::Pass,
        ));
    }
}

/// The piece that shows a button as it stands, falling back to the one at
/// rest.
fn piece(look: &ButtonLook, greyed: bool, on: bool, interaction: Interaction) -> Option<&Piece> {
    let hovered = interaction != Interaction::None;
    let down = on || interaction == Interaction::Pressed;
    match (greyed, down, hovered) {
        (true, _, _) => look.disabled.as_ref(),
        (false, true, true) => look.pressed_flyby.as_ref().or(look.pressed.as_ref()),
        (false, true, false) => look.pressed.as_ref(),
        (false, false, true) => look.flyby.as_ref(),
        (false, false, false) => None,
    }
    .or(look.normal.as_ref())
}

/// Says how a button stands: what the button carries requires this, or its
/// window puts it on the button. It is asked every frame, just before the
/// button is drawn ([`stand`]).
#[derive(Component, Clone, Copy)]
pub(crate) struct Stands(pub(crate) fn(&World, Entity) -> Standing);

/// The picture a hotbutton shows while it holds nothing, from the same skin.
#[derive(Component)]
pub(crate) struct EmptyFace {
    pub(super) image: ImageNode,
    skin: Option<String>,
}

impl EmptyFace {
    pub(super) fn from_pieces(
        index: usize,
        pieces: &[(String, Element)],
        art: &mut crate::sheets::Art,
    ) -> Option<Self> {
        let id = format!("HB_InvSlot{}", index + 1);
        let piece = pieces.iter().find_map(|(_, element)| match element {
            Element::InvSlot(slot) if slot.id.as_deref() == Some(id.as_str()) => {
                slot.background.as_ref()
            }
            _ => None,
        })?;
        Some(Self {
            image: art.cut(piece)?,
            skin: art.drawing_skin(),
        })
    }

    fn draw(
        &self,
        empty: bool,
        piece: Option<&Piece>,
        art: &mut crate::sheets::Art,
    ) -> Option<ImageNode> {
        if empty {
            return Some(self.image.clone());
        }
        art.draw_in(self.skin.clone());
        let image = piece.and_then(|piece| art.cut(piece));
        art.draw_in(None);
        image
    }
}

/// Asks each skin button how it stands, for [`buttons`] to draw.
pub(crate) fn stand(mut commands: Commands, buttons: Query<(Entity, &Stands), With<SkinButton>>) {
    let buttons: Vec<_> = buttons
        .iter()
        .map(|(button, stands)| (button, *stands))
        .collect();
    if buttons.is_empty() {
        return;
    }
    commands.queue(move |world: &mut World| {
        for (button, Stands(stands)) in buttons {
            if world.get_entity(button).is_err() {
                continue;
            }
            let standing = stands(world, button);
            if let Some(mut stood) = world.get_mut::<Standing>(button) {
                stood.set_if_neq(standing);
            }
        }
    });
}

/// A skin button, how it stands and the picture that shows it.
type Drawing = (
    Entity,
    &'static SkinButton,
    &'static Standing,
    Has<Greyed>,
    Option<&'static EmptyFace>,
    &'static Interaction,
    &'static mut ImageNode,
);

/// Draws each skin button in its state: pressed in while it is on, lit under
/// the pointer, and in its disabled look while greyed.
pub(crate) fn buttons(
    mut art: crate::sheets::Art,
    mut buttons: Query<Drawing, (Without<DrawsItself>, Without<SkinDecal>)>,
    mut decals: Query<(&SkinDecal, &ChildOf, &mut ImageNode)>,
    stood: Query<(&Standing, Has<Greyed>, &Interaction), With<SkinButton>>,
    mut trace: Option<ResMut<crate::button_trace::Drawn>>,
) {
    for (entity, SkinButton(look), standing, greyed, empty_face, interaction, mut image) in
        &mut buttons
    {
        let on = standing.on;
        let greyed = greyed || standing.greyed;
        let piece = piece(look, greyed, on, *interaction);
        if let Some(trace) = &mut trace {
            trace.piece(entity, look, piece, on, greyed);
        }
        let wanted = if let Some(face) = empty_face {
            face.draw(standing.empty, piece, &mut art)
        } else {
            piece.and_then(|piece| art.cut(piece))
        };
        paint(&mut image, wanted, empty_face.is_some());
    }
    for (decal, button, mut image) in &mut decals {
        let Ok((standing, greyed, interaction)) = stood.get(button.parent()) else {
            continue;
        };
        let greyed = greyed || standing.greyed;
        art.draw_in(decal.skin.clone());
        let wanted =
            piece(&decal.look, greyed, standing.on, *interaction).and_then(|piece| art.cut(piece));
        art.draw_in(None);
        paint(&mut image, wanted, true);
    }
}

/// A button whose window draws all of its picture.
#[derive(Component, Clone, Copy, Default)]
pub(crate) struct DrawsItself;

fn paint(image: &mut Mut<ImageNode>, wanted: Option<ImageNode>, swap_sheet: bool) {
    if let Some(wanted) = wanted {
        if swap_sheet && image.image != wanted.image {
            image.image = wanted.image;
        }
        if image.rect != wanted.rect {
            image.rect = wanted.rect;
        }
        if image.color.alpha() == 0.0 {
            image.color.set_alpha(1.0);
        }
    } else if image.color.alpha() != 0.0 {
        // A button the skin draws only under the pointer.
        image.color.set_alpha(0.0);
    }
}
