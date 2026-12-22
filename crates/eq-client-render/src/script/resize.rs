//! Dragging a window or an edge with the script pointer. The window input
//! follows that pointer as it follows the player's, and the script checks
//! each frame that the drag it began is the one held.
use super::*;
use crate::windows::{WindowId, resize::Edges};

pub(crate) struct DragPath {
    pub(crate) frame: Entity,
    pub(crate) handle: Entity,
    pub(crate) edges: Option<Edges>,
    pub(crate) from: Vec2,
    pub(crate) to: Vec2,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Hold,
    Final,
    Release,
}

pub(crate) struct Gesture {
    path: DragPath,
    stage: Stage,
    began: Duration,
}

impl Gesture {
    fn advance(mut self, frame: Frame<'_, '_, '_>, scale: f32) -> Result<bool, &'static str> {
        let Frame {
            script,
            keys,
            mouse,
            aim,
            commands,
            buttons,
            now,
            window,
            ..
        } = frame;
        if keys.native_button(MouseButton::Left) {
            return Err("native input interrupted the drag");
        }
        let owner = aim.drag.as_deref().ok_or("window input is missing")?;
        let path = &self.path;
        let ours = match self.stage {
            Stage::Hold | Stage::Final => {
                owner.held() == Some((path.frame, path.edges))
                    && aim.owns(path.handle, path.frame)
                    && window
                        .is_some_and(|window| path.to.cmplt(window.physical_size().as_vec2()).all())
            }
            Stage::Release => owner.dropped().is_some_and(|dropped| {
                (dropped.frame, dropped.edges, dropped.changed) == (path.frame, path.edges, true)
            }),
        };
        if !ours {
            return Err("window drag was refused or interrupted");
        }
        match self.stage {
            Stage::Hold => {
                let held = now.saturating_sub(self.began);
                let at = pointer::glide_at(path.from, path.to, held);
                self.stage = if held >= pointer::GLIDE {
                    Stage::Final
                } else {
                    Stage::Hold
                };
                aim.place(commands, at / scale);
            }
            Stage::Final => {
                // A drag's release must not also activate a button.
                script.cancel_press(buttons, commands);
                script.release_button(keys, mouse);
                self.stage = Stage::Release;
            }
            Stage::Release => return Ok(true),
        }
        script.resize = Some(self);
        Ok(false)
    }
}

pub(super) fn advance(
    frame: Frame<'_, '_, '_>,
    name: &str,
    edges: Option<(i8, i8)>,
    target: Vec2,
    elapsed: Duration,
) -> Result<bool, &'static str> {
    let window = frame.window.ok_or("no window for the drag")?;
    if elapsed > MAX_WAIT {
        return Err("window drag timed out");
    }
    let scale = window.scale_factor();
    if let Some(drag) = frame.script.resize.take() {
        return drag.advance(frame, scale);
    }
    let Frame {
        script,
        keys,
        mouse,
        buttons,
        commands,
        pointers,
        aim,
        now,
        ..
    } = frame;
    let id = WindowId::named(name).ok_or("unknown window")?;
    let path = aim
        .drag_path(id, edges.map(|(x, y)| Edges { x, y }), target)
        .ok_or("no reachable drag handle or destination")?;
    let handle = path.handle;
    let at = path.from / scale;
    let glide = script.glide.get_or_insert_with(|| pointer::Glide {
        target: handle,
        from: aim.at(),
        began: now,
        at: Some(at),
    });
    if glide.target != handle || glide.at != Some(at) {
        return Err("the drag handle moved");
    }
    let Glided::Over(over) =
        clicking::glide(script, (handle, now), (&mut *aim, &mut *commands), buttons)
    else {
        return Ok(false);
    };
    if over != Some(handle)
        || mouse.pressed(MouseButton::Left)
        || keys.native_button(MouseButton::Left)
    {
        return Err("cannot press the drag handle");
    }
    press(
        commands,
        (handle, Interaction::Pressed),
        aim,
        buttons,
        pointers,
    );
    keys.mark_pointer(MouseButton::Left, Some(handle), true);
    mouse.press(MouseButton::Left);
    script.clicked = Some(MouseButton::Left);
    script.pressed = Some(handle);
    script.resize = Some(Gesture {
        path,
        stage: Stage::Hold,
        began: now,
    });
    Ok(false)
}
