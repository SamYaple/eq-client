//! A click on a thing in the world: aim, press, release.
use super::*;

/// A click on a thing in the scene (checklist 6.587): what it names,
/// where it has got to, where the script pointer is once it is on its way,
/// and how many clicks remain (a door takes two).
#[derive(Clone, Copy, Debug)]
pub(super) struct SceneClick {
    pub(super) thing: crate::target::Thing,
    pub(super) stage: SceneStage,
    pub(super) at: Option<Vec2>,
    pub(super) clicks: u8,
}

/// Where a scene click has got to, frame by frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SceneStage {
    /// Waiting for the scene's pick to say where the thing shows.
    Aiming,
    /// The pointer on its way: from, to (following a moving thing), since.
    Gliding(Vec2, Vec2, Duration),
    /// The button went down last frame.
    Pressed,
    /// The button came up last frame.
    Released,
}

impl SceneClick {
    pub(super) fn new(thing: crate::target::Thing) -> Self {
        Self {
            thing,
            stage: SceneStage::Aiming,
            at: None,
            clicks: if matches!(thing, crate::target::Thing::Door(_)) {
                2
            } else {
                1
            },
        }
    }

    /// Whether the press has taken an object off the ground, given whether
    /// the scene says the press acted. The server's word that the object is
    /// gone can come before the button is up again.
    pub(super) const fn picked_up(self, acted: bool) -> bool {
        matches!(self.thing, crate::target::Thing::Object(_))
            && match self.stage {
                SceneStage::Aiming | SceneStage::Gliding(..) => false,
                SceneStage::Pressed => acted,
                SceneStage::Released => true,
            }
    }
}

/// One frame of a scene click under way (checklist 6.587), through the
/// scene's own pick: it aims where the pick names the thing, glides there,
/// presses as a person does, and lets go; a door takes a second click on
/// the same point. Ok(true) once done; Err(reason) when the pick names
/// something else, or nothing takes the press, and nothing was done.
pub(super) fn scene_frame(
    script: &mut Script,
    (step, began, now): (&Step, Duration, Duration),
    (keys, mouse): (&mut Keyboard, &mut ButtonInput<MouseButton>),
    (aim, commands): (&mut pointer::Aim, &mut Commands),
    scene: &mut crate::target::ScenePointer,
) -> Result<bool, String> {
    let Some(mut click) = script.scene else {
        return Ok(true);
    };
    let refused = scene.refused.take();
    let acted = std::mem::take(&mut scene.acted);
    let verdict = scene.aim.take();
    match click.stage {
        SceneStage::Aiming => match verdict {
            None if now.saturating_sub(began) > MAX_WAIT => {
                return Err(click.thing.covered().to_owned());
            }
            None => {}
            Some(Err(reason)) => return Err(reason),
            Some(Ok(to)) => {
                let from = aim.at();
                aim.place(commands, from);
                click.at = Some(from);
                click.stage = SceneStage::Gliding(from, to, now);
            }
        },
        SceneStage::Gliding(from, to, since) => {
            // A thing that moves as the pointer heads for it is followed.
            let to = match &verdict {
                Some(Ok(point)) => *point,
                _ => to,
            };
            let elapsed = now.saturating_sub(since);
            let at = pointer::glide_at(from, to, elapsed);
            aim.place(commands, at);
            click.at = Some(at);
            click.stage = SceneStage::Gliding(from, to, since);
            if elapsed >= pointer::GLIDE {
                // Checked again where it lands, before the press.
                match verdict {
                    Some(Ok(_)) => {}
                    Some(Err(reason)) => return Err(reason),
                    None => return Err(click.thing.covered().to_owned()),
                }
                scene_press(script, step, keys, mouse);
                click.stage = SceneStage::Pressed;
            }
        }
        SceneStage::Pressed => {
            if let Some(reason) = refused {
                return Err(reason);
            }
            if !acted {
                // A window, a drag or a held key took the press, as it
                // would a person's.
                return Err(click.thing.covered().to_owned());
            }
            script.release_button(keys, mouse);
            click.stage = SceneStage::Released;
        }
        SceneStage::Released => {
            if let Some(reason) = refused {
                return Err(reason);
            }
            click.clicks = click.clicks.saturating_sub(1);
            if click.clicks == 0 {
                script.release_step(keys, mouse);
                return Ok(true);
            }
            // The door's second click, on the same point.
            scene_press(script, step, keys, mouse);
            click.stage = SceneStage::Pressed;
        }
    }
    script.scene = Some(click);
    Ok(false)
}

/// Presses the step's button for a scene click, with its modifiers held
/// down from the first press until the click is done.
pub(super) fn scene_press(
    script: &mut Script,
    step: &Step,
    keys: &mut Keyboard,
    mouse: &mut ButtonInput<MouseButton>,
) {
    let button = if matches!(
        step,
        Step::RightClick(_) | Step::ClickWith { right: true, .. }
    ) {
        MouseButton::Right
    } else {
        MouseButton::Left
    };
    if let Step::ClickWith {
        keys: modifiers, ..
    } = step
        && script.held.is_empty()
    {
        for key in modifiers {
            keys.press(*key);
        }
        script.held.clone_from(modifiers);
    }
    keys.mark_pointer(button, None, true);
    mouse.press(button);
    script.clicked = Some(button);
}

/// The thing a scene target names, if the world still holds it as
/// reported; otherwise why the click is refused before anything moves.
pub(super) fn scene_thing(
    target: ClickTarget,
    world: &eq_client_core::world::ClientWorld,
) -> Option<Result<crate::target::Thing, &'static str>> {
    use crate::target::Thing;
    let (admission, thing, known) = match target {
        ClickTarget::World { admission, x, y } => (admission, Thing::World(x, y), true),
        ClickTarget::Spawn {
            admission,
            id,
            revision,
        } => (
            admission,
            Thing::Spawn(id),
            world
                .spawn(id)
                .is_some_and(|spawn| spawn.revision == revision),
        ),
        ClickTarget::Object { admission, drop_id } => (
            admission,
            Thing::Object(drop_id),
            world.objects().entries().contains_key(&drop_id),
        ),
        ClickTarget::Door { admission, id } => (
            admission,
            Thing::Door(id),
            world.doors().entries().contains_key(&id),
        ),
        _ => return None,
    };
    Some(
        if !world.in_world() || world.session_id() != Some(admission) {
            Err("that scene target was reported in another admission")
        } else if known {
            Ok(thing)
        } else {
            Err(match thing {
                Thing::World(..) => "that world point is unavailable",
                Thing::Spawn(_) => "that spawn is gone or has changed",
                Thing::Object(_) => "that object is not in this zone's list",
                Thing::Door(_) => "that door is not in this zone's list",
            })
        },
    )
}

/// Lends the scene the script's pointer for the frame while a scene click
/// is under way; any other frame, including the first after a run stops or
/// fails, the scene reads the real pointer and nothing of the click is left.
pub(crate) fn lease_scene(
    script: Option<Res<Script>>,
    scene: Option<ResMut<crate::target::ScenePointer>>,
) {
    let Some(mut scene) = scene else {
        return;
    };
    let request = script
        .and_then(|script| script.scene)
        .map(|click| crate::target::SceneRequest {
            thing: click.thing,
            at: click.at,
        });
    if request.is_some() {
        scene.request = request;
    } else if scene.request.is_some()
        || scene.aim.is_some()
        || scene.refused.is_some()
        || scene.acted
    {
        *scene = crate::target::ScenePointer::default();
    }
}
