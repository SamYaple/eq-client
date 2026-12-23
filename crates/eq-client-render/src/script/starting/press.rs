//! Starting a step that presses keys or moves the camera or the wheel.
use crate::script::*;

/// Starts the step; false when it stopped the run or could not start.
#[allow(clippy::too_many_lines)]
pub(super) fn started(frame: Frame<'_, '_, '_>, step: &Step) -> bool {
    let Frame {
        commands,
        script,
        keys,
        mouse,
        online,
        asks,
        observed,
        players,
        cameras,
        buttons,
        aim,
        detached_camera,
        ..
    } = frame;
    match step {
        Step::PressWindow(name) => {
            let window = crate::windows::WindowId::named(name)
                .filter(|window| window.describe().toggle != crate::windows::Toggle::Never);
            if let Some(window) = window.filter(|_| online.world().in_world()) {
                asks.ask(crate::windows::Toggled(window));
            } else {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "that window shortcut needs a character in the world",
                );
                return false;
            }
        }
        Step::Press(chord) | Step::Hold(chord, _) => {
            for key in chord {
                keys.press(*key);
            }
            script.held.clone_from(chord);
        }
        Step::KeyDown(chord) => {
            for key in chord {
                if !script.latched.contains(key) {
                    keys.press(*key);
                    script.latched.push(*key);
                }
            }
        }
        Step::KeyUp(chord) => {
            for key in chord {
                if let Some(index) = script.latched.iter().position(|held| held == key) {
                    script.latched.remove(index);
                    if !script.held.contains(key) {
                        keys.release(*key);
                    }
                }
            }
        }
        Step::Camera {
            heading,
            relative,
            pitch,
            radius,
        } => {
            let base = if *relative {
                players
                    .single()
                    .map_or(0.0, |transform| report::placement(transform).3)
            } else {
                0.0
            };
            for mut camera in &mut *cameras {
                // The view holds the pitch and distance within its own
                // ranges from the next frame, as it holds the mouse's.
                camera.reset_view();
                camera.yaw = crate::behind(eq_client_core::render_heading(base + *heading));
                camera.pitch = pitch.to_radians();
                if let Some(radius) = radius {
                    camera.radius = *radius;
                }
            }
            return false;
        }
        Step::PreviewWheel(_) | Step::WorldWheel(_) | Step::WorldLook { .. } => {
            let preview_wheel = matches!(step, Step::PreviewWheel(_));
            if !script.background_owns_input() {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    if preview_wheel {
                        "preview wheel requires background input ownership"
                    } else {
                        "world gestures require background input ownership"
                    },
                );
                return false;
            }
            let preview_key = preview_wheel
                .then(|| {
                    observed
                        .14
                        .4
                        .as_deref()
                        .and_then(|preview| preview.input_key(&*online))
                })
                .flatten();
            if (preview_wheel && preview_key.is_none())
                || (!preview_wheel
                    && ((online.enabled && online.script_world().is_none())
                        || online.selection.is_some()
                        || online.world().is_dead()
                        || online.world().is_unconscious()))
                || players.single().is_err()
                || cameras.single().is_err()
                // The free camera looks, but has nothing to zoom.
                || (!matches!(step, Step::WorldLook { .. })
                    && detached_camera.iter().any(|free| free))
            {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    if preview_wheel {
                        "preview wheel needs the loaded selected character and attached camera"
                    } else if matches!(step, Step::WorldLook { .. }) {
                        "a world look needs an admitted player"
                    } else {
                        "a world wheel needs an admitted player and attached camera"
                    },
                );
                return false;
            }
            let Some(at) = aim.world_at() else {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    if preview_wheel {
                        "preview wheel needs visible uncovered preview space"
                    } else {
                        "world gesture needs visible uncovered world space"
                    },
                );
                return false;
            };
            script.pointed = script.hovering.take().or(script.pointed);
            point(script, None, &mut *commands, &mut *buttons);
            aim.place(&mut *commands, at);
            let (held, scroll) = match step {
                Step::WorldWheel(lines) => (false, *lines),
                _ => (true, 0.0),
            };
            script.world_gesture = Some(if let Some(listed) = preview_key {
                let Step::PreviewWheel(scroll) = step else {
                    unreachable!()
                };
                input::world::WorldGesture::for_preview(listed, at, *scroll)
            } else {
                input::world::WorldGesture::new(&*online, held, scroll)
            });
        }
        Step::FaceHeading(heading) => script.facing = Some(*heading),
        Step::Move(command, _) => {
            script.acts = vec![match command {
                MoveCommand::Forward => Act::Forward,
                MoveCommand::Back => Act::Back,
                MoveCommand::CameraForward => Act::CameraForward,
                MoveCommand::CameraBack => Act::CameraBack,
                MoveCommand::StrafeLeft => Act::StrafeLeft,
                MoveCommand::StrafeRight => Act::StrafeRight,
                MoveCommand::TurnLeft => Act::TurnLeft,
                MoveCommand::TurnRight => Act::TurnRight,
            }];
        }
        _ => unreachable!("only press steps are sent here"),
    }
    true
}
