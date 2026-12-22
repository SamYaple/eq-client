//! The installed zone's placed point lights, and the installed
//! program's day light tables.
pub use crate::sky_light::{SkyLight, sky_light};
use glam::Vec3;
use libeq::wld::parser::{PointLight, WldDoc};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError},
};

/// A resolved WLD light chain or static EQGZ1 descriptor light, in renderer coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedLight {
    /// Position in the zone.
    pub position: [f32; 3],
    /// Authored radius in zone units.
    pub radius: f32,
    /// First authored RGB frame (or white for an explicitly colorless light).
    pub rgb: [f32; 3],
    /// First authored brightness frame; neutral 1 for a static EQGZ1 RGB frame.
    pub level: f32,
}

pub(crate) fn placed(doc: &WldDoc) -> Vec<PlacedLight> {
    doc.fragment_iter::<PointLight>()
        .filter_map(|point| {
            let reference = doc.get(&point.reference)?;
            let light = doc.get(&reference.reference)?;
            let level = *light.light_levels.as_ref()?.first()?;
            let rgb = match &light.colors {
                Some(colors) => {
                    let &(red, green, blue) = colors.first()?;
                    [red, green, blue]
                }
                None => [1.0; 3],
            };
            let position = eq_client_axes::from_wld(Vec3::new(point.x, point.y, point.z));
            if !position.is_finite()
                || !point.radius.is_finite()
                || point.radius <= 0.0
                || !level.is_finite()
                || level <= 0.0
                || !rgb
                    .iter()
                    .all(|channel| channel.is_finite() && *channel >= 0.0)
            {
                return None;
            }
            Some(PlacedLight {
                position: position.to_array(),
                radius: point.radius,
                rgb,
                level,
            })
        })
        .collect()
}

/// eqgame.exe's day light, a row an hour from 12 AM, in zones of time type
/// 1, 2 or 5.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DayLight {
    /// The zone ambient (0x441295).
    pub ambient: [[f32; 3]; 24],
    /// The sun's grey (0x4437e5).
    pub sun: [f32; 24],
}

/// The colours of a day's light at one time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Daytime {
    /// The zone ambient.
    pub ambient: [f32; 3],
    /// The sun's.
    pub sun: [f32; 3],
    /// The moon's.
    pub moon: [f32; 3],
    /// The fog's, where a sky gives one; the program's tables have none.
    pub fog: Option<[f32; 3]>,
}

impl DayLight {
    /// The light at a minute after 12 AM, an hour's row moving toward the next
    /// by the minute.
    #[must_use]
    pub fn at(&self, minute: u16) -> Daytime {
        let minute = minute % (24 * 60);
        let hour = usize::from(minute / 60);
        let part = f32::from(minute % 60) / 60.0;
        let hourly = |row: &dyn Fn(usize) -> f32| {
            let (from, to) = (row(hour), row((hour + 1) % 24));
            (from + (to - from) * part).min(1.0)
        };
        let sun = [hourly(&|hour| self.sun[hour]); 3];
        Daytime {
            ambient: std::array::from_fn(|channel| hourly(&|hour| self.ambient[hour][channel])),
            sun,
            moon: sun,
            fog: None,
        }
    }
}

/// The Titanium program's sun table, 24 floats.
const DAY_SUN: u32 = 0x0078_f618;
/// Its ambient table's three columns, 24 floats each.
const DAY_AMBIENT_COLUMNS: [u32; 3] = [0x0078_f708, 0x0078_f768, 0x0078_f7c8];

/// The installed Titanium program's day light tables, read from its
/// eqgame.exe once per installation; None where the program doesn't hold
/// plausible ones there (another client, or another build).
#[must_use]
pub fn day_light(eq_directory: &Path) -> Option<DayLight> {
    static READ: OnceLock<Mutex<HashMap<PathBuf, Option<DayLight>>>> = OnceLock::new();
    let read = READ.get_or_init(Mutex::default);
    // A poisoned lock still holds what was read (the client's one policy for
    // them; this crate has no log to say so in).
    let known = read
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(eq_directory)
        .copied();
    if let Some(known) = known {
        return known;
    }
    let table = std::fs::read(eq_directory.join("eqgame.exe"))
        .ok()
        .and_then(|bytes| day_light_from_pe(&bytes));
    read.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(eq_directory.to_owned(), table);
    table
}

fn day_light_from_pe(bytes: &[u8]) -> Option<DayLight> {
    let column = |address| {
        let mut hours = [0.0_f32; 24];
        let read = crate::pe::data(bytes, address, 96)?.as_chunks::<4>().0;
        for (hour, value) in hours.iter_mut().zip(read) {
            *hour = f32::from_le_bytes(*value);
        }
        hours
            .iter()
            .all(|value| (0.0..=1.0).contains(value))
            .then_some(hours)
    };
    let [red, green, blue] = DAY_AMBIENT_COLUMNS.map(column);
    let (red, green, blue) = (red?, green?, blue?);
    Some(DayLight {
        ambient: std::array::from_fn(|hour| [red[hour], green[hour], blue[hour]]),
        sun: column(DAY_SUN)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_light_tables_are_read_from_the_program_and_checked() {
        // The sun's hours, then the gap before the ambient's columns.
        let mut columns: Vec<u8> = (0..60_u8)
            .flat_map(|row| (f32::from(row) / 60.0).to_le_bytes())
            .collect();
        for channel in 0..3_u8 {
            for row in 0..24_u8 {
                columns.extend((f32::from(row) / 24.0 + f32::from(channel) / 100.0).to_le_bytes());
            }
        }
        let bytes = crate::pe::tests::image(0x0018_f618, &columns);
        let table = day_light_from_pe(&bytes).unwrap();
        assert_eq!(table.ambient[0], [0.0, 0.01, 0.02]);
        assert_eq!(table.ambient[12][0], 0.5);
        assert_eq!(table.sun[12], 0.2);
        // A value out of range, in either table, means these aren't they.
        for at in [0, 240] {
            let mut wrong = columns.clone();
            wrong[at..at + 4].copy_from_slice(&2.0_f32.to_le_bytes());
            assert!(day_light_from_pe(&crate::pe::tests::image(0x0018_f618, &wrong)).is_none());
        }
        assert!(day_light_from_pe(&bytes[..bytes.len() - 1]).is_none());
    }
    use crate::test_world::{OLD_FORMAT, WorldFile};

    #[test]
    fn placed_lights_resolve_the_wld_chain_and_skip_unresolved_or_invalid_ones() {
        let mut file = WorldFile::new(OLD_FORMAT);
        let words = |words: &[u32]| words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let rgb = [1.0_f32, 0.5, 0.25];
        let source = file.fragment(
            0x1b,
            words(&[
                0,
                0x14,
                1,
                0.75_f32.to_bits(),
                rgb[0].to_bits(),
                rgb[1].to_bits(),
                rgb[2].to_bits(),
            ]),
        );
        let reference = file.fragment(0x1c, words(&[0, source.cast_unsigned(), 0]));
        for (link, radius) in [(reference, 30.0_f32), (reference, 0.0), (999, 30.0)] {
            file.fragment(
                0x28,
                words(&[
                    0,
                    link.cast_unsigned(),
                    0x100,
                    2.0_f32.to_bits(),
                    3.0_f32.to_bits(),
                    4.0_f32.to_bits(),
                    radius.to_bits(),
                ]),
            );
        }
        let doc = WldDoc::parse(&file.bytes()).unwrap();
        assert_eq!(
            placed(&doc),
            [PlacedLight {
                position: eq_client_axes::from_wld(Vec3::new(2.0, 3.0, 4.0)).to_array(),
                radius: 30.0,
                rgb,
                level: 0.75,
            }]
        );
    }
}
