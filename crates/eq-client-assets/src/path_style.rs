//! Installed Find Person path styles. No style or image is bundled here.
//!
//! This is a reader for the ordinary Titanium path style, not a request codec
//! or a navigator. Count, byte and finite-number limits are defensive reader
//! policy; they are not claims about how the original handles damaged files.

use std::{fs::File, io, io::Read, path::Path};

use thiserror::Error;

mod frames;
pub use frames::{LoadedFrame, LoadedStyle};

const MAX_BYTES: usize = 256 * 1024;
const MAX_SHAPES: usize = 16;
const MAX_POINTS: u16 = 256;
const MAX_FRAMES: i32 = 256;
const MAX_NUMBER: f32 = 1_000_000.0;

/// Why an installed path style cannot be used. There is no substitute style.
#[derive(Debug, Error)]
pub enum StyleError {
    /// The installation did not provide a readable style file.
    #[error("could not read the installed path style: {0}")]
    Read(#[from] io::Error),
    /// The file exceeds the reader's byte budget.
    #[error("path style exceeds the reader's byte budget")]
    TooLarge,
    /// A required named section was absent or empty.
    #[error("missing path style section: {0}")]
    MissingSection(String),
    /// An explicitly supplied value was invalid or outside the reader budget.
    #[error("invalid path style value: [{section}] {key}")]
    Value {
        /// The section containing it.
        section: String,
        /// Its key.
        key: String,
    },
}

/// An ordered, nonempty range of authored values; equal endpoints are retained.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    /// Lower endpoint.
    pub min: f32,
    /// Upper endpoint.
    pub max: f32,
}

/// Settings used by the still separate centerline preparation stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Sampling {
    /// Distance between visual samples.
    pub segment_length: f32,
    /// Distance-dependent level-of-detail factor.
    pub lod_factor: f32,
    /// Distance between control samples.
    pub control_segment_length: f32,
    /// Near-point merge distance.
    pub merge_distance: f32,
    /// Tail extension distance, not squared.
    pub extend_distance: f32,
    /// Local completion proximity, not a server acknowledgment.
    pub finish_range: f32,
    /// Initial visible extent.
    pub initial_length: f32,
    /// Visual extent growth rate.
    pub grow_speed: f32,
    /// Multiplier of the local actor's scaled `ROffset`, not a world-unit lift.
    pub floor_offset: f32,
    /// Curve interpolation input; parsing does not implement interpolation.
    pub curve_scale: f32,
}

/// Parsed animation inputs, before centerline/time evaluation.
#[derive(Clone, Debug, PartialEq)]
pub struct Motion {
    /// Sorted scale endpoints.
    pub scale: Range,
    /// Spatial scale phase rate.
    pub scale_speed: f32,
    /// Axis-angle factor and temporal rate.
    pub twist_factor: f32,
    /// Temporal twist rate.
    pub twist_speed: f32,
    /// Cosine periods in raw native XYZ order.
    pub sine_period: [f32; 3],
    /// Cosine radii in the same order.
    pub sine_radius: [f32; 3],
    /// Phase rates in the same order.
    pub sine_speed: [f32; 3],
    /// Effective initial phases. Titanium reads the Z key for both Y and Z.
    pub sine_offset: [f32; 3],
}

/// One authored circular cross-section, including its closing sample.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// The named section, retained for diagnostics.
    pub name: String,
    /// Local XZ vertices. The other local coordinate is zero.
    pub section: Vec<[f32; 2]>,
    /// Section scale, also used when generating the authored circle.
    pub scale: f32,
    /// Multiplier of each prepared point's twist in radians.
    pub twist: f32,
    /// Multiplier of its longitudinal texture coordinate.
    pub texture_scale: f32,
    /// Authored RGBA bytes.
    pub color: [u8; 4],
}

/// A successfully read style. This alone does not make any texture ready.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// Image filenames relative to the installed `SpellEffects` directory.
    pub frames: Vec<String>,
    /// Texture frame interval in milliseconds, including explicit zero.
    pub frame_millis: u32,
    /// Authored additive versus ordinary alpha choice.
    pub additive: bool,
    /// Global alpha byte.
    pub alpha: u8,
    /// Fade-out distance endpoints.
    pub fade: Range,
    /// Fade-in distance endpoints.
    pub opaque: Range,
    /// Longitudinal texture scale.
    pub texture_scale: f32,
    /// Temporal texture offset rate.
    pub texture_speed: f32,
    /// Centerline preparation settings, not applied by the low-level sweep.
    pub sampling: Sampling,
    /// Animation settings, not applied by the low-level sweep.
    pub motion: Motion,
    /// Every named shape, in file order. No generic shape is synthesized.
    pub shapes: Vec<Shape>,
}

impl Style {
    /// Reads `SpellEffects/Path.ini` from the user's installation.
    ///
    /// # Errors
    /// Fails on missing, oversized or unusable input. Text is decoded as the
    /// installation's Windows-1252 text, like other classic configuration data.
    pub fn read_titanium(directory: &Path) -> Result<Self, StyleError> {
        let file = File::open(directory.join("SpellEffects").join("Path.ini"))?;
        let mut bytes = Vec::new();
        file.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_BYTES {
            return Err(StyleError::TooLarge);
        }
        Self::parse(&encoding_rs::WINDOWS_1252.decode(&bytes).0)
    }

    /// Parses a style without opening any file or loading an image.
    ///
    /// Unknown keys (including optional emitters/sounds) are left to their
    /// owning subsystem. Duplicate keys use the first value. Section/key
    /// lookup ignores ASCII case; shape enumeration preserves file order.
    /// This does not claim the original hash table's draw-order equivalence.
    ///
    /// # Errors
    /// Fails on missing sections, unsafe image stems, invalid explicit numbers
    /// or exceeded budgets. Defaults apply only when a key is absent.
    pub fn parse(text: &str) -> Result<Self, StyleError> {
        let ini = Ini::parse(text)?;
        let path = ini.section("Path")?;
        let set = path
            .value("ShapeSet")
            .filter(|s| !s.eq_ignore_ascii_case("*NULL*"))
            .ok_or_else(|| path.error("ShapeSet"))?;
        let names = ini.section(set)?;
        if names.entries.is_empty() || names.entries.len() > MAX_SHAPES {
            return Err(names.error("shapes"));
        }
        let shapes = names
            .entries
            .iter()
            .map(|(name, _)| shape(ini.section(name)?))
            .collect::<Result<Vec<_>, StyleError>>()?;
        let stem = path.value("Texture").unwrap_or("Path");
        if stem.is_empty()
            || stem.len() > 96
            || !stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b' '))
        {
            return Err(path.error("Texture"));
        }
        let count = path.integer("FrameCount", 0)?;
        if count > MAX_FRAMES {
            return Err(path.error("FrameCount"));
        }
        let frames = if count > 0 {
            (0..count).map(|i| format!("{stem}{i}.tga")).collect()
        } else {
            vec![format!("{stem}.tga")]
        };
        let millis = path.integer("Duration", 0)?;
        let frame_millis = u32::try_from(millis).map_err(|_| path.error("Duration"))?;
        let number = |key, default| path.number(key, default);
        Ok(Self {
            frames,
            frame_millis,
            additive: path.boolean("Additive", true)?,
            alpha: path.byte("Alpha", 128)?,
            fade: path.range("FadeStart", 80.0, "FadeEnd", 110.0)?,
            opaque: path.range("OpaqueStart", 10.0, "OpaqueEnd", 20.0)?,
            texture_scale: number("TextureScale", 1.0)?,
            texture_speed: number("TextureSpeed", 0.0)?,
            sampling: sampling(path)?,
            motion: motion(path)?,
            shapes,
        })
    }

    /// Multiplies a confirmed local model's already scaled `ROffset` once.
    /// Missing or invalid visual-model input stays unavailable; no body-height
    /// approximation is substituted. This does not perform a terrain query.
    pub fn floor_lift(&self, scaled_roffset: Option<f32>) -> Option<f32> {
        let reference = scaled_roffset.filter(|value| value.is_finite() && *value >= 0.0)?;
        let lift = reference * self.sampling.floor_offset;
        lift.is_finite().then_some(lift)
    }
}

fn sampling(path: &Section<'_>) -> Result<Sampling, StyleError> {
    Ok(Sampling {
        segment_length: path.number("SegmentLength", 5.0)?,
        lod_factor: path.number("LODFactor", 0.0)?,
        control_segment_length: path.number("ControlSegmentLength", 5.0)?,
        merge_distance: path.number("MergeDistance", 5.0)?,
        extend_distance: path.number("ExtendDistance", 0.1)?,
        finish_range: path.number("FinishRange", 10.0)?,
        initial_length: path.number("InitialLength", 1.0)?,
        grow_speed: path.number("GrowSpeed", 1.0)?,
        floor_offset: path.number("FloorOffset", 1.0)?,
        curve_scale: path.number("CurveScale", 20.0)?,
    })
}

fn motion(path: &Section<'_>) -> Result<Motion, StyleError> {
    Ok(Motion {
        scale: path.range("ScaleMin", 0.5, "ScaleMax", 1.5)?,
        scale_speed: path.number("ScaleSpeed", 1.0)?,
        twist_factor: path.number("TwistFactor", 0.0)?,
        twist_speed: path.number("TwistSpeed", 1.0)?,
        sine_period: path.axes("SinePeriod")?,
        sine_radius: path.axes("SineRadius")?,
        sine_speed: path.axes("SineSpeed")?,
        sine_offset: [
            path.number("SineOffsetX", 0.0)?,
            path.number("SineOffsetZ", 0.0)?,
            path.number("SineOffsetZ", 0.0)?,
        ],
    })
}

fn shape(section: &Section<'_>) -> Result<Shape, StyleError> {
    let points = section.integer("Points", 8)?;
    let points = u16::try_from(points)
        .ok()
        .filter(|n| (3..=MAX_POINTS).contains(n))
        .ok_or_else(|| section.error("Points"))?;
    let x = section.number("X", 0.0)?;
    let y = section.number("Y", 0.0)?;
    let scale = section.number("Scale", 1.0)?;
    let mut vertices = Vec::with_capacity(usize::from(points) + 1);
    for i in 0..points {
        let angle = std::f32::consts::PI + std::f32::consts::TAU * f32::from(i) / f32::from(points);
        let (sin, cos) = angle.sin_cos();
        vertices.push([y + cos * scale, x + sin * scale]);
    }
    // Share the seam exactly rather than accumulate one revolution's rounding.
    vertices.push(vertices[0]);
    Ok(Shape {
        name: section.name.to_owned(),
        section: vertices,
        scale,
        twist: section.number("Twist", 1.0)?,
        texture_scale: section.number("TextureScale", 1.0)?,
        color: [
            section.byte("Red", 255)?,
            section.byte("Green", 255)?,
            section.byte("Blue", 255)?,
            section.byte("Alpha", 255)?,
        ],
    })
}

struct Ini<'a> {
    sections: Vec<Section<'a>>,
}

struct Section<'a> {
    name: &'a str,
    entries: Vec<(&'a str, &'a str)>,
}

impl<'a> Ini<'a> {
    fn parse(text: &'a str) -> Result<Self, StyleError> {
        if text.len() > MAX_BYTES {
            return Err(StyleError::TooLarge);
        }
        let mut sections: Vec<Section<'a>> = Vec::new();
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.starts_with(';') || line.starts_with('#') || line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                sections.push(Section {
                    name: name.trim(),
                    entries: Vec::new(),
                });
            } else if let Some((key, value)) = line.split_once('=')
                && let Some(section) = sections.last_mut()
                && !key.trim().is_empty()
            {
                section
                    .entries
                    .push((key.trim(), value.trim().trim_matches('"')));
            }
        }
        Ok(Self { sections })
    }

    fn section(&self, name: &str) -> Result<&Section<'a>, StyleError> {
        self.sections
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| StyleError::MissingSection(name.to_owned()))
    }
}

impl Section<'_> {
    fn error(&self, key: &str) -> StyleError {
        StyleError::Value {
            section: self.name.to_owned(),
            key: key.to_owned(),
        }
    }

    fn value(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, value)| *value)
    }

    fn integer(&self, key: &str, default: i32) -> Result<i32, StyleError> {
        self.value(key)
            .map_or(Ok(default), |s| s.parse().map_err(|_| self.error(key)))
    }

    fn byte(&self, key: &str, default: u8) -> Result<u8, StyleError> {
        u8::try_from(self.integer(key, i32::from(default))?).map_err(|_| self.error(key))
    }

    fn boolean(&self, key: &str, default: bool) -> Result<bool, StyleError> {
        match self.value(key) {
            None => Ok(default),
            Some(s) if s.eq_ignore_ascii_case("true") || s == "1" => Ok(true),
            Some(s) if s.eq_ignore_ascii_case("false") || s == "0" => Ok(false),
            Some(_) => Err(self.error(key)),
        }
    }

    fn number(&self, key: &str, default: f32) -> Result<f32, StyleError> {
        let number = self.value(key).map_or(Ok(default), |s| {
            s.parse::<f32>().map_err(|_| self.error(key))
        })?;
        if !number.is_finite() || number.abs() > MAX_NUMBER {
            return Err(self.error(key));
        }
        Ok(number)
    }

    fn range(
        &self,
        low: &str,
        low_default: f32,
        high: &str,
        high_default: f32,
    ) -> Result<Range, StyleError> {
        let a = self.number(low, low_default)?;
        let b = self.number(high, high_default)?;
        Ok(Range {
            min: a.min(b),
            max: a.max(b),
        })
    }

    fn axes(&self, prefix: &str) -> Result<[f32; 3], StyleError> {
        Ok([
            self.number(&format!("{prefix}X"), 0.0)?,
            self.number(&format!("{prefix}Y"), 0.0)?,
            self.number(&format!("{prefix}Z"), 0.0)?,
        ])
    }
}

#[cfg(test)]
mod tests;
