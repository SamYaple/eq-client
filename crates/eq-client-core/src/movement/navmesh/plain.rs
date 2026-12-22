//! Open ground told from its triangles alone: one unbroken walkable sheet over
//! a square needs no measuring, which costs as much for a bare field as for a
//! town. What lies over a square is first told apart into layers, so that a
//! field over a cave, or over the floor a zone often has far below all of its
//! ground, is still a bare field.

use super::height_in;
use glam::{Vec2, Vec3};

/// The area by which the triangles over a square may miss or overlap it. The
/// walker stands over a hole this small, and corners that should meet lie this
/// much apart at worst.
const LOOSE: f64 = 0.25;
/// The widest gap in height between triangles that meet, for one sheet.
const SEAM: f32 = 0.2;
/// The most the ground may lie off a square's one polygon.
const OFF: f32 = 0.5;
/// More triangles than this in a square are no open ground.
const MANY: usize = 256;
/// Points to a side where a square is looked at for holes.
const LOOKS: u8 = 8;

/// A square of ground, from its low corner to its high one, seen from above.
#[derive(Clone, Copy, Debug)]
pub(super) struct Square {
    pub(super) low: Vec2,
    pub(super) high: Vec2,
}

impl Square {
    pub(super) fn widened(self, by: f32) -> Self {
        Self {
            low: self.low - Vec2::splat(by),
            high: self.high + Vec2::splat(by),
        }
    }

    fn holds(self, at: Vec3) -> bool {
        let at = Vec2::new(at.x, at.z);
        at.cmpge(self.low).all() && at.cmple(self.high).all()
    }

    /// Whether the triangle's bounds reach into the square.
    pub(super) fn meets(self, triangle: &[[f32; 3]; 3]) -> bool {
        let points = triangle.map(|p| Vec2::new(p[0], p[2]));
        let low = points[0].min(points[1]).min(points[2]);
        let high = points[0].max(points[1]).max(points[2]);
        low.cmple(self.high).all() && high.cmpge(self.low).all()
    }

    fn corners(self) -> [Vec2; 4] {
        [
            self.low,
            Vec2::new(self.low.x, self.high.y),
            self.high,
            Vec2::new(self.high.x, self.low.y),
        ]
    }
}

/// Some of what lies over a square and its border, with room for anyone to
/// stand between it and whatever lies over or under it there.
pub(super) struct Layer {
    /// Its triangles.
    pub(super) own: Vec<u32>,
    /// Each one's part within the border, seen as it lies.
    parts: Vec<Vec<Vec3>>,
    top: f32,
}

/// What the triangles at `indices` make over `square`, in layers with more
/// than `room` between one's highest place and the next one's lowest.
pub(super) fn layers(
    triangles: &[[[f32; 3]; 3]],
    indices: &[u32],
    square: Square,
    room: f32,
) -> Vec<Layer> {
    let mut parts: Vec<_> = indices
        .iter()
        .filter_map(|&i| {
            let part = within(&triangles[i as usize].map(Vec3::from_array), square);
            let (low, high) = span(part.iter())?;
            Some((low, high, i, part))
        })
        .collect();
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut layers: Vec<Layer> = Vec::new();
    for (low, high, i, part) in parts {
        match layers.last_mut().filter(|layer| low - layer.top <= room) {
            Some(layer) => {
                layer.own.push(i);
                layer.parts.push(part);
                layer.top = layer.top.max(high);
            }
            None => layers.push(Layer {
                own: vec![i],
                parts: vec![part],
                top: high,
            }),
        }
    }
    layers
}

/// The lowest and the highest of some points, if there are any.
fn span<'a>(points: impl Iterator<Item = &'a Vec3>) -> Option<(f32, f32)> {
    points
        .map(|at| (at.y, at.y))
        .reduce(|(low, high), at| (low.min(at.0), high.max(at.1)))
}

/// The open ground over a square and its border.
pub(super) struct Sheet<'a>(&'a [Vec<Vec3>]);

/// Whether a triangle is flat enough to stand on, whichever way it faces.
fn is_floor(triangle: &[[f32; 3]; 3], floor_normal_y: f32) -> bool {
    let [a, b, c] = triangle.map(Vec3::from_array);
    let normal = (b - a).cross(c - a).normalize_or_zero();
    normal.y.abs() >= floor_normal_y
}

impl Layer {
    /// Whether there is anything to stand on in it.
    pub(super) fn has_floor(&self, triangles: &[[[f32; 3]; 3]], floor_normal_y: f32) -> bool {
        self.own
            .iter()
            .any(|&i| is_floor(&triangles[i as usize], floor_normal_y))
    }

    /// This layer, if it is one unbroken sheet a walker stands on anywhere:
    /// none of it steeper than `floor_normal_y` allows or over another part,
    /// and no hole or step in it.
    pub(super) fn sheet(
        &self,
        triangles: &[[[f32; 3]; 3]],
        square: Square,
        floor_normal_y: f32,
    ) -> Option<Sheet<'_>> {
        let steep = |&i: &u32| !is_floor(&triangles[i as usize], floor_normal_y);
        if self.parts.len() > MANY || self.own.iter().any(steep) {
            return None;
        }
        let covered: f64 = self.parts.iter().map(|part| area(part, square.low)).sum();
        let side = (square.high - square.low).as_dvec2();
        let sheet = Sheet(&self.parts);
        ((covered - side.x * side.y).abs() <= LOOSE && sheet.unbroken(square)).then_some(sheet)
    }
}

impl Sheet<'_> {
    /// The lowest and the highest of the ground.
    pub(super) fn span(&self) -> (f32, f32) {
        span(self.0.iter().flatten()).unwrap_or_default()
    }

    /// The heights of the sheet at `at`, seen from above.
    fn heights(&self, at: Vec3) -> impl Iterator<Item = f32> {
        self.0.iter().filter_map(move |part| height_in(part, at))
    }

    fn unbroken(&self, square: Square) -> bool {
        let level = |at: Vec3| {
            let (mut low, mut high) = (f32::MAX, f32::MIN);
            for height in self.heights(at) {
                (low, high) = (low.min(height), high.max(height));
            }
            low <= high && high - low <= SEAM
        };
        let side = square.high - square.low;
        let looks = (0..LOOKS).flat_map(|x| (0..LOOKS).map(move |z| (x, z)));
        let met = self.0.iter().flat_map(|part| {
            let next = part.iter().cycle().skip(1);
            part.iter()
                .zip(next)
                .flat_map(|(a, b)| [*a, a.midpoint(*b)])
        });
        looks
            .map(|(x, z)| {
                let at = Vec2::new(f32::from(x) + 0.5, f32::from(z) + 0.5) / f32::from(LOOKS);
                let at = square.low + side * at;
                Vec3::new(at.x, 0.0, at.y)
            })
            .chain(met)
            .all(level)
    }

    /// `square`'s corners on the sheet, counter-clockwise from above, if the
    /// ground between them lies near enough to the one polygon they make.
    /// `rough` takes it however it lies.
    pub(super) fn polygon(&self, square: Square, rough: bool) -> Option<[Vec3; 4]> {
        let mut corners = square.corners().map(|at| Vec3::new(at.x, 0.0, at.y));
        for corner in &mut corners {
            corner.y = self.heights(*corner).next()?;
        }
        let near =
            |at: &Vec3| height_in(&corners, *at).is_none_or(|height| (height - at.y).abs() <= OFF);
        let flat = rough
            || self
                .0
                .iter()
                .flatten()
                .filter(|at| square.holds(**at))
                .all(near)
                && square.crossed(self).all(|at| near(&at));
        flat.then_some(corners)
    }
}

impl Square {
    /// Points of the sheet along the square's sides and its diagonal, where
    /// its polygon bends or ends between the ground's own corners.
    fn crossed(self, sheet: &Sheet<'_>) -> impl Iterator<Item = Vec3> {
        let [a, b, c, d] = self.corners();
        [(a, b), (b, c), (c, d), (d, a), (a, c)]
            .into_iter()
            .flat_map(|(from, to)| (1..LOOKS).map(move |i| (from, to, i)))
            .filter_map(move |(from, to, i)| {
                let at = from.lerp(to, f32::from(i) / f32::from(LOOKS));
                let at = Vec3::new(at.x, 0.0, at.y);
                Some(at.with_y(sheet.heights(at).next()?))
            })
    }
}

/// The part of a triangle within a square, seen from above.
fn within(triangle: &[Vec3; 3], square: Square) -> Vec<Vec3> {
    let mut part = triangle.to_vec();
    // How far a point lies inside each side.
    let sides = [
        (Vec3::X, -square.low.x),
        (Vec3::NEG_X, square.high.x),
        (Vec3::Z, -square.low.y),
        (Vec3::NEG_Z, square.high.y),
    ];
    for (inward, limit) in sides {
        let inside = |p: Vec3| inward.dot(p) + limit;
        let mut kept = Vec::with_capacity(part.len() + 1);
        for (i, &a) in part.iter().enumerate() {
            let b = part[(i + 1) % part.len()];
            let (from, to) = (inside(a), inside(b));
            if from >= 0.0 {
                kept.push(a);
            }
            if (from > 0.0 && to < 0.0) || (from < 0.0 && to > 0.0) {
                kept.push(a.lerp(b, from / (from - to)));
            }
        }
        part = kept;
        if part.is_empty() {
            break;
        }
    }
    part
}

/// A part's area seen from above, measured from near it to keep its digits.
fn area(part: &[Vec3], from: Vec2) -> f64 {
    let flat = |p: Vec3| Vec2::new(p.x, p.z).as_dvec2() - from.as_dvec2();
    let twice: f64 = part
        .iter()
        .zip(part.iter().cycle().skip(1))
        .map(|(a, b)| flat(*a).perp_dot(flat(*b)))
        .sum();
    twice.abs() / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: Square = Square {
        low: Vec2::new(-8.0, -8.0),
        high: Vec2::new(8.0, 8.0),
    };

    /// Ground in squares of 4 from -20 to 20, at the height `y` gives.
    fn ground(y: impl Fn(f32, f32) -> f32) -> Vec<[[f32; 3]; 3]> {
        let mut triangles = Vec::new();
        for x in -5_i8..5 {
            for z in -5_i8..5 {
                let at = |dx: i8, dz: i8| {
                    let (x, z) = (f32::from(x + dx) * 4.0, f32::from(z + dz) * 4.0);
                    [x, y(x, z), z]
                };
                triangles.push([at(0, 0), at(0, 1), at(1, 1)]);
                triangles.push([at(0, 0), at(1, 1), at(1, 0)]);
            }
        }
        triangles
    }

    /// Each layer's polygon over the square, from the lowest.
    fn polygons(triangles: &[[[f32; 3]; 3]], rough: bool) -> Vec<Option<[Vec3; 4]>> {
        let all: Vec<u32> = (0..u32::try_from(triangles.len()).unwrap()).collect();
        let wide = SQUARE.widened(2.0);
        layers(triangles, &all, wide, 12.0)
            .iter()
            .map(|layer| layer.sheet(triangles, wide, 0.7)?.polygon(SQUARE, rough))
            .collect()
    }

    #[test]
    fn a_slope_is_one_sheet_and_one_polygon_with_its_corners_on_it() {
        let slope = ground(|x, z| x * 0.3 - z * 0.2);
        let polygons = polygons(&slope, false);
        let [Some(polygon)] = polygons[..] else {
            panic!("{polygons:?}");
        };
        let normal = (polygon[1] - polygon[0]).cross(polygon[2] - polygon[0]);
        assert!(normal.y > 0.0, "it faces up");
        for corner in polygon {
            assert_eq!((corner.x.abs(), corner.z.abs()), (8.0, 8.0));
            let height = corner.x * 0.3 - corner.z * 0.2;
            assert!((corner.y - height).abs() < 1e-3, "{corner}");
        }
    }

    #[test]
    fn a_hill_is_a_sheet_but_no_one_polygon() {
        let hill = ground(|x, z| {
            if x.abs() < 1.0 && (z - 4.0).abs() < 1.0 {
                2.0
            } else {
                0.0
            }
        });
        assert!(matches!(polygons(&hill, false)[..], [None]));
        assert!(matches!(polygons(&hill, true)[..], [Some(_)]));
    }

    #[test]
    fn ground_over_a_floor_far_below_is_two_sheets_and_under_a_low_roof_none() {
        let over = |y: f32| {
            let mut both = ground(|_, _| 0.0);
            both.extend(ground(|x, _| y + x * 0.1));
            polygons(&both, false)
        };
        let far = over(20.0);
        let [Some(low), Some(high)] = far[..] else {
            panic!("{far:?}");
        };
        assert!(low.iter().all(|at| at.y == 0.0) && high.iter().all(|at| at.y > 18.0));
        assert!(matches!(over(9.0)[..], [None]));
    }

    #[test]
    fn what_a_walker_meets_there_makes_it_no_sheet() {
        let flat = || ground(|_, _| 0.0);
        // Another floor over it, a hole, a wall, a step, a cliff, an edge.
        let mut under = flat();
        under.extend(flat().into_iter().map(|t| t.map(|[x, _, z]| [x, 9.0, z])));
        let mut hole = flat();
        hole.remove(110);
        let mut wall = flat();
        wall.push([[1.0, 0.0, 1.0], [1.0, 9.0, 1.0], [2.0, 0.0, 1.0]]);
        let step = flat().into_iter().map(|t| {
            let up = if t.iter().all(|p| p[0] >= 0.0) {
                1.0
            } else {
                0.0
            };
            t.map(|[x, _, z]| [x, up, z])
        });
        let cliff = ground(|x, _| x.max(0.0) * 1.5);
        let mut edge = flat();
        edge.retain(|t| t.iter().all(|p| p[0] <= 8.0));
        assert!(matches!(polygons(&flat(), true)[..], [Some(_)]));
        for (what, triangles) in [
            ("floor over it", under),
            ("hole", hole),
            ("wall", wall),
            ("step", step.collect()),
            ("cliff", cliff),
            ("edge", edge),
        ] {
            assert!(matches!(polygons(&triangles, true)[..], [None]), "{what}");
        }
    }
}
