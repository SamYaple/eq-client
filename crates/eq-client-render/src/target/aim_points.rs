//! Bounded script-only candidates on projected drawn triangles. These are
//! suggestions, never picks: window/UI and ordinary scene checks still apply.
use bevy::prelude::*;

const COLUMNS: u16 = 8;
const ROWS: u16 = 6;
const LIMIT: usize = 48;

/// One actual face-interior point per sampling-domain cell. Clipping before sampling
/// preserves useful points on large faces and partly offscreen meshes without
/// collecting every triangle or casting a scene ray per triangle.
pub(super) struct Faces {
    domain: Rect,
    points: [Option<Vec2>; LIMIT],
}

impl Faces {
    fn new(domain: Rect) -> Option<Self> {
        valid(domain).then_some(Self {
            domain,
            points: [None; LIMIT],
        })
    }

    /// Fit to reliable projected target bounds, clipped to the active view.
    /// Bounds choose only the grid's domain; samples still come from real
    /// triangles and require ordinary scene triangle hits. Unknown/degenerate
    /// bounds use the viewport; reliable fully offscreen bounds give no grid.
    pub(super) fn fitted(viewport: Rect, extent: Option<Rect>) -> Option<Self> {
        let mut faces = Self::new(viewport)?;
        if let Some(extent) = extent.filter(|rect| valid(*rect)) {
            faces.domain = Self::new(Rect {
                min: viewport.min.max(extent.min),
                max: viewport.max.min(extent.max),
            })?
            .domain;
        }
        Some(faces)
    }

    /// A projected triangle whose three vertices are in front of the camera.
    /// The screen-space polygon remains on the face's projection; a later
    /// normal triangle hit, rather than the posed box, must confirm it.
    pub(super) fn visit(&mut self, triangle: [Vec2; 3]) {
        if triangle.iter().any(|point| !point.is_finite()) {
            return;
        }
        let [a, b, c] = triangle;
        if (b - a).perp_dot(c - a).abs() <= 1e-6 {
            return;
        }
        let low = a.min(b).min(c);
        let high = a.max(b).max(c);
        let size = self.domain.size() / Vec2::new(f32::from(COLUMNS), f32::from(ROWS));
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let min = self.domain.min + size * Vec2::new(f32::from(column), f32::from(row));
                let cell = Rect::from_corners(min, min + size);
                if high.cmple(cell.min).any() || low.cmpge(cell.max).any() {
                    continue;
                }
                let Some(point) = clipped_point(triangle, cell) else {
                    continue;
                };
                let entry = &mut self.points[usize::from(row * COLUMNS + column)];
                if entry.is_none_or(|old| {
                    point.distance_squared(cell.center()) < old.distance_squared(cell.center())
                }) {
                    *entry = Some(point);
                }
            }
        }
    }

    pub(super) fn finish(self) -> Vec<Vec2> {
        let mut points: Vec<_> = self.points.into_iter().flatten().collect();
        points.sort_by(|a, b| {
            a.distance_squared(self.domain.center())
                .total_cmp(&b.distance_squared(self.domain.center()))
                .then(a.x.total_cmp(&b.x))
                .then(a.y.total_cmp(&b.y))
        });
        let mut unique: Vec<Vec2> = Vec::with_capacity(points.len());
        for point in points {
            if !unique.iter().any(|old| old.distance_squared(point) <= 0.25) {
                unique.push(point);
            }
        }
        unique
    }
}

fn valid(rect: Rect) -> bool {
    rect.min.is_finite()
        && rect.max.is_finite()
        && rect.size().is_finite()
        && rect.size().cmpgt(Vec2::ZERO).all()
}

/// Clip a convex triangle against four cell edges. A clipped triangle has at
/// most seven vertices; fixed scratch space bounds memory independently of
/// mesh size. The average is interior to a nondegenerate convex polygon.
fn clipped_point(triangle: [Vec2; 3], cell: Rect) -> Option<Vec2> {
    let mut polygon = [Vec2::ZERO; 8];
    polygon[..3].copy_from_slice(&triangle);
    let mut count = 3;
    for (normal, edge) in [
        (Vec2::X, cell.min.x),
        (Vec2::NEG_X, -cell.max.x),
        (Vec2::Y, cell.min.y),
        (Vec2::NEG_Y, -cell.max.y),
    ] {
        if count == 0 {
            return None;
        }
        let old = polygon;
        let mut written = 0;
        let mut from = old[count - 1];
        let mut before = from.dot(normal) - edge;
        for &to in &old[..count] {
            let after = to.dot(normal) - edge;
            if (before >= 0.0) != (after >= 0.0) {
                *polygon.get_mut(written)? = from.lerp(to, before / (before - after));
                written += 1;
            }
            if after >= 0.0 {
                *polygon.get_mut(written)? = to;
                written += 1;
            }
            from = to;
            before = after;
        }
        count = written;
    }
    if count < 3 {
        return None;
    }
    let area: f32 = (1..count - 1)
        .map(|i| (polygon[i] - polygon[0]).perp_dot(polygon[i + 1] - polygon[0]))
        .sum();
    let point =
        polygon[..count].iter().copied().sum::<Vec2>() / f32::from(u16::try_from(count).ok()?);
    (area.is_finite() && area.abs() > 1e-6 && point.is_finite()).then_some(point)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(point: Vec2, [a, b, c]: [Vec2; 3]) -> bool {
        let signs = [
            (b - a).perp_dot(point - a),
            (c - b).perp_dot(point - b),
            (a - c).perp_dot(point - c),
        ];
        signs.iter().all(|n| *n >= -0.01) || signs.iter().all(|n| *n <= 0.01)
    }

    #[test]
    fn face_samples_are_bounded_distributed_and_inside_real_faces() {
        let view = Rect::new(100.0, 50.0, 900.0, 650.0);
        let triangle = [
            Vec2::new(-2000.0, -1000.0),
            Vec2::new(3000.0, -1000.0),
            Vec2::new(500.0, 4000.0),
        ];
        let mut faces = Faces::new(view).unwrap();
        for _ in 0..100 {
            faces.visit(triangle);
        }
        let points = faces.finish();
        assert_eq!(points.len(), LIMIT);
        assert!(
            points
                .iter()
                .all(|p| view.contains(*p) && inside(*p, triangle))
        );
        assert!(points.iter().any(|p| p.x < 200.0));
        assert!(points.iter().any(|p| p.x > 800.0));
        assert!(points.iter().any(|p| p.y < 150.0));
        assert!(points.iter().any(|p| p.y > 550.0));
    }

    #[test]
    fn face_samples_keep_thin_edges_and_partly_offscreen_faces() {
        let view = Rect::new(0.0, 0.0, 800.0, 600.0);
        let triangle = [
            Vec2::new(-1000.0, 294.0),
            Vec2::new(1000.0, 294.0),
            Vec2::new(0.0, 306.0),
        ];
        let mut faces = Faces::new(view).unwrap();
        faces.visit(triangle);
        let points = faces.finish();
        assert_ne!(points, Vec::<Vec2>::new());
        assert!(
            points
                .iter()
                .all(|p| view.contains(*p) && inside(*p, triangle))
        );
        assert!(points.iter().any(|p| p.x < 100.0));
        assert!(points.iter().any(|p| p.x > 700.0));
    }

    #[test]
    fn face_samples_skip_invalid_degenerate_and_offscreen_data() {
        let view = Rect::new(0.0, 0.0, 800.0, 600.0);
        assert!(Faces::new(Rect::from_corners(Vec2::ZERO, Vec2::ZERO)).is_none());
        let mut faces = Faces::new(view).unwrap();
        faces.visit([Vec2::ZERO; 3]);
        faces.visit([Vec2::splat(f32::NAN), Vec2::ZERO, Vec2::ONE]);
        faces.visit([
            Vec2::new(900.0, 0.0),
            Vec2::new(1000.0, 0.0),
            Vec2::new(900.0, 100.0),
        ]);
        assert_eq!(faces.finish(), Vec::<Vec2>::new());
    }

    #[test]
    fn face_samples_deduplicate_shared_edges_without_inventing_gap_points() {
        let view = Rect::new(0.0, 0.0, 800.0, 600.0);
        let left = [
            Vec2::new(10.0, 200.0),
            Vec2::new(30.0, 200.0),
            Vec2::new(20.0, 400.0),
        ];
        let right = left.map(|p| p + Vec2::new(700.0, 0.0));
        let mut faces = Faces::new(view).unwrap();
        faces.visit(left);
        faces.visit(right);
        let points = faces.finish();
        assert!(points.iter().any(|p| p.x < 30.0));
        assert!(points.iter().any(|p| p.x > 710.0));
        assert!(points.iter().all(|p| inside(*p, left) || inside(*p, right)));
        for (i, p) in points.iter().enumerate() {
            assert!(
                points[i + 1..]
                    .iter()
                    .all(|q| p.distance_squared(*q) > 0.25)
            );
        }
    }

    #[test]
    fn fitted_face_samples_find_free_triangle_parts_inside_one_old_viewport_cell() {
        let view = Rect::new(0.0, 0.0, 800.0, 600.0);
        let extent = Rect::new(320.0, 220.0, 380.0, 280.0);
        let triangle = [extent.min, Vec2::new(380.0, 220.0), Vec2::new(350.0, 280.0)];
        let cover = Rect::new(342.0, 230.0, 358.0, 258.0);
        // Entire target fits the old [300,400] by [200,300] cell; the
        // midpoint and its single face sample are both covered.
        let old_cell = Rect::new(300.0, 200.0, 400.0, 300.0);
        assert!(triangle.iter().all(|p| old_cell.contains(*p)));
        assert!(cover.contains(extent.center()));
        let mut old = Faces::new(view).unwrap();
        old.visit(triangle);
        let old_points = old.finish();
        assert_eq!(old_points.len(), 1);
        assert!(old_points.iter().all(|p| cover.contains(*p)));
        let mut fitted = Faces::fitted(view, Some(extent)).unwrap();
        fitted.visit(triangle);
        let points = fitted.finish();
        assert!(points.len() > old_points.len() && points.len() <= LIMIT);
        assert!(
            points
                .iter()
                .all(|p| extent.contains(*p) && inside(*p, triangle))
        );
        assert!(
            points
                .iter()
                .any(|p| !cover.contains(*p) && p.x < cover.min.x)
        );
        assert!(
            points
                .iter()
                .any(|p| !cover.contains(*p) && p.x > cover.max.x)
        );
    }

    #[test]
    fn fitted_face_domain_clips_reliable_bounds_and_falls_back_only_if_unknown() {
        let view = Rect::new(100.0, 50.0, 900.0, 650.0);
        let clipped = Faces::fitted(view, Some(Rect::new(-100.0, 70.0, 200.0, 200.0))).unwrap();
        assert_eq!(clipped.domain, Rect::new(100.0, 70.0, 200.0, 200.0));
        for extent in [
            None,
            Some(Rect::new(f32::NAN, 0.0, 10.0, 10.0)),
            Some(Rect::from_corners(Vec2::ZERO, Vec2::ZERO)),
        ] {
            assert_eq!(Faces::fitted(view, extent).unwrap().domain, view);
        }
        assert!(Faces::fitted(view, Some(Rect::new(901.0, 50.0, 1000.0, 100.0))).is_none());
        assert!(
            Faces::fitted(
                Rect {
                    min: Vec2::ONE,
                    max: Vec2::ZERO
                },
                None
            )
            .is_none()
        );
    }
}
