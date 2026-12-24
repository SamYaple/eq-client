use super::*;

/// Up 5 and down again, 10 across, and on down at the same speed.
fn hop() -> Leap {
    let arc = std::array::from_fn(|point| {
        let across = f32::from(u8::try_from(point).unwrap());
        (across, 5.0 - (across - 5.0) * (across - 5.0) / 5.0)
    });
    Leap::new(1.5, arc).unwrap()
}

#[test]
fn a_jump_reaches_farther_down_than_up() {
    let hop = hop();
    for (rise, across) in [(0.0, 10.0), (4.8, 6.0), (-15.0, 15.0)] {
        assert!((hop.reach(rise) - across).abs() < 0.05, "{rise}");
    }
    // Higher than it goes at all.
    assert_eq!(hop.reach(5.5), 0.0);
    assert!(Leap::new(1.5, [(0.0, 0.0); Leap::POINTS]).is_none());
}
