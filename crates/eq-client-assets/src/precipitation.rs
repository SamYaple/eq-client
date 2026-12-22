//! Precipitation definitions read from the selected local installation.
//! Missing installations stay unavailable; no game files are bundled or written.
use crate::{ZoneTexture, dds};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

/// A drawable configured sprite. Sizes are the authored values, not a fallback
/// assertion about an installation which has not been read.
#[derive(Clone, Debug, PartialEq)]
pub struct Appearance {
    /// Authored horizontal extent.
    pub width: f32,
    /// Authored vertical extent.
    pub height: f32,
    /// Animation frames per second.
    pub rate: f32,
    /// Native atlas selector: 16 is four by four, 4 is two by two, others whole.
    pub frames: i32,
    /// Raw orientation selector; unrecognized values are retained.
    pub orientation: i32,
    /// Decoded texture index; unavailable images do not become invented art.
    pub texture: Option<usize>,
}
/// One falling variant.
#[derive(Clone, Debug, PartialEq)]
pub struct Falling {
    /// Sprite settings.
    pub appearance: Appearance,
    /// Terminal scalar speed along the supplied normalized direction.
    pub max_speed: f32,
    /// Scalar acceleration per second.
    pub acceleration: f32,
}
/// One contact-effect variant.
#[derive(Clone, Debug, PartialEq)]
pub struct Splash {
    /// Sprite settings.
    pub appearance: Appearance,
    /// Remaining time supplied when this effect starts.
    pub life: f32,
    /// Authored chance, kept as supplied rather than silently clamped.
    pub chance: f32,
}
/// The weather types a configuration names, by the report's kind: its
/// `Settings` keys are each name followed by `Falling1..3` and
/// `Splashing1..3` (`EQGraphicsDX9.dll` 0x1006da87-0x1006db0e).
pub const KINDS: [&str; 7] = ["Rain", "Snow", "Hail", "Ice", "Blood", "Slime", "Fire"];
/// One native weather type's bounded variants.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kind {
    /// Up to three selected falling entries, in configured slot order.
    pub falling: Vec<Falling>,
    /// Up to three selected contact entries, in configured slot order.
    pub splashing: Vec<Splash>,
}
/// Selected zone/default configuration and its referenced local DDS data.
#[derive(Clone, Debug)]
pub struct Definitions {
    /// The configuration actually selected.
    pub source: PathBuf,
    /// Rain at zero, snow at one.
    pub kinds: [Kind; KINDS.len()],
    /// Unique decoded configured DDS images.
    pub textures: Vec<ZoneTexture>,
    /// Local unreadable-entry/image diagnostics; a partial read is not complete.
    pub diagnostics: Vec<String>,
}
const FLOAT_DEFAULT: f32 = f32::from_bits(0x4200_9be3);

/// Advance the configured downward scalar: acceleration, then movement at the
/// updated capped speed (`EQGraphicsDX9.dll` 0x1006d8a0, 0x1006c090).
#[must_use]
pub fn advance(speed: &mut f32, acceleration: f32, max_speed: f32, dt: f32) -> f32 {
    if !dt.is_finite() || dt <= 0.0 {
        return 0.0;
    }
    *speed = (*speed + acceleration * dt).min(max_speed);
    *speed * dt
}
impl Appearance {
    /// Raw atlas UV rectangle at a nonnegative particle age.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    pub fn uv(&self, age: f32) -> [f32; 4] {
        // EQGraphicsDX9.dll 0x1006d0a3-0x1006d199.
        let side = match self.frames {
            16 => 4_u32,
            4 => 2,
            _ => return [0.0, 0.0, 1.0, 1.0],
        };
        let frame = ((age.max(0.0) * self.rate).trunc() as u32) % (side * side);
        let cell = 1.0 / side as f32;
        let left = (frame % side) as f32 * cell;
        let top = (frame / side) as f32 * cell;
        [left, top, left + cell, top + cell]
    }
}

/// Read the zone's valid file, otherwise the default, and its local DDS images.
/// A missing precipitation directory is unavailable, allowing an explicitly
/// labelled presentation fallback. A zone file that cannot be opened or is
/// not valid falls through to the default, and one bad number never rejects
/// its file (`EQGraphicsDX9.dll` 0x1006d9a0-0x1006da80, readers 0x101a78c0).
/// Only these local files are read; none is modified.
///
/// # Errors
/// Returns an unsafe zone or texture name, or a missing or unreadable default
/// configuration. Individual missing textures are retained in `diagnostics`
/// and leave that sprite unavailable.
pub fn read(install: &Path, zone: &str) -> io::Result<Option<Definitions>> {
    if zone.is_empty() || !zone.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid precipitation zone name",
        ));
    }
    let Some(resources) = child(install, "Resources")? else {
        return Ok(None);
    };
    let Some(folder) = child(&resources, "Precipitation")? else {
        return Ok(None);
    };
    // EQGraphicsDX9.dll 0x1006d9a0-0x1006da80. A zone file which cannot be
    // found or opened is the same as one without `Valid=1`.
    let selected = child(&folder, &format!("{zone}.ini"))
        .ok()
        .flatten()
        .and_then(|path| read_ini(&path).ok().map(|ini| (path, ini)));
    let (source, ini) = match selected {
        Some((path, ini)) if ini.integer("Settings", "Valid", 0) == 1 => (path, ini),
        _ => {
            let path = child(&folder, "default.ini")?.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "default precipitation configuration missing",
                )
            })?;
            let ini = read_ini(&path)?;
            (path, ini)
        }
    };
    let mut result = Definitions {
        source,
        kinds: Default::default(),
        textures: Vec::new(),
        diagnostics: Vec::new(),
    };
    let mut cache = BTreeMap::new();
    for (kind, prefix) in KINDS.into_iter().enumerate() {
        for slot in 1..=3 {
            let falling = ini.integer("Settings", &format!("{prefix}Falling{slot}"), -1);
            if falling != -1 {
                let section = format!("Falling{falling}");
                let entry = Falling {
                    appearance: appearance(&ini, &section, &folder, &mut result, &mut cache)?,
                    max_speed: ini.number(&section, "MaxSpeed", FLOAT_DEFAULT),
                    acceleration: ini.number(&section, "Acceleration", FLOAT_DEFAULT),
                };
                result.kinds[kind].falling.push(entry);
            }
            let splash = ini.integer("Settings", &format!("{prefix}Splashing{slot}"), -1);
            if splash != -1 {
                let section = format!("Splashing{splash}");
                let entry = Splash {
                    appearance: appearance(&ini, &section, &folder, &mut result, &mut cache)?,
                    life: ini.number(&section, "Life", FLOAT_DEFAULT),
                    chance: ini.number(&section, "Chance", FLOAT_DEFAULT),
                };
                result.kinds[kind].splashing.push(entry);
            }
        }
    }
    Ok(Some(result))
}
fn appearance(
    ini: &Ini,
    section: &str,
    folder: &Path,
    result: &mut Definitions,
    cache: &mut BTreeMap<String, Option<usize>>,
) -> io::Result<Appearance> {
    let texture = if let Some(file) = ini.value(section, "File").filter(|file| !file.is_empty()) {
        let name = format!("{file}.dds");
        if !file
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b' '))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported precipitation texture name",
            ));
        }
        let key = name.to_ascii_lowercase();
        *cache.entry(key).or_insert_with(|| {
            let decoded = child(folder, &name)
                .and_then(|path| {
                    path.ok_or_else(|| {
                        io::Error::new(io::ErrorKind::NotFound, "precipitation texture missing")
                    })
                })
                .and_then(|path| dds::open_image(&path).map_err(io::Error::other));
            match decoded {
                Ok(image) => {
                    let index = result.textures.len();
                    result.textures.push(ZoneTexture {
                        name,
                        width: image.width(),
                        height: image.height(),
                        rgba8: image.into_raw(),
                        color_key: None,
                        compressed: None,
                    });
                    Some(index)
                }
                Err(error) => {
                    result.diagnostics.push(format!("{section}: {error}"));
                    None
                }
            }
        })
    } else {
        None
    };
    Ok(Appearance {
        width: ini.number(section, "Width", 1.0),
        height: ini.number(section, "Height", 1.0),
        rate: ini.number(section, "Rate", 1.0),
        frames: ini.integer(section, "Frames", 0),
        orientation: ini.integer(section, "Orientation", 0),
        texture,
    })
}
pub(crate) fn child(folder: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    let exact = folder.join(name);
    if exact.exists() {
        return Ok(Some(exact));
    }
    match std::fs::read_dir(folder) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                if entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(name)
                {
                    return Ok(Some(entry.path()));
                }
            }
            Ok(None)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
pub(crate) struct Ini(BTreeMap<(String, String), String>);
pub(crate) fn read_ini(path: &Path) -> io::Result<Ini> {
    let bytes = std::fs::read(path)?;
    Ok(Ini::parse(&String::from_utf8_lossy(&bytes)))
}
impl Ini {
    fn parse(text: &str) -> Self {
        let mut fields = BTreeMap::new();
        let mut section = String::new();
        for line in text
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#') && !line.starts_with(';'))
        {
            if let Some(name) = line
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
            {
                section = name.trim().to_ascii_lowercase();
            } else if let Some((key, value)) = line.split_once('=') {
                fields
                    .entry((section.clone(), key.trim().to_ascii_lowercase()))
                    .or_insert_with(|| value.trim().trim_matches('"').to_owned());
            }
        }
        Self(fields)
    }
    pub(crate) fn value(&self, section: &str, key: &str) -> Option<&str> {
        self.0
            .get(&(section.to_ascii_lowercase(), key.to_ascii_lowercase()))
            .map(String::as_str)
    }
    /// A present integer is its signed decimal prefix, or zero without
    /// digits; only an absent key takes `fallback`.
    /// \[I\] A value past the 32-bit range saturates here.
    fn integer(&self, section: &str, key: &str, fallback: i32) -> i32 {
        let Some(value) = self.value(section, key) else {
            return fallback;
        };
        let text = value.trim_start();
        let (negative, digits) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        let mut total = 0_i64;
        for digit in digits.bytes().take_while(u8::is_ascii_digit) {
            total = (total * 10 + i64::from(digit - b'0')).min(i64::from(u32::MAX));
        }
        let signed = if negative { -total } else { total };
        i32::try_from(signed).unwrap_or(if negative { i32::MIN } else { i32::MAX })
    }
    /// A present number keeps its sign. \[I\] The program's result for text
    /// that does not scan as a number is not reliable, so that field alone
    /// takes its authored default, as a non-finite value does.
    pub(crate) fn number(&self, section: &str, key: &str, fallback: f32) -> f32 {
        self.value(section, key)
            .and_then(|value| value.trim().parse::<f32>().ok())
            .filter(|value| value.is_finite())
            .unwrap_or(fallback)
    }
}

#[cfg(test)]
mod tests;
