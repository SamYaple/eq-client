//! Retained rectangle relationships. Updating a size never replaces widgets.
use super::at;
use bevy::prelude::*;
use eq_client_assets::{
    sidl::{Anchor, Anchors},
    ui::Area,
};
use std::collections::BTreeMap;

#[derive(Component, Clone, Copy)]
pub(crate) struct Geometry(pub Anchors);

#[derive(Clone, Copy)]
pub(super) enum Axis {
    Start,
    Stretch,
    End,
}

impl Geometry {
    /// An inset client box, backdrop, or other box stretched with its parent.
    pub(crate) fn inset(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self(Anchors {
            left: Anchor::Start(left),
            top: Anchor::Start(top),
            right: Anchor::End(right),
            bottom: Anchor::End(bottom),
        })
    }

    /// Keep the same authored offsets as the parent changes size.
    pub(super) fn from_area(area: Area, parent: Vec2, horizontal: Axis, vertical: Axis) -> Self {
        let edge = |point: f32, length: f32, end: bool| {
            if end {
                Anchor::End(length - point)
            } else {
                Anchor::Start(point)
            }
        };
        Self(Anchors {
            left: edge(area.x, parent.x, matches!(horizontal, Axis::End)),
            top: edge(area.y, parent.y, matches!(vertical, Axis::End)),
            right: edge(
                area.x + area.width,
                parent.x,
                !matches!(horizontal, Axis::Start),
            ),
            bottom: edge(
                area.y + area.height,
                parent.y,
                !matches!(vertical, Axis::Start),
            ),
        })
    }
}

type SizedNodes<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Node,
        Option<&'static crate::windows::Frame>,
    ),
>;

/// A sizable stack uses the first slot's dimensions and a one-pixel gap.
#[derive(Component)]
pub(crate) struct SlotGrid(Vec2);

#[derive(Component)]
pub(crate) struct SlotIndex(pub u32);

impl SlotGrid {
    pub(super) fn from_screen(
        owner: super::Owner,
        screen: &eq_client_assets::sidl::Screen,
    ) -> Option<Self> {
        if !owner.skin.holds_stacked()
            || owner.skin.resizing() != Some(super::Resizing::Declared)
            || screen.sizable != eq_client_assets::sidl::Sizable::Enabled
        {
            return None;
        }
        screen.pieces.iter().find_map(|(_, piece)| {
            let eq_client_assets::sidl::Element::Button(button) = piece else {
                return None;
            };
            let slot = super::bound(button.id.as_deref()?, owner)?.stacked?;
            let size = Vec2::new(button.area.width, button.area.height);
            (slot == 0 && button.anchors.is_none() && size.is_finite() && size.min_element() > 0.0)
                .then_some(Self(size + Vec2::ONE))
        })
    }

    fn place(&self, mut node: Mut<'_, Node>, size: Vec2, index: u32) {
        let pitch = self.0;
        let capacity = (size / pitch).floor();
        let slot = super::to_f32(index);
        if capacity.min_element() < 1.0 || slot >= capacity.x * capacity.y {
            if node.display != Display::None {
                node.display = Display::None;
            }
            return;
        }
        let column = (slot / capacity.y).floor();
        let x = px(size.x - (column + 1.0) * pitch.x);
        let y = px((slot % capacity.y) * pitch.y);
        if (node.left, node.top, node.display) != (x, y, Display::Flex) {
            node.left = x;
            node.top = y;
            node.display = Display::Flex;
        }
    }
}

/// Uses explicit logical rectangle sizes before Bevy's layout pass. Resolve
/// containers before descendants, including nested anchored views and clips.
/// Natural flex content below these boxes stays with Bevy's layout owner.
pub(crate) fn update(
    mut nodes: ParamSet<(SizedNodes, Query<&mut Node>)>,
    rules: Query<(Entity, &Geometry, &ChildOf)>,
    grids: Query<&SlotGrid>,
    slots: Query<(Entity, &SlotIndex, &ChildOf)>,
    mut pixel_pieces: Query<&mut super::pixel_edges::Piece>,
) {
    let mut sizes: BTreeMap<_, _> = nodes
        .p0()
        .iter()
        .filter_map(|(entity, node, frame)| {
            let (Val::Px(width), Val::Px(mut height)) = (node.width, node.height) else {
                return None;
            };
            if let Some(frame) = frame {
                height = frame.full_height(height);
            }
            Some((entity, Vec2::new(width, height)))
        })
        .collect();
    let mut pending: BTreeMap<_, _> = rules
        .iter()
        .map(|(entity, rule, parent)| (entity, (rule.0, parent.parent())))
        .collect();
    let mut resolved = Vec::with_capacity(pending.len());
    while !pending.is_empty() {
        let before = pending.len();
        let ready: Vec<_> = pending
            .iter()
            .filter_map(|(entity, (rule, parent))| {
                (!pending.contains_key(parent))
                    .then(|| {
                        sizes
                            .get(parent)
                            .map(|size| (*entity, rule.within(size.x, size.y)))
                    })
                    .flatten()
            })
            .collect();
        for (entity, area) in ready {
            pending.remove(&entity);
            sizes.insert(entity, Vec2::new(area.width, area.height));
            resolved.push((entity, area));
        }
        if pending.len() == before {
            break;
        }
    }
    let mut nodes = nodes.p1();
    for (entity, index, parent) in &slots {
        let parent = parent.parent();
        if let Ok(grid) = grids.get(parent)
            && let Some(&size) = sizes.get(&parent)
            && let Ok(node) = nodes.get_mut(entity)
        {
            grid.place(node, size, index.0);
        }
    }
    for (entity, area) in resolved {
        if let Ok(mut node) = nodes.get_mut(entity) {
            let wanted = at(area.x, area.y, area.width, area.height);
            let height = if node.height == Val::Auto {
                Val::Auto
            } else {
                wanted.height
            };
            if (node.left, node.top, node.width, node.height)
                != (wanted.left, wanted.top, wanted.width, height)
            {
                node.left = wanted.left;
                node.top = wanted.top;
                node.width = wanted.width;
                node.height = height;
            }
        }
        if let Ok(mut piece) = pixel_pieces.get_mut(entity) {
            let min = Vec2::new(area.x, area.y);
            piece.0 = Rect::from_corners(min, min + Vec2::new(area.width, area.height));
        }
    }
}

/// Identity for a skin's window as its frame is authored: a saved size holds
/// until the skin gives the window another place, size or kind of frame.
/// Stored only as a number in the user's own settings, never a global size.
/// The layout file keeps it, so its text must not change.
pub(super) fn scope(skin: &str, screen: &eq_client_assets::sidl::Screen) -> u64 {
    use eq_client_assets::{sidl::Sizable, ui::Area};
    let Area {
        x,
        y,
        width,
        height,
    } = screen.area;
    let sizable = match screen.sizable {
        Sizable::Omitted => "omitted",
        Sizable::Invalid => "invalid",
        Sizable::Fixed => "fixed",
        Sizable::Enabled => "enabled",
    };
    let [x, y, width, height] = [x, y, width, height].map(f32::to_bits);
    fnv(&format!(
        "{skin}\n{}\n{x:08x} {y:08x} {width:08x} {height:08x}\n{sizable} {} {}",
        screen.name,
        screen.border,
        screen.title_bar.is_some(),
    ))
}

/// The identity sizes were saved under before [`scope`] named its fields:
/// the whole parsed layout as Rust prints it, which any change to that type
/// changes.
pub(super) fn former_scope(skin: &str, screen: &eq_client_assets::sidl::Screen) -> u64 {
    fnv(&format!("{skin}:{screen:?}"))
}

/// The 64-bit FNV-1a hash.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

pub(super) fn eligible_scope(
    skin: &str,
    owner: super::Owner,
    screen: &eq_client_assets::sidl::Screen,
) -> Option<u64> {
    let resizing = owner.skin.resizing();
    if resizing == Some(super::Resizing::Declared)
        && (!screen.area.width.is_finite()
            || !screen.area.height.is_finite()
            || screen.area.width <= 0.0
            || screen.area.height <= 0.0)
    {
        return None;
    }
    (matches!(resizing, Some(super::Resizing::Free(_)))
        || (retains_geometry(owner) && screen.sizable == eq_client_assets::sidl::Sizable::Enabled))
        .then(|| scope(skin, screen))
}

/// The least size a resize leaves of a window the skin draws. Its controls
/// stay where the skin put them, so a window smaller than the skin made it
/// would cut some off: the skin's size is the least. A window that rearranges
/// what it holds, as the chat wraps its lines and the effects window restacks
/// its buffs, has only the client's own least size.
pub(super) fn floor(owner: super::Owner, authored: Vec2) -> Vec2 {
    let skin = owner.skin;
    match skin.resizing() {
        Some(super::Resizing::Free(least)) => least,
        Some(super::Resizing::Declared) if !skin.holds_stacked() => authored,
        _ => Vec2::ZERO,
    }
}

/// These windows keep child anchors when their outer frame changes size.
/// Retaining geometry alone does not admit a resize or a saved size.
pub(super) fn retains_geometry(owner: super::Owner) -> bool {
    owner.skin.follows_size() || owner.skin.resizing().is_some()
}

/// Whether a window's labels keep their anchors too.
pub(super) fn labels_follow(owner: super::Owner) -> bool {
    owner.skin.follows_size()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_resizes_without_a_declaration_while_chat_and_bazaar_keep_authored_eligibility() {
        use eq_client_assets::sidl::{Library, Sizable};
        let mut screen = Library::parse("<XML/>", "<XML/>").unwrap().screen("<XML><Screen item=\"Example\"><Size><CX>400</CX><CY>250</CY></Size></Screen></XML>", "Example").unwrap();
        for sizable in [
            Sizable::Omitted,
            Sizable::Invalid,
            Sizable::Fixed,
            Sizable::Enabled,
        ] {
            screen.sizable = sizable;
            for id in [
                super::super::WindowId::Chat,
                super::super::WindowId::ChatGroup(1),
                super::super::WindowId::Map,
                super::super::WindowId::BazaarSearch,
                super::super::WindowId::Options,
                super::super::WindowId::Inventory,
                super::super::WindowId::Spellbook,
            ] {
                assert_eq!(
                    eligible_scope("synthetic", crate::window_skins::owner(id), &screen).is_some(),
                    id == super::super::WindowId::Map
                        || ((id.is_chat()
                            || matches!(
                                id,
                                super::super::WindowId::BazaarSearch
                                    | super::super::WindowId::Options
                            ))
                            && sizable == Sizable::Enabled)
                );
            }
        }
        let first = scope("synthetic", &screen);
        assert_ne!(first, scope("other", &screen));
        screen.area.width += 1.0;
        assert_ne!(first, scope("synthetic", &screen));
    }

    #[test]
    fn a_saved_sizes_scope_never_changes_for_the_same_frame() {
        use eq_client_assets::sidl::Library;
        // Players' layout files hold this number.
        const SAVED: u64 = 0x0523_e181_8fbd_30ca;
        let mut screen = Library::parse("<XML/>", "<XML/>")
            .unwrap()
            .screen("<XML><Screen item=\"Example\"><Style_Sizable>true</Style_Sizable><Size><CX>515</CX><CY>400</CY></Size></Screen></XML>", "Example")
            .unwrap();
        assert_eq!(scope("synthetic", &screen), SAVED);
        // What the frame holds is no part of it.
        screen.tooltip = Some("Another".into());
        assert_eq!(scope("synthetic", &screen), SAVED);
        assert_ne!(former_scope("synthetic", &screen), SAVED);
    }

    #[test]
    fn only_a_window_that_rearranges_its_contents_may_be_smaller_than_its_skin_made_it() {
        use super::super::WindowId;
        let authored = Vec2::new(400.0, 452.0);
        for (id, least) in [
            (WindowId::Options, authored),
            (WindowId::BazaarSearch, authored),
            (WindowId::Map, Vec2::new(400.0, 340.0)),
            (WindowId::Effects, Vec2::ZERO),
            (WindowId::Chat, Vec2::ZERO),
            (WindowId::ChatGroup(1), Vec2::ZERO),
        ] {
            assert_eq!(
                floor(crate::window_skins::owner(id), authored),
                least,
                "{id:?}"
            );
        }
    }

    #[test]
    fn a_hidden_or_invalid_bazaar_extent_cannot_admit_a_saved_size() {
        use eq_client_assets::sidl::Library;
        let mut screen = Library::parse("<XML/>", "<XML/>")
            .unwrap()
            .screen("<XML><Screen item=\"Example\"><Style_Sizable>true</Style_Sizable><Size><CX>515</CX><CY>400</CY></Size></Screen></XML>", "Example")
            .unwrap();
        for size in [
            Vec2::new(0.0, 400.0),
            Vec2::new(515.0, 0.0),
            Vec2::new(-1.0, 400.0),
            Vec2::new(f32::INFINITY, 400.0),
            Vec2::new(515.0, f32::NAN),
        ] {
            screen.area.width = size.x;
            screen.area.height = size.y;
            for id in [
                super::super::WindowId::BazaarSearch,
                super::super::WindowId::Options,
            ] {
                assert!(
                    eligible_scope("custom", crate::window_skins::owner(id), &screen).is_none(),
                    "{id:?} {size:?}"
                );
            }
        }
    }
}
