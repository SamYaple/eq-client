//! What the login screens take from the skin's login pictures to stand over
//! the live scene: the logo, cut out along its letters with a soft shadow
//! behind it, and the list of worlds' picture, clear outside its frame.
//!
//! Everything is made at run time from the installation's own pictures.
use eq_client_assets::{sidl::Element, ui::Area};
use image::{GrayImage, Luma, Rgba, RgbaImage};

/// The largest screen read, in its own units, each way.
const LARGEST: f32 = 2048.0;

/// How far past the form's sides the logo over it may reach.
const REACH: f32 = 42.0;

/// How much redder than blue a pixel is where the logo's gold begins, and
/// where it is all gold: between them it fades into the picture's night.
const GOLDEN: (i16, i16) = (10, 44);

/// How much of a letter's light is gold. The frame's ornaments are a greyer
/// one, about a third.
const PURE: f32 = 0.5;

/// Fewer pixels than this together are a speck, not part of the logo.
const SPECK: usize = 8;

/// How much of the form's width a logo spans at the least.
const SPAN: f32 = 0.5;

/// The logo's shadow: how far it is blurred, and how dark it is.
const SHADOW: (f32, f32) = (12.0, 1.4);

/// The room round the logo for its shadow.
const ROOM: u32 = 30;

/// Darker than this, a pixel outside the frame is the black round it.
const BLACK: u8 = 24;

/// As bright as this, a pixel of the frame's rim is all frame.
const RIM: f32 = 150.0;

/// The logo, cut out.
pub(super) struct Logo {
    /// Its pixels, clear but for the letters and their shadow.
    pub(super) image: RgbaImage,
    /// Where it stands on the login screen.
    pub(super) area: Area,
}

impl Logo {
    /// The box round its letters, without the room for their shadow.
    pub(super) fn letters(&self) -> Area {
        let room = as_f32(ROOM);
        Area {
            x: self.area.x + room,
            y: self.area.y + room,
            width: self.area.width - 2.0 * room,
            height: self.area.height - 2.0 * room,
        }
    }
}

/// How much of what lies behind it a shade covers in the window to look this
/// dark: a picture's numbers follow the eye, and the window mixes light.
pub(super) fn covering(share: f32) -> f32 {
    1.0 - (1.0 - share.clamp(0.0, 1.0)).powf(2.2)
}

/// A picture flattened on black, with the pixels it has to each unit.
pub(super) struct Picture {
    pixels: RgbaImage,
    scale: u32,
}

impl Picture {
    /// The still pictures of a screen of this size, in drawing order, each
    /// texture read by its file name; None with one missing, or with none.
    pub(super) fn of(
        pieces: &[(String, Element)],
        (width, height): (f32, f32),
        mut read: impl FnMut(&str) -> Option<RgbaImage>,
    ) -> Option<Self> {
        let drawn = || {
            pieces.iter().filter_map(|(_, element)| match element {
                Element::Image {
                    area,
                    piece: Some(piece),
                    ..
                } if area.width > 0.0 && area.height > 0.0 => Some((area, piece)),
                _ => None,
            })
        };
        // A pack's pictures may be finer than the original's; twice is enough.
        let scale = drawn()
            .map(|(area, piece)| {
                if as_f32(piece.width) >= area.width * 1.5 {
                    2
                } else {
                    1
                }
            })
            .max()?;
        let [wide, high] = [width, height].map(|side| floor(side.clamp(1.0, LARGEST)) * scale);
        let mut pixels = RgbaImage::from_pixel(wide, high, Rgba([0, 0, 0, u8::MAX]));
        for (area, piece) in drawn() {
            let texture = read(&piece.texture)?;
            let [left, top, width, height] =
                [area.x, area.y, area.width, area.height].map(|side| side * as_f32(scale));
            for y in span(top, height, pixels.height()) {
                for x in span(left, width, pixels.width()) {
                    let from = |at: u32, start: f32, length: f32, first: u32, count: u32| {
                        let along = (as_f32(at) + 0.5 - start) / length * as_f32(count);
                        first + floor(along).min(count.saturating_sub(1))
                    };
                    let u = from(x, left, width, piece.x, piece.width);
                    let v = from(y, top, height, piece.y, piece.height);
                    let over = texture.get_pixel_checked(u, v)?;
                    let under = pixels.get_pixel_mut(x, y);
                    let share = f32::from(over[3]) / 255.0;
                    for channel in 0..3 {
                        under[channel] = byte(
                            f32::from(over[channel]) * share
                                + f32::from(under[channel]) * (1.0 - share),
                        );
                    }
                }
            }
        }
        Some(Self { pixels, scale })
    }

    /// The whole picture, clear outside its frame. None where the picture
    /// has no frame that closes round its middle.
    pub(super) fn framed(self) -> Option<RgbaImage> {
        let (width, height) = self.pixels.dimensions();
        let outside = outside(&self.pixels);
        let middle = (width / 2, height / 2);
        if outside[index(width, middle)] {
            return None;
        }
        Some(clear(self.pixels, &outside))
    }

    /// The logo over the form, whose controls lie within `form`. None for a
    /// picture with no gold logo there.
    pub(super) fn logo(self, form: &Area) -> Option<Logo> {
        let Self { pixels, scale } = self;
        let unit = as_f32(scale);
        let columns = span(
            (form.x - REACH) * unit,
            (form.width + 2.0 * REACH) * unit,
            pixels.width(),
        );
        let rows = span(0.0, (form.y + 2.0) * unit, pixels.height());
        if columns.is_empty() || rows.is_empty() {
            return None;
        }
        let part = image::imageops::crop_imm(
            &pixels,
            columns.start,
            rows.start,
            columns.end - columns.start,
            rows.end - rows.start,
        )
        .to_image();
        let letters = letters(&part, scale);
        let (left, top, right, bottom) = bounds(&letters)?;
        if as_f32(right - left) < form.width * SPAN * unit {
            return None;
        }
        // The letters alone, with room for their shadow.
        let room = ROOM * scale;
        let (width, height) = (right - left + 2 * room, bottom - top + 2 * room);
        let inside = |x: u32, y: u32| {
            let (x, y) = ((x + left).checked_sub(room)?, (y + top).checked_sub(room)?);
            (x < part.width() && y < part.height()).then_some((x, y))
        };
        let mask = GrayImage::from_fn(width, height, |x, y| {
            inside(x, y).map_or(Luma([0]), |(x, y)| *letters.get_pixel(x, y))
        });
        let shadow = image::imageops::blur(&mask, SHADOW.0 * unit);
        let image = RgbaImage::from_fn(width, height, |x, y| {
            let share = f32::from(mask.get_pixel(x, y)[0]) / 255.0;
            let dark = (f32::from(shadow.get_pixel(x, y)[0]) / 255.0 * SHADOW.1).min(1.0);
            let all = share + covering(dark) * (1.0 - share);
            let Some((x, y)) = inside(x, y).filter(|_| share > 0.0) else {
                return Rgba([0, 0, 0, byte(all * 255.0)]);
            };
            let own = part.get_pixel(x, y);
            // An edge's own colour, without the night it was painted into.
            let lifted = |channel: usize| {
                (f32::from(own[channel]) / share.max(0.35)).min(255.0) * share / all
            };
            Rgba([
                byte(lifted(0)),
                byte(lifted(1)),
                byte(lifted(2)),
                byte(all * 255.0),
            ])
        });
        let place = |first: u32, at: u32| (as_f32(first + at) - as_f32(room)) / unit;
        Some(Logo {
            area: Area {
                x: place(columns.start, left),
                y: place(rows.start, top),
                width: as_f32(width) / unit,
                height: as_f32(height) / unit,
            },
            image,
        })
    }
}

/// How much of each pixel is one of the logo's letters: the gold parts of
/// the picture that hang together and are pure gold, with their soft edges.
fn letters(part: &RgbaImage, scale: u32) -> GrayImage {
    let (width, height) = part.dimensions();
    let share = |x: u32, y: u32| {
        let (from, to) = GOLDEN;
        let over = f32::from(warmth(*part.get_pixel(x, y)) - from);
        (over / f32::from(to - from)).clamp(0.0, 1.0)
    };
    let mut seen = vec![false; part.pixels().len()];
    let mut kept = GrayImage::new(width, height);
    let speck = SPECK * scale as usize * scale as usize;
    for start in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
        let mut next = vec![start];
        let mut found = Vec::new();
        let (mut pure, mut whole) = (0.0, 0.0);
        while let Some((x, y)) = next.pop() {
            let at = index(width, (x, y));
            if seen[at] || share(x, y) <= 0.15 {
                continue;
            }
            seen[at] = true;
            let pixel = *part.get_pixel(x, y);
            pure += f32::from(warmth(pixel)) / f32::from(light(pixel).max(1));
            whole += 1.0;
            found.push((x, y));
            next.extend(beside((x, y), 1, (width, height)));
        }
        if found.len() <= speck || pure <= PURE * whole {
            continue;
        }
        // The faintest of an edge lies just past what was found.
        for (x, y) in found {
            for (x, y) in std::iter::once((x, y))
                .chain((1..=2 * scale).flat_map(|by| beside((x, y), by, (width, height))))
            {
                kept.put_pixel(x, y, Luma([byte(share(x, y) * 255.0)]));
            }
        }
    }
    kept
}

/// The pixels this far to each side of one, within a picture this size.
fn beside(
    (x, y): (u32, u32),
    by: u32,
    (width, height): (u32, u32),
) -> impl Iterator<Item = (u32, u32)> {
    [
        x.checked_sub(by).map(|x| (x, y)),
        y.checked_sub(by).map(|y| (x, y)),
        (x + by < width).then_some((x + by, y)),
        (y + by < height).then_some((x, y + by)),
    ]
    .into_iter()
    .flatten()
}

/// The box round a mask's pixels: left, top, and past the right and bottom.
fn bounds(mask: &GrayImage) -> Option<(u32, u32, u32, u32)> {
    mask.enumerate_pixels()
        .filter(|(_, _, share)| share[0] > 0)
        .map(|(x, y, _)| (x, y, x + 1, y + 1))
        .reduce(|all, one| {
            (
                all.0.min(one.0),
                all.1.min(one.1),
                all.2.max(one.2),
                all.3.max(one.3),
            )
        })
}

/// Which pixels lie in the black outside a picture's frame: those joined to
/// the picture's sides by black alone.
fn outside(pixels: &RgbaImage) -> Vec<bool> {
    let (width, height) = pixels.dimensions();
    let mut found = vec![false; pixels.pixels().len()];
    let mut next: Vec<(u32, u32)> = (0..width)
        .flat_map(|x| [(x, 0), (x, height - 1)])
        .chain((0..height).flat_map(|y| [(0, y), (width - 1, y)]))
        .collect();
    while let Some((x, y)) = next.pop() {
        let at = index(width, (x, y));
        if found[at] || light(*pixels.get_pixel(x, y)) >= BLACK {
            continue;
        }
        found[at] = true;
        next.extend((x > 0).then(|| (x - 1, y)));
        next.extend((y > 0).then(|| (x, y - 1)));
        next.extend((x + 1 < width).then_some((x + 1, y)));
        next.extend((y + 1 < height).then_some((x, y + 1)));
    }
    found
}

/// Clears what lies outside. The frame's rim was painted into the black; it
/// becomes as clear as it was dark, so no black fringe shows over the scene.
fn clear(mut pixels: RgbaImage, outside: &[bool]) -> RgbaImage {
    let (width, height) = pixels.dimensions();
    let reach = 2_u32;
    for y in 0..height {
        for x in 0..width {
            if outside[index(width, (x, y))] {
                pixels.put_pixel(x, y, Rgba([0; 4]));
                continue;
            }
            let beside = |x: u32, y: u32| outside[index(width, (x, y))];
            let rim = (1..=reach).any(|by| {
                (x >= by && beside(x - by, y))
                    || (y >= by && beside(x, y - by))
                    || (x + by < width && beside(x + by, y))
                    || (y + by < height && beside(x, y + by))
            });
            if !rim {
                continue;
            }
            let pixel = pixels.get_pixel_mut(x, y);
            let share = (f32::from(light(*pixel)) / RIM).min(1.0);
            for channel in 0..3 {
                pixel[channel] = byte(f32::from(pixel[channel]) / share.max(0.01));
            }
            pixel[3] = byte(share * 255.0);
        }
    }
    pixels
}

/// A pixel's strongest channel.
fn light(pixel: Rgba<u8>) -> u8 {
    pixel[0].max(pixel[1]).max(pixel[2])
}

/// How much redder than blue a pixel is, as gold is and moonlight is not.
fn warmth(pixel: Rgba<u8>) -> i16 {
    i16::from(pixel[0]) - i16::from(pixel[2])
}

/// The whole pixels a stretch starting here covers, within a picture this
/// long.
fn span(start: f32, length: f32, limit: u32) -> std::ops::Range<u32> {
    let at = |place: f32| floor(place.max(0.0).round()).min(limit);
    at(start)..at(start + length)
}

/// A pixel's place in a list of a picture's pixels, row by row.
const fn index(width: u32, (x, y): (u32, u32)) -> usize {
    y as usize * width as usize + x as usize
}

fn as_f32(value: u32) -> f32 {
    // No picture read is near so large.
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn byte(value: f32) -> u8 {
    u8::try_from(floor(value.round())).unwrap_or(u8::MAX)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "never below 0, and picture sizes are small"
)]
fn floor(value: f32) -> u32 {
    value.max(0.0) as u32
}

#[cfg(test)]
#[path = "panel_testing.rs"]
pub(super) mod testing;

#[cfg(test)]
#[path = "panel_tests.rs"]
mod tests;
