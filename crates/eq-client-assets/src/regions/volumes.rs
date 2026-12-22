//! Explicit region volumes, as an EQG zone lists them, in the shape of a
//! classic zone's tree so that every query reads both alike.
use super::{Liquid, Medium, Node, RegionKind, ZoneLine, ZoneRegions, invalid};
use crate::LoadError;

/// More volumes than this in one zone, or [`CROWD`] with no plane to part
/// them, are refused: a zone of the original's has a hundred or so.
const MOST: usize = 1024;
/// How many volumes one cell of the tree may test in turn.
const CROWD: usize = 128;
/// A cell with no more volumes than this is not parted further.
const FEW: usize = 4;

/// Six inward planes of an explicit volume, tested in descriptor order, and
/// what its tag gives the space inside. A volume whose tag gives neither a
/// liquid nor a route is dry, and still hides the volumes listed after it.
pub(crate) struct BoundaryVolume {
    pub(crate) planes: [[f32; 4]; 6],
    /// The lowest and highest corner of a box around it.
    pub(crate) bounds: [[f32; 3]; 2],
    pub(crate) kind: RegionKind,
    pub(crate) route: Option<ZoneLine>,
}

impl BoundaryVolume {
    /// The box, widened past what rounding can move a face.
    fn reach(&self, axis: usize) -> (f32, f32) {
        let slack = |value: f32| value.abs().mul_add(1e-5, 0.01);
        let [low, high] = self.bounds.map(|corner| corner[axis]);
        (low - slack(low), high + slack(high))
    }
}

const fn leaf(region: usize) -> Node {
    Node {
        normal: [0.; 3],
        distance: 0.,
        region: Some(region),
        front: None,
        back: None,
    }
}

impl ZoneRegions {
    /// The tree over a zone's volumes. A point is in the first listed volume
    /// that holds it. Axis planes between groups of volumes keep a lookup
    /// from testing them all; they part space without changing any answer.
    pub(crate) fn from_boundary_volumes(volumes: &[BoundaryVolume]) -> Result<Self, LoadError> {
        if volumes.is_empty() {
            return Ok(Self::default());
        }
        if volumes.len() > MOST {
            return Err(invalid("too many explicit regions"));
        }
        let mut result = Self {
            boundaries_inclusive: true,
            ..Self::default()
        };
        for (region, volume) in volumes.iter().enumerate() {
            if volume.planes.iter().any(|plane| {
                !plane.iter().all(|value| value.is_finite())
                    || plane[..3].iter().all(|value| *value == 0.0)
            }) || !volume
                .bounds
                .iter()
                .flatten()
                .all(|value| value.is_finite())
            {
                return Err(invalid("unusable explicit region plane"));
            }
            if let Some(route) = volume.route {
                result.routes.insert(region, route);
            }
            if volume.kind != RegionKind::DRY {
                result.kinds.insert(region, volume.kind);
            }
            // The server's own map of these volumes knows water and lava, as
            // `liquid_tag` reads it for a classic zone.
            match volume.kind {
                RegionKind::WATER => result.liquids.insert(region, Liquid::Water),
                RegionKind::LAVA => result.liquids.insert(region, Liquid::Lava),
                _ => None,
            };
            let medium = volume.kind.medium();
            if medium != Medium::Air {
                result.media.insert(region, medium);
            }
        }
        result.cell(volumes, &(0..volumes.len()).collect::<Vec<_>>())?;
        Ok(result)
    }

    /// Adds the tree over the `listed` volumes, in their order, and gives its
    /// first node.
    fn cell(&mut self, volumes: &[BoundaryVolume], listed: &[usize]) -> Result<usize, LoadError> {
        let base = self.nodes.len();
        if let Some((axis, at, [front, back])) = part(volumes, listed) {
            let mut normal = [0.; 3];
            normal[axis] = 1.;
            self.nodes.push(Node {
                normal,
                distance: -at,
                region: None,
                front: None,
                back: None,
            });
            self.nodes[base].front = Some(self.cell(volumes, &front)?);
            self.nodes[base].back = Some(self.cell(volumes, &back)?);
            return Ok(base);
        }
        if listed.len() > CROWD {
            return Err(invalid("too many explicit regions in one place"));
        }
        for &region in listed {
            let base = self.nodes.len();
            for (index, plane) in volumes[region].planes.into_iter().enumerate() {
                self.nodes.push(Node {
                    normal: [plane[0], plane[1], plane[2]],
                    distance: plane[3],
                    region: None,
                    front: Some(base + index + 1),
                    back: Some(base + 7),
                });
            }
            self.nodes.push(leaf(region));
        }
        // An explicit-volume miss is dry; it does not assert a WLD BSP leaf.
        self.nodes.push(leaf(volumes.len()));
        Ok(base)
    }
}

/// The axis plane that best parts the `listed` volumes, and those reaching
/// its front and its back. None where few are left or no plane parts them
/// without counting many twice.
fn part(volumes: &[BoundaryVolume], listed: &[usize]) -> Option<(usize, f32, [Vec<usize>; 2])> {
    if listed.len() <= FEW {
        return None;
    }
    (0..3)
        .filter_map(|axis| {
            let mut middles: Vec<f32> = listed
                .iter()
                .map(|&region| {
                    let (low, high) = volumes[region].reach(axis);
                    f32::midpoint(low, high)
                })
                .collect();
            middles.sort_unstable_by(f32::total_cmp);
            let half = middles.len() / 2;
            let at = f32::midpoint(middles[half - 1], middles[half]);
            // A point on the plane goes to its front.
            let reaching = |side: fn((f32, f32), f32) -> bool| -> Vec<usize> {
                let near = |region: &usize| side(volumes[*region].reach(axis), at);
                listed.iter().copied().filter(near).collect()
            };
            let front = reaching(|(_, high), at| high >= at);
            let back = reaching(|(low, _), at| low <= at);
            let most = front.len().max(back.len());
            let parted = front.len() + back.len() <= listed.len() + listed.len() / 4
                && most <= listed.len() - listed.len() / 4;
            parted.then_some((most, (axis, at, [front, back])))
        })
        .min_by_key(|(most, _)| *most)
        .map(|(_, part)| part)
}
