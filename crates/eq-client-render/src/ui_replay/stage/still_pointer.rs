//! A pointer that rests on the client while another window opens over it and
//! goes away again.
use super::*;
use bevy::window::CursorEntered;

/// How far down the main chat is scrolled.
fn scrolled(stage: &mut Stage) -> f32 {
    let world = stage.app.world_mut();
    world
        .query_filtered::<&ScrollPosition, With<crate::chat::Viewport>>()
        .iter(world)
        .next()
        .expect("the chat is drawn")
        .y
}

/// The client with more lines in its chat than it shows, and the pointer on
/// them.
fn over_the_chat() -> (Stage, Vec2) {
    let mut stage = Stage::new(&recording("dialog_replaced"));
    let mut chat = stage
        .app
        .world_mut()
        .resource_mut::<crate::chat::ChatState>();
    for line in 0..60 {
        chat.refuse(format!("line {line}"));
    }
    settle(&mut stage);
    let world = stage.app.world_mut();
    let at = world
        .query_filtered::<&UiGlobalTransform, With<crate::chat::Viewport>>()
        .iter(world)
        .next()
        .expect("the chat is drawn")
        .translation;
    stage.frame(Input::Move(at));
    (stage, at)
}

fn settle(stage: &mut Stage) {
    for _ in 0..SETTLE {
        stage.update(Duration::from_millis(16));
    }
}

/// Turns the wheel one notch up, and tells whether the chat scrolled.
fn turns(stage: &mut Stage) -> bool {
    let before = scrolled(stage);
    stage.frame(Input::Wheel {
        lines: true,
        by: Vec2::Y,
    });
    settle(stage);
    scrolled(stage) < before
}

#[test]
fn the_wheel_works_again_once_nothing_covers_a_resting_pointer() {
    let (mut stage, at) = over_the_chat();
    assert!(turns(&mut stage));

    stage.frame(Input::Leave);
    assert!(!turns(&mut stage), "the pointer is on another window");

    // winit names no place: it is the one it told last.
    let window = stage.window;
    stage.write(CursorEntered { window });
    stage.update(Duration::from_millis(16));
    let place = stage.window().physical_cursor_position();
    assert!(place.is_some_and(|place| place.distance(at) < 0.01));
    assert!(turns(&mut stage));
}

#[test]
fn a_pointer_that_only_passed_over_the_window_is_not_on_it() {
    let (mut stage, _) = over_the_chat();
    stage.frame(Input::Leave);
    let window = stage.window;
    stage.write(CursorEntered { window });
    stage.frame(Input::Leave);
    assert_eq!(stage.window().physical_cursor_position(), None);
    assert!(!turns(&mut stage));
}
