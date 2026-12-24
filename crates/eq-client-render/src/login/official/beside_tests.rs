use super::*;

/// The windows the form is laid out for.
const WINDOWS: [(f32, f32); 7] = [
    (800.0, 600.0),
    (1024.0, 768.0),
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3440.0, 1440.0),
];

/// The box round the stock skin's logo and controls, about.
const FORM: Area = Area {
    x: 325.0,
    y: 26.0,
    width: 250.0,
    height: 450.0,
};

fn form_of(beside: &Beside) -> Area {
    Area {
        x: beside.origin.x + FORM.x,
        y: beside.origin.y + FORM.y,
        ..FORM
    }
}

#[test]
fn everything_stands_whole_and_in_order_in_every_window() {
    for window in WINDOWS {
        for (batch, cache) in [(true, false), (true, true), (false, true)] {
            let beside = Beside::in_window(window, &FORM, batch, cache).unwrap();
            let form = form_of(&beside);
            let name = Area {
                y: beside.picker.y - PICKER_NAME,
                height: PICKER_NAME,
                ..beside.picker
            };
            assert_eq!(beside.cache.is_some(), cache);
            let mut column = vec![name, beside.picker, form];
            if batch {
                column.push(beside.prebuild);
            }
            column.extend(beside.cache);
            for one in &column {
                assert!(
                    one.x >= 16.0
                        && one.y >= 16.0
                        && one.x + one.width <= window.0 - 16.0
                        && one.y + one.height <= window.1 - 16.0,
                    "{window:?} {one:?}"
                );
                // On whole pixels, so the skin's art stays sharp.
                assert_eq!((one.x.fract(), one.y.fract()), (0.0, 0.0), "{window:?}");
                let middle = one.x + one.width / 2.0;
                assert!(
                    (middle - middle_of(&form)).abs() <= 1.0,
                    "{window:?} {one:?}"
                );
            }
            for pair in column.windows(2) {
                assert!(pair[0].y + pair[0].height <= pair[1].y, "{window:?}");
            }
            // As much above it all as under it, to a pixel.
            let last = column.last().unwrap();
            let below = window.1 - (last.y + last.height);
            assert!((name.y - below).abs() <= 1.0, "{window:?}");
            // The scene is darkest before the form begins, and left alone well
            // before the window's left.
            let darkest = middle_of(&form) - DARKEST;
            assert!(
                beside.darkens >= 16.0 && beside.darkens < form.x,
                "{window:?}"
            );
            assert!(darkest > beside.darkens + 200.0, "{window:?}");
            // The words at the foot keep clear of the form.
            assert!(
                beside.words.y - 2.0 * LINE >= form.y + form.height
                    || beside.words.x + 520.0 < form.x
            );
        }
    }
}

fn middle_of(area: &Area) -> f32 {
    area.x + area.width / 2.0
}

#[test]
fn the_scene_keeps_what_the_form_leaves() {
    for window in WINDOWS {
        let beside = Beside::in_window(window, &FORM, true, false).unwrap();
        let share = free_share(window);
        assert!((0.4..0.85).contains(&share), "{window:?} {share}");
        assert!(share * window.0 < form_of(&beside).x);
    }
    assert!((free_share((640.0, 480.0)) - 1.0).abs() < f32::EPSILON);
}

#[test]
fn a_window_too_small_for_both_keeps_the_screen_as_it_is() {
    for window in [(799.0, 1000.0), (1000.0, 599.0), (640.0, 480.0)] {
        assert_eq!(Beside::in_window(window, &FORM, true, false), None);
    }
}

#[test]
fn the_darkening_begins_from_nothing_and_never_lightens() {
    let covers: Vec<f32> = darkness().iter().map(|stop| stop.color.alpha()).collect();
    assert!(covers[0].abs() < f32::EPSILON);
    assert!(covers.windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(covers.last().is_some_and(|last| (0.7..0.8).contains(last)));
}
