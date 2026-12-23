//! Where a zone draws the tops of its water and lava.
//!
//! A zone's regions, which movement goes by, end up to a unit above or below
//! the sheets it draws. The view goes by the sheets.
use super::level_corners;
use crate::scene_collision::{Collision, triangle_height_at};
use bevy::{ecs::system::SystemParam, prelude::*};
use eq_client_assets::{
    TerrainMaterial, ZonePrimitive,
    regions::{Liquid, RegionKind},
};
use std::collections::HashMap;

/// How far from a sheet the same liquid's region may end, and its other side
/// be drawn. In the 124 zones that draw any, all but a few small pieces lie
/// within 1.07.
const APART: f32 = 1.25;

/// The edge of a [`Sheets`] cell.
const CELL: f32 = 256.0;

/// The sheets a zone draws the tops of its liquids as, seen from above, by
/// the cells of the ground they lie over.
#[derive(Resource, Default)]
pub struct Sheets {
    triangles: Vec<[Vec3; 3]>,
    cells: HashMap<IVec2, Vec<usize>>,
}

fn cell(at: Vec3) -> IVec2 {
    (at.xz() / CELL).floor().as_ivec2()
}

impl Sheets {
    /// The sheets of the primitives that `liquids` (from
    /// [`super::surface_liquids`]) says are the top of one, their under
    /// sides brought to the height of the upper.
    ///
    /// A zone draws most tops twice, facing up and down, and in some the
    /// sheet that faces down hangs lower: up to 1.07 under the sea of Erud's
    /// Crossing. An eye between the two is behind both and sees no water at
    /// all, so here they meet (labelled departure `water-sides-meet`).
    pub fn join(
        primitives: &mut [ZonePrimitive],
        materials: &[TerrainMaterial],
        liquids: &[Option<Liquid>],
    ) -> Self {
        let mut sheets = Self::default();
        let mut under = Vec::new();
        for (index, liquid) in liquids.iter().enumerate() {
            if liquid.is_none() {
                continue;
            }
            let both = materials
                .get(index)
                .is_some_and(|material| material.double_sided);
            for (normal, corners) in level_corners(&primitives[index]) {
                if both || normal.y > 0.0 {
                    sheets.push(corners.map(|(_, at)| at));
                } else {
                    under.extend(corners.map(|(vertex, _)| (index, vertex)));
                }
            }
        }
        under.sort_unstable();
        under.dedup();
        for (index, vertex) in under {
            let [x, y, z] = &mut primitives[index].positions[vertex];
            if let Some(height) = sheets.near(Vec3::new(*x, *y, *z)) {
                *y = height;
            }
        }
        sheets
    }

    fn push(&mut self, triangle: [Vec3; 3]) {
        let [a, b, c] = triangle;
        let (low, high) = (a.min(b).min(c), a.max(b).max(c));
        let (first, last) = (cell(low), cell(high));
        for x in first.x..=last.x {
            for z in first.y..=last.y {
                self.cells
                    .entry(IVec2::new(x, z))
                    .or_default()
                    .push(self.triangles.len());
            }
        }
        self.triangles.push(triangle);
    }

    /// The height of the sheet straight over or under `at`, the nearest
    /// within [`APART`].
    fn near(&self, at: Vec3) -> Option<f32> {
        let off = |height: &f32| (height - at.y).abs();
        self.cells
            .get(&cell(at))?
            .iter()
            .filter_map(|&index| triangle_height_at(self.triangles[index], at.x, at.z))
            .filter(|height| off(height) <= APART)
            .min_by(|a, b| off(a).total_cmp(&off(b)))
    }

    /// The liquid at `at`: the regions say which, and end at the sheet where
    /// one is drawn.
    fn liquid<L>(&self, at: Vec3, regions: impl Fn(Vec3) -> Option<L>) -> Option<L> {
        match self.near(at) {
            Some(height) if at.y >= height => None,
            Some(height) => regions(at).or_else(|| regions(Vec3::new(at.x, height - APART, at.z))),
            None => regions(at),
        }
    }

    /// The share of the short way from `eye` along `reach` that is clear of
    /// any sheet.
    fn clear(&self, eye: Vec3, reach: Vec3) -> f32 {
        let end = eye + reach;
        let (from, to) = (cell(eye), cell(end));
        // Each cell the way touches; one named twice changes nothing.
        [from, to, IVec2::new(from.x, to.y), IVec2::new(to.x, from.y)]
            .iter()
            .filter_map(|cell| self.cells.get(cell))
            .flatten()
            .filter_map(|&index| crossing(self.triangles[index], eye, reach))
            .fold(1.0, f32::min)
    }
}

/// The share of the way from `eye` along `reach` at which it goes through a
/// near level triangle's height.
fn crossing(triangle: [Vec3; 3], eye: Vec3, reach: Vec3) -> Option<f32> {
    let over = |at: Vec3| Some(at.y - triangle_height_at(triangle, at.x, at.z)?);
    let end = eye + reach;
    // A shore's edge may lie between the two: the end that is over the sheet
    // gives its height, which hardly changes over so short a way.
    let (from, to) = match (over(eye), over(end)) {
        (Some(from), Some(to)) => (from, to),
        (Some(from), None) => (from, from + reach.y),
        (None, Some(to)) => (to - reach.y, to),
        (None, None) => return None,
    };
    ((from >= 0.0) != (to >= 0.0)).then(|| from / (from - to))
}

/// Which side of the drawn water or lava a place is on, for what the camera
/// shows.
#[derive(SystemParam)]
pub struct DrawnLiquids<'w> {
    collision: Option<Res<'w, Collision>>,
    sheets: Option<Res<'w, Sheets>>,
}

impl DrawnLiquids<'_> {
    /// The liquid a place is in, as the zone draws it.
    #[must_use]
    pub fn at(&self, at: Vec3) -> Option<eq_client_core::movement::Liquid> {
        let world = self.collision.as_ref()?.0.as_ref()?;
        let regions = |at| world.liquid_at(at);
        match self.sheets.as_deref() {
            Some(sheets) => sheets.liquid(at, regions),
            None => regions(at),
        }
    }

    /// The original's kind for the liquid a place is in, as the zone draws it.
    #[must_use]
    pub fn kind(&self, at: Vec3) -> Option<RegionKind> {
        let world = self.collision.as_ref()?.0.as_ref()?;
        let regions = |at| {
            world
                .region_kind_at(at)
                .map(RegionKind)
                .filter(|kind| kind.is_liquid())
        };
        match self.sheets.as_deref() {
            Some(sheets) => sheets.liquid(at, regions),
            None => regions(at),
        }
    }

    /// The share of the short way from `eye` along `reach` that is clear of
    /// any sheet.
    #[must_use]
    pub fn clear(&self, eye: Vec3, reach: Vec3) -> f32 {
        self.sheets
            .as_deref()
            .map_or(1.0, |sheets| sheets.clear(eye, reach))
    }
}

#[cfg(test)]
mod tests;
