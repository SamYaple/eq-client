//! Classic WLD boundary regions, independent of server destinations, and
//! the regions the zone fills with water or lava.
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

use glam::Vec3;
use libeq::wld::parser::{FragmentRef, Region, WldDoc, WorldTree, Zone};

use crate::LoadError;

mod volumes;
pub(crate) use volumes::BoundaryVolume;

#[derive(Clone, Debug)]
struct Node {
    normal: [f32; 3],
    distance: f32,
    region: Option<usize>,
    front: Option<usize>,
    back: Option<usize>,
}

/// Where the tree ends for a position.
enum Leaf {
    Region(usize),
    /// A side the file gives no region: the space inside a solid, or outside
    /// the zone.
    Nothing,
}

/// Clips a floor polygon at actor-origin height to one side of a BSP plane.
fn clip_boundary(polygon: &[Vec3], node: &Node, front: bool, inclusive: bool) -> Vec<Vec3> {
    let normal = Vec3::from_array(node.normal);
    let distance = |point: Vec3| normal.dot(point) + node.distance;
    let inside = |distance: f32| {
        if front {
            distance > 0.0 || (inclusive && distance == 0.0)
        } else {
            distance < 0.0
        }
    };
    let mut clipped = Vec::new();
    let Some(&last) = polygon.last() else {
        return clipped;
    };
    let mut previous = last;
    let mut before = distance(previous);
    for &point in polygon {
        let after = distance(point);
        if inside(before) != inside(after) {
            let fraction = before / (before - after);
            if fraction.is_finite() {
                clipped.push(previous.lerp(point, fraction));
            }
        }
        if inside(after) {
            clipped.push(point);
        }
        previous = point;
        before = after;
    }
    clipped
}

/// Whether a clipped piece kept no area: an edge shared with an inclusive
/// face, which the space on the other side of that face already has.
fn flat(polygon: &[Vec3]) -> bool {
    let Some((&first, rest)) = polygon.split_first() else {
        return true;
    };
    rest.windows(2)
        .map(|edge| (edge[0] - first).cross(edge[1] - first))
        .sum::<Vec3>()
        == Vec3::ZERO
}

/// The side a polygon lies on without touching the plane: true in front.
/// None when it touches or crosses, or a distance is not a number.
fn whole_side(polygon: &[Vec3], node: &Node) -> Option<bool> {
    let normal = Vec3::from_array(node.normal);
    let side = |point: &Vec3| (normal.dot(*point) + node.distance).partial_cmp(&0.0);
    let first = side(polygon.first()?)?;
    (first.is_ne() && polygon.iter().all(|point| side(point) == Some(first)))
        .then_some(first.is_gt())
}

/// Destination metadata encoded by a local WLD boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZoneLine {
    /// Lookup number in the current server-provided zone-point table.
    Reference(u32),
    /// Older assets embed a destination directly.
    Absolute {
        /// Destination zone ID.
        zone_id: u16,
        /// Destination in world coordinates, as servers place spawns.
        position: [f32; 3],
        /// Facing, including the protocol's preserve-facing sentinel.
        heading: f32,
    },
}

/// What fills a region of the zone, read as `EQEmu` reads it for its water
/// maps (zone-utilities' `awater`, `water_map.cpp`): a region named `WT...`
/// is water and `LA...` lava, and one named for none of the kinds there is
/// read the same way by its user data. The server's own test for liquid is
/// water or lava (`WaterMap::InLiquid`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Liquid {
    /// Water.
    Water,
    /// Lava.
    Lava,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpanKind {
    Dry,
    Wet(Liquid),
    Unresolved,
}

/// The medium classified from a classic WLD region tag for Titanium hazards.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Medium {
    /// No tag that restricts breathing.
    Air,
    /// Water that restricts breathing.
    Water,
    /// WLD lava that restricts breathing and causes heat on body contact.
    Lava,
    /// Another classified medium that restricts breathing.
    OtherSubmerging,
}

/// The kind the Titanium program gives a region from its tag, the low byte
/// its classifier (0x435ec9) sets and the origin and head probes keep (read
/// R49-26): 5 `WT`, 6 `SL`, 7 `LA`, 8 `VW`, 9 `W2`, 10 `W3`; 0 is dry. Its
/// motion step, swim choice and breath take 5 or more as in liquid; its
/// liquid routine (0x41d4ba) takes 7 as lava and 8 as cold (R49-3 b).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct RegionKind(pub u8);

impl RegionKind {
    /// No liquid.
    pub const DRY: Self = Self(0);
    /// `WT`: water.
    pub const WATER: Self = Self(5);
    /// `SL`: slime.
    pub const SLIME: Self = Self(6);
    /// `LA`: lava.
    pub const LAVA: Self = Self(7);
    /// `VW`: Velious water, which is cold.
    pub const VELIOUS_WATER: Self = Self(8);
    /// `W2`: the second water.
    pub const WATER_2: Self = Self(9);
    /// `W3`: the third water.
    pub const WATER_3: Self = Self(10);

    /// Whether the program counts the region as liquid: 5 or more.
    #[must_use]
    pub const fn is_liquid(self) -> bool {
        self.0 >= 5
    }

    /// Whether the program's motion step damps it with its slower set: 6
    /// to 8, slime, lava and Velious water (R49-26 a, R7).
    #[must_use]
    pub const fn is_slower(self) -> bool {
        matches!(self.0, 6..=8)
    }

    /// Whether the program's liquid routine hurts with cold there: 4 or 8
    /// (R49-3 b). No tag gives 4 (R49-26 c).
    #[must_use]
    pub const fn is_cold(self) -> bool {
        matches!(self.0, 4 | 8)
    }

    /// The breathing medium this kind gives the Titanium hazards.
    #[must_use]
    pub const fn medium(self) -> Medium {
        match self.0 {
            5 => Medium::Water,
            3 | 7 => Medium::Lava,
            6 | 8..=10 => Medium::OtherSubmerging,
            _ => Medium::Air,
        }
    }
}

/// Region prefixes checked by Awater's S3D converter.
const REGION_KINDS: [&str; 7] = ["WT", "LA", "DRNTP", "DRP_", "SL", "DRN", "VWA"];

/// Spatial lookup for zone-line references in classic WLD assets, and for
/// the regions filled with water or lava, in the renderer's frame like the
/// rest of a zone's geometry.
///
/// Numbers refer to the server's zone-point table, not destination zone IDs.
/// Unrecognized or malformed tags intentionally produce no route.
#[derive(Clone, Debug, Default)]
pub struct ZoneRegions {
    nodes: Vec<Node>,
    boundaries_inclusive: bool,
    routes: BTreeMap<usize, ZoneLine>,
    liquids: BTreeMap<usize, Liquid>,
    media: BTreeMap<usize, Medium>,
    kinds: BTreeMap<usize, RegionKind>,
    dead_lines: Vec<String>,
}

impl ZoneRegions {
    /// Reuses the spatial tree with the Titanium program's liquids: every
    /// kind of 5 or more is liquid its motion step swims (R33, R49-26), so
    /// slime, Velious water and the second and third waters move as water,
    /// and lava (7) stays lava. The server water map uses a different tag
    /// precedence.
    #[must_use]
    pub fn with_titanium_liquids(mut self) -> Self {
        self.liquids = self
            .kinds
            .iter()
            .filter_map(|(&region, &kind)| match kind {
                RegionKind::LAVA => Some((region, Liquid::Lava)),
                kind if kind.is_liquid() => Some((region, Liquid::Water)),
                _ => None,
            })
            .collect();
        self
    }

    /// Reuses the spatial tree with the liquids the Titanium program's own
    /// moves meet: every kind of 5 or more swims (R33, R49-26), lava (7)
    /// included, so lava moves as water here. The player's walks, falls
    /// and strokes take these; routes this client chooses keep
    /// [`Self::with_titanium_liquids`], which keeps lava apart.
    #[must_use]
    pub fn with_titanium_own_liquids(mut self) -> Self {
        self.liquids = self
            .kinds
            .iter()
            .filter(|(_, kind)| kind.is_liquid())
            .map(|(&region, _)| (region, Liquid::Water))
            .collect();
        self
    }

    /// Constructs a finite slab containing a zone trigger for synthetic tests.
    ///
    /// # Panics
    /// Panics unless both bounds are finite and `low < high`.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn test_zone_line_slab(low: f32, high: f32, route: ZoneLine) -> Self {
        assert!(low.is_finite() && high.is_finite() && low < high);
        let leaf = |region| Node {
            normal: [0.; 3],
            distance: 0.,
            region: Some(region),
            front: None,
            back: None,
        };
        Self {
            nodes: vec![
                Node {
                    normal: [1., 0., 0.],
                    distance: -low,
                    region: None,
                    front: Some(1),
                    back: Some(2),
                },
                Node {
                    normal: [1., 0., 0.],
                    distance: -high,
                    region: None,
                    front: Some(2),
                    back: Some(3),
                },
                leaf(1),
                leaf(0),
            ],
            routes: BTreeMap::from([(0, route)]),
            ..Self::default()
        }
    }

    /// One region but for the inside of a ledge, which has none: past x 0 and
    /// below `top`.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn test_ledge(top: f32) -> Self {
        let mut regions = Self::test_region_above(top);
        let side = Node {
            normal: [-1., 0., 0.],
            distance: 0.,
            region: None,
            front: Some(2),
            back: Some(1),
        };
        for node in &mut regions.nodes {
            node.front = node.front.map(|next| next + 1);
        }
        regions.nodes.insert(0, side);
        regions
    }

    /// A region above the given height, with no leaf below it, for movement tests.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn test_region_above(height: f32) -> Self {
        Self {
            nodes: vec![
                Node {
                    normal: [0., 1., 0.],
                    distance: -height,
                    region: None,
                    front: Some(1),
                    back: None,
                },
                Node {
                    normal: [0.; 3],
                    distance: 0.,
                    region: Some(0),
                    front: None,
                    back: None,
                },
            ],
            ..Self::default()
        }
    }

    /// Constructs a horizontal liquid surface for other crates' synthetic tests.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn test_liquid_surface(height: f32, liquid: Liquid) -> Self {
        let kind = match liquid {
            Liquid::Water => RegionKind::WATER,
            Liquid::Lava => RegionKind::LAVA,
        };
        Self::test_kind_surface(height, kind)
    }

    /// Constructs a horizontal surface over a region of one program kind for
    /// other crates' synthetic tests. Water and lava kinds also fill the
    /// liquid map, as a classic zone's would.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn test_kind_surface(height: f32, kind: RegionKind) -> Self {
        let leaf = |region| Node {
            normal: [0.0; 3],
            distance: 0.0,
            region: Some(region),
            front: None,
            back: None,
        };
        let medium = kind.medium();
        let liquids = match medium {
            Medium::Water => BTreeMap::from([(1, Liquid::Water)]),
            Medium::Lava => BTreeMap::from([(1, Liquid::Lava)]),
            Medium::Air | Medium::OtherSubmerging => BTreeMap::new(),
        };
        Self {
            nodes: vec![
                Node {
                    normal: [0.0, 1.0, 0.0],
                    distance: -height,
                    region: None,
                    front: Some(1),
                    back: Some(2),
                },
                leaf(0),
                leaf(1),
            ],
            liquids,
            media: BTreeMap::from([(1, medium)]),
            kinds: BTreeMap::from([(1, kind)]),
            routes: BTreeMap::new(),
            boundaries_inclusive: false,
            dead_lines: Vec::new(),
        }
    }

    /// Constructs a liquid top falling by `slope` per renderer X unit.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn test_sloping_liquid_surface(height: f32, slope: f32, liquid: Liquid) -> Self {
        let mut regions = Self::test_liquid_surface(height, liquid);
        regions.nodes[0].normal[0] = slope;
        regions
    }

    /// Stable identity of the spatial tree and liquid assignments for navigation
    /// caches. Zone destinations are excluded because they do not affect liquids.
    /// Change the policy tag when the interpretation of these inputs changes.
    #[must_use]
    pub fn liquid_fingerprint(&self) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut write = |bytes: &[u8]| {
            for byte in bytes {
                hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3);
            }
        };
        write(b"zone-liquids-v1");
        if self.boundaries_inclusive {
            write(b"eqg-inclusive-regions-v1");
        }
        write(&(self.nodes.len() as u64).to_le_bytes());
        for node in &self.nodes {
            for value in node.normal.into_iter().chain([node.distance]) {
                write(&value.to_le_bytes());
            }
            for index in [node.region, node.front, node.back] {
                write(&index.map_or(u64::MAX, |i| i as u64).to_le_bytes());
            }
        }
        write(&(self.liquids.len() as u64).to_le_bytes());
        for (region, liquid) in &self.liquids {
            write(&(*region as u64).to_le_bytes());
            write(&[match liquid {
                Liquid::Water => 0,
                Liquid::Lava => 1,
            }]);
        }
        hash
    }

    /// Loads the spatial tree and zone-line tags from an already parsed world.
    ///
    /// # Errors
    /// Rejects invalid tree references, non-finite planes and ambiguous regions.
    pub fn from_doc(doc: &WldDoc) -> Result<Self, LoadError> {
        let mut trees = doc.fragment_iter::<WorldTree>();
        let Some(tree) = trees.next() else {
            return Ok(Self::default());
        };
        if trees.next().is_some() {
            return Err(invalid("multiple world trees"));
        }
        let region_count = doc.fragment_iter::<Region>().count();
        let nodes = tree
            .world_nodes
            .iter()
            .map(|node| {
                let normal = [node.normal.0, node.normal.1, node.normal.2];
                if !normal.iter().all(|v| v.is_finite()) || !node.split_distance.is_finite() {
                    return Err(invalid("non-finite BSP plane"));
                }
                Ok(Node {
                    // The conversion keeps lengths, so a plane's distance stays.
                    normal: eq_client_axes::from_wld(Vec3::from_array(normal)).to_array(),
                    distance: node.split_distance,
                    region: index(&node.region, region_count)?,
                    front: index(&node.front_tree, tree.world_nodes.len())?,
                    back: index(&node.back_tree, tree.world_nodes.len())?,
                })
            })
            .collect::<Result<Vec<_>, LoadError>>()?;
        let mut routes = BTreeMap::new();
        let mut liquids = BTreeMap::new();
        let mut media = BTreeMap::new();
        let mut kinds = BTreeMap::new();
        let mut dead_lines = Vec::new();
        for zone in doc.fragment_iter::<Zone>() {
            let name = doc.get_string(zone.name_reference).unwrap_or_default();
            // As the water maps mark them, the last list naming a region
            // decides what fills it. A region past the tree fills nothing,
            // and a list naming one does not cost the zone its other regions.
            let liquid = liquid_tag(name, &zone.user_data);
            let kind = titanium_kind(name, &zone.user_data);
            let medium = kind.medium();
            let listed = zone
                .regions
                .iter()
                .filter_map(|region| usize::try_from(*region).ok())
                .filter(|region| *region < region_count);
            for region in listed {
                match liquid {
                    Some(liquid) => liquids.insert(region, liquid),
                    None => liquids.remove(&region),
                };
                if medium == Medium::Air {
                    media.remove(&region);
                } else {
                    media.insert(region, medium);
                }
                if kind == RegionKind::DRY {
                    kinds.remove(&region);
                } else {
                    kinds.insert(region, kind);
                }
            }
            let tag = if zone.user_data.is_empty() {
                name
            } else {
                &zone.user_data
            };
            let Some(route) = zone_line_tag(tag) else {
                if marks_zone_line(tag) {
                    dead_lines.push(tag.to_owned());
                }
                continue;
            };
            for region in &zone.regions {
                // Zone lists are zero-based; tree leaf references are one-based.
                let region = usize::try_from(*region).map_err(|_| invalid("region overflow"))?;
                if region >= region_count {
                    return Err(invalid("zone-line region out of range"));
                }
                if routes.insert(region, route).is_some_and(|old| old != route) {
                    return Err(invalid("conflicting zone-line references"));
                }
            }
        }
        Ok(Self {
            nodes,
            routes,
            liquids,
            media,
            kinds,
            boundaries_inclusive: false,
            dead_lines,
        })
    }

    /// The tags that mark a zone line but name no zone, so that crossing
    /// there does nothing.
    #[must_use]
    pub fn dead_zone_lines(&self) -> &[String] {
        &self.dead_lines
    }

    /// The zone's boundaries, one for each region that has one.
    pub fn zone_lines(&self) -> impl Iterator<Item = ZoneLine> + '_ {
        self.routes.values().copied()
    }

    /// Finds a boundary at a position in the renderer's frame.
    ///
    /// A broken tree or a cycle yields no route.
    pub fn zone_line_at(&self, position: [f32; 3]) -> Option<ZoneLine> {
        self.routes.get(&self.region_at(position)?).copied()
    }

    /// The numbers its zone lines look up in the server's table.
    pub(crate) fn zone_line_numbers(&self) -> BTreeSet<u32> {
        let number = |line: &ZoneLine| match line {
            ZoneLine::Reference(number) => Some(*number),
            ZoneLine::Absolute { .. } => None,
        };
        self.routes.values().filter_map(number).collect()
    }

    /// Floor points inside matching source boundary regions. Embedded arrival
    /// coordinates are never interpreted as positions in this zone. Triangles
    /// are clipped by the authored BSP planes at the actor's origin height;
    /// a narrow region therefore needs no arbitrary sampling stride.
    #[must_use]
    pub fn zone_line_floor_points(
        &self,
        floors: &[[[f32; 3]; 3]],
        feet_offset: f32,
        keep: impl Fn(ZoneLine) -> bool,
        cancelled: &impl Fn() -> bool,
    ) -> Vec<[f32; 3]> {
        if !feet_offset.is_finite() || self.routes.is_empty() {
            return Vec::new();
        }
        let mut points = Vec::new();
        for triangle in floors {
            if cancelled() {
                break;
            }
            let [a, b, c] = triangle.map(Vec3::from_array);
            let normal = (b - a).cross(c - a).normalize_or_zero();
            if normal.y < 0.7 {
                continue;
            }
            let polygon = vec![
                a + Vec3::Y * feet_offset,
                b + Vec3::Y * feet_offset,
                c + Vec3::Y * feet_offset,
            ];
            let mut pending = vec![(0_usize, polygon, 0_usize)];
            // Each plane cuts a convex polygon at most once, and `depth` ends
            // every piece's own descent, so the work is bounded even where
            // pieces share the rest of an explicit volume list.
            while let Some((index, polygon, depth)) = pending.pop() {
                if depth >= self.nodes.len() || cancelled() {
                    continue;
                }
                let Some(node) = self.nodes.get(index) else {
                    continue;
                };
                if let Some(region) = node.region {
                    if !flat(&polygon) && self.routes.get(&region).copied().is_some_and(&keep) {
                        #[allow(clippy::cast_precision_loss)]
                        // A clipped triangle has few vertices.
                        let centre = polygon.iter().copied().sum::<Vec3>() / polygon.len() as f32;
                        if self.zone_line_at(centre.to_array()).is_some_and(&keep) {
                            points.push((centre - Vec3::Y * feet_offset).to_array());
                        }
                    }
                    continue;
                }
                if let Some(front) = whole_side(&polygon, node) {
                    if let Some(child) = if front { node.front } else { node.back } {
                        pending.push((child, polygon, depth + 1));
                    }
                    continue;
                }
                for (child, front) in [(node.front, true), (node.back, false)] {
                    let Some(child) = child else { continue };
                    let clipped = clip_boundary(&polygon, node, front, self.boundaries_inclusive);
                    if clipped.len() >= 3 {
                        pending.push((child, clipped, depth + 1));
                    }
                }
            }
        }
        points
    }

    /// What fills the zone at a position in the renderer's frame: water,
    /// lava, or neither.
    ///
    /// A broken tree or a cycle is in neither.
    pub fn liquid_at(&self, position: [f32; 3]) -> Option<Liquid> {
        self.liquids.get(&self.region_at(position)?).copied()
    }

    /// The Titanium program's kind for the region at a point ([`RegionKind`]);
    /// dry where no tag gives one. Missing geometry supplies none.
    #[must_use]
    pub fn kind_at(&self, position: [f32; 3]) -> Option<RegionKind> {
        let region = self.region_at(position)?;
        Some(self.kinds.get(&region).copied().unwrap_or(RegionKind::DRY))
    }

    /// The kind that sets the lift of a player's body with its origin at a
    /// point. The space inside a solid has no region of its own and counts as
    /// dry: a body resting on an edge can have its origin in there. None only
    /// without a tree that can be read.
    #[must_use]
    pub fn body_kind_at(&self, position: [f32; 3]) -> Option<RegionKind> {
        match self.leaf_at(position)? {
            Leaf::Region(_) => self.kind_at(position),
            Leaf::Nothing => Some(RegionKind::DRY),
        }
    }

    /// Reads Titanium's classic WLD classification for a resolved leaf.
    /// Missing geometry supplies no medium.
    #[must_use]
    pub fn medium_at(&self, position: [f32; 3]) -> Option<Medium> {
        let region = self.region_at(position)?;
        Some(self.media.get(&region).copied().unwrap_or(Medium::Air))
    }

    /// Whether a segment in the renderer's frame passes through this
    /// liquid anywhere, however thin.
    ///
    /// The segment is followed down the tree, split at each plane it
    /// crosses, so no region is skipped however narrow. Parts of it on a
    /// plane, in a broken tree, or in a cycle are in neither.
    pub fn passes_through(&self, start: [f32; 3], end: [f32; 3], liquid: Liquid) -> bool {
        !self.liquids.is_empty()
            && self
                .first_matching_span(start, end, |kind| kind == SpanKind::Wet(liquid))
                .is_some()
    }

    /// Whether the point resolves to a zone region. Zones with no region tree
    /// impose no region boundary on movement.
    #[must_use]
    pub fn inside(&self, position: [f32; 3]) -> bool {
        self.nodes.is_empty() || self.region_at(position).is_some()
    }

    /// Whether every positive-length part of the segment resolves to a region.
    #[must_use]
    pub fn segment_known(&self, start: [f32; 3], end: [f32; 3]) -> bool {
        self.region_at(start).is_some()
            && self.region_at(end).is_some()
            && self
                .first_matching_span(start, end, |kind| kind == SpanKind::Unresolved)
                .is_none()
    }

    /// A resolved ordinary-water/air leaf for surface motion. Zone lines,
    /// other liquid kinds and ambiguous leaves cannot supply this evidence.
    #[must_use]
    pub fn surface_motion_region(&self, at: [f32; 3]) -> Option<RegionKind> {
        let region = self.region_at(at)?;
        if self.routes.contains_key(&region) {
            return None;
        }
        let kind = self.kinds.get(&region).copied().unwrap_or(RegionKind::DRY);
        match kind {
            RegionKind::WATER | RegionKind::WATER_2 | RegionKind::WATER_3
                if self.liquids.get(&region) == Some(&Liquid::Water) =>
            {
                Some(kind)
            }
            RegionKind::DRY
                if self.media.get(&region).is_none_or(|&m| m == Medium::Air)
                    && !self.liquids.contains_key(&region) =>
            {
                Some(kind)
            }
            _ => None,
        }
    }

    /// Whether the whole original BSP segment contains only known air and
    /// the specified ordinary water kind, without a zone line or other kind.
    #[must_use]
    pub fn surface_motion_segment(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        water: RegionKind,
    ) -> bool {
        if !matches!(
            water,
            RegionKind::WATER | RegionKind::WATER_2 | RegionKind::WATER_3
        ) {
            return false;
        }
        let allowed = |kind| kind == RegionKind::DRY || kind == water;
        self.surface_motion_region(start).is_some_and(allowed)
            && self.surface_motion_region(end).is_some_and(allowed)
            && self
                .first_matching_span_with(
                    start,
                    end,
                    |region| {
                        if self.routes.contains_key(&region) {
                            return SpanKind::Unresolved;
                        }
                        let kind = self.kinds.get(&region).copied().unwrap_or(RegionKind::DRY);
                        if kind == water && self.liquids.get(&region) == Some(&Liquid::Water) {
                            SpanKind::Wet(Liquid::Water)
                        } else if kind == RegionKind::DRY
                            && !self.liquids.contains_key(&region)
                            && self.media.get(&region).is_none_or(|&m| m == Medium::Air)
                        {
                            SpanKind::Dry
                        } else {
                            SpanKind::Unresolved
                        }
                    },
                    |kind| kind == SpanKind::Unresolved,
                )
                .is_none()
    }

    /// Original authored water-region identity, not merely its liquid kind.
    #[must_use]
    pub fn surface_motion_water_identity(&self, at: [f32; 3]) -> Option<usize> {
        matches!(
            self.surface_motion_region(at)?,
            RegionKind::WATER | RegionKind::WATER_2 | RegionKind::WATER_3
        )
        .then(|| self.region_at(at))
        .flatten()
    }

    /// Authored water of this exact kind and identity below resolved air, with no other
    /// medium, zone line or unknown span before it. No surface is inferred.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)] // Original bounded BSP interpolation.
    pub fn surface_motion_water_below(
        &self,
        top: [f32; 3],
        bottom: f32,
        water: RegionKind,
        water_region: usize,
    ) -> Option<f32> {
        if self.surface_motion_region(top) != Some(RegionKind::DRY)
            || !bottom.is_finite()
            || top[1] <= bottom
            || !matches!(
                water,
                RegionKind::WATER | RegionKind::WATER_2 | RegionKind::WATER_3
            )
        {
            return None;
        }
        let end = [top[0], bottom, top[2]];
        let (span, kind) = self.first_matching_span_with(
            top,
            end,
            |region| {
                if self.routes.contains_key(&region) {
                    return SpanKind::Unresolved;
                }
                let kind = self.kinds.get(&region).copied().unwrap_or(RegionKind::DRY);
                if region == water_region
                    && kind == water
                    && self.liquids.get(&region) == Some(&Liquid::Water)
                {
                    SpanKind::Wet(Liquid::Water)
                } else if kind == RegionKind::DRY
                    && !self.liquids.contains_key(&region)
                    && self
                        .media
                        .get(&region)
                        .is_none_or(|&medium| medium == Medium::Air)
                {
                    SpanKind::Dry
                } else {
                    SpanKind::Unresolved
                }
            },
            |kind| kind != SpanKind::Dry,
        )?;
        if kind != SpanKind::Wet(Liquid::Water) || span.start <= 0. {
            return None;
        }
        let start = f64::from(top[1]);
        Some(((f64::from(bottom) - start).mul_add(span.start, start)) as f32)
    }

    /// Highest mapped water or lava entry along a downward ray from above.
    /// The entry must follow resolved dry space along the ray.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)] // Interpolation stays between f32 endpoints.
    pub fn liquid_surface(&self, top: [f32; 3], bottom: f32) -> Option<(f32, Liquid)> {
        if self.liquids.is_empty()
            || !top.iter().all(|value| value.is_finite())
            || !bottom.is_finite()
            || top[1] <= bottom
            || self.liquid_at(top).is_some()
        {
            return None;
        }
        let end = [top[0], bottom, top[2]];
        let (span, kind) = self.first_matching_span(top, end, |kind| kind != SpanKind::Dry)?;
        let SpanKind::Wet(liquid) = kind else {
            return None;
        };
        if span.start <= 0.0 {
            return None;
        }
        let height = f64::from(top[1]);
        let surface = ((f64::from(bottom) - height).mul_add(span.start, height)) as f32;
        Some((surface, liquid))
    }

    /// First positive-length span outside a liquid, measured in fractions of
    /// the segment from start to end. An unknown span counts as outside.
    /// Crossing a plane between two wet leaves leaves no dry span.
    pub fn first_outside(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        liquid: Liquid,
    ) -> Option<Range<f64>> {
        self.first_matching_span(start, end, |kind| kind != SpanKind::Wet(liquid))
            .map(|(span, _)| span)
    }

    /// A segment from this movement view's water into resolved dry air.
    /// Only mapped movement water and known air may fill the segment;
    /// unmapped submerging media, guarded lava and unknown spans stay excluded.
    #[must_use]
    pub fn water_surface_exit(&self, start: [f32; 3], end: [f32; 3]) -> bool {
        self.liquid_at(start) == Some(Liquid::Water)
            && self.medium_at(end) == Some(Medium::Air)
            && self.liquid_at(end).is_none()
            && self
                .first_matching_span_with(
                    start,
                    end,
                    |region| match self.liquids.get(&region) {
                        Some(Liquid::Water) => SpanKind::Wet(Liquid::Water),
                        Some(Liquid::Lava) => SpanKind::Unresolved,
                        None => match self.media.get(&region).copied().unwrap_or(Medium::Air) {
                            Medium::Air => SpanKind::Dry,
                            Medium::Water | Medium::Lava | Medium::OtherSubmerging => {
                                SpanKind::Unresolved
                            }
                        },
                    },
                    |kind| !matches!(kind, SpanKind::Dry | SpanKind::Wet(Liquid::Water)),
                )
                .is_none()
    }

    fn first_matching_span(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        matches: impl Fn(SpanKind) -> bool,
    ) -> Option<(Range<f64>, SpanKind)> {
        self.first_matching_span_with(
            start,
            end,
            |region| {
                self.liquids
                    .get(&region)
                    .map_or(SpanKind::Dry, |&liquid| SpanKind::Wet(liquid))
            },
            matches,
        )
    }

    fn first_matching_span_with(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        classify: impl Fn(usize) -> SpanKind,
        matches: impl Fn(SpanKind) -> bool,
    ) -> Option<(Range<f64>, SpanKind)> {
        if !start.iter().chain(&end).all(|v| v.is_finite()) {
            return matches(SpanKind::Unresolved).then_some((0.0..1.0, SpanKind::Unresolved));
        }
        // Push the far part first so the next pop follows the direction of travel.
        let mut parts = vec![(Some(0), 0.0_f64..1.0, 0)];
        while let Some((cursor, part, depth)) = parts.pop() {
            let node = cursor
                .and_then(|i| self.nodes.get(i))
                .filter(|_| depth < self.nodes.len());
            let Some(node) = node else {
                if matches(SpanKind::Unresolved) {
                    return Some((part, SpanKind::Unresolved));
                }
                continue;
            };
            if let Some(region) = node.region {
                let kind = classify(region);
                if matches(kind) {
                    return Some((part, kind));
                }
                continue;
            }
            let distance = |point: [f32; 3]| {
                point
                    .into_iter()
                    .zip(node.normal)
                    .fold(f64::from(node.distance), |sum, (p, n)| {
                        sum + f64::from(p) * f64::from(n)
                    })
            };
            let a = distance(start);
            let b = distance(end);
            if !a.is_finite() || !b.is_finite() {
                if matches(SpanKind::Unresolved) {
                    return Some((part, SpanKind::Unresolved));
                }
                continue;
            }
            let cut = a / (a - b);
            let child = |positive| if positive { node.front } else { node.back };
            if part.start < cut && cut < part.end {
                parts.push((child(b > a), cut..part.end, depth + 1));
                parts.push((child(a > b), part.start..cut, depth + 1));
            } else {
                let middle = f64::midpoint(part.start, part.end);
                let positive = (b - a).mul_add(middle, a) >= 0.0;
                parts.push((child(positive), part, depth + 1));
            }
        }
        None
    }

    /// The leaf region holding a position in the renderer's frame.
    fn region_at(&self, position: [f32; 3]) -> Option<usize> {
        match self.leaf_at(position)? {
            Leaf::Region(region) => Some(region),
            Leaf::Nothing => None,
        }
    }

    /// Where the tree ends for a position in the renderer's frame. None
    /// without a tree, or with a broken one or a cycle.
    fn leaf_at(&self, position: [f32; 3]) -> Option<Leaf> {
        if !position.iter().all(|v| v.is_finite()) {
            return None;
        }
        let mut cursor = 0;
        for _ in 0..self.nodes.len() {
            let node = self.nodes.get(cursor)?;
            if let Some(region) = node.region {
                return Some(Leaf::Region(region));
            }
            let distance = position
                .iter()
                .zip(node.normal)
                .fold(node.distance, |sum, (p, n)| sum + p * n);
            if !distance.is_finite() {
                return None;
            }
            let side = if distance >= 0.0 {
                node.front
            } else {
                node.back
            };
            let Some(next) = side else {
                return Some(Leaf::Nothing);
            };
            cursor = next;
        }
        None
    }

    /// Returns a point inside the first boundary crossed by a movement segment,
    /// in the renderer's frame. An already occupied boundary is ignored so
    /// admission does not trigger zoning.
    #[allow(clippy::cast_possible_truncation)] // Interpolation stays between finite f32 endpoints.
    pub fn zone_line_entry(&self, start: [f32; 3], end: [f32; 3]) -> Option<[f32; 3]> {
        if self.routes.is_empty()
            || !start.iter().chain(&end).all(|v| v.is_finite())
            || self.zone_line_at(start).is_some()
        {
            return None;
        }
        // Every leaf transition crosses a BSP plane. Partitioning at all plane
        // intersections avoids a sampling stride that could skip narrow regions.
        let mut cuts = vec![0.0_f64, 1.0];
        for node in &self.nodes {
            if node.region.is_some() {
                continue;
            }
            let distance = |point: [f32; 3]| {
                point
                    .into_iter()
                    .zip(node.normal)
                    .fold(f64::from(node.distance), |sum, (p, n)| {
                        sum + f64::from(p) * f64::from(n)
                    })
            };
            let a = distance(start);
            let b = distance(end);
            let t = a / (a - b);
            if t.is_finite() && t > 0.0 && t < 1.0 {
                cuts.push(t);
            }
        }
        cuts.sort_unstable_by(f64::total_cmp);
        cuts.dedup();
        for pair in cuts.windows(2) {
            let t = f64::midpoint(pair[0], pair[1]);
            let point = std::array::from_fn(|axis| {
                (f64::from(start[axis]) + (f64::from(end[axis]) - f64::from(start[axis])) * t)
                    as f32
            });
            if self.zone_line_at(point).is_some() {
                return Some(point);
            }
        }
        None
    }

    /// Number of BSP leaf regions linked to numbered zone points.
    pub fn boundary_region_count(&self) -> usize {
        self.routes.len()
    }

    /// Number of BSP leaf regions filled with water or lava.
    pub fn liquid_region_count(&self) -> usize {
        self.liquids.len()
    }

    /// The liquids within the box from `low` to `high` in the renderer's
    /// frame, as a tree of only the planes that cut it: each other plane
    /// gives way to its child on the box's side. It answers
    /// [`liquid_at`](Self::liquid_at) as the whole tree does for any point
    /// in the box, at a fraction of the descent. None when no water or lava
    /// is in the box, or the tree breaks before any.
    #[must_use]
    pub fn within(&self, low: [f32; 3], high: [f32; 3]) -> Option<Self> {
        let (low, high) = (Vec3::from_array(low), Vec3::from_array(high));
        if self.liquids.is_empty() || !low.is_finite() || !high.is_finite() {
            return None;
        }
        let (middle, half) = ((low + high) / 2.0, (high - low).abs() / 2.0);
        let mut pruned = Self {
            boundaries_inclusive: self.boundaries_inclusive,
            ..Self::default()
        };
        self.prune(0, middle, half, 0, &mut pruned, &mut BTreeMap::new())?;
        (!pruned.liquids.is_empty()).then_some(pruned)
    }

    /// Copies the node at `cursor` into `pruned`, as [`within`](Self::within)
    /// keeps it, and gives its new index; None for a missing node, or one
    /// past as many steps as the tree has nodes, a cycle. `kept` holds each
    /// finished node's new index: explicit volumes share the rest of their
    /// list from all six faces, which is copied once.
    fn prune(
        &self,
        cursor: usize,
        middle: Vec3,
        half: Vec3,
        depth: usize,
        pruned: &mut Self,
        kept: &mut BTreeMap<usize, usize>,
    ) -> Option<usize> {
        if let Some(&index) = kept.get(&cursor) {
            return Some(index);
        }
        let node = self
            .nodes
            .get(cursor)
            .filter(|_| depth < self.nodes.len())?;
        if let Some(region) = node.region {
            if let Some(&liquid) = self.liquids.get(&region) {
                pruned.liquids.insert(region, liquid);
            }
            if let Some(&route) = self.routes.get(&region) {
                pruned.routes.insert(region, route);
            }
            pruned.nodes.push(node.clone());
            kept.insert(cursor, pruned.nodes.len() - 1);
            return Some(pruned.nodes.len() - 1);
        }
        let normal = Vec3::from_array(node.normal);
        // The box's distances from the plane run this far either side of
        // its middle's.
        let (distance, reach) = (node.distance + normal.dot(middle), normal.abs().dot(half));
        if !distance.is_finite() || !reach.is_finite() {
            return None;
        }
        if distance - reach > 0.0 {
            return self.prune(node.front?, middle, half, depth + 1, pruned, kept);
        }
        if distance + reach < 0.0 {
            return self.prune(node.back?, middle, half, depth + 1, pruned, kept);
        }
        let index = pruned.nodes.len();
        pruned.nodes.push(Node {
            region: None,
            front: None,
            back: None,
            ..node.clone()
        });
        let front = node
            .front
            .and_then(|next| self.prune(next, middle, half, depth + 1, pruned, kept));
        let back = node
            .back
            .and_then(|next| self.prune(next, middle, half, depth + 1, pruned, kept));
        (pruned.nodes[index].front, pruned.nodes[index].back) = (front, back);
        kept.insert(cursor, index);
        Some(index)
    }
}

fn invalid(message: &str) -> LoadError {
    LoadError::ParseWorld(message.into())
}

fn index<T>(reference: &FragmentRef<T>, len: usize) -> Result<Option<usize>, LoadError> {
    match reference {
        FragmentRef::Index(value, _) => {
            let value = usize::try_from(*value).map_err(|_| invalid("BSP index overflow"))?;
            if value == 0 || value > len {
                return Err(invalid("BSP reference out of range"));
            }
            Ok(Some(value - 1))
        }
        FragmentRef::Name(name, _) if name.to_bytes() == [0; 4] => Ok(None),
        FragmentRef::Name(..) => Err(invalid("named BSP reference")),
    }
}

/// Movement's region tag selection follows [Awater's S3D converter]. A
/// recognized name prefix takes precedence over user data. The comparison
/// is case-sensitive.
///
/// [Awater's S3D converter]: https://github.com/EQEmu/zone-utilities/blob/b361e63dd067e8959f5bf2341579f481d2374fd5/src/awater/water_map.cpp#L58-L102
fn liquid_tag(name: &str, user_data: &str) -> Option<Liquid> {
    let tag = if REGION_KINDS.iter().any(|kind| name.starts_with(kind)) {
        name
    } else {
        user_data
    };
    if tag.starts_with("WT") {
        Some(Liquid::Water)
    } else if tag.starts_with("LA") {
        Some(Liquid::Lava)
    } else {
        None
    }
}

#[cfg(test)]
fn titanium_medium(name: &str, user_data: &str) -> Medium {
    titanium_kind(name, user_data).medium()
}

/// The program's kind for a region by its tag ([`RegionKind`]), as Titanium
/// `eqgame.exe`'s classic region tag callback at 0x435db5 (registered at
/// 0x443f8f) takes it, by the classifier's prefixes (R49-26), with that
/// callback's `A` forms of water, lava and Velious water. The classic
/// lookup uses the last region-list assignment and prefers nonempty user
/// data. Movement's `liquid_tag` uses Awater's name-first rule.
pub(crate) fn titanium_kind(name: &str, user_data: &str) -> RegionKind {
    // The region callback receives nonempty user data first and otherwise
    // the fragment name. Its tag must have at least four bytes.
    let tag = if user_data.is_empty() {
        name
    } else {
        user_data
    };
    if tag.len() < 4 {
        return RegionKind::DRY;
    }
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| tag.starts_with(prefix));
    if starts(&["WT", "AWT"]) {
        RegionKind::WATER
    } else if starts(&["LA", "ALV"]) {
        RegionKind::LAVA
    } else if starts(&["SL"]) {
        RegionKind::SLIME
    } else if starts(&["VW", "AVW"]) {
        RegionKind::VELIOUS_WATER
    } else if starts(&["W2"]) {
        RegionKind::WATER_2
    } else if starts(&["W3"]) {
        RegionKind::WATER_3
    } else {
        RegionKind::DRY
    }
}

/// Whether a tag marks a zone line: `TP` after three letters that say what
/// fills the region, in capitals, as eqgame.exe 0x435db5 tests it. The tags
/// that start with an `A` are the EQG's, which have a form of their own.
fn marks_zone_line(tag: &str) -> bool {
    !tag.starts_with('A') && tag.as_bytes().get(3..5) == Some(b"TP")
}

/// The number a field of a tag starts with, as C's `atol` and `atof` read it:
/// up to the first letter that is not part of one, or zero without any.
fn leading_number<T: std::str::FromStr + Default>(tag: &str, field: Range<usize>) -> T {
    // The whole field has to be there, and only ASCII is ever part of a number.
    let field = tag
        .as_bytes()
        .get(field)
        .unwrap_or_default()
        .trim_ascii_start();
    let end = field
        .iter()
        .position(|letter| !matches!(letter, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E'))
        .unwrap_or(field.len());
    (1..=end)
        .rev()
        .find_map(|end| str::from_utf8(&field[..end]).ok()?.parse().ok())
        .unwrap_or_default()
}

/// The zone line a tag gives, read as eqgame.exe 0x489cc2 reads it: fields of
/// fixed widths, so that a fraction leaves out leading zeros and one field
/// runs into the next (`DRNTP00061-01234-145.6-00078999_ZONE`). Zone 255 means
/// the number in the first field is one of the server's list. Any other zone
/// has its arrival in the tag, 999999 for a coordinate to keep. None for a tag
/// that names no zone: the original asks its server for zone 0 there, leaving
/// it to find the way, and this client can't ask that yet.
pub(crate) fn zone_line_tag(tag: &str) -> Option<ZoneLine> {
    if !marks_zone_line(tag) {
        return None;
    }
    let zone_id = u16::try_from(leading_number::<i64>(tag, 5..10)).ok()?;
    let coordinate = |field| leading_number::<f32>(tag, field);
    if zone_id == 255 {
        return u32::try_from(leading_number::<i64>(tag, 10..16))
            .ok()
            .map(ZoneLine::Reference);
    }
    let wld = Vec3::new(coordinate(10..16), coordinate(16..22), coordinate(22..28));
    (zone_id != 0 && wld.is_finite()).then(|| ZoneLine::Absolute {
        zone_id,
        position: eq_client_axes::wld_to_world(wld).to_array(),
        heading: coordinate(28..31),
    })
}

#[cfg(test)]
mod tests;
