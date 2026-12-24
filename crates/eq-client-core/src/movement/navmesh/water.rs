//! The zone's water for one search: columns of it a swimmer can move up and
//! down in, joined where the body gets across, and the shores where the mesh
//! meets them. Nothing of it is baked. A search looks at the water it comes
//! to, with the sweeps a swimmer's own strokes make.

use super::{
    NavMesh, Outline,
    route::{Crossing, Open},
};
use crate::movement::{CollisionWorld, Liquid, Passage, liquids::SOLES};
use glam::{IVec2, Vec2, Vec3};
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

/// How far apart the columns stand.
const COLUMN: f32 = 4.0;
/// How far under the surface a swimmer's origin is kept, so that the next
/// step is a stroke and not a fall.
const FLOAT: f32 = 0.25;
/// How far up and down a column is followed.
const DEEPEST: f32 = 512.0;
/// The steps down a column at which an opening beside it is looked for.
const OPENING: f32 = 2.0;
/// How many columns one search looks at, however often it goes round again: a
/// lake or a zone's sewers many times over, and a few seconds' work.
const MOST_COLUMNS: usize = 60_000;
/// How far apart shores are looked for along the mesh's outline.
const SHORE: f32 = 2.0;
/// How far past a ledge's edge the water beside it is looked for: the mesh
/// keeps its own room from the edge.
const PAST: [f32; 3] = [1.5, 3.0, 4.5];
/// How far from the bank the widest body is held by it.
const WIDE: f32 = 3.0;
/// How far to each side the widest body reaches as it is carried a little off
/// the way.
const ASIDE: f32 = 2.5;
/// How far over a ledge a body passes it.
const LIFTED: f32 = 0.5;
/// What it costs to climb out where only a slim body has room: there is mostly
/// a better place close by.
const TIGHT_TOLL: f32 = 40.0;
/// The highest edge over the water a swimmer gets out onto: what the first
/// surface hop clears, wherever in its stroke it is made.
const HOP: f32 = 4.0;
/// The most a swimmer steps down into water from a ledge, or comes up for air.
const HIGHEST: f32 = 100.0;
/// What a unit swum costs against one walked, and how much more one with the
/// head under does.
pub(super) const STROKE_TOLL: f32 = 2.0;
const UNDER_TOLL: f32 = 1.0;
/// The same for one who starts with the head under and has yet to come up:
/// nobody knows how much breath they have left.
const GASP_TOLL: f32 = 4.0;
/// How much farther than the nearest air one may go to other air, where the
/// breath lasts to neither: the way on may lead from that side alone.
const FARTHER: f32 = 1.25;
/// What the rounding of a way's many lengths may add to it.
const ROUNDING: f32 = 0.05;
/// The room a straightened way keeps on either side where it can.
const ROOM: f32 = 1.2;
/// The longest leg given to a swimmer, who drifts off a longer one's height.
const LONGEST: f32 = 12.0;

type Cell = IVec2;

/// Where the mesh meets water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shore {
    pub polygon: u32,
    /// Where the walker stands.
    pub stand: Vec3,
    /// What they pass over on the way to `afloat`.
    over: Vec3,
    /// Where they float then.
    afloat: Vec3,
    /// Whether a swimmer gets out there too.
    back: bool,
    /// Whether only a slim body has room to climb out: something stands in the
    /// water beside the way, or hangs low over it.
    tight: bool,
}

impl Shore {
    /// Whether a body `height` tall gets over it in `world`.
    fn passes(&self, world: &CollisionWorld, height: f32) -> bool {
        if self.over == self.stand {
            return clear(world, height, self.stand, self.afloat);
        }
        let lifted = |at: Vec3| at + Vec3::Y * LIFTED;
        clear(world, height, lifted(self.stand), lifted(self.over))
            && clear(world, height, lifted(self.over), self.afloat)
    }
}

/// The shores of a mesh, in the order of its outline. They are the zone's own,
/// looked for with every door out of it, so a mesh finds them once.
#[derive(Debug, Default)]
pub(super) struct Shores {
    all: Vec<Shore>,
    /// The islands one gets into the water from, and out of it onto.
    pub into: HashSet<u32>,
    pub out: HashSet<u32>,
}

impl Shores {
    /// The places along the outline of `mesh` where a body `height` tall
    /// would swim if it stood there, or steps down into water. A big zone's
    /// outline takes seconds, so several threads share it.
    pub fn of(mesh: &NavMesh, world: &CollisionWorld, height: f32) -> Self {
        let doors: Vec<u8> = world.door_bounds().iter().map(|door| door.0).collect();
        let world = world.without_doors(&doors);
        let threads = super::build_threads();
        let each = |outline: &Outline| along(mesh, &world, height, outline);
        let (mut all, _) =
            super::ledges::over(&mesh.outline, threads, &|| false, &each).unwrap_or_default();
        let mut seen = HashSet::new();
        all.retain(|shore: &(Cell, Shore)| seen.insert((shore.0, shore.1.polygon)));
        let all: Vec<Shore> = all.into_iter().map(|(_, shore)| shore).collect();
        let island = |shore: &Shore| mesh.island_of(shore.polygon);
        Self {
            into: all.iter().map(island).collect(),
            out: all.iter().filter(|shore| shore.back).map(island).collect(),
            all,
        }
    }
}

/// Whether a swimmer `height` tall gets out of the water somewhere along this
/// stretch of the mesh's outline.
pub(super) fn comes_out(
    mesh: &NavMesh,
    world: &CollisionWorld,
    height: f32,
    outline: &Outline,
) -> bool {
    let shores = along(mesh, world, height, outline);
    shores.iter().any(|(_, shore)| shore.back)
}

/// The shores along one stretch of the mesh's outline, one for each cell, and
/// the cells.
fn along(
    mesh: &NavMesh,
    world: &CollisionWorld,
    height: f32,
    outline: &Outline,
) -> Vec<(Cell, Shore)> {
    let mut shores: Vec<(Cell, Shore)> = Vec::new();
    let across = outline.b - outline.a;
    for share in super::shares(Vec2::new(across.x, across.z).length(), SHORE) {
        let at = outline.a.lerp(outline.b, share);
        let cell = cell_of(at);
        if shores.last().is_none_or(|&(last, _)| last != cell)
            && let Some(shore) = shore(mesh, world, height, outline, at)
        {
            shores.push((cell, shore));
        }
    }
    shores
}

/// The shore at `at` on the mesh's outline, if water lies there.
fn shore(
    mesh: &NavMesh,
    world: &CollisionWorld,
    height: f32,
    outline: &Outline,
    at: Vec3,
) -> Option<Shore> {
    let polygon = outline.polygon;
    let stand = |at: Vec3| {
        let floor = world.nearest_ground(at, height / 2.0, height / 2.0)?;
        Some(Vec3::new(at.x, floor, at.z))
    };
    if let Some(level) = afloat(world, height, at)
        && level >= at.y - 1.0
    {
        let stand = stand(at)?;
        let afloat = stand.with_y(level.max(stand.y));
        if world.in_swimmable_water(afloat, height) {
            let shore = Shore {
                polygon,
                stand,
                over: stand,
                afloat,
                back: true,
                tight: false,
            };
            return shore.passes(world, height).then_some(shore);
        }
    }
    let middle = mesh.polygon_point(polygon)?;
    let along = outline.b - outline.a;
    let side = Vec3::new(-along.z, 0.0, along.x).normalize_or_zero();
    let beside = along.with_y(0.0).normalize_or_zero();
    let out = if side.dot(at - middle) < 0.0 {
        -side
    } else {
        side
    };
    let stand = stand(at)?;
    let origin = world.swim_probe(height).y;
    // The nearest place to float with room for the body: a bank too steep to
    // walk leaves none close by.
    PAST.into_iter().find_map(|past| {
        let past = at + out * past;
        let level = afloat(world, height, past)?;
        if !(0.0..=HIGHEST).contains(&(at.y - level)) {
            return None;
        }
        // Over the ledge's own lip, then down.
        let (over, afloat) = (past.with_y(stand.y), past.with_y(level));
        let rim = stand.y - (level + FLOAT + origin);
        // The hop is made at the bank, where the program looks for dry ground.
        let hops = rim <= HOP && world.hop_ground((at + out * PAST[0]).with_y(level), origin, -out);
        // Something beside the way out, or over it, holds a wide body off as it
        // comes up at the bank.
        let held = |aside: f32| {
            let wide = (at + out * WIDE + beside * aside).with_y(level);
            let risen = wide.with_y(stand.y + LIFTED);
            !clear(world, height, afloat, wide) || !clear(world, height, wide, risen)
        };
        let tight = hops && [-ASIDE, 0.0, ASIDE].into_iter().any(held);
        let shore = Shore {
            polygon,
            stand,
            over,
            afloat,
            back: hops,
            tight,
        };
        (world.in_swimmable_water(afloat, height) && shore.passes(world, height)).then_some(shore)
    })
}

/// How high the feet of a body `height` tall float in the first water under
/// one that stands at `at`.
fn afloat(world: &CollisionWorld, height: f32, at: Vec3) -> Option<f32> {
    let top = at + Vec3::Y * (height + 0.5);
    match world
        .liquids
        .as_ref()?
        .liquid_surface(top, at.y - HIGHEST)?
    {
        (surface, Liquid::Water) => Some(surface - world.swim_probe(height).y - FLOAT),
        (_, Liquid::Lava) => None,
    }
}

impl CollisionWorld {
    /// Where a swimmer `height` tall would have the feet at `at`: there, if
    /// that is in water, or else afloat in the first water under it. None where
    /// a wall leaves no room for them.
    #[must_use]
    pub fn swimmer_at(&self, at: Vec3, height: f32) -> Option<Vec3> {
        self.floats_at(at, height).filter(|&place| {
            self.clearance(place, height, 0.0)
                .is_none_or(|room| room >= 0.0)
        })
    }

    /// The same for one who is there already, however near a wall, and may be
    /// bobbing out of the water: no higher than one swims on from.
    pub(super) fn floats_at(&self, at: Vec3, height: f32) -> Option<Vec3> {
        let wet = |place: &Vec3| self.in_swimmable_water(*place, height);
        Some(at)
            .filter(|at| wet(at) && wet(&(*at + Vec3::Y * FLOAT)))
            .or_else(|| afloat(self, height, at).map(|y| at.with_y(y)))
            .filter(wet)
            .or(Some(at).filter(wet))
    }
}

impl CollisionWorld {
    /// Whether nothing but water breaks the fall of a body `height` tall from
    /// `at`.
    pub(in crate::movement) fn falls_afloat(&self, at: Vec3, height: f32) -> bool {
        afloat(self, height, at).is_some_and(|level| {
            let fall = (at.y - level).max(0.0);
            self.ray_distance(at + Vec3::Y * 0.5, -Vec3::Y, fall + 0.5)
                .is_none()
        })
    }
}

impl CollisionWorld {
    /// Whether a swimmer `height` tall gets straight from `from` to `to`, both
    /// feet, in water all the way and with room on either side.
    pub(in crate::movement) fn swims_straight(&self, from: Vec3, to: Vec3, height: f32) -> bool {
        let Some(liquids) = &self.liquids else {
            return false;
        };
        let (probe, soles) = (self.swim_probe(height), Vec3::Y * SOLES);
        let side = Vec3::new(to.z - from.z, 0.0, from.x - to.x).normalize_or_zero() * ROOM;
        liquids
            .first_outside(from + probe, to + probe, Liquid::Water)
            .is_none()
            && !liquids.passes_through(from + soles, to + soles, Liquid::Lava)
            && [Vec3::ZERO, side, -side]
                .into_iter()
                .all(|by| clear(self, height, from + by, to + by))
    }
}

/// Whether a body `height` tall gets straight from `from` to `to`.
fn clear(world: &CollisionWorld, height: f32, from: Vec3, to: Vec3) -> bool {
    from == to
        || world
            .swim_sweep(from, to - from, height)
            .is_some_and(|(_, hit)| hit.is_none())
}

/// A column of water: where the swimmer's feet can go up and down at one
/// place.
#[derive(Clone, Debug)]
struct Column {
    cell: Cell,
    low: f32,
    high: f32,
    /// Its place, at the height a way through it is kept at: afloat, or under
    /// what covers the water.
    at: Vec3,
    /// The shores that lead here.
    shores: Vec<u32>,
}

impl Column {
    const fn level(&self, y: f32) -> Vec3 {
        Vec3::new(self.at.x, y, self.at.z)
    }
}

/// A stroke from one place of the search to the next.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stroke {
    pub to: u32,
    /// Where it comes to.
    pub entry: Vec3,
    /// What it costs.
    pub cost: f32,
    /// What it passes on the way.
    pub over: [Vec3; 2],
}

/// The way from one column over to another.
#[derive(Clone, Copy, Debug)]
struct Across {
    to: u32,
    over: [Vec3; 2],
    /// How long it is, from the height the one is kept at to the other's, and
    /// how much of that has the head under.
    length: f32,
    ducked: f32,
}

/// How a swimmer is off for breath at a place on the way.
#[derive(Clone, Copy, Debug, Default)]
struct Held {
    /// How far they have come since the head was last out.
    under: f32,
    /// Whether they started with the head under and haven't been up since.
    first: bool,
}

/// The water as one search comes to know it. Its columns are numbered on from
/// the mesh's polygons. A search that goes round again takes it along, with all
/// it knows of the water, which is most of the work: only the breath held on
/// the way is of the one round.
pub(super) struct Water {
    world: CollisionWorld,
    /// Whether doors stand in it, which its shores were found without.
    doors: bool,
    height: f32,
    /// How far the swimmer may go with the head under in one go.
    breath: f32,
    /// The same for one who starts with the head under, before they first come
    /// up: about as far as the nearest air is, where the breath doesn't last
    /// that far. They gain nothing by staying.
    first_breath: f32,
    /// The columns the way's ends are in, by where those are.
    entered: Vec<(Vec3, Option<u32>)>,
    /// How far the nearest air is, for a start with the head under.
    air: Option<f32>,
    /// Where the way ends, if that is in a column.
    last: Option<(u32, Vec3)>,
    first: u32,
    columns: Vec<Column>,
    cells: HashMap<Cell, Vec<u32>>,
    shores: Arc<Shores>,
    /// The shores by the cell they float in, until a search comes there.
    unseen: HashMap<Cell, Vec<u32>>,
    /// Every polygon's shores.
    beside: HashMap<u32, Vec<u32>>,
    /// The column each shore leads to.
    leads: HashMap<u32, u32>,
    /// The ways over to other columns from each one a search went on from.
    across: HashMap<u32, Arc<[Across]>>,
    /// The breath held where the best way to a column gets there.
    held: HashMap<u32, Held>,
}

/// Places of a search are numbered in u32, far more than any mesh has.
fn number(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn cell_of(at: Vec3) -> Cell {
    (Vec2::new(at.x, at.z) / COLUMN).floor().as_ivec2()
}

/// The middle of `cell` at the height `y`.
fn middle(cell: Cell, y: f32) -> Vec3 {
    let at = (cell.as_vec2() + 0.5) * COLUMN;
    Vec3::new(at.x, y, at.y)
}

impl Water {
    /// The water of `world` beside `mesh` for a body `height` tall that may go
    /// `breath` with its head under.
    pub fn new(
        mesh: &NavMesh,
        shores: Arc<Shores>,
        world: CollisionWorld,
        height: f32,
        breath: f32,
    ) -> Self {
        let mut unseen: HashMap<Cell, Vec<u32>> = HashMap::new();
        let mut beside: HashMap<u32, Vec<u32>> = HashMap::new();
        for (index, shore) in (0..).zip(&shores.all) {
            unseen.entry(cell_of(shore.afloat)).or_default().push(index);
            beside.entry(shore.polygon).or_default().push(index);
        }
        let first = number(mesh.polygon_count());
        Self {
            doors: !world.door_bounds().is_empty(),
            world,
            height,
            breath,
            first_breath: breath,
            entered: Vec::new(),
            air: None,
            last: None,
            first,
            columns: Vec::new(),
            cells: HashMap::new(),
            shores,
            unseen,
            beside,
            leads: HashMap::new(),
            across: HashMap::new(),
            held: HashMap::new(),
        }
    }

    pub const fn holds(&self, at: u32) -> bool {
        at >= self.first
    }

    fn column(&self, at: u32) -> &Column {
        &self.columns[(at - self.first) as usize]
    }

    fn head(&self, at: Vec3) -> Vec3 {
        at + Vec3::Y * self.height
    }

    /// The column one end of the way is in, if it is in water.
    pub fn end(&mut self, at: Vec3) -> Option<u32> {
        if let Some(&(_, column)) = self.entered.iter().find(|(end, _)| *end == at) {
            return column;
        }
        let column = self.enter(at);
        self.entered.push((at, column));
        column
    }

    /// The column at `at`, where a swimmer's feet are.
    fn enter(&mut self, at: Vec3) -> Option<u32> {
        if self.columns.len() >= MOST_COLUMNS || !self.world.in_swimmable_water(at, self.height) {
            return None;
        }
        let up = Vec3::Y * DEEPEST;
        let (roof, covered) = self.world.swim_sweep(at, up, self.height)?;
        let (bed, _) = self.world.swim_sweep(at, -up, self.height)?;
        let liquids = self.world.liquids.as_ref()?;
        let probe = self.world.swim_probe(self.height);
        // How far the origin can go up, then down, in the same water.
        let wet = |to: Vec3| match liquids.first_outside(at + probe, to + probe, Liquid::Water) {
            Some(gap) if !gap.is_empty() => {
                let end = at.as_dvec3().lerp(to.as_dvec3(), gap.start);
                Some(end.as_vec3().y - at.y)
            }
            Some(_) => None,
            None => Some(to.y - at.y),
        };
        let (rise, fall) = (wet(at + up)?, wet(at - up)?);
        let high = (at.y + rise - FLOAT).min(roof.y).max(at.y);
        let low = (at.y + fall + FLOAT).max(bed.y).min(at.y);
        // Some shafts have no lid, and their water goes on up outside the zone:
        // with no surface in reach the way stays where it is.
        let deep = high - at.y > self.breath.min(HIGHEST);
        let kept = if deep {
            at.y
        } else if covered.is_some() && roof.y <= at.y + rise - FLOAT {
            // Under a roof the way keeps off it where there is room to.
            high - ((high - low) / 2.0).min(0.5)
        } else {
            high
        };
        let id = self.first + number(self.columns.len());
        // The air over deep water is a place of its own, for one with the
        // breath to go up there.
        let air = (deep && !self.submerged(at.with_y(high))).then_some(high);
        let cell = cell_of(at);
        for (id, y) in (id..).zip([Some(kept), air].into_iter().flatten()) {
            self.columns.push(Column {
                cell,
                low,
                high,
                at: at.with_y(y),
                shores: Vec::new(),
            });
            self.cells.entry(cell).or_default().push(id);
        }
        Some(id)
    }

    /// A search sets out from the point `start`, at place `from`, to `goal`, at
    /// place `to`.
    pub fn sets_out(&mut self, (start, from): (Vec3, u32), (goal, to): (Vec3, u32)) {
        self.held.clear();
        self.last = None;
        if self.holds(from) {
            let up = self.column(from).at;
            let held = Held {
                under: self.dive(0.0, &[start, up]).0,
                first: self.submerged(start) && self.submerged(up),
            };
            if held.first && self.breath < f32::MAX {
                let air = match self.air {
                    Some(air) => air,
                    None => self.nearest_air(from, held.under),
                };
                self.air = Some(air);
                self.first_breath = if air > self.breath {
                    air * FARTHER
                } else {
                    self.breath
                };
            }
            self.held = HashMap::from([(from, held)]);
        }
        self.last = self.holds(to).then_some((to, goal));
    }

    /// How far it is to the nearest air for one who has come `under` with the
    /// head under to column `from`; without end where there is none.
    fn nearest_air(&mut self, from: u32, under: f32) -> f32 {
        self.first_breath = f32::INFINITY;
        let mut nearest = f32::INFINITY;
        let mut best = HashMap::from([(from, under)]);
        let mut open = BinaryHeap::from([Open(under, from)]);
        while let Some(Open(under, at)) = open.pop() {
            if under >= nearest || self.columns.len() >= MOST_COLUMNS / 2 {
                break;
            }
            if best[&at] < under {
                continue;
            }
            self.held.insert(at, Held { under, first: true });
            let place = self.column(at).at;
            for Stroke {
                to, entry, over, ..
            } in self.strokes(at)
            {
                let mut under = under;
                let way = [place, over[0], over[1], entry];
                let up = way.windows(2).any(|leg| {
                    under = self.dive(under, leg).1;
                    !self.submerged(leg[1])
                });
                if up {
                    nearest = nearest.min(under);
                } else if self.holds(to) && best.get(&to).is_none_or(|&known| under < known) {
                    best.insert(to, under);
                    open.push(Open(under, to));
                }
            }
        }
        nearest
    }

    /// How the breath goes on a way through `points` for one who has come
    /// `under` with the head under before it: how far that is at its end, and
    /// the farthest it gets on the way. Air counts where the way comes up to
    /// it at a point of its own, and a leg that has the head under anywhere
    /// counts whole.
    fn dive(&self, mut under: f32, points: &[Vec3]) -> (f32, f32) {
        let mut most = under;
        for leg in points.windows(2).filter(|leg| leg[0] != leg[1]) {
            if self.ducks(leg[0], leg[1]) {
                under += leg[0].distance(leg[1]);
                most = most.max(under);
            }
            if !self.submerged(leg[1]) {
                under = 0.0;
            }
        }
        (under, most)
    }

    /// Whether the head of one with the feet at `at` is under.
    fn submerged(&self, at: Vec3) -> bool {
        self.world.liquid_at(self.head(at)) == Some(Liquid::Water)
    }

    /// The column shore `index` leads to.
    fn lead(&mut self, index: u32) -> Option<u32> {
        if let Some(&to) = self.leads.get(&index) {
            return Some(to);
        }
        let shore = self.shores.all[index as usize];
        if self.doors && !shore.passes(&self.world, self.height) {
            return None;
        }
        let to = self.enter(shore.afloat)?;
        self.columns[(to - self.first) as usize].shores.push(index);
        self.leads.insert(index, to);
        Some(to)
    }

    /// The strokes off place `at` of the search.
    pub fn strokes(&mut self, at: u32) -> Vec<Stroke> {
        if self.holds(at) {
            self.swim(at)
        } else {
            self.wade(at)
        }
    }

    /// Into the water from polygon `at`.
    fn wade(&mut self, at: u32) -> Vec<Stroke> {
        let shores = self.beside.get(&at).cloned().unwrap_or_default();
        shores
            .into_iter()
            .filter_map(|index| {
                let to = self.lead(index)?;
                let Shore { stand, over, .. } = self.shores.all[index as usize];
                let entry = self.column(to).at;
                Some(Stroke {
                    to,
                    entry,
                    cost: (stand.distance(over) + over.distance(entry)) * STROKE_TOLL,
                    over: [stand, over],
                })
            })
            .collect()
    }

    /// From column `at` to those beside it, and to the shore.
    fn swim(&mut self, at: u32) -> Vec<Stroke> {
        // Those it meets on the way over to the columns beside it are among
        // its own shores then.
        let across = self.all_across(at);
        let from = self.column(at);
        let mut strokes: Vec<Stroke> = from
            .shores
            .iter()
            .map(|&index| self.shores.all[index as usize])
            .filter(|shore| shore.back)
            .map(|shore| Stroke {
                to: shore.polygon,
                entry: shore.stand,
                cost: from.at.distance(shore.stand) * STROKE_TOLL
                    + if shore.tight { TIGHT_TOLL } else { 0.0 },
                over: [from.at, shore.stand],
            })
            .collect();
        strokes.extend(across.iter().filter_map(|across| self.stroke(at, across)));
        strokes
    }

    /// The ways from column `at` over to those beside it.
    fn all_across(&mut self, at: u32) -> Arc<[Across]> {
        if let Some(known) = self.across.get(&at) {
            return Arc::clone(known);
        }
        let from = self.column(at).clone();
        let mut ways = Vec::new();
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            let cell = from.cell + IVec2::new(x, z);
            for index in self.unseen.remove(&cell).unwrap_or_default() {
                self.lead(index);
            }
            let known = self.cells.get(&cell).cloned().unwrap_or_default();
            let mut levels = Vec::new();
            for to in known.into_iter().filter(|&to| to != at) {
                let beside = self.column(to);
                levels.push((beside.low, beside.high));
                let (low, high) = (from.low.max(beside.low), from.high.min(beside.high));
                let place = beside.at;
                if let Some(y) = self.across(&from, place, (low, high), &[]) {
                    ways.push(self.way(&from, y, to));
                }
            }
            // What is not known of that cell yet: an opening of its own at any
            // height, though straight across alone at a corner.
            if (x, z) == (0, 0) {
                continue;
            }
            let window = if x == 0 || z == 0 {
                (from.low, from.high)
            } else {
                (from.at.y, from.at.y)
            };
            while let Some(y) = self.across(&from, middle(cell, from.at.y), window, &levels) {
                let Some(to) = self.enter(middle(cell, y)) else {
                    break;
                };
                let beside = self.column(to);
                levels.push((beside.low, beside.high));
                ways.push(self.way(&from, y, to));
            }
        }
        let ways: Arc<[Across]> = ways.into();
        self.across.insert(at, Arc::clone(&ways));
        ways
    }

    /// The way from column `from` over at height `y` to column `to`.
    fn way(&self, from: &Column, y: f32, to: u32) -> Across {
        let entry = self.column(to).at;
        let over = [from.level(y), entry.with_y(y)];
        let way = [from.at, over[0], over[1], entry];
        Across {
            to,
            over,
            length: way.windows(2).map(|leg| leg[0].distance(leg[1])).sum(),
            ducked: self.ducked(&way),
        }
    }

    /// A height within `window` at which the body gets across from column
    /// `from` to `place` in water, none of those in `known`: the one the way is
    /// kept at, or the highest.
    fn across(
        &self,
        from: &Column,
        place: Vec3,
        (low, high): (f32, f32),
        known: &[(f32, f32)],
    ) -> Option<f32> {
        if low > high {
            return None;
        }
        let probe = self.world.swim_probe(self.height);
        let liquids = self.world.liquids.as_ref()?;
        let gets = |y: f32| {
            let (a, b) = (from.level(y), place.with_y(y));
            liquids.liquid_at(b + probe) == Some(Liquid::Water)
                && (a == b
                    || liquids
                        .first_outside(a + probe, b + probe, Liquid::Water)
                        .is_none())
                && !self.burns(a, b)
                && clear(&self.world, self.height, a, b)
        };
        let new = |y: f32| {
            !known
                .iter()
                .any(|&(low, high)| (low - 0.1..=high + 0.1).contains(&y))
        };
        let kept = from.at.y.clamp(low, high);
        std::iter::once(kept)
            .chain(super::shares(high - low, OPENING).into_iter().map(|share| {
                // From the top down.
                high + (low - high) * share
            }))
            .find(|&y| new(y) && gets(y))
    }

    fn burns(&self, from: Vec3, to: Vec3) -> bool {
        let soles = Vec3::Y * SOLES;
        self.world
            .liquids
            .as_ref()
            .is_some_and(|liquids| liquids.passes_through(from + soles, to + soles, Liquid::Lava))
    }

    /// Whether the head is under anywhere on the way.
    fn ducks(&self, from: Vec3, to: Vec3) -> bool {
        let (from, to) = (self.head(from), self.head(to));
        self.world
            .liquids
            .as_ref()
            .is_some_and(|liquids| liquids.passes_through(from, to, Liquid::Water))
    }

    /// How far a way through `points` goes on legs that put the head under.
    fn ducked(&self, points: &[Vec3]) -> f32 {
        points
            .windows(2)
            .filter(|leg| leg[0] != leg[1] && self.ducks(leg[0], leg[1]))
            .map(|leg| leg[0].distance(leg[1]))
            .sum()
    }

    /// The stroke from column `at` by one of its ways over, where the breath
    /// lasts for it.
    fn stroke(&self, at: u32, across: &Across) -> Option<Stroke> {
        let Across { to, over, .. } = *across;
        let entry = self.column(to).at;
        let held = self.held.get(&at).copied().unwrap_or_default();
        let onward = self.last.filter(|&(last, _)| last == to);
        let (_, most) = self.dive(
            held.under,
            &[
                self.column(at).at,
                over[0],
                over[1],
                entry,
                onward.map_or(entry, |(_, goal)| goal),
            ],
        );
        let toll = if held.first { GASP_TOLL } else { UNDER_TOLL };
        (most <= self.lasts(held.first)).then_some(Stroke {
            to,
            entry,
            cost: across.length * STROKE_TOLL + across.ducked * toll,
            over,
        })
    }

    /// Notes that the best way to column `to` comes from `at` by `over`, to
    /// `entry`.
    pub fn came(&mut self, at: u32, to: u32, over: [Vec3; 2], entry: Vec3) {
        if !self.holds(to) {
            return;
        }
        let before = self.held.get(&at).copied().unwrap_or_default();
        let from = if self.holds(at) {
            self.column(at).at
        } else {
            over[0]
        };
        let held = Held {
            under: self.dive(before.under, &[from, over[0], over[1], entry]).0,
            first: before.first && self.submerged(entry),
        };
        self.held.insert(to, held);
    }

    /// The steps of a way from `start` to `goal`, with every run of strokes
    /// among them straightened and cut into the legs a swimmer keeps to. None
    /// where that has the head under for longer than the breath lasts: this is
    /// the one place that answers for it, whatever made the way.
    pub fn straightened(
        &self,
        start: Vec3,
        goal: Vec3,
        steps: Vec<Crossing>,
    ) -> Option<Vec<Crossing>> {
        let wet = |at| self.world.in_swimmable_water(at, self.height);
        let mut way = Vec::new();
        let mut run = if matches!(steps.first(), None | Some(Crossing::Swim { .. })) && wet(start) {
            vec![start]
        } else {
            Vec::new()
        };
        let ends_wet = matches!(steps.last(), None | Some(Crossing::Swim { .. })) && wet(goal);
        for step in steps {
            if let Crossing::Swim { from, over, to } = step {
                run.extend([from, over[0], over[1], to]);
            } else {
                way.extend(self.legs(std::mem::take(&mut run)));
                way.push(step);
            }
        }
        if ends_wet {
            run.push(goal);
        }
        way.extend(self.legs(run));
        self.breathes(start, &way).then_some(way)
    }

    /// How far the swimmer may go with the head under in one go, `first` before
    /// they first come up.
    const fn lasts(&self, first: bool) -> f32 {
        if first {
            self.first_breath
        } else {
            self.breath
        }
    }

    /// Whether the breath lasts for `way` from `start`.
    fn breathes(&self, start: Vec3, way: &[Crossing]) -> bool {
        let mut under = 0.0;
        let mut first = self.submerged(start);
        way.iter().all(|step| {
            let Crossing::Ground {
                passage: Some(Passage::Swim),
                start,
                end,
            } = *step
            else {
                (under, first) = (0.0, false);
                return true;
            };
            let (left, most) = self.dive(under, &[start, end]);
            let lasts = most <= self.lasts(first) + ROUNDING;
            under = left;
            first &= self.submerged(end);
            lasts
        })
    }

    /// The legs of one run of strokes through `points`.
    fn legs(&self, mut points: Vec<Vec3>) -> Vec<Crossing> {
        points.dedup_by(|a, b| a.distance_squared(*b) < 1e-4);
        // The breath along the way as it was found, to each point.
        let mut found = vec![(0.0, 0.0)];
        for leg in points.windows(2) {
            let (under, _) = found[found.len() - 1];
            found.push(self.dive(under, leg));
        }
        let mut legs = Vec::new();
        let (mut at, mut under) = (0, 0.0);
        while at + 1 < points.len() {
            // Farther and farther on, while the straight way holds. A swimmer
            // gets to every point it keeps with the breath the way found left
            // them there, or more, and on the way there never holds it for
            // longer: so what the search answered for still holds.
            let (mut next, mut ahead) = (at + 1, 1);
            while next + ahead < points.len() {
                let farther = next + ahead;
                let (left, most) = self.dive(under, &[points[at], points[farther]]);
                let longest = found[at + 1..=farther]
                    .iter()
                    .map(|&(_, most)| most)
                    .fold(0.0, f32::max);
                let lasts =
                    left <= found[farther].0 + ROUNDING / 2.0 && most <= longest + ROUNDING / 2.0;
                if lasts
                    && self
                        .world
                        .swims_straight(points[at], points[farther], self.height)
                {
                    (next, ahead) = (farther, ahead * 2);
                } else if ahead > 1 {
                    ahead = 1;
                } else {
                    break;
                }
            }
            let (from, to) = (points[at], points[next]);
            (under, _) = self.dive(under, &[from, to]);
            let shares = super::shares(from.distance(to), LONGEST);
            legs.extend(shares.windows(2).map(|share| Crossing::Ground {
                passage: Some(Passage::Swim),
                start: from.lerp(to, share[0]),
                end: from.lerp(to, share[1]),
            }));
            at = next;
        }
        legs
    }
}
