use super::*;

fn style() -> Style {
    Style::parse("[Path]\nShapeSet=Set\n[Set]\nA=\n[A]\nPoints=3").unwrap()
}

fn samples() -> [Sample; 2] {
    [
        Sample {
            position: [1.0, 2.0, 3.0],
            tangent: [1.0, 0.0, 0.0],
            scale: 1.0,
            twist: 0.0,
            texture_coordinate: 0.0,
            color: [255; 4],
            draw_opacity: 255,
        },
        Sample {
            position: [4.0, 6.0, 8.0],
            tangent: [1.0, 0.0, 0.0],
            scale: 1.0,
            twist: 0.0,
            texture_coordinate: 1.0,
            color: [255; 4],
            draw_opacity: 255,
        },
    ]
}

#[test]
fn find_path_frame_clock_strict_threshold_stall_zero_and_missing_frames() {
    let mut clock = FrameClock::start(100);
    assert_eq!(clock.poll(100, 10, 3), Some(0));
    assert_eq!(clock.poll(110, 10, 3), Some(0));
    assert_eq!(clock.poll(111, 10, 3), Some(1));
    assert_eq!(clock.poll(10_000, 10, 3), Some(2));
    assert_eq!(clock.poll(10_000, 10, 3), Some(2));
    assert_eq!(clock.poll(10_011, 10, 3), Some(0));
    assert_eq!(clock.poll(10_011, 0, 3), Some(0));
    assert_eq!(clock.poll(10_012, 0, 3), Some(1));
    assert_eq!(clock.poll(10_013, 0, 0), None);
    // Only successful image handles are passed in; wrapping uses that count.
    let mut clock = FrameClock::start(0);
    assert_eq!(clock.poll(11, 10, 2), Some(1));
    assert_eq!(clock.poll(22, 10, 2), Some(0));
    assert_eq!(clock.poll(1, 10, 2), Some(0));
}

#[test]
fn find_path_frame_clock_30_and_60_hz_poll_once_without_catchup() {
    for step in [16, 33] {
        let mut clock = FrameClock::start(0);
        let mut last = 0;
        let mut expected = 0;
        for now in (0..1000).step_by(step) {
            if now - last > 25 {
                expected = (expected + 1) % 3;
                last = now;
            }
            assert_eq!(clock.poll(now, 25, 3), Some(expected));
        }
    }
}

#[test]
fn find_path_end_suppresses_late_geometry_until_an_intentional_new_request() {
    let mut path = ReceivedPath::default();
    let style = style();
    assert!(!path.request(7, 0));
    assert!(!path.receive(7, &style, &samples(), 0).unwrap());
    path.enter(Some(7));
    assert!(path.request(7, 0));
    assert!(path.receive(7, &style, &samples(), 1).unwrap());
    assert!(path.mesh().is_some());
    assert_eq!(path.frame(1, 10, 0), None);
    assert_eq!(path.frame(1, 10, 2), Some(0));
    path.end();
    assert!(path.mesh().is_none());
    assert_eq!(path.frame(500, 10, 2), None);
    assert!(!path.receive(7, &style, &samples(), 500).unwrap());
    path.enter(Some(7));
    assert!(!path.receive(7, &style, &samples(), 501).unwrap());
    assert!(path.request(7, 502));
    assert!(path.receive(7, &style, &samples(), 503).unwrap());
    // Still unattributed: this receipt cannot identify a particular request.
    assert_eq!(path.frame(503, 10, 2), Some(0));
}

#[test]
fn find_path_admission_changes_and_invalid_replacements_clear_visual_custody() {
    let mut path = ReceivedPath::default();
    let style = style();
    path.enter(Some(7));
    assert!(path.request(7, 0));
    assert!(path.receive(7, &style, &samples(), 1).unwrap());
    assert_eq!(
        path.receive(7, &style, &[], 2),
        Err(GeometryError::Incomplete)
    );
    assert!(path.mesh().is_none());
    assert!(path.receive(7, &style, &samples(), 3).unwrap());
    path.enter(Some(8));
    assert!(path.mesh().is_none());
    assert!(!path.request(7, 4));
    assert!(!path.receive(7, &style, &samples(), 4).unwrap());
    assert!(!path.receive(8, &style, &samples(), 4).unwrap());
    assert!(path.request(8, 5));
    assert!(path.receive(8, &style, &samples(), 6).unwrap());
    // A stale admission cannot overwrite a current visible path.
    let current = path.mesh().cloned();
    assert!(!path.receive(7, &style, &[], 7).unwrap());
    assert_eq!(path.mesh(), current.as_ref());
    path.enter(None);
    assert!(path.mesh().is_none());
    assert!(!path.request(8, 8));
}

#[test]
fn find_path_new_request_and_style_epoch_start_at_first_ready_frame() {
    let mut path = ReceivedPath::default();
    let style = style();
    path.enter(Some(7));
    assert!(path.request(7, 0));
    assert!(path.receive(7, &style, &samples(), 1).unwrap());
    assert_eq!(path.frame(12, 10, 3), Some(1));
    assert!(path.request(7, 13));
    assert!(path.mesh().is_none());
    assert_eq!(path.frame(14, 10, 3), None);
    assert!(path.receive(7, &style, &samples(), 15).unwrap());
    assert_eq!(path.frame(15, 10, 3), Some(0));
    let mut clock = FrameClock::start(100);
    assert_eq!(clock.poll(111, 10, 3), Some(1));
    clock = FrameClock::start(112);
    assert_eq!(clock.poll(112, 10, 1), Some(0));
}
