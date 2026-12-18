//! Comparing a new picture with its baseline, and drawing where they differ.
use crate::scenes::{Mask, Tolerance};
use image::{Rgb, RgbImage};
use serde::Serialize;

/// What a comparison found.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Comparison {
    /// Share of unmasked pixels that changed.
    pub changed_fraction: f64,
    /// The worst tile's share of changed pixels.
    pub worst_tile_fraction: f64,
    /// Top-left corner of the worst tile, in pixels.
    pub worst_tile: [u32; 2],
    /// Mean brightness of the new picture minus the baseline's (0 to 255 scale).
    pub mean_luma_shift: f64,
    /// Largest single channel change seen anywhere unmasked.
    pub max_channel_delta: u8,
    /// Tiles over their limit, by top-left corner.
    pub failing_tiles: Vec<[u32; 2]>,
    /// Why the comparison failed; empty when it passed.
    pub failures: Vec<String>,
}

impl Comparison {
    /// Whether the new picture is within tolerance.
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
    }
}

fn masked(masks: &[Mask], x: u32, y: u32) -> bool {
    masks.iter().any(|&[left, top, width, height]| {
        x >= left && x < left.saturating_add(width) && y >= top && y < top.saturating_add(height)
    })
}

/// Rec. 601 brightness, 0 to 255.
fn luma(pixel: Rgb<u8>) -> f64 {
    let [red, green, blue] = pixel.0;
    0.299 * f64::from(red) + 0.587 * f64::from(green) + 0.114 * f64::from(blue)
}

/// A dim grey copy of a pixel: 35% of its Rec. 601 brightness, rounded down.
fn dim_grey(pixel: Rgb<u8>) -> u8 {
    let [red, green, blue] = pixel.0.map(u32::from);
    let dimmed = (299 * red + 587 * green + 114 * blue) * 35 / 100_000;
    u8::try_from(dimmed).unwrap_or(u8::MAX)
}

fn delta(left: Rgb<u8>, right: Rgb<u8>) -> u8 {
    left.0
        .iter()
        .zip(right.0)
        .map(|(&from, to)| from.abs_diff(to))
        .max()
        .unwrap_or(0)
}

/// A count over pixels as a share.
fn share(part: u32, whole: u32) -> f64 {
    if whole == 0 {
        0.0
    } else {
        f64::from(part) / f64::from(whole)
    }
}

/// Compares `actual` with `expected`. Pictures of different sizes fail
/// outright, since a size change is itself a regression.
pub fn compare(
    expected: &RgbImage,
    actual: &RgbImage,
    masks: &[Mask],
    tolerance: Tolerance,
) -> Comparison {
    if expected.dimensions() != actual.dimensions() {
        return Comparison {
            changed_fraction: 1.0,
            worst_tile_fraction: 1.0,
            worst_tile: [0, 0],
            mean_luma_shift: 0.0,
            max_channel_delta: u8::MAX,
            failing_tiles: Vec::new(),
            failures: vec![format!(
                "size changed from {}x{} to {}x{}",
                expected.width(),
                expected.height(),
                actual.width(),
                actual.height()
            )],
        };
    }
    let (width, height) = expected.dimensions();
    let tile = tolerance.tile;
    let columns = width.div_ceil(tile);
    let rows = height.div_ceil(tile);
    let mut tiles = vec![(0_u32, 0_u32); (columns * rows) as usize];
    let (mut changed, mut counted) = (0_u32, 0_u32);
    let (mut expected_luma, mut actual_luma) = (0.0, 0.0);
    let mut max_channel_delta = 0;
    for (x, y, &before) in expected.enumerate_pixels() {
        if masked(masks, x, y) {
            continue;
        }
        let after = *actual.get_pixel(x, y);
        let moved = delta(before, after);
        max_channel_delta = max_channel_delta.max(moved);
        expected_luma += luma(before);
        actual_luma += luma(after);
        counted += 1;
        let cell = &mut tiles[((y / tile) * columns + x / tile) as usize];
        cell.1 += 1;
        if moved > tolerance.channel {
            changed += 1;
            cell.0 += 1;
        }
    }
    let changed_fraction = share(changed, counted);
    let mean_luma_shift = if counted == 0 {
        0.0
    } else {
        (actual_luma - expected_luma) / f64::from(counted)
    };
    // A tile mostly under masks says too little to judge on its own.
    let minimum = tile.saturating_mul(tile) / 4;
    let (mut worst_tile_fraction, mut worst_tile) = (0.0, [0, 0]);
    let mut failing_tiles = Vec::new();
    for (index, &(tile_changed, tile_counted)) in (0_u32..).zip(&tiles) {
        if tile_counted < minimum {
            continue;
        }
        let fraction = share(tile_changed, tile_counted);
        let corner = [(index % columns) * tile, (index / columns) * tile];
        if fraction > worst_tile_fraction {
            worst_tile_fraction = fraction;
            worst_tile = corner;
        }
        if fraction > tolerance.tile_fraction {
            failing_tiles.push(corner);
        }
    }
    let mut failures = Vec::new();
    if changed_fraction > tolerance.changed_fraction {
        failures.push(format!(
            "{:.2}% of pixels changed (limit {:.2}%)",
            changed_fraction * 100.0,
            tolerance.changed_fraction * 100.0
        ));
    }
    if !failing_tiles.is_empty() {
        failures.push(format!(
            "{} tile(s) of {tile}x{tile} changed over {:.0}%, worst {:.0}% at {},{}",
            failing_tiles.len(),
            tolerance.tile_fraction * 100.0,
            worst_tile_fraction * 100.0,
            worst_tile[0],
            worst_tile[1]
        ));
    }
    if mean_luma_shift.abs() > tolerance.mean_luma {
        failures.push(format!(
            "mean brightness moved {mean_luma_shift:+.1} (limit {:.1})",
            tolerance.mean_luma
        ));
    }
    Comparison {
        changed_fraction,
        worst_tile_fraction,
        worst_tile,
        mean_luma_shift,
        max_channel_delta,
        failing_tiles,
        failures,
    }
}

/// A picture of where `actual` differs: the new picture dimmed to grey,
/// changed pixels red, masked regions tinted blue, failing tiles outlined
/// yellow.
pub fn diff_picture(
    expected: &RgbImage,
    actual: &RgbImage,
    masks: &[Mask],
    tolerance: Tolerance,
    comparison: &Comparison,
) -> RgbImage {
    let (width, height) = actual.dimensions();
    let mut picture = RgbImage::from_fn(width, height, |x, y| {
        let after = *actual.get_pixel(x, y);
        let grey = dim_grey(after);
        if masked(masks, x, y) {
            return Rgb([grey, grey, grey.saturating_add(70)]);
        }
        let changed = expected
            .get_pixel_checked(x, y)
            .is_none_or(|&before| delta(before, after) > tolerance.channel);
        if changed {
            Rgb([255, 40, 40])
        } else {
            Rgb([grey, grey, grey])
        }
    });
    let tile = tolerance.tile;
    for &[left, top] in &comparison.failing_tiles {
        let right = (left + tile).min(width) - 1;
        let bottom = (top + tile).min(height) - 1;
        for x in left..=right {
            picture.put_pixel(x, top, Rgb([255, 220, 0]));
            picture.put_pixel(x, bottom, Rgb([255, 220, 0]));
        }
        for y in top..=bottom {
            picture.put_pixel(left, y, Rgb([255, 220, 0]));
            picture.put_pixel(right, y, Rgb([255, 220, 0]));
        }
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOLERANCE: Tolerance = Tolerance {
        channel: 20,
        changed_fraction: 0.003,
        tile: 16,
        tile_fraction: 0.05,
        mean_luma: 3.0,
    };

    fn flat(value: u8) -> RgbImage {
        RgbImage::from_pixel(320, 160, Rgb([value, value, value]))
    }

    #[test]
    fn identical_pictures_pass() {
        let picture = flat(100);
        let result = compare(&picture, &picture, &[], TOLERANCE);
        assert!(result.passed());
        assert_eq!(result.max_channel_delta, 0);
    }

    #[test]
    fn small_noise_under_the_channel_limit_passes() {
        let expected = flat(100);
        let mut actual = flat(100);
        for (x, y, pixel) in actual.enumerate_pixels_mut() {
            if (x + y) % 3 == 0 {
                *pixel = Rgb([110, 95, 100]);
            }
        }
        assert!(compare(&expected, &actual, &[], TOLERANCE).passed());
    }

    #[test]
    fn a_thin_local_break_fails_on_its_tile_though_the_whole_share_is_small() {
        // A see-through window edge: a 1-pixel line, 30 pixels long.
        let expected = flat(100);
        let mut actual = flat(100);
        for y in 40..70 {
            for x in 64..65 {
                actual.put_pixel(x, y, Rgb([250, 250, 250]));
            }
        }
        let result = compare(&expected, &actual, &[], TOLERANCE);
        assert!(result.changed_fraction < TOLERANCE.changed_fraction);
        assert!(!result.passed(), "{result:?}");
        assert_ne!(result.failing_tiles.len(), 0);
    }

    #[test]
    fn an_even_darkening_fails_on_brightness_alone() {
        let result = compare(&flat(100), &flat(90), &[], TOLERANCE);
        assert_eq!(result.changed_fraction, 0.0);
        assert!(!result.passed());
        assert!(result.mean_luma_shift < -9.0);
    }

    #[test]
    fn masked_regions_are_ignored() {
        let expected = flat(100);
        let mut actual = flat(100);
        for y in 0..64 {
            for x in 0..64 {
                actual.put_pixel(x, y, Rgb([0, 255, 0]));
            }
        }
        assert!(!compare(&expected, &actual, &[], TOLERANCE).passed());
        assert!(compare(&expected, &actual, &[[0, 0, 64, 64]], TOLERANCE).passed());
    }

    #[test]
    fn a_size_change_fails() {
        let result = compare(&flat(1), &RgbImage::new(10, 10), &[], TOLERANCE);
        assert!(!result.passed());
        assert!(result.failures[0].contains("size changed"));
    }

    #[test]
    fn the_diff_marks_changes_red_and_outlines_failing_tiles() {
        let expected = flat(100);
        let mut actual = flat(100);
        actual.put_pixel(40, 40, Rgb([255, 255, 255]));
        let tight = Tolerance {
            tile_fraction: 0.0,
            ..TOLERANCE
        };
        let result = compare(&expected, &actual, &[], tight);
        let picture = diff_picture(&expected, &actual, &[], tight, &result);
        assert_eq!(*picture.get_pixel(40, 40), Rgb([255, 40, 40]));
        assert_eq!(*picture.get_pixel(32, 32), Rgb([255, 220, 0]));
        assert_eq!(*picture.get_pixel(100, 100), Rgb([35, 35, 35]));
    }
}
