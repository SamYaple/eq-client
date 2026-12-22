//! A click, held click or hover in progress: the pointer's glide, the press and its release.
use crate::script::*;

/// Whether the step is done this frame; false also when it stopped the run.
#[allow(clippy::too_many_lines)]
pub(super) fn carried(frame: Frame<'_, '_, '_>, step: &Step, elapsed: Duration) -> bool {
    let Frame {
        commands,
        script,
        keys,
        mouse,
        online,
        buttons,
        layout,
        pointers,
        needs,
        aim,
        scene,
        now,
        window,
        ..
    } = frame;
    match step {
        Step::Click(target) | Step::RightClick(target) | Step::ClickWith { target, .. } => {
            if elapsed > MAX_WAIT {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "the pointer stayed over the window",
                );
                return false;
            }
            if !script.background_owns_input()
                && window.is_some_and(|window| window.cursor_position().is_some())
            {
                script.progress.phase = Phase::WaitingForPointer;
                return false;
            }
            if matches!(target, ClickTarget::MapLabel(_))
                && !frame.shown.displayed(crate::windows::WindowId::MapToolbar)
            {
                script.stop(
                    &mut *keys,
                    &mut *mouse,
                    "open the map toolbar to select a label",
                );
                return false;
            }
            if let Some(thing) = scene_thing(*target, online.world()) {
                // A thing in the scene, clicked where it shows
                // (checklist 6.587); the next frames go through
                // `scene_frame`.
                match thing {
                    Ok(thing) => {
                        if let Some(scene) = scene.as_deref_mut() {
                            *scene = crate::target::ScenePointer::default();
                        }
                        script.scene = Some(SceneClick::new(thing));
                        script.current = Some((step.clone(), now));
                    }
                    Err(reason) => script.stop(&mut *keys, &mut *mouse, reason),
                }
                return false;
            }
            let entity = match aim_click(
                script,
                (*target, now),
                (&mut *aim, &mut *commands),
                (&mut *buttons, layout, needs),
                online.world(),
            ) {
                Ok(Some(entity)) => entity,
                Ok(None) => return false,
                Err(reason) => {
                    script.stop(&mut *keys, &mut *mouse, &reason);
                    return false;
                }
            };
            if let ClickTarget::MapVisibility(layer, wanted) = *target {
                match aim
                    .map
                    .as_ref()
                    .and_then(|view| view.checked(MapButton::Layer(layer)))
                {
                    Some(current) if current == wanted => return true,
                    Some(_) => (),
                    None => {
                        script.stop(&mut *keys, &mut *mouse, "map layer state is unavailable");
                        return false;
                    }
                }
            }
            let button = if matches!(
                step,
                Step::RightClick(_) | Step::ClickWith { right: true, .. }
            ) {
                MouseButton::Right
            } else {
                MouseButton::Left
            };
            press(
                &mut *commands,
                (entity, marked(button, *target)),
                aim,
                &mut *buttons,
                &mut *pointers,
            );
            if let Step::ClickWith {
                keys: modifiers, ..
            } = step
            {
                // Down with the button, so the press reads them.
                for key in modifiers {
                    keys.press(*key);
                }
                script.held.clone_from(modifiers);
            }
            if button == MouseButton::Left {
                script.answer = delivery::Press::capture(
                    entity,
                    *target,
                    buttons,
                    frame.observed.10.as_deref(),
                    online.world(),
                );
            }
            keys.mark_pointer(button, Some(entity), true);
            mouse.press(button);
            script.clicked = Some(button);
            script.pressed = Some(entity);
            false
        }
        Step::HoldClick(target, duration) => {
            if script.clicked.is_none() {
                // Pressed as a click presses, the hold is timed from the
                // press.
                if elapsed > MAX_WAIT {
                    script.stop(
                        &mut *keys,
                        &mut *mouse,
                        "the pointer stayed over the window",
                    );
                    return false;
                }
                if !script.background_owns_input()
                    && window.is_some_and(|window| window.cursor_position().is_some())
                {
                    script.progress.phase = Phase::WaitingForPointer;
                    return false;
                }
                let entity = match aim_click(
                    script,
                    (*target, now),
                    (&mut *aim, &mut *commands),
                    (&mut *buttons, layout, needs),
                    online.world(),
                ) {
                    Ok(Some(entity)) => entity,
                    Ok(None) => return false,
                    Err(reason) => {
                        script.stop(&mut *keys, &mut *mouse, &reason);
                        return false;
                    }
                };
                press(
                    &mut *commands,
                    (entity, Interaction::Pressed),
                    aim,
                    &mut *buttons,
                    &mut *pointers,
                );
                script.answer = delivery::Press::capture(
                    entity,
                    *target,
                    buttons,
                    frame.observed.10.as_deref(),
                    online.world(),
                );
                keys.mark_pointer(MouseButton::Left, Some(entity), true);
                mouse.press(MouseButton::Left);
                script.clicked = Some(MouseButton::Left);
                script.pressed = Some(entity);
                script.current = Some((step.clone(), now));
                return false;
            }
            if elapsed < *duration {
                return false;
            }
            // Let go over the control it pressed, as a click lets go.
            if let Some(entity) = script.pressed
                && let Ok((_, mut interaction, ..)) = buttons.get_mut(entity)
            {
                interaction.set_if_neq(Interaction::Hovered);
            }
            true
        }
        Step::Hover(target) => {
            // The real pointer coming back over the window ends the glide
            // where it is, and the hover rests on the control as it would
            // without one; a glide that ends over another control stops
            // the script, as a click's does.
            let target_entity = script
                .glide
                .filter(|_| script.scrolling.is_none())
                .map(|glide| glide.target)
                .or_else(|| find(*target, &*buttons, layout));
            let inside = !script.background_owns_input()
                && window.is_some_and(|window| window.cursor_position().is_some());
            if let Some(entity) = target_entity.filter(|_| !inside) {
                match scroll_to(
                    script,
                    (entity, now),
                    (&mut *aim, &mut *commands),
                    &mut *buttons,
                ) {
                    Ok(true) => (),
                    Ok(false) => return false,
                    Err(reason) => {
                        script.stop(&mut *keys, &mut *mouse, &reason);
                        return false;
                    }
                }
            }
            let ended_over = match target_entity {
                Some(entity) if !inside => match glide(
                    script,
                    (entity, now),
                    (&mut *aim, &mut *commands),
                    &mut *buttons,
                ) {
                    Glided::Moving => return false,
                    Glided::Over(over) => Some(over),
                },
                _ => None,
            };
            script.glide = None;
            script.scrolling = None;
            let Some(entity) = find(*target, &*buttons, layout) else {
                script.stop(&mut *keys, &mut *mouse, "hover target is not visible");
                return false;
            };
            if ended_over.is_some_and(|over| over != Some(entity)) {
                script.stop(&mut *keys, &mut *mouse, "the hover target is covered");
                return false;
            }
            point(script, Some(entity), &mut *commands, &mut *buttons);
            script.hovering = Some(entity);
            true
        }
        _ => true,
    }
}
