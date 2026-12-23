//! The skin's artwork on the EQ menu: the frame its windows have, the rows'
//! pictures, the arrows and the line. Where a skin names no such piece, the
//! default skin's stands in, and without an installation the client's own
//! plain look.
use super::{ROW, rows::Picture};
use crate::{sheets::Art, theme};
use bevy::prelude::*;
use eq_client_assets::ui::DEFAULT_SKIN;

/// A box drawn with the skin's window frame.
#[derive(Component)]
pub(super) struct Framed;

/// A box's background or frame, behind its rows.
#[derive(Component)]
pub(super) struct Dressing;

/// A picture beside a row's words.
#[derive(Component, Clone, Copy)]
pub(super) struct Icon(Picture);

/// The arrow of a row that opens a submenu.
#[derive(Component)]
pub(super) struct Arrow;

/// The line across the menu.
#[derive(Component)]
pub(super) struct Line;

const ARROW: Vec2 = Vec2::new(10.0, 11.0);

/// The column stands without its picture, so the words stay in line.
pub(super) fn icon(picture: Picture) -> impl Bundle {
    (
        Icon(picture),
        Node {
            width: px(ROW),
            height: px(ROW),
            flex_shrink: 0.0,
            ..default()
        },
    )
}

pub(super) fn arrow() -> impl Bundle {
    (
        Arrow,
        Node {
            width: px(ARROW.x),
            height: px(ARROW.y),
            margin: UiRect::left(auto()),
            flex_shrink: 0.0,
            ..default()
        },
    )
}

/// The skin's window for the menu, and the button's own, whose frame it has
/// where the skin names none for the menu, as Velious does.
const FRAMES: [&str; 2] = ["CascadeTopWnd", "EQMainWnd"];

/// A picture from the player's skin, or else from the default skin.
fn picture(art: &mut Art, draw: impl Fn(&mut Art) -> Option<ImageNode>) -> Option<ImageNode> {
    draw(art).or_else(|| {
        art.draw_in(Some(DEFAULT_SKIN.into()));
        let image = draw(art);
        art.draw_in(None);
        image
    })
}

/// What the menu's rows hold of the skin's.
type Pictures<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        AnyOf<(&'static Icon, &'static Arrow, &'static Line)>,
    ),
>;

/// Draws the menu anew from a newly chosen skin.
#[allow(clippy::too_many_arguments)]
pub(super) fn dress(
    mut commands: Commands,
    settings: Res<crate::ViewerSettings>,
    skin: Res<crate::skin::UiSkin>,
    mut screens: ResMut<crate::skinned::Screens>,
    mut art: Art,
    mut boxes: Query<(Entity, &mut Node), With<Framed>>,
    old: Query<Entity, With<Dressing>>,
    pictures: Pictures,
) {
    if !settings.is_changed() && !skin.is_changed() {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let template = settings.0.eq_directory.as_deref().and_then(|directory| {
        [skin.0.as_str(), DEFAULT_SKIN]
            .into_iter()
            .find_map(|from| {
                FRAMES.into_iter().find_map(|name| {
                    let template = screens
                        .screen(directory, from, ("EQUI_EQMainWnd.xml", name))?
                        .template
                        .clone()?;
                    Some((from, template))
                })
            })
    });
    for (entity, mut node) in &mut boxes {
        let mut framed = commands.entity(entity);
        let Some((from, template)) = &template else {
            node.border = UiRect::all(px(1));
            node.padding = UiRect::all(px(2));
            framed.insert((BackgroundColor(theme::COVER), BorderColor::all(theme::EDGE)));
            continue;
        };
        node.border = UiRect::ZERO;
        framed.insert(BackgroundColor(Color::NONE));
        framed.with_children(|framed| {
            art.draw_in((*from != skin.0).then(|| (*from).into()));
            let insets = crate::skinned::fitted_frame(framed, &mut art, template, Dressing);
            art.draw_in(None);
            node.padding = UiRect {
                left: px(insets.left),
                top: px(insets.top),
                right: px(insets.right),
                bottom: px(insets.bottom),
            };
        });
    }
    for (entity, part) in &pictures {
        let (image, plain) = match part {
            (Some(Icon(cell)), ..) => (
                picture(&mut art, |art| art.cell("A_MenuIcons", *cell as u32)),
                Color::NONE,
            ),
            (_, Some(Arrow), _) => (
                picture(&mut art, |art| art.named("A_CascadeSubmenuIndicator")),
                Color::NONE,
            ),
            _ => (
                picture(&mut art, |art| art.named("A_CascadeMenuSeparator")),
                theme::EDGE,
            ),
        };
        let mut part = commands.entity(entity);
        if let Some(image) = image {
            part.insert((image, BackgroundColor(Color::NONE)));
        } else {
            part.remove::<ImageNode>();
            part.insert(BackgroundColor(plain));
        }
    }
}
