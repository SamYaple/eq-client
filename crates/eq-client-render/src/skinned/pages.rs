//! The pages of a tab box whose tabs wrap onto more rows. The skin places a
//! page's pieces for one row of tabs. Each further row takes its height from
//! the page: its lists give the height up, and the page scrolls only where
//! that leaves a piece of fixed size cut off.
//!
//! The original never has a second row: it draws equal tabs in one and cuts
//! their names short (0x5a3c80). Keeping whole names is this client's choice.
use super::{Owner, SkinPage, controls, frame::Insets, reflow, tree};
use bevy::prelude::*;
use eq_client_assets::{
    sidl::{Anchor, Anchors, Element},
    ui::Area,
};
use std::collections::BTreeMap;

type Piece = (String, Element);

/// The least height a page leaves its list: its heading and three rows.
const LEAST_LIST: f32 = 60.0;

/// Where a page's pieces lie, inside its frame. [`fit`] keeps it as large as
/// the page is drawn, and its pieces follow it as a window's follow the window.
#[derive(Component)]
pub(crate) struct Inside {
    /// The page's viewport, which lies under its tab box's tabs.
    pub(super) page: Entity,
    /// The page frame's edges.
    pub(super) insets: Insets,
    /// The least height the page's pieces need.
    pub(super) least: f32,
}

impl Inside {
    /// How high the pieces are laid out in a page drawn this high.
    pub(super) fn height(&self, page: f32) -> f32 {
        (page - self.insets.top - self.insets.bottom).max(self.least)
    }
}

/// A page's pieces as they follow its height, from `height` inside its frame
/// as the skin places them, with the least height they need. A list the skin
/// gives a fixed place follows the page's bottom when nothing lies below it.
pub(super) fn following(pieces: &[Piece], height: f32, owner: Owner) -> (Vec<Piece>, f32) {
    let placed: Vec<Area> = pieces
        .iter()
        .filter_map(|(_, element)| area(element, height))
        .filter(|area| area.height > 0.0)
        .collect();
    let mut pieces = pieces.to_vec();
    for (_, element) in &mut pieces {
        if let Element::Listbox(list) = element
            && list.anchors.is_none()
            && let Some(area) = list.area
            && !placed.iter().any(|other| other.y >= area.y + area.height)
        {
            list.anchors = Some(Anchors {
                left: Anchor::Start(area.x),
                top: Anchor::Start(area.y),
                right: Anchor::Start(area.x + area.width),
                bottom: Anchor::End(height - area.y - area.height),
            });
        }
    }
    let least = pieces
        .iter()
        .filter_map(|(_, element)| least(element, height, owner))
        .fold(0.0, f32::max);
    (pieces, least)
}

/// How a piece stretches with its container, when the skin anchors it.
const fn anchors(element: &Element) -> Option<Anchors> {
    match element {
        Element::Button(button) => button.anchors,
        Element::InvSlot(slot) => slot.anchors,
        Element::View(view) => view.anchors,
        Element::Combobox(combobox) => combobox.anchors,
        Element::Listbox(list) => list.anchors,
        Element::Label(label) => label.anchors,
        Element::TextBox(text) => text.anchors,
        _ => None,
    }
}

/// Where a piece lies in a page this high; None for one that fills it.
fn area(element: &Element, height: f32) -> Option<Area> {
    anchors(element).map_or_else(
        || tree::placed(element),
        |anchors| Some(anchors.within(0.0, height)),
    )
}

/// Whether the page's bottom moves the piece's, as the skin anchors it and
/// as the window's pieces are drawn.
fn follows(element: &Element, owner: Owner) -> bool {
    let kept = match element {
        Element::Listbox(_) => controls::lists_follow(owner),
        Element::Button(_) | Element::View(_) | Element::TextBox(_) => {
            reflow::retains_geometry(owner)
        }
        Element::Label(_) => reflow::labels_follow(owner),
        _ => false,
    };
    kept && matches!(
        anchors(element),
        Some(Anchors {
            bottom: Anchor::End(_),
            ..
        })
    )
}

/// The least page height that shows enough of a piece: all of one that stays
/// where it is drawn, and a list's first rows, with what the skin leaves
/// below it.
fn least(element: &Element, height: f32, owner: Owner) -> Option<f32> {
    let follows = follows(element, owner);
    match (element, area(element, height)) {
        (Element::Listbox(_), None) => Some(LEAST_LIST),
        (Element::Listbox(_), Some(area)) if follows => {
            Some(height - (area.height - LEAST_LIST).max(0.0))
        }
        (_, Some(area)) if !follows => Some(area.y + area.height),
        _ => None,
    }
}

/// Gives every page of a tab box the size its chosen page was laid out with,
/// before its pieces follow it, so a page is ready when its tab is chosen.
pub(crate) fn fit(
    mut insides: Query<(&Inside, &mut Node)>,
    pages: Query<(&ComputedNode, &ChildOf), With<SkinPage>>,
) {
    let shown: BTreeMap<Entity, Vec2> = pages
        .iter()
        .filter(|(page, _)| page.size().cmpgt(Vec2::ZERO).all())
        .map(|(page, tab_box)| (tab_box.parent(), page.size() * page.inverse_scale_factor()))
        .collect();
    for (inside, mut node) in &mut insides {
        let Some(page) = pages
            .get(inside.page)
            .ok()
            .and_then(|(_, tab_box)| shown.get(&tab_box.parent()))
        else {
            continue;
        };
        let width = (page.x - inside.insets.left - inside.insets.right).max(0.0);
        let height = inside.height(page.y);
        if (node.width, node.height) != (px(width), px(height)) {
            node.width = px(width);
            node.height = px(height);
        }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// Where this page's pieces lie, with no frame around them.
    pub(crate) fn inside(page: Entity) -> Inside {
        Inside {
            page,
            insets: Insets::default(),
            least: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::WindowId;
    use eq_client_assets::sidl::{Align, Label};

    /// Only the chat's labels move with their page, so one anchored to the
    /// bottom of another window's page still needs the height it is drawn at.
    #[test]
    fn a_piece_that_stays_where_it_is_drawn_keeps_its_page_that_high() {
        let label = Element::Label(Label {
            area: Area {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            anchors: Some(Anchors {
                left: Anchor::Start(0.0),
                top: Anchor::End(30.0),
                right: Anchor::End(0.0),
                bottom: Anchor::End(10.0),
            }),
            text: "Example".into(),
            color: None,
            font: None,
            align: Align::Left,
            wraps: false,
            eq_type: None,
            id: None,
            client_value: None,
        });
        let pieces = [("Example".to_owned(), label)];
        let least = |owner| following(&pieces, 160.0, crate::window_skins::owner(owner)).1;
        assert_eq!(least(WindowId::AlternateAdvancement), 150.0);
        assert_eq!(least(WindowId::Chat), 0.0);
    }
}
