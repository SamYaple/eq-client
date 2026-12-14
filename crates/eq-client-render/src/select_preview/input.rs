//! Preview-only orbit and wheel zoom: never turns or selects the character.
use super::{Listed, Preview};
use crate::{OrbitCamera, camera, options, windows};
use bevy::{
    input::mouse::{MouseButtonInput, MouseMotion},
    prelude::*,
    window::{PrimaryWindow, WindowFocused},
};

#[derive(Default)]
pub(crate) struct Drag {
    listed: Option<Listed>,
    held: bool,
}

/// A fresh right press on the preview captures until release or cancellation.
/// Moving across UI during capture does not transfer the gesture to a control.
#[allow(clippy::too_many_arguments)]
pub(crate) fn orbit_input(
    mut preview: ResMut<Preview>,
    mut drag: Local<Drag>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut motion: MessageReader<MouseMotion>,
    mut focus: MessageReader<WindowFocused>,
    keyboard: Res<ButtonInput<KeyCode>>,
    held: Res<ButtonInput<MouseButton>>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    ui: windows::pointer::PointerUi,
    options: Res<options::OptionsState>,
    wheel: Res<windows::pointer::Wheel>,
    online: Res<crate::online::OnlineState>,
    scripted: Option<Res<crate::script::WorldInput>>,
    mut cameras: Query<&mut OrbitCamera>,
) {
    let window = windows.single().ok();
    let primary = window.map(|(entity, _)| entity);
    let lost_focus = focus
        .read()
        .any(|event| Some(event.window) == primary && !event.focused);
    let listed = preview.showing().then_some(preview.shown).flatten();
    let available = listed.is_some()
        && window.is_some_and(|(_, window)| window.focused)
        && !lost_focus
        && !keyboard.just_pressed(KeyCode::Escape);
    if !available || drag.listed != listed || !held.pressed(MouseButton::Right) {
        drag.held = false;
    }
    drag.listed = listed;
    for event in buttons.read().filter(|event| Some(event.window) == primary) {
        if event.button == MouseButton::Right {
            drag.held = event.state.is_pressed()
                && available
                && window
                    .and_then(|(_, window)| window.physical_cursor_position())
                    .is_some_and(|cursor| !ui.contains(cursor));
            if drag.held {
                preview.turning = false;
            }
        }
    }
    // A captured RMB drag can cross UI; its wheel still belongs to the UI
    // beneath the pointer. Reuse the in-game exponential notch scale without
    // entering its first-person modes or altering the character's heading.
    let preview_gesture = scripted
        .as_deref()
        .is_some_and(|input| input.preview.is_some());
    let scripted_point = scripted
        .as_deref()
        .filter(|input| input.active)
        .and_then(|input| input.preview)
        .filter(|(listed, _)| preview.input_key(&online) == Some(*listed))
        .map(|(_, point)| point);
    // The executor finds uncovered preview space; check it again here after
    // this frame's UI updates, through the same geometry as native input.
    let scripted_clear = scripted_point.is_some_and(|point| {
        window.is_some_and(|(_, window)| !ui.covers(point * window.scale_factor()))
    });
    let wheel_ready = if preview_gesture {
        scripted_clear
    } else {
        available
            && window
                .and_then(|(_, window)| window.physical_cursor_position())
                .is_some_and(|cursor| !ui.contains(cursor))
    };
    if wheel_ready
        && options.options.wheel_zoom
        && wheel.surface.is_none()
        && wheel.lines != 0.0
        && wheel.lines.is_finite()
        && let Ok(mut camera) = cameras.single_mut()
    {
        camera.radius = (camera.radius * (-wheel.lines * 0.12).exp()).clamp(
            eq_client_core::select_spots::MIN_DISTANCE,
            preview.zoom_limit(),
        );
        // Taking control stops the turn even at a zoom bound, just as a
        // captured RMB press does before it has moved.
        preview.turning = false;
    }
    if !drag.held {
        motion.clear();
        return;
    }
    let delta: Vec2 = motion.read().map(|event| event.delta).sum();
    let turn = options
        .options
        .turn_per_pixel(camera::screen_width(window.map(|(_, window)| window)));
    let rise = if options.options.invert_y { -1.0 } else { 1.0 };
    if let Ok(mut camera) = cameras.single_mut() {
        camera.yaw -= delta.x * turn;
        camera.pitch = (camera.pitch - delta.y * turn * rise).clamp(-1.45, 1.45);
    }
}

#[cfg(test)]
mod tests;
