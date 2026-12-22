//! Dragging a window or an edge with the script pointer. Window input alone applies
//! the samples and acknowledges them after capture, movement and release.
use std::sync::Arc;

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
pub(crate) enum Stage {
    Press,
    Hold,
    Final,
    Release,
}

#[derive(Clone)]
pub(crate) struct Gesture {
    pub(crate) path: Arc<DragPath>,
    pub(crate) stage: Stage,
    pub(crate) at: Vec2,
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
            ..
        } = frame;
        if keys.native_button(MouseButton::Left) {
            return Err("native input interrupted the drag");
        }
        let owner = aim.drag.as_deref().ok_or("window input is missing")?;
        if !owner
            .scripted
            .as_ref()
            .is_some_and(|(last, _)| self.accepted(last))
        {
            return Err("window drag was refused or interrupted");
        }
        match self.stage {
            Stage::Press | Stage::Hold => {
                let held = now.saturating_sub(self.began);
                self.at = pointer::glide_at(self.path.from, self.path.to, held);
                self.stage = if held >= pointer::GLIDE {
                    Stage::Final
                } else {
                    Stage::Hold
                };
                aim.place(commands, self.at / scale);
            }
            Stage::Final => {
                // A drag's release must not also activate a button.
                script.cancel_press(buttons, commands);
                script.release_button(keys, mouse);
                self.stage = Stage::Release;
            }
            Stage::Release if owner.dragging() => return Err("window drag did not release"),
            Stage::Release => return Ok(true),
        }
        script.resize = Some(self);
        Ok(false)
    }

    pub(crate) fn follows(&self, previous: &Self) -> bool {
        Arc::ptr_eq(&self.path, &previous.path)
            && match self.stage {
                Stage::Press => false,
                Stage::Hold | Stage::Final => matches!(previous.stage, Stage::Press | Stage::Hold),
                Stage::Release => previous.stage == Stage::Final,
            }
    }

    fn accepted(&self, previous: &Self) -> bool {
        Arc::ptr_eq(&self.path, &previous.path)
            && self.stage == previous.stage
            && self.at == previous.at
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
    if !frame.script.background_owns_input() && window.cursor_position().is_some() {
        if frame.script.resize.is_some() {
            return Err("the pointer returned during the drag");
        }
        frame.script.progress.phase = Phase::WaitingForPointer;
        return Ok(false);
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
        at: path.from,
        path: Arc::new(path),
        stage: Stage::Press,
        began: now,
    });
    Ok(false)
}
