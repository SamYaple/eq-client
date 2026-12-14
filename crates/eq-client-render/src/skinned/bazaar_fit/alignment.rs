//! Keep a tight authored Bazaar Query on its perimeter's physical grid.
//! This moves complete computed subtrees before clipping, never logical layout.
use super::super::{SkinId, pixel_edges};
use crate::windows::WindowId;
use bevy::{ecs::system::SystemParam, prelude::*, ui::ui_surface::UiSurface};
use std::collections::BTreeMap;

#[derive(Component)]
pub(crate) struct Client;

pub(crate) fn register(app: &mut App) {
    app.add_systems(
        PostUpdate,
        align
            .after(pixel_edges::snap)
            .after(bevy::ui::UiSystems::Layout)
            .before(bevy::ui::UiSystems::PostLayout),
    );
}

type Boxes<'w, 's> = Query<
    'w,
    's,
    (
        &'static Node,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        Option<&'static InheritedVisibility>,
        Option<&'static ComputedUiRenderTargetInfo>,
    ),
>;

fn pixels(node: &Node) -> Option<Rect> {
    let (Val::Px(x), Val::Px(y), Val::Px(width), Val::Px(height)) =
        (node.left, node.top, node.width, node.height)
    else {
        return None;
    };
    (width > 0.0
        && height > 0.0
        && [x, y, width, height, x + width, y + height]
            .into_iter()
            .all(f32::is_finite))
    .then_some(Rect::from_corners(
        Vec2::new(x, y),
        Vec2::new(x + width, y + height),
    ))
    .filter(|rect| rect.size().cmpgt(Vec2::ZERO).all())
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner.min.cmpge(outer.min).all() && inner.max.cmple(outer.max).all()
}

fn plain(entity: Entity, relations: &pixel_edges::Relations) -> bool {
    relations.get(entity).is_ok_and(|(_, config, transform)| {
        config.is_none_or(|config| config.use_rounding)
            && transform.is_none_or(|transform| *transform == UiTransform::IDENTITY)
    })
}

fn rendered(boxes: &Boxes, entity: Entity) -> Option<Rect> {
    let (style, node, transform, visible, _) = boxes.get(entity).ok()?;
    (style.display != Display::None
        && visible.is_none_or(|visible| visible.get())
        && node.size().is_finite()
        && node.size().cmpgt(Vec2::ZERO).all()
        && node.scroll_position == Vec2::ZERO
        && transform.translation.is_finite())
    .then(|| Rect::from_center_size(transform.translation, node.size()))
}

/// Already-clear or unsupported geometry retains Bevy's existing placement.
fn offsets(
    client: Rect,
    query: Rect,
    desired_client: Rect,
    desired_query: Rect,
) -> Option<(f32, f32)> {
    if !contains(desired_client, desired_query)
        || (client.size() - desired_client.size()).abs().max_element() > 0.05
        || (query.size() - desired_query.size()).abs().max_element() > 0.05
        || (contains(client, query) && query.max.y <= desired_client.max.y)
    {
        return None;
    }
    let client_y = desired_client.min.y - client.min.y;
    let query_y = desired_query.min.y - query.min.y - client_y;
    // Never rescue a horizontal overflow or change an authored size.
    let moved_client = Rect::from_corners(
        client.min + Vec2::Y * client_y,
        client.max + Vec2::Y * client_y,
    );
    let moved_query = Rect::from_corners(
        query.min + Vec2::Y * (client_y + query_y),
        query.max + Vec2::Y * (client_y + query_y),
    );
    (contains(moved_client, moved_query) && moved_query.max.y <= desired_client.max.y)
        .then_some((client_y, query_y))
}

fn shift_tree(
    entity: Entity,
    delta: f32,
    children: &Query<&Children>,
    shifts: &mut BTreeMap<Entity, f32>,
) {
    if delta == 0.0 {
        return;
    }
    *shifts.entry(entity).or_default() += delta;
    if let Ok(children_of) = children.get(entity) {
        for child in children_of.iter().copied() {
            shift_tree(child, delta, children, shifts);
        }
    }
}

#[derive(SystemParam)]
struct Layout<'w, 's> {
    owners: Query<'w, 's, &'static WindowId>,
    ids: Query<'w, 's, &'static SkinId>,
    children: Query<'w, 's, &'static Children>,
    relations: pixel_edges::Relations<'w, 's>,
    surface: ResMut<'w, UiSurface>,
}

impl Layout<'_, '_> {
    fn plan(&mut self, boxes: &Boxes, client: Entity, root: Entity) -> Option<(Entity, f32, f32)> {
        if self.owners.get(root) != Ok(&WindowId::BazaarSearch)
            || !plain(client, &self.relations)
            || rendered(boxes, root).is_none()
        {
            return None;
        }
        let mut queries = self
            .children
            .get(client)
            .ok()?
            .iter()
            .copied()
            .filter(|child| {
                self.ids.get(*child).is_ok_and(|id| {
                    id.window == WindowId::BazaarSearch && id.id == "BZR_QueryButton"
                })
            });
        let query = queries.next()?;
        if queries.next().is_some() || !plain(query, &self.relations) {
            return None;
        }
        let client_rect = rendered(boxes, client)?;
        let query_rect = rendered(boxes, query)?;
        let (client_style, _, _, _, _) = boxes.get(client).ok()?;
        let (query_style, _, _, _, target) = boxes.get(query).ok()?;
        let client_px = pixels(client_style)?;
        let query_px = pixels(query_style)?;
        if client_style.border != UiRect::ZERO
            || client_style.padding != UiRect::ZERO
            || client_style.overflow != Overflow::clip()
            || !contains(Rect::from_corners(Vec2::ZERO, client_px.size()), query_px)
            || target.is_some_and(|target| {
                !contains(
                    Rect::from_corners(Vec2::ZERO, target.physical_size().as_vec2()),
                    query_rect,
                )
            })
        {
            return None;
        }
        let (_, root_node, root_transform, _, _) = boxes.get(root).ok()?;
        let grid = pixel_edges::grid(
            root,
            root_node,
            root_transform,
            &self.relations,
            &mut self.surface,
        )?;
        let (client_layout, _) = self.surface.get_layout(client, false).ok()?;
        let (query_layout, _) = self.surface.get_layout(query, false).ok()?;
        let client_at = Vec2::new(client_layout.location.x, client_layout.location.y);
        let query_at = client_at + Vec2::new(query_layout.location.x, query_layout.location.y);
        let desired_client = Rect::from_corners(
            grid.physical_point(client_at),
            grid.physical_point(
                client_at + Vec2::new(client_layout.size.width, client_layout.size.height),
            ),
        );
        let desired_query = Rect::from_corners(
            grid.physical_point(query_at),
            grid.physical_point(
                query_at + Vec2::new(query_layout.size.width, query_layout.size.height),
            ),
        );
        offsets(client_rect, query_rect, desired_client, desired_query)
            .map(|(client_y, query_y)| (query, client_y, query_y))
    }
}

#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
fn align(
    clients: Query<(Entity, &ChildOf), With<Client>>,
    mut layout: Layout,
    mut geometry: ParamSet<(Boxes, Query<&mut UiGlobalTransform>)>,
) {
    let mut shifts = BTreeMap::new();
    {
        let boxes = geometry.p0();
        for (client, parent) in &clients {
            if let Some((query, client_y, query_y)) = layout.plan(&boxes, client, parent.parent()) {
                shift_tree(client, client_y, &layout.children, &mut shifts);
                shift_tree(query, query_y, &layout.children, &mut shifts);
            }
        }
    }
    let mut transforms = geometry.p1();
    for (entity, delta) in shifts {
        if let Ok(mut transform) = transforms.get_mut(entity) {
            let mut affine = transform.affine();
            affine.translation.y += delta;
            *transform = UiGlobalTransform::from(affine);
        }
    }
}
