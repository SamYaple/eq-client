//! Gliding the script pointer to a control, scrolling it into view and pressing it.
use super::*;
use crate::controls_base::Interaction;

/// Where a glide of the script pointer stands after a frame.
pub(super) enum Glided {
    /// It is still on its way.
    Moving,
    /// It is over, with the control the pointer ended over, if any.
    Over(Option<Entity>),
}

/// One frame of the script pointer's glide to the middle of `target`, begun
/// on the first from where the pointer rests: it moves the pointer and
/// gives the control under it the hover a `hover` step gives.
pub(super) fn glide(
    script: &mut Script,
    (target, now): (Entity, Duration),
    (aim, commands): (&mut pointer::Aim, &mut Commands),
    buttons: &mut Buttons,
) -> Glided {
    let glide = *script.glide.get_or_insert_with(|| pointer::Glide {
        from: aim.at(),
        began: now,
        target,
        at: None,
    });
    let elapsed = now.saturating_sub(glide.began);
    // A control that moves as the pointer heads for it is followed.
    let to = glide
        .at
        .or_else(|| aim.clickable(glide.target))
        .unwrap_or(glide.from);
    let at = pointer::glide_at(glide.from, to, elapsed);
    aim.place(commands, at);
    let over = aim.under(at);
    point(script, over, commands, buttons);
    if elapsed < pointer::GLIDE {
        return Glided::Moving;
    }
    script.glide = None;
    Glided::Over(over)
}

/// One frame of scrolling `target` into view in the nearest list above it
/// that the wheel scrolls, as a player scrolls a list before clicking a row
/// it hides: true once the control shows whole, or an oversized row has a
/// reachable point in the list; at once when it lies in no such list. The
/// script pointer first glides just inside the list's edge nearest the
/// control, then the wheel turns a
/// notch a frame toward it. An unchanged offset or a repeated two-offset
/// cycle without a reachable target stops the script.
pub(super) fn scroll_to(
    script: &mut Script,
    (target, now): (Entity, Duration),
    (aim, commands): (&mut pointer::Aim, &mut Commands),
    buttons: &mut Buttons,
) -> Result<bool, String> {
    let Some(list) = script
        .scrolling
        .map(|scrolling| scrolling.list)
        .or_else(|| aim.wheel_list(target))
    else {
        return Ok(true);
    };
    let (Some(row), Some(view)) = (aim.rect(target), aim.rect(list)) else {
        return Ok(true);
    };
    // The wheel scrolls up and down, so only how high the control lies counts.
    let shows = row.min.y >= view.min.y - 0.5 && row.max.y <= view.max.y + 0.5;
    let up = row.min.y < view.min.y;
    if aim.wheel_list(target) != Some(list) {
        return Err("the target's scroll owner changed".to_owned());
    }
    if row.height() > view.height() + 1.0
        && aim
            .clickable(target)
            .is_some_and(|at| view.contains(at) && aim.under(at) == Some(target))
    {
        script.scrolling = None;
        if script.glide.is_some_and(|glide| glide.target == list) {
            script.glide = None;
        }
        return Ok(true);
    }
    if script.scrolling.is_none() {
        if shows {
            return Ok(true);
        }
        let x = row
            .center()
            .x
            .min(view.max.x - pointer::EDGE)
            .max(view.min.x + pointer::EDGE);
        let y = if up {
            view.min.y + pointer::EDGE
        } else {
            view.max.y - pointer::EDGE
        };
        script.scrolling = Some(pointer::Scrolling {
            list,
            before: None,
            previous: None,
        });
        script.glide = Some(pointer::Glide {
            from: aim.at(),
            began: now,
            target: list,
            at: Some(Vec2::new(x, y)),
        });
    }
    if script.glide.is_some()
        && matches!(
            glide(script, (list, now), (aim, commands), buttons),
            Glided::Moving
        )
    {
        return Ok(false);
    }
    if shows {
        script.scrolling = None;
        return Ok(true);
    }
    let scrolled = aim.scrolled(list);
    let Some(scrolling) = script.scrolling.as_mut() else {
        return Ok(true);
    };
    if scrolling.stalled(scrolled) {
        return Err("the target can't be scrolled into view".to_owned());
    }
    script.notch = Some(if up { 1.0 } else { -1.0 });
    Ok(false)
}

/// Rests the script pointer's hover on `over`, as a `hover` step rests it,
/// and clears the hover of the control it leaves.
pub(super) fn point(
    script: &mut Script,
    over: Option<Entity>,
    commands: &mut Commands,
    buttons: &mut Buttons,
) {
    if script.pointed != over {
        if let Some(left) = script.pointed
            && let Ok((_, mut interaction, ..)) = buttons.get_mut(left)
            && *interaction == Interaction::Hovered
        {
            *interaction = Interaction::None;
        }
        if let Some(entered) = over {
            commands
                .entity(entered)
                .remove::<crate::tooltip::ScriptPressed>();
        }
        script.pointed = over;
    }
    if let Some(over) = over
        && let Ok((_, mut interaction, ..)) = buttons.get_mut(over)
    {
        interaction.set_if_neq(Interaction::Hovered);
    }
}

/// A click's aim this frame: none while the control the click names is
/// scrolled into view (see [`scroll_to`]) and the script pointer glides to
/// it, then that control, once the pointer has ended over it; or why the
/// script stops: the control is out of reach as [`reach`] says, cannot be
/// scrolled into view, or another control covers it where the pointer ends.
pub(super) fn aim_click(
    script: &mut Script,
    (target, now): (ClickTarget, Duration),
    (aim, commands): (&mut pointer::Aim, &mut Commands),
    (buttons, layout, needs): (&mut Buttons, &Layout, &Query<&crate::outbox::Needs>),
    world: &eq_client_core::world::ClientWorld,
) -> Result<Option<Entity>, String> {
    let heading = if let Some(glide) = script.glide.filter(|_| script.scrolling.is_none()) {
        glide.target
    } else {
        let entity = reach(target, buttons, layout, needs, world)?;
        if !scroll_to(script, (entity, now), (&mut *aim, &mut *commands), buttons)? {
            return Ok(None);
        }
        entity
    };
    // Where on the control the click goes, when the middle isn't the place.
    let place = match target {
        ClickTarget::MapLabel(name) => Some(
            aim.map
                .as_ref()
                .and_then(|map| map.label_point(heading, name))
                .and_then(|local| aim.local_point(heading, local))
                .ok_or("the map label is missing, hidden or ambiguous")?,
        ),
        ClickTarget::MapSpot(x, y) => Some(
            aim.map
                .as_ref()
                .and_then(|map| map.spot_point([x, y].map(f32::from)))
                .and_then(|local| aim.local_point(heading, local))
                .ok_or("the map does not show that spot")?,
        ),
        ClickTarget::Slider(_, percent) => match buttons.get(heading) {
            Ok((.., (Some((slider, _)), ..))) => {
                aim.across(heading, slider.across(f32::from(percent) / 100.0))
            }
            _ => None,
        },
        _ => None,
    };
    if let Some(at) = place {
        script
            .glide
            .get_or_insert_with(|| pointer::Glide {
                from: aim.at(),
                began: now,
                target: heading,
                at: None,
            })
            .at = Some(at);
    }
    let Glided::Over(over) = glide(script, (heading, now), (&mut *aim, &mut *commands), buttons)
    else {
        return Ok(None);
    };
    // The click lands as it did without a pointer to glide, on the control
    // found as it lands, only if the pointer is over it.
    let entity = reach(target, buttons, layout, needs, world)?;
    if over == Some(entity) {
        Ok(Some(entity))
    } else {
        aim.report_cover(entity);
        Err("the click target is covered".to_owned())
    }
}

/// What a control shows as a button goes down on it, as Bevy's UI focus
/// marks it: the left button presses it, and any other leaves it hovered.
pub(super) fn marked(button: MouseButton, target: ClickTarget) -> Interaction {
    // A script's right click on a raid row is documented to select the row
    // without targeting. A person's does nothing there, so this is a
    // script's alone.
    if button == MouseButton::Left
        || matches!(
            target,
            ClickTarget::RaidRow(..) | ClickTarget::RaidNotesRow(_)
        )
    {
        Interaction::Pressed
    } else {
        Interaction::Hovered
    }
}

/// Gives the control the script pointer is on what Bevy's UI focus gives one
/// the real pointer is on, so its owner reads both alike. It shows no tooltip
/// for a click.
pub(super) fn press(
    commands: &mut Commands,
    (entity, marked): (Entity, Interaction),
    aim: &pointer::Aim,
    buttons: &mut Buttons,
    pointers: &mut Pointers,
) {
    commands
        .entity(entity)
        .insert(crate::tooltip::ScriptPressed);
    let Ok((_, mut interaction, ..)) = buttons.get_mut(entity) else {
        return;
    };
    if marked == Interaction::Pressed {
        // Even one still pressed reads as pressed afresh.
        *interaction = marked;
    } else {
        interaction.set_if_neq(marked);
    }
    rest(entity, aim, pointers);
}

/// Where the script pointer is over a control, for one that reads it.
pub(super) fn rest(entity: Entity, aim: &pointer::Aim, pointers: &mut Pointers) {
    if let Ok(mut relative) = pointers.get_mut(entity) {
        relative.set_if_neq(aim.relative(entity));
    }
}

/// Whether a node and every node above it are laid out, as a pointer needs
/// to reach it.
pub(super) fn displayed(entity: Entity, layout: &Layout) -> bool {
    let mut next = Some(entity);
    while let Some((node, parent, _)) = next.and_then(|entity| layout.get(entity).ok()) {
        if node.display == Display::None {
            return false;
        }
        next = parent.map(ChildOf::parent);
    }
    true
}
