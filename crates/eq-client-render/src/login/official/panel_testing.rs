//! A made-up login picture laid out as the original's, in this test's own
//! plain shapes.
use super::*;

/// The logo's gold, and the greyer gold of the frame's ornaments.
pub(in crate::login::official) const GOLD: Rgba<u8> = Rgba([220, 150, 30, 255]);
pub(super) const ORNAMENT: Rgba<u8> = Rgba([200, 175, 135, 255]);
pub(super) const MOON: Rgba<u8> = Rgba([230, 235, 240, 255]);
const NIGHT: Rgba<u8> = Rgba([5, 6, 8, 255]);

/// The logo's letters as one bar, and the trademark sign beyond it.
pub(in crate::login::official) const LETTERS: [u32; 4] = [300, 40, 600, 140];
pub(super) const SIGN: [u32; 4] = [606, 98, 611, 104];

/// Where a stock screen's controls lie.
pub(super) const CONTROLS: Area = Area {
    x: 325.0,
    y: 165.0,
    width: 250.0,
    height: 271.0,
};

/// The whole picture, the moon on its left.
pub(in crate::login::official) fn picture() -> RgbaImage {
    let mut picture = RgbaImage::from_fn(640, 480, |x, y| {
        if !(10..637).contains(&x) || !(11..474).contains(&y) {
            Rgba([0, 0, 0, 255])
        } else if x < 13 || y < 14 || x >= 634 || y >= 471 {
            ORNAMENT
        } else if x < 290 {
            MOON
        } else {
            NIGHT
        }
    });
    let mut fill = |[left, top, right, bottom]: [u32; 4], with| {
        for y in top..bottom {
            for x in left..right {
                picture.put_pixel(x, y, with);
            }
        }
    };
    // The ornate corners, a crest above the frame, and the logo.
    for (top, bottom) in [(14, 36), (434, 471)] {
        fill([286, top, 296, bottom], ORNAMENT);
        fill([603, top, 613, bottom], ORNAMENT);
    }
    fill([440, 4, 459, 14], ORNAMENT);
    fill(LETTERS, GOLD);
    fill(SIGN, GOLD);
    picture
}

/// The six tiles the original cuts its picture into: each one's place on the
/// screen, and its picture, 256 pixels square.
pub(in crate::login::official) fn tiles(picture: &RgbaImage) -> Vec<([u32; 4], RgbaImage)> {
    let mut tiles = Vec::new();
    for top in [0, 256] {
        for left in [0, 256, 512] {
            let (width, height) = ((640 - left).min(256), (480 - top).min(256));
            let tile = RgbaImage::from_fn(256, 256, |x, y| {
                picture
                    .get_pixel_checked(left + x, top + y)
                    .copied()
                    .unwrap_or(Rgba([0, 0, 0, 255]))
            });
            tiles.push(([left, top, width, height], tile));
        }
    }
    tiles
}
