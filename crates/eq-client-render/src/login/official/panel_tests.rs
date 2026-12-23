use super::testing::{CONTROLS, GOLD, LETTERS, MOON, ORNAMENT, SIGN, picture, tiles};
use super::*;
use eq_client_assets::sidl::Piece;

/// The picture as the login screen's pieces give it, each texture `scale`
/// times as fine.
fn read(picture: &RgbaImage, scale: u32) -> Option<Picture> {
    let tiles = tiles(picture);
    let pieces: Vec<_> = tiles
        .iter()
        .enumerate()
        .map(|(number, ([x, y, width, height], _))| {
            let element = Element::Image {
                id: None,
                area: Area {
                    x: as_f32(*x),
                    y: as_f32(*y),
                    width: as_f32(*width),
                    height: as_f32(*height),
                },
                piece: Some(Piece {
                    texture: number.to_string(),
                    x: 0,
                    y: 0,
                    width: width * scale,
                    height: height * scale,
                }),
            };
            (String::new(), element)
        })
        .collect();
    Picture::of(&pieces, (640.0, 480.0), |file| {
        let tile = &tiles[file.parse::<usize>().unwrap()].1;
        let size = 256 * scale;
        Some(image::imageops::resize(
            tile,
            size,
            size,
            image::imageops::FilterType::Nearest,
        ))
    })
}

fn logo(picture: &RgbaImage) -> Option<Logo> {
    read(picture, 1).unwrap().logo(&CONTROLS)
}

/// The logo's pixel at this place on the login screen.
fn at(logo: &Logo, x: u32, y: u32) -> Rgba<u8> {
    let (left, top) = (floor(logo.area.x), floor(logo.area.y));
    *logo.image.get_pixel(x - left, y - top)
}

#[test]
fn tiles_make_the_picture_they_were_cut_from() {
    let picture = picture();
    assert_eq!(read(&picture, 1).unwrap().pixels, picture);
    let fine = read(&picture, 2).unwrap();
    assert_eq!((fine.scale, fine.pixels.dimensions()), (2, (1280, 960)));
    assert_eq!(fine.pixels.get_pixel(601, 121), picture.get_pixel(300, 60));
}

#[test]
fn the_logo_is_cut_along_its_letters_with_only_a_shadow_round_them() {
    let logo = logo(&picture()).unwrap();
    let [left, top, right, bottom] = LETTERS;
    let letters = logo.letters();
    assert_eq!((letters.x, letters.y), (as_f32(left), as_f32(top)));
    assert_eq!(letters.width, as_f32(SIGN[2] - left));
    assert_eq!(letters.height, as_f32(bottom - top));
    for (x, y) in [
        (left, top),
        (right - 1, bottom - 1),
        (450, 90),
        (SIGN[0], SIGN[1]),
    ] {
        assert_eq!(at(&logo, x, y), GOLD, "{x},{y}");
    }
    // Black round it, fading to nothing before the picture's edge.
    for (x, y) in [(left - 3, 90), (450, bottom + 3)] {
        let shade = at(&logo, x, y);
        assert_eq!([shade[0], shade[1], shade[2]], [0; 3]);
        assert!((80..250).contains(&shade[3]), "{shade:?}");
    }
    let (width, height) = logo.image.dimensions();
    for (x, y) in [(0, height / 2), (width / 2, 0), (width - 1, height - 1)] {
        assert!(logo.image.get_pixel(x, y)[3] < 12, "{x},{y}");
    }
    // Neither the frame nor the moon comes along.
    for own in logo.image.pixels().filter(|pixel| pixel[3] == u8::MAX) {
        assert!(*own != ORNAMENT && *own != MOON, "{own:?}");
    }
}

#[test]
fn a_letters_soft_edge_keeps_its_gold_and_loses_the_night_behind_it() {
    let mut picture = picture();
    let [left, ..] = LETTERS;
    for y in 60..120 {
        picture.put_pixel(left - 1, y, Rgba([110, 75, 15, 255]));
        picture.put_pixel(left - 2, y, Rgba([35, 25, 10, 255]));
    }
    let logo = logo(&picture).unwrap();
    let edge = at(&logo, left - 2, 90);
    assert!(edge[3] < 255 && edge[0] > edge[2], "{edge:?}");
    assert_eq!(at(&logo, left - 1, 90)[3], 255);
}

#[test]
fn a_finer_pack_gives_a_finer_logo_in_the_same_place() {
    let plain = logo(&picture()).unwrap();
    let fine = read(&picture(), 2).unwrap().logo(&CONTROLS).unwrap();
    assert_eq!(fine.area, plain.area);
    let (width, height) = plain.image.dimensions();
    assert_eq!(fine.image.dimensions(), (width * 2, height * 2));
}

#[test]
fn a_picture_without_a_logo_gives_none() {
    let blank = RgbaImage::from_pixel(640, 480, Rgba([0, 0, 0, 0]));
    assert!(logo(&blank).is_none());
    // The frame alone, or a few gold specks, are none either.
    let mut bare = picture();
    let [left, top, right, bottom] = LETTERS;
    for (x, y) in (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y))) {
        bare.put_pixel(x, y, Rgba([5, 6, 8, 255]));
    }
    assert!(logo(&bare).is_none());
    for x in (left..right).step_by(20) {
        bare.put_pixel(x, 90, GOLD);
    }
    assert!(logo(&bare).is_none());
}

#[test]
fn a_picture_with_a_part_missing_is_not_read() {
    let piece = |file: &str| {
        let area = Area {
            x: 0.0,
            y: 0.0,
            width: 640.0,
            height: 480.0,
        };
        let piece = Piece {
            texture: file.into(),
            x: 0,
            y: 0,
            width: 640,
            height: 480,
        };
        (
            String::new(),
            Element::Image {
                id: None,
                area,
                piece: Some(piece),
            },
        )
    };
    let here = |file: &str| (file == "here").then(picture);
    assert!(Picture::of(&[piece("here")], (640.0, 480.0), here).is_some());
    assert!(Picture::of(&[piece("here"), piece("gone")], (640.0, 480.0), here).is_none());
    assert!(Picture::of(&[], (640.0, 480.0), here).is_none());
}

#[test]
fn a_framed_picture_loses_only_what_lies_outside_its_frame() {
    let framed = read(&picture(), 1).unwrap().framed().unwrap();
    assert_eq!(framed.get_pixel(3, 200)[3], 0);
    assert_eq!(*framed.get_pixel(20, 200), MOON);
    assert_eq!(*framed.get_pixel(11, 200), ORNAMENT);
    let black = RgbaImage::from_pixel(640, 480, Rgba([0, 0, 0, 255]));
    assert!(read(&black, 1).unwrap().framed().is_none());
}
