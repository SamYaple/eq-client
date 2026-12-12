use super::{Style, StyleError};
use crate::spells::effects::ImageFamily;
use std::path::Path;

const MAX_DECODED_BYTES: usize = 128 * 1024 * 1024;

/// One successfully decoded installed frame, in the surviving frame order.
pub struct LoadedFrame {
    /// Original filename, useful for diagnostics and cache identity.
    pub name: String,
    /// Decoded installed pixels; never a generated fallback image.
    pub pixels: image::RgbaImage,
}

/// Installed style and only the frames that actually loaded.
/// An empty frame vector has no drawable image, even though the style parsed.
pub struct LoadedStyle {
    /// Parsed section and animation data.
    pub style: Style,
    /// Successful frames in authored order, with missing frames skipped.
    pub frames: Vec<LoadedFrame>,
    /// Filename and failure text for every skipped frame.
    pub failures: Vec<(String, String)>,
}

impl LoadedStyle {
    /// Reads the installed style and its images through the spell-image reader.
    /// No other image family, stock texture or generated color substitutes for
    /// a missing image. A decoded-byte budget bounds the retained cache.
    ///
    /// # Errors
    /// Fails if the style cannot be read. Image failures are retained alongside
    /// surviving frames so a caller can distinguish missing from ready assets.
    pub fn read_titanium(directory: &Path) -> Result<Self, StyleError> {
        let style = Style::read_titanium(directory)?;
        Ok(Self::load(style, |name| {
            ImageFamily::Spell
                .read(directory, name)
                .map_err(|error| error.to_string())
        }))
    }

    fn load(style: Style, mut read: impl FnMut(&str) -> Result<image::RgbaImage, String>) -> Self {
        let mut frames = Vec::new();
        let mut failures = Vec::new();
        let mut bytes = 0_usize;
        for name in &style.frames {
            match read(name) {
                Ok(pixels)
                    if pixels.width() > 0
                        && pixels.height() > 0
                        && bytes
                            .checked_add(pixels.as_raw().len())
                            .is_some_and(|n| n <= MAX_DECODED_BYTES) =>
                {
                    bytes += pixels.as_raw().len();
                    frames.push(LoadedFrame {
                        name: name.clone(),
                        pixels,
                    });
                }
                Ok(_) => failures.push((
                    name.clone(),
                    "decoded image exceeds the retained path-image budget or is empty".to_owned(),
                )),
                Err(error) => failures.push((name.clone(), error)),
            }
        }
        Self {
            style,
            frames,
            failures,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> Style {
        Style::parse(
            "[Path]\nShapeSet=Set\nTexture=Example\nFrameCount=3\n[Set]\nA=\n[A]\nPoints=4",
        )
        .unwrap()
    }

    #[test]
    fn loaded_path_frames_skip_missing_images_without_fabricating_a_substitute() {
        let loaded = LoadedStyle::load(style(), |name| {
            if name == "Example1.tga" {
                return Err("missing".to_owned());
            }
            Ok(image::RgbaImage::from_pixel(
                1,
                1,
                image::Rgba([1, 2, 3, 4]),
            ))
        });
        assert_eq!(
            loaded
                .frames
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>(),
            ["Example0.tga", "Example2.tga"]
        );
        assert_eq!(
            loaded.failures,
            [("Example1.tga".to_owned(), "missing".to_owned())]
        );
        let missing = LoadedStyle::load(style(), |_| Err("unreadable".to_owned()));
        assert_eq!(missing.frames.len(), 0);
        assert_eq!(missing.failures.len(), 3);
    }

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
    fn installed_path_style_and_frames_decode_without_substitutes() {
        let directory = std::env::var_os("EQ_PROBE_INSTALL").expect("set EQ_PROBE_INSTALL");
        let loaded = LoadedStyle::read_titanium(Path::new(&directory)).unwrap();
        assert_ne!(loaded.frames.len(), 0);
        for frame in loaded.frames {
            assert!(frame.pixels.width() > 0 && frame.pixels.height() > 0);
        }
    }
}
