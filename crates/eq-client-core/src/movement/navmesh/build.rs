//! Building the polygons: the zone is cut into square tiles, each tile's
//! polygons are built on their own, and the tiles are joined where their
//! border edges meet. Open ground is one polygon as it lies ([`plain`]); a
//! tile with anything on it is cut in four, down to small squares, and only
//! the squares that hold something are measured by rerecast.

use super::holes::{Merged, merge_holes};
use super::plain::{Layer, Square, layers};
use super::{Fits, Link, Polygon, Settings};
use crate::movement::liquids::submerged_in;
use crate::movement::{CollisionWorld, Liquids};
use glam::{UVec3, Vec3A};
use glam::{Vec2, Vec3};
use rerecast::{AreaType, HeightfieldBuilder, PolygonNavmesh, RegionId, TriMesh};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How a build went.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuildReport {
    /// Tiles with any triangles.
    pub tiles: usize,
    /// Squares measured cell by cell, the rest being open ground.
    pub measured: usize,
    /// Tiles that made polygons.
    pub tiles_with_polygons: usize,
    /// Tiles rerecast refused; each leaves a hole in the mesh.
    pub refused: Vec<RefusedTile>,
    /// Holes in regions, round solids standing in them, joined to their
    /// regions' outlines before the polygons are cut.
    pub merged_holes: usize,
    /// Holes no bridge to their outline was found for; a tile with one is
    /// refused.
    pub failed_hole_merges: usize,
    /// Triangles left out of at least one tile for lying wholly under the
    /// tallest heightfield rerecast can hold below the rest of the tile.
    /// The walker still collides with them; only the mesh leaves them out.
    pub deep_triangles: usize,
    /// Each build thread's tiles and the time it spent building them.
    pub threads: Vec<(usize, Duration)>,
    /// Short walks found between pieces of floor that share no edge.
    pub seams: usize,
    /// Ways off ledges found.
    pub drop_links: usize,
    /// The ways up ledges.
    pub climbs: usize,
    /// Ways up ladders, one way each.
    pub ladders: usize,
    /// Stretches of outline whose seams or drops were refused for a panic.
    pub refused_stretches: usize,
    /// The search for both.
    pub drop_elapsed: Duration,
    /// The whole build.
    pub elapsed: Duration,
}

/// A tile rerecast refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedTile {
    /// The tile's column and row from the zone's low corner.
    pub tile: (i32, i32),
    /// The step that refused it: heightfield, rasterize, compact, regions or
    /// polygons.
    pub step: &'static str,
    /// rerecast's own error text.
    pub reason: String,
}

impl BuildReport {
    /// Refused tiles counted by step and reason, with the numbers in the
    /// reason masked so like refusals count together.
    #[must_use]
    pub fn refusals_by_reason(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for refused in &self.refused {
            let reason: String = refused
                .reason
                .chars()
                .map(|c| if c.is_ascii_digit() { '#' } else { c })
                .collect();
            *counts
                .entry(format!("{}: {reason}", refused.step))
                .or_default() += 1;
        }
        counts
    }
}

/// A tile's polygon before the tiles are joined.
struct Tiled {
    polygon: Polygon,
    /// Border edges of its square not yet joined: (side, a, b).
    open: Vec<(u8, Vec3, Vec3)>,
    place: Place,
}

/// A square of a tile: its low corner and its side, in the smallest squares a
/// tile is cut to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    x: i32,
    z: i32,
    side: i32,
}

/// A side of the smallest square a tile is cut to, at least, in world units.
/// A smaller one would be mostly the border every square is measured with.
const SMALLEST: f32 = 12.0;

/// How a square of a tile is to be built, or some of what lies over it.
enum Planned {
    /// Open ground, one polygon.
    Plain([Vec3; 4]),
    /// Measured by rerecast, these triangles of it.
    Measured(Vec<u32>),
}

/// What a square of a tile came to.
enum Built {
    /// Open ground, one polygon.
    Plain([Vec3; 4]),
    /// Measured by rerecast.
    Measured(TileResult),
}

/// A tile's polygons and how its holes merged, or the step that refused it
/// and why.
pub(super) type TileResult = Result<(PolygonNavmesh, Merged), (&'static str, String)>;
/// An edge's two ends.
type Edge = (Vec3, Vec3);
/// A line squares meet along: across x or not, which it is, and the tile
/// along it, all in the smallest squares but the last.
type Line = (bool, i32, i32);

/// Builds the polygons over `triangles` on `threads` threads, joined across
/// tiles, leaving out floor where the tallest size would be under water or
/// in lava in `world`, the zone's own world, when there is one; None when
/// `cancelled` turns true before the last tile is built. It is asked before
/// each tile.
pub(super) fn polygons(
    triangles: &[[[f32; 3]; 3]],
    world: Option<&CollisionWorld>,
    settings: &Settings,
    threads: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<(Vec<Polygon>, BuildReport)> {
    polygons_with(
        triangles,
        settings,
        threads,
        cancelled,
        &|low, high| {
            world.is_some_and(|world| {
                let high = high + Vec3::Y * settings.sizes[2];
                world.liquids_within(low, high).is_some()
            })
        },
        &|triangles, indices, min, max, border, settings| {
            build_tile(triangles, indices, min, max, border, settings, world)
        },
    )
}

/// Builds one tile: the triangles at `indices`, in the box from `min` to
/// `max` with a `border` of voxels.
pub(super) type TileBuilder<'a> =
    dyn Fn(&[[[f32; 3]; 3]], &[u32], Vec3, Vec3, u16, &Settings) -> TileResult + Sync + 'a;

/// Whether any water or lava lies in a box.
pub(super) type Wet<'a> = dyn Fn(Vec3, Vec3) -> bool + Sync + 'a;

/// How a zone is cut into squares, and what builds them.
struct Grid<'a> {
    triangles: &'a [[[f32; 3]; 3]],
    settings: &'a Settings,
    /// The low corner of the first tile.
    low: Vec3,
    /// The smallest squares' side, and how many go along a tile's.
    small: f32,
    cuts: i32,
    /// The border a square is measured with, in cells and in units.
    border: u16,
    pad: f32,
    wet: &'a Wet<'a>,
    builder: &'a TileBuilder<'a>,
}

impl<'a> Grid<'a> {
    fn new(
        (triangles, settings): (&'a [[[f32; 3]; 3]], &'a Settings),
        (low, tile_cells, border): (Vec3, u16, u16),
        (wet, builder): (&'a Wet<'a>, &'a TileBuilder<'a>),
    ) -> Self {
        let cells = |cuts: u8| f32::from(tile_cells / u16::from(cuts)) * settings.cell_size;
        // A square is a whole number of cells, as a tile is.
        let cuts = [4_u8, 2]
            .into_iter()
            .find(|&cuts| tile_cells.is_multiple_of(cuts.into()) && cells(cuts) >= SMALLEST)
            .unwrap_or(1);
        Self {
            triangles,
            settings,
            low,
            small: cells(cuts),
            cuts: cuts.into(),
            border,
            pad: f32::from(border) * settings.cell_size,
            wet,
            builder,
        }
    }

    fn square(&self, place: Place) -> Square {
        #[allow(clippy::cast_precision_loss)] // Squares are few along a zone.
        let at = |i: i32| i as f32 * self.small;
        let low = Vec2::new(self.low.x, self.low.z);
        Square {
            low: low + Vec2::new(at(place.x), at(place.z)),
            high: low + Vec2::new(at(place.x + place.side), at(place.z + place.side)),
        }
    }

    /// Builds a tile, and gives the triangles left out for lying too far
    /// under a square.
    fn tile(&self, (x, z): (i32, i32), indices: &[u32]) -> (Vec<(Place, Built)>, Vec<u32>) {
        let whole = Place {
            x: x * self.cuts,
            z: z * self.cuts,
            side: self.cuts,
        };
        let mut deep = Vec::new();
        let squares = self
            .plan(indices, whole)
            .into_iter()
            .map(|(place, planned)| {
                let built = match planned {
                    Planned::Plain(polygon) => Built::Plain(polygon),
                    Planned::Measured(own) => Built::Measured(self.measure(&own, place, &mut deep)),
                };
                (place, built)
            })
            .collect();
        (squares, deep)
    }

    /// A square and the border it is measured with, and the ground over them.
    fn layers(&self, indices: &[u32], place: Place) -> (Square, Vec<Layer>) {
        let wide = self.square(place).widened(self.pad);
        let own: Vec<u32> = indices
            .iter()
            .copied()
            .filter(|&i| wide.meets(&self.triangles[i as usize]))
            .collect();
        // Room for the tallest size, and a cell over for the rounding.
        let room = self.settings.clearance(2) + self.settings.cell_height;
        let mut layers = layers(self.triangles, &own, wide, room);
        layers.retain(|layer| layer.has_floor(self.triangles, self.settings.floor_normal_y));
        (wide, layers)
    }

    /// The squares to build a tile's `place` by: those of open ground with
    /// their polygon, and those to measure with the triangles to measure
    /// there. Layers are told from one another, so that open ground stays so
    /// over a cave. Where no quarter of a square has open ground, the square is
    /// measured whole.
    fn plan(&self, indices: &[u32], place: Place) -> Vec<(Place, Planned)> {
        let (wide, layers) = self.layers(indices, place);
        let mut plan = Vec::new();
        let mut rest = Vec::new();
        for layer in layers {
            match self.plain(&layer, wide, place) {
                Some(polygon) => plan.push((place, Planned::Plain(polygon))),
                None => rest.extend(layer.own),
            }
        }
        if rest.is_empty() {
            return plan;
        }
        if place.side > 1 {
            let side = place.side / 2;
            let cut: Vec<_> = [(0, 0), (0, side), (side, 0), (side, side)]
                .into_iter()
                .flat_map(|(x, z)| {
                    let quarter = Place {
                        x: place.x + x,
                        z: place.z + z,
                        side,
                    };
                    self.plan(&rest, quarter)
                })
                .collect();
            if cut.iter().any(|(_, way)| matches!(way, Planned::Plain(_))) {
                plan.extend(cut);
                return plan;
            }
        }
        // In the zone's order, so that one build is like another.
        rest.sort_unstable();
        plan.push((place, Planned::Measured(rest)));
        plan
    }

    /// The polygon of a layer that is open ground.
    fn plain(&self, layer: &Layer, wide: Square, place: Place) -> Option<[Vec3; 4]> {
        let sheet = layer.sheet(self.triangles, wide, self.settings.floor_normal_y)?;
        let polygon = sheet.polygon(self.square(place), place.side == 1)?;
        let (bottom, top) = sheet.span();
        let low = Vec3::new(wide.low.x, bottom - 1.0, wide.low.y);
        let high = Vec3::new(wide.high.x, top + 1.0, wide.high.y);
        (!(self.wet)(low, high)).then_some(polygon)
    }

    /// Measures the triangles at `own` over a square cell by cell, and adds
    /// those left out for lying too far under it to `deep`.
    fn measure(&self, own: &[u32], place: Place, deep: &mut Vec<u32>) -> TileResult {
        let wide = self.square(place).widened(self.pad);
        let (bottom, top, kept, under) =
            tile_heights(self.triangles, own, self.low.y - 1.0, self.settings);
        deep.extend(under);
        let min = Vec3::new(wide.low.x, bottom, wide.low.y);
        let max = Vec3::new(wide.high.x, top, wide.high.y);
        // A square rerecast panics on is refused like one it reports an
        // error for, and the build goes on.
        std::panic::catch_unwind(AssertUnwindSafe(|| {
            (self.builder)(self.triangles, &kept, min, max, self.border, self.settings)
        }))
        .unwrap_or_else(|panic| Err(("panic", panic_message(&*panic))))
    }
}

/// [`polygons`], with each square that needs measuring built by
/// `tile_builder`, and `wet` telling whether a box holds water or lava.
pub(super) fn polygons_with(
    triangles: &[[[f32; 3]; 3]],
    settings: &Settings,
    threads: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
    wet: &Wet<'_>,
    tile_builder: &TileBuilder<'_>,
) -> Option<(Vec<Polygon>, BuildReport)> {
    let started = Instant::now();
    let (low, high) = triangles.iter().flatten().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(low, high), p| {
            (
                low.min(Vec3::from_array(*p)),
                high.max(Vec3::from_array(*p)),
            )
        },
    );
    let cs = settings.cell_size;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let tile_cells = (settings.tile / cs).round().max(8.0) as u16;
    let tile = f32::from(tile_cells) * cs;
    let low = on_world_grid(low, tile);
    let border = walkable_radius(settings) + 3;
    let pad = f32::from(border) * cs;
    #[allow(clippy::cast_possible_truncation)]
    let (tiles_x, tiles_z) = (
        ((high.x - low.x) / tile).ceil().max(1.0) as i32,
        ((high.z - low.z) / tile).ceil().max(1.0) as i32,
    );
    let jobs = bucket(triangles, low, tile, pad, (tiles_x, tiles_z));
    let grid = Grid::new(
        (triangles, settings),
        (low, tile_cells, border),
        (wet, tile_builder),
    );
    let threads = threads.max(1);
    // Tiles differ widely in cost, so each thread takes the next tile from a
    // shared counter rather than a fixed share.
    let next = AtomicUsize::new(0);
    let mut built: Vec<Option<Vec<_>>> = (0..jobs.len()).map(|_| None).collect();
    let mut report = BuildReport {
        tiles: jobs.len(),
        ..BuildReport::default()
    };
    let mut deep_triangles = BTreeSet::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut busy = Duration::ZERO;
                    let mut done = Vec::new();
                    while !cancelled() {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((tile, indices)) = jobs.get(i) else {
                            break;
                        };
                        let began = Instant::now();
                        let (squares, deep) = grid.tile(*tile, indices);
                        done.push((i, squares, deep));
                        busy += began.elapsed();
                    }
                    (done, busy)
                })
            })
            .collect();
        for handle in handles {
            // Tile panics are caught above, so a thread panics only on a
            // bug here; pass it on.
            let (done, busy) = handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            report.threads.push((done.len(), busy));
            for (i, result, deep) in done {
                built[i] = Some(result);
                deep_triangles.extend(deep);
            }
        }
    });
    report.deep_triangles = deep_triangles.len();
    // A tile left unbuilt means the build was cancelled.
    let built: Option<Vec<_>> = built.into_iter().collect();
    let built_tiles = jobs.into_iter().map(|(tile, _)| tile).zip(built?);
    let polygons = join_squares(
        squares(built_tiles, &mut report),
        settings.cell_height * 4.0 + settings.climb,
        grid.cuts,
    );
    report.elapsed = started.elapsed();
    Some((polygons, report))
}

/// Every built square's polygons, with what became of each tile put in
/// `report`.
fn squares(
    built: impl Iterator<Item = ((i32, i32), Vec<(Place, Built)>)>,
    report: &mut BuildReport,
) -> Vec<Tiled> {
    let mut tiled = Vec::new();
    for (tile, squares) in built {
        let before = tiled.len();
        for (place, square) in squares {
            match square {
                Built::Plain(corners) => tiled.push(open_ground(corners, place)),
                Built::Measured(Ok((mesh, merged))) => {
                    report.measured += 1;
                    report.merged_holes += merged.holes;
                    report.failed_hole_merges += merged.failed;
                    append_square(&mut tiled, &mesh, place);
                }
                Built::Measured(Err((step, reason))) => {
                    report.measured += 1;
                    report.refused.push(RefusedTile { tile, step, reason });
                }
            }
        }
        report.tiles_with_polygons += usize::from(tiled.len() > before);
    }
    tiled
}

/// `low` moved down across to the world's grid of `tile`-wide tiles, so a
/// tile's box depends on where it is, not on how far the zone's solids reach.
fn on_world_grid(low: Vec3, tile: f32) -> Vec3 {
    Vec3::new(
        (low.x / tile).floor() * tile,
        low.y,
        (low.z / tile).floor() * tile,
    )
}

/// Each triangle's index under every tile its bounds, widened by `pad`,
/// touch; ordered by tile so a build is the same on any thread count.
fn bucket(
    triangles: &[[[f32; 3]; 3]],
    low: Vec3,
    tile: f32,
    pad: f32,
    (tiles_x, tiles_z): (i32, i32),
) -> Vec<((i32, i32), Vec<u32>)> {
    let mut buckets: BTreeMap<(i32, i32), Vec<u32>> = BTreeMap::new();
    for (i, triangle) in triangles.iter().enumerate() {
        let (min, max) = triangle.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(min, max), p| {
                (
                    min.min(Vec2::new(p[0], p[2])),
                    max.max(Vec2::new(p[0], p[2])),
                )
            },
        );
        #[allow(clippy::cast_possible_truncation)]
        let cell = |v: f32, base: f32| ((v - base) / tile).floor() as i32;
        for tx in cell(min.x - pad, low.x).max(0)..=cell(max.x + pad, low.x).min(tiles_x - 1) {
            for tz in cell(min.y - pad, low.z).max(0)..=cell(max.y + pad, low.z).min(tiles_z - 1) {
                #[allow(clippy::cast_possible_truncation)] // Triangles are counted in u32.
                buckets.entry((tx, tz)).or_default().push(i as u32);
            }
        }
    }
    buckets.into_iter().collect()
}

/// A tile's heightfield bottom and top, the triangles it is built over and
/// those it leaves out. It spans its own triangles' heights, from a cell
/// under the lowest to the walker's height and a unit over the highest, so
/// a zone's height adds nothing to a tile's. Its bottom stays on the cell
/// grid that starts at `base`, so a tile's cells lie where a heightfield
/// spanning the whole zone puts them. A tile taller than rerecast's tallest
/// span is built over its top that tall, and leaves out the triangles
/// wholly under it.
fn tile_heights<'a>(
    triangles: &[[[f32; 3]; 3]],
    indices: &'a [u32],
    base: f32,
    settings: &Settings,
) -> (f32, f32, Cow<'a, [u32]>, Vec<u32>) {
    let ch = settings.cell_height;
    let (lowest, highest) = indices
        .iter()
        .flat_map(|&i| triangles[i as usize])
        .fold((f32::MAX, f32::MIN), |(low, high), p| {
            (low.min(p[1]), high.max(p[1]))
        });
    let top = highest + settings.clearance(0) + 1.0;
    // Spans count cells in 16 bits; two short of the most keeps a span
    // started at the top inside them after rounding.
    let tallest = f32::from(u16::MAX - 2) * ch;
    let on_grid = |y: f32| base + ((y - base) / ch).floor() * ch;
    let bottom = on_grid(lowest - 1.0);
    if top - bottom <= tallest {
        return (bottom, top, Cow::Borrowed(indices), Vec::new());
    }
    let bottom = on_grid(top - tallest) + ch;
    let (kept, deep): (Vec<u32>, Vec<u32>) = indices
        .iter()
        .partition(|&&i| triangles[i as usize].iter().any(|p| p[1] >= bottom));
    (bottom, top, Cow::Owned(kept), deep)
}

/// A panic's message, as `panic!` gives it.
fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no message".to_owned())
}

/// The walker's radius in voxels.
fn walkable_radius(settings: &Settings) -> u16 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let radius = (settings.radius / settings.cell_size).ceil() as u16;
    radius
}

pub(super) fn build_tile(
    triangles: &[[[f32; 3]; 3]],
    indices: &[u32],
    min: Vec3,
    max: Vec3,
    border: u16,
    settings: &Settings,
    world: Option<&CollisionWorld>,
) -> TileResult {
    let mut contours = tile_contours(triangles, indices, min, max, border, settings, world)?;
    let merged = merge_holes(&mut contours);
    contours
        .into_polygon_mesh(6)
        .map(|mesh| (mesh, merged))
        .map_err(refused("polygons"))
}

/// The step that refused a tile, with rerecast's error.
fn refused<E: std::fmt::Display>(step: &'static str) -> impl Fn(E) -> (&'static str, String) {
    move |error| (step, error.to_string())
}

/// A tile's regions' outlines, as rerecast traces them, before their holes
/// are merged.
pub(super) fn tile_contours(
    triangles: &[[[f32; 3]; 3]],
    indices: &[u32],
    min: Vec3,
    max: Vec3,
    border: u16,
    settings: &Settings,
    world: Option<&CollisionWorld>,
) -> Result<rerecast::ContourSet, (&'static str, String)> {
    let (cs, ch) = (settings.cell_size, settings.cell_height);
    let mut trimesh = TriMesh::default();
    for &i in indices {
        #[allow(clippy::cast_possible_truncation)] // Three per triangle, counted in u32.
        let base = trimesh.vertices.len() as u32;
        let [a, b, c] = triangles[i as usize].map(Vec3A::from_array);
        // The walker stands on a triangle whichever way it was wound, so
        // each is turned to face up before rerecast judges its slope.
        let up = (b - a).cross(c - a).y >= 0.0;
        trimesh
            .vertices
            .extend(if up { [a, b, c] } else { [a, c, b] });
        trimesh.indices.push(UVec3::new(base, base + 1, base + 2));
        trimesh.area_types.push(AreaType::NOT_WALKABLE);
    }
    trimesh.mark_walkable_triangles(settings.floor_normal_y.acos());
    let mut heightfield = HeightfieldBuilder {
        aabb: rerecast::Aabb3d {
            min: glam::Vec3::from_array(min.to_array()),
            max: glam::Vec3::from_array(max.to_array()),
        },
        cell_size: cs,
        cell_height: ch,
    }
    .build()
    .map_err(refused("heightfield"))?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (walkable_height, walkable_climb) = (
        (settings.clearance(0) / ch).ceil() as u16,
        (settings.climb / ch).floor() as u16,
    );
    let radius = walkable_radius(settings);
    heightfield
        .rasterize_triangles(&trimesh, walkable_climb)
        .map_err(refused("rasterize"))?;
    heightfield.filter_low_hanging_walkable_obstacles(walkable_climb);
    heightfield.filter_ledge_spans(walkable_height, walkable_climb);
    heightfield.filter_walkable_low_height_spans(walkable_height);
    let mut compact = heightfield
        .into_compact(walkable_height, walkable_climb)
        .map_err(refused("compact"))?;
    tag_sizes(&mut compact, settings)?;
    // Only the liquids in the tile, up to the tallest size's head over its
    // highest floor, are asked about; a tile with none asks nothing.
    if let Some(liquids) =
        world.and_then(|world| world.liquids_within(min, max + Vec3::Y * settings.sizes[2]))
    {
        leave_out_drowned(&mut compact, &*liquids, settings);
    }
    keep_sizes_apart(&mut compact, radius);
    compact.erode_walkable_area(radius);
    compact.build_distance_field();
    compact
        .build_regions(border, 8 * 8, 20 * 20)
        .map_err(refused("regions"))?;
    Ok(compact.build_contours(1.3, radius * 8, rerecast::BuildContoursFlags::default()))
}

/// Takes from each walkable span the sizes that, standing on it at the
/// middle of its cell, would be under water or in lava in `liquids`, the
/// zone's world's within the tile: the walker's own guard refuses every step
/// there. A size's height stands for its walkers', who are no shorter.
fn leave_out_drowned(
    compact: &mut rerecast::CompactHeightfield,
    liquids: &dyn Liquids,
    settings: &Settings,
) {
    let (cs, ch, min) = (compact.cell_size, compact.cell_height, compact.aabb.min);
    for z in 0..compact.height {
        for x in 0..compact.width {
            let cell = compact.cell_at(x, z);
            let spans = cell.index() as usize..cell.index() as usize + usize::from(cell.count());
            for i in spans {
                let feet = Vec3::new(
                    min.x + (f32::from(x) + 0.5) * cs,
                    min.y + f32::from(compact.spans[i].y) * ch,
                    min.z + (f32::from(z) + 0.5) * cs,
                );
                for (size, &height) in settings.sizes.iter().enumerate() {
                    let bit = 1 << size;
                    if compact.areas[i].0 & bit != 0 && submerged_in(liquids, feet, height) {
                        compact.areas[i].0 &= !bit;
                    }
                }
            }
        }
    }
}

/// Tags each walkable span with the sizes its headroom fits, as [`Fits`]
/// keeps them; an area of none is not walkable. Regions, and so polygons,
/// never cross a change of tag.
fn tag_sizes(
    compact: &mut rerecast::CompactHeightfield,
    settings: &Settings,
) -> Result<(), (&'static str, String)> {
    let ch = settings.cell_height;
    // A span's headroom is kept in a byte of cell heights; open sky and any
    // gap above the byte read as its top.
    let cap = f32::from(u8::MAX) * ch;
    if settings.clearance(2) >= cap {
        return Err((
            "sizes",
            format!(
                "the tallest size {}'s clearance {} is over the headroom cap {cap}",
                settings.sizes[2],
                settings.clearance(2)
            ),
        ));
    }
    for (span, area) in compact.spans.iter().zip(compact.areas.iter_mut()) {
        if !area.is_walkable() {
            continue;
        }
        let headroom = f32::from(span.height()) * ch;
        // The build's own height filter leaves only spans the shortest fits.
        *area = AreaType((1..settings.sizes.len()).fold(1, |fits, size| {
            fits | u8::from(headroom >= settings.clearance(size)) << size
        }));
    }
    Ok(())
}

/// Narrows each size's floor away from where it no longer fits by the
/// walker's `radius`, as a plain build at that size erodes it from a low
/// ceiling: a walker standing on a size's floor keeps its whole width out
/// from under a ceiling too low for it, and as far from water too deep. For
/// each size, the spans it doesn't fit are treated as walls, rerecast's own
/// erosion runs, and what it takes that size loses.
fn keep_sizes_apart(compact: &mut rerecast::CompactHeightfield, radius: u16) {
    let mut tags = compact.areas.clone();
    let walkable = |tag: &&AreaType| tag.is_walkable();
    for bit in [0b100_u8, 0b010, 0b001] {
        // One that fits wherever any does has nothing to keep from.
        if tags.iter().filter(walkable).all(|tag| tag.0 & bit != 0) {
            continue;
        }
        for (area, tag) in compact.areas.iter_mut().zip(&tags) {
            *area = if tag.0 & bit == 0 {
                AreaType::NOT_WALKABLE
            } else {
                *tag
            };
        }
        compact.erode_walkable_area(radius);
        for (tag, area) in tags.iter_mut().zip(&compact.areas) {
            if !area.is_walkable() {
                tag.0 &= !bit;
            }
        }
    }
    compact.areas = tags;
}

/// A square of open ground: one polygon, all its edges its square's border.
/// The sky over it leaves room for every size.
fn open_ground(corners: [Vec3; 4], place: Place) -> Tiled {
    let [a, b, c, d] = corners;
    Tiled {
        polygon: Polygon {
            vertices: corners.to_vec(),
            links: Vec::new(),
            fits: Fits::ALL,
        },
        open: vec![(0, a, b), (1, b, c), (2, c, d), (3, d, a)],
        place,
    }
}

/// Adds a measured square's polygons, in world units, with links inside the
/// square and its border edges left open for [`join_squares`].
fn append_square(tiled: &mut Vec<Tiled>, mesh: &PolygonNavmesh, place: Place) {
    let nvp = mesh.max_vertices_per_polygon as usize;
    let world = |i: u16| {
        let v = mesh.vertices[i as usize];
        Vec3::new(
            mesh.aabb.min.x + f32::from(v.x) * mesh.cell_size,
            mesh.aabb.min.y + f32::from(v.y) * mesh.cell_height,
            mesh.aabb.min.z + f32::from(v.z) * mesh.cell_size,
        )
    };
    #[allow(clippy::cast_possible_truncation)] // Polygons are counted in u32.
    let base = tiled.len() as u32;
    for p in 0..mesh.polygon_count() {
        let indices: Vec<u16> = mesh.polygons[p * nvp..(p + 1) * nvp]
            .iter()
            .take_while(|&&i| i != PolygonNavmesh::NO_INDEX)
            .copied()
            .collect();
        let vertices: Vec<Vec3> = indices.iter().map(|&i| world(i)).collect();
        let mut links = Vec::new();
        let mut open = Vec::new();
        for j in 0..indices.len() {
            let (a, b) = (vertices[j], vertices[(j + 1) % indices.len()]);
            let neighbor = mesh.polygon_neighbors[p * nvp + j];
            if neighbor == PolygonNavmesh::NO_CONNECTION {
                continue;
            }
            if neighbor & RegionId::BORDER_REGION.bits() != 0 {
                // The low two bits name the square's side the edge lies on.
                open.push(((neighbor & 0x3) as u8, a, b));
            } else {
                links.push(Link {
                    to: base + u32::from(neighbor),
                    a,
                    b,
                });
            }
        }
        tiled.push(Tiled {
            polygon: Polygon {
                vertices,
                links,
                // As `tag_sizes` sets the areas.
                fits: Fits::read(*mesh.areas[p]).unwrap_or(Fits::ALL),
            },
            open,
            place,
        });
    }
}

/// Joins squares where a border edge of one overlaps the facing border edge of
/// its neighbour within `tolerance` in height. A tile is `cuts` of the
/// smallest squares along.
fn join_squares(mut tiled: Vec<Tiled>, tolerance: f32, cuts: i32) -> Vec<Polygon> {
    // The edges on either side of each line: of the squares at its low side
    // and of those at its high side.
    let mut meeting: BTreeMap<Line, [Vec<(u32, Edge)>; 2]> = BTreeMap::new();
    for (i, polygon) in tiled.iter().enumerate() {
        let Place { x, z, side } = polygon.place;
        for &(facing, a, b) in &polygon.open {
            // Sides: 0 at low x, 1 at high z, 2 at high x, 3 at low z.
            let (line, high) = match facing {
                0 => ((true, x, z.div_euclid(cuts)), 1),
                1 => ((false, z + side, x.div_euclid(cuts)), 0),
                2 => ((true, x + side, z.div_euclid(cuts)), 0),
                _ => ((false, z, x.div_euclid(cuts)), 1),
            };
            #[allow(clippy::cast_possible_truncation)] // Polygons are counted in u32.
            meeting.entry(line).or_default()[high].push((i as u32, (a, b)));
        }
    }
    let mut links: Vec<(u32, Link)> = Vec::new();
    for (((across_x, ..), sides), own) in meeting.iter().flat_map(|line| [(line, 0), (line, 1)]) {
        let (edges, theirs) = (&sides[own], &sides[1 - own]);
        // Along the shared line: z for the x sides, x for the z sides.
        let along = |v: Vec3| if *across_x { v.z } else { v.x };
        let at = |p: Vec3, q: Vec3, t: f32| {
            let span = along(q) - along(p);
            if span.abs() < f32::EPSILON {
                p
            } else {
                p.lerp(q, (t - along(p)) / span)
            }
        };
        for &(mine, (a, b)) in edges {
            let (lo, hi) = (along(a).min(along(b)), along(a).max(along(b)));
            for &(their, (c, d)) in theirs {
                let (start, end) = (
                    lo.max(along(c).min(along(d))),
                    hi.min(along(c).max(along(d))),
                );
                if end - start < 0.01 {
                    continue;
                }
                let (m0, m1) = (at(a, b, start), at(a, b, end));
                let (t0, t1) = (at(c, d, start), at(c, d, end));
                if (m0.y - t0.y).abs() > tolerance || (m1.y - t1.y).abs() > tolerance {
                    continue;
                }
                links.push((
                    mine,
                    Link {
                        to: their,
                        a: m0,
                        b: m1,
                    },
                ));
            }
        }
    }
    for (from, link) in links {
        tiled[from as usize].polygon.links.push(link);
    }
    tiled.into_iter().map(|t| t.polygon).collect()
}
