//! The colours a zone's own sky gives the day: its sun, its moon, its fog and
//! its ambient, from the installed `Resources/Sky` (`EQGraphicsDX9.dll`).
//!
//! `sky.ini` names a zone's weather, `weather.ini` that weather's colour set,
//! and the set up to twelve colour maps with the time each begins (0x100358f0,
//! 0x1002b1d0). A map is a picture of 32 by 32, of which the last column holds
//! the sun's colour, the moon's, the fog's (0x10029b40, which eqgame.exe
//! 0x44104c takes over the zone header's) and the ambient (0x100306a0). Its other pixels are the dome's, which this client draws in
//! its own way.
use crate::lighting::Daytime;
use crate::precipitation::{Ini, child, read_ini};
use std::path::Path;

/// The side of a colour map; the original refuses any other.
const SIDE: u32 = 32;
/// The most maps a colour set lists.
const MOST_MAPS: usize = 12;
/// The rows of the last column that hold the sun, the moon, the fog and the
/// ambient.
const ROWS: [u32; 4] = [0, 1, 2, 3];

/// A sky's colours through the day.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyLight {
    /// By the time each begins, never empty.
    maps: Vec<Map>,
}

/// One colour map, by parts of a day.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Map {
    begins: f32,
    /// How long it takes over from the one before.
    transition: f32,
    /// The sun, the moon, the fog and the ambient.
    colours: [[u8; 3]; ROWS.len()],
}

/// The colours of the sky `zone` shows, or None where the installation has
/// none that can be read: the original then takes the program's tables.
#[must_use]
pub fn sky_light(install: &Path, zone: &str) -> Option<SkyLight> {
    let folder = child(&child(install, "Resources").ok()??, "Sky").ok()??;
    let ini = |name| read_ini(&child(&folder, name).ok()??).ok();
    let (sky, weather) = (ini("sky.ini")?, ini("weather.ini")?);
    // A zone without a setting of its own takes the default one (inferred).
    let pattern = [zone, "default"]
        .iter()
        .find_map(|zone| sky.value(&format!("SkySetting-{zone}"), "DefaultWeather"))?;
    let set = weather.value(&format!("WeatherPattern-{pattern}"), "ColorSet")?;
    let mut maps: Vec<_> = (0..MOST_MAPS)
        .filter_map(|index| map(&weather, &folder, set, index))
        .collect();
    maps.sort_by(|a, b| a.begins.total_cmp(&b.begins));
    (!maps.is_empty()).then_some(SkyLight { maps })
}

/// A colour set's map of this number, where it lists one that can be read.
fn map(weather: &Ini, folder: &Path, set: &str, index: usize) -> Option<Map> {
    let section = format!("ColorSet-{set}");
    let name = weather.value(&section, &format!("ColorMap{index}"))?;
    let file = weather.value(&format!("ColorMap-{name}"), "File")?;
    let path = child(folder, &format!("ColorMap-{file}.dds")).ok()??;
    let picture = crate::dds::open_image(&path).ok()?;
    if picture.dimensions() != (SIDE, SIDE) {
        return None;
    }
    let number = |key: &str| weather.number(&section, &format!("{key}{index}"), 0.0);
    Some(Map {
        begins: number("Time"),
        transition: number("Transition"),
        colours: ROWS.map(|row| {
            let [red, green, blue, _] = picture.get_pixel(SIDE - 1, row).0;
            [red, green, blue]
        }),
    })
}

impl SkyLight {
    /// A sky of one map, its sun, moon, fog and ambient, the whole day.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn steady(colours: [[u8; 3]; 4]) -> Self {
        let (begins, transition) = (0.0, 0.0);
        Self {
            maps: vec![Map {
                begins,
                transition,
                colours,
            }],
        }
    }

    /// The colours at a minute after 12 AM: those of the last map begun, or
    /// before the first those of the last, blended with the map before while
    /// it takes over (0x1002b610).
    #[must_use]
    pub fn at(&self, minute: u16) -> Daytime {
        let now = f32::from(minute % (24 * 60)) / (24.0 * 60.0);
        let last = self.maps.len() - 1;
        let begun = self.maps.iter().rposition(|map| map.begins <= now);
        let index = begun.unwrap_or(last);
        let (map, before) = (
            &self.maps[index],
            &self.maps[index.checked_sub(1).unwrap_or(last)],
        );
        let since = now - map.begins;
        let share = if begun.is_some() && since < map.transition {
            since / map.transition
        } else {
            1.0
        };
        let [sun, moon, fog, ambient] = std::array::from_fn(|which| {
            std::array::from_fn(|channel| {
                let [from, to] =
                    [before, map].map(|map| f32::from(map.colours[which][channel]) / 255.0);
                from + (to - from) * share
            })
        });
        Daytime {
            ambient,
            sun,
            moon,
            fog: Some(fog),
        }
    }
}

#[cfg(test)]
mod tests;
