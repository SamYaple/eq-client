//! Chase camera placement, input arbitration and collision-aware zoom.
pub(crate) use eq_client_world::camera::*;
mod look_keys;
pub(super) mod shake;
pub(super) use crate::motion::{behind, camera_relative_direction};
use crate::{
    Collision, Player, PlayerBody, ProjectionStyle, chat, inventory, items, online, options,
    sounds, windows,
};
use bevy::input::mouse::{MouseButtonInput, MouseMotion};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use eq_client_core::movement::CollisionWorld;
pub(crate) use look_keys::look_keys;
/// A detached view. Its transform is the camera's alone; the orbit keeps
/// following the real player so returning never changes the player's position.
#[derive(Component)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct FreeCamera {
    yaw: f32,
    pitch: f32,
    admission: Option<u64>,
}

/// Toggles before character input, and leaves free camera on an admission change.
pub(crate) fn toggle_free(
    mut commands: Commands,
    keys: crate::keys::Keys,
    online: Res<online::OnlineState>,
    options: Res<options::OptionsState>,
    players: Query<&Transform, (With<Player>, Without<OrbitCamera>)>,
    mut cameras: Query<
        (
            Entity,
            &mut OrbitCamera,
            &mut Transform,
            Option<&FreeCamera>,
        ),
        Without<Player>,
    >,
) {
    let admission = online.world().session_id();
    // A QoL setting ([`eq_client_core::qol::Fix::FreeCamera`]): off, the key
    // does nothing and a detached camera returns at once.
    let offered = options.options.qol.on(eq_client_core::qol::Fix::FreeCamera);
    let playing =
        offered && (!online.enabled || (admission.is_some() && online.world().connected()));
    let pressed = keys.pressed(crate::keys::Act::FreeCamera);
    for (entity, mut orbit, mut transform, free) in &mut cameras {
        let expired = free.is_some_and(|free| free.admission != admission || !playing);
        if free.is_some() && (pressed || expired) {
            commands.entity(entity).remove::<FreeCamera>();
            if let Ok(player) = players.single() {
                orbit.focus = player.translation;
            }
            orbit.pulled = None;
            *transform = orbit_transform(&orbit);
        } else if pressed && playing && players.single().is_ok() {
            let (yaw, pitch, _) = transform.rotation.to_euler(EulerRot::YXZ);
            commands.entity(entity).insert(FreeCamera {
                yaw,
                pitch,
                admission,
            });
        }
    }
}

/// The free camera's speed in world units per second, independent of the
/// character's movement grants, and its keyboard turning rate in radians.
const FLY_SPEED: f32 = 60.0;
const FLY_TURN: f32 = 2.0;

impl FreeCamera {
    fn fly(
        &mut self,
        transform: &mut Transform,
        drag: Vec2,
        movement: Vec3,
        turn: f32,
        seconds: f32,
    ) {
        self.yaw += turn * FLY_TURN * seconds - drag.x;
        self.pitch = (self.pitch - drag.y).clamp(-1.55, 1.55);
        transform.rotation = Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0);
        let direction = *transform.right() * movement.x
            + Vec3::Y * movement.y
            + *transform.forward() * movement.z;
        transform.translation += direction.normalize_or_zero() * FLY_SPEED * seconds;
    }
}

/// Flies only the detached view, with the same keyboard ownership and mouse
/// sensitivity as the character controls. No collision or network path runs here.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fly_camera(
    keys: crate::keys::Keys,
    navigation: Res<crate::navigation::NavigationKeys>,
    time: Res<Time>,
    look: Res<MouseLook>,
    options: Res<options::OptionsState>,
    (mut motion, scripted): (
        MessageReader<MouseMotion>,
        Option<Res<crate::script::WorldInput>>,
    ),
    mut cameras: Query<(&mut FreeCamera, &mut Transform)>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    use crate::keys::Act;
    // A script looks around while the player types, as it does with the
    // attached camera.
    let scripts = scripted.as_ref().is_some_and(|input| input.active);
    let drag = if look.held && (scripts || keys.has_keyboard()) {
        world_motion(&mut motion, scripted.as_deref())
    } else {
        motion.clear();
        Vec2::ZERO
    };
    let (mut movement, mut turning) = (Vec3::ZERO, 0.0);
    if keys.has_keyboard() {
        let input = navigation.sample(&keys.input);
        let held = |a, b| keys.map.held(&input, a) || keys.map.held(&input, b);
        movement.x = f32::from(held(Act::StrafeRight, Act::CameraRight))
            - f32::from(held(Act::StrafeLeft, Act::CameraLeft));
        movement.y = f32::from(held(Act::CameraUp, Act::Jump))
            - f32::from(keys.map.held(&input, Act::CameraDown));
        movement.z = f32::from(held(Act::Forward, Act::CameraForward))
            - f32::from(held(Act::Back, Act::CameraBack));
        turning = keys.map.axis(&input, Act::TurnRight, Act::TurnLeft);
    }
    let turn = options
        .options
        .turn_per_pixel(screen_width(windows.single().ok()));
    let rise = if options.options.invert_y { -1.0 } else { 1.0 };
    for (mut free, mut transform) in &mut cameras {
        free.fly(
            &mut transform,
            drag * Vec2::new(turn, turn * rise),
            movement,
            turning,
            time.delta_secs(),
        );
    }
}

/// The width the program measures a mouse drag against: the main window's
/// drawn width in pixels, or Bevy's default window's (1280) without one.
pub(crate) fn screen_width(window: Option<&Window>) -> f32 {
    #[allow(clippy::cast_precision_loss)] // Screen widths are far below 2^24.
    window.map_or(1280.0, |window| window.physical_width() as f32)
}

/// A right press over the world keeps the look until release, even if the
/// pointer moves over UI. Left presses during that look belong to movement.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MouseLook {
    /// The right button is held from a press over the world.
    pub(crate) held: bool,
    /// The left button is held from a press that belonged to this look.
    pub(crate) left: bool,
    /// A script holds the look, with its own right button.
    pub(crate) scripted: bool,
}

impl MouseLook {
    /// Both native and script world gestures capture right only from an
    /// available world press, and release the captured look together.
    pub(crate) fn right(&mut self, down: bool, available: bool, world: bool) {
        if down {
            self.held = available && world;
            self.scripted = false;
        } else {
            *self = Self::default();
        }
    }

    /// Takes the look for a script, whose pointer is over the open world.
    pub(crate) fn script_takes(&mut self) {
        self.held = true;
        self.scripted = true;
    }

    /// Whether the player holds the look, and so steers the character.
    pub(crate) const fn players(self) -> bool {
        self.held && !self.scripted
    }
}

#[derive(Resource, Default, Clone, Copy)]
pub(crate) struct MouseAim {
    /// Horizontal input owned by an attached online look this frame.
    pub(crate) horizontal: Option<f32>,
    /// A captured press starts this frame's look from the existing view.
    pub(crate) acquired: bool,
    /// Completed facing along the camera's horizontal sightline on acquisition
    /// or drag. Retained yaw defines it even at vertical pitch.
    pub(crate) heading: Option<f32>,
    /// Admission or exclusive input ownership changed.
    pub(crate) interrupted: bool,
}

#[derive(Default)]
pub(crate) struct LookOwnership {
    admission: Option<u64>,
}

/// Reads native button edges before UI focus. The button resource can then
/// hide a captured press without also erasing the look's held state.
#[allow(clippy::too_many_arguments)]
pub(crate) fn look(
    mut look: ResMut<MouseLook>,
    mut aim: ResMut<MouseAim>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut ownership: Local<LookOwnership>,
    mut events: MessageReader<MouseButtonInput>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    ui: windows::pointer::PointerUi,
    online: Res<online::OnlineState>,
    script: Option<Res<crate::script::Script>>,
    (chat, items, inventory): (
        Res<chat::ChatState>,
        Res<items::ItemState>,
        Res<inventory::InventoryState>,
    ),
) {
    let window = windows.single().ok();
    let primary = window.map(|(entity, _)| entity);
    let admission = online.world().session_id();
    let playing = online.selection.is_none()
        && !online.world().is_dead()
        && !online.world().is_unconscious()
        && (!online.enabled || online.world().connected());
    let available =
        window.is_some() && playing && !script.is_some_and(|script| script.background_owns_input());
    aim.acquired = false;
    // A script's look ends where the player takes the input back, and their
    // press begins one of their own.
    aim.interrupted = !available || ownership.admission != admission || look.scripted;
    if aim.interrupted {
        *look = MouseLook::default();
    }
    ownership.admission = admission;
    let over_ui = window
        .and_then(|(_, window)| window.physical_cursor_position())
        .is_some_and(|cursor| ui.contains(cursor));
    let free = !over_ui && !chat.hovered && !items.hovered && !inventory.hovered;
    // A captured left press is hidden from UI and world clicks. Once taken
    // from the buttons, its release does not show either.
    let mut mask_left = false;
    for event in events.read().filter(|event| Some(event.window) == primary) {
        match (event.button, event.state.is_pressed()) {
            (MouseButton::Right, down) => {
                // A press let go of since, as the window went behind another
                // in the same frame, takes no hold.
                let held = buttons.pressed(MouseButton::Right)
                    || buttons.just_released(MouseButton::Right);
                look.right(down && held, available, free);
                if down && look.held {
                    aim.acquired = true;
                }
            }
            (MouseButton::Left, true) => {
                look.left = look.held;
                mask_left = look.left;
            }
            (MouseButton::Left, false) => look.left = false,
            _ => {}
        }
    }
    if mask_left {
        buttons.reset(MouseButton::Left);
    }
}

/// `yaw`, in radians, as the program holds the mouse's heading rate for the
/// controlled spawn's `race` over a frame of `seconds`: 8 heading units a
/// step for races 216 and 472, 3 for race 141, and no hold for the rest
/// (0x4929dd, read R49-24 d). A frame of no time holds nothing.
fn mouse_turn_capped(yaw: f32, race: Option<u32>, seconds: f32) -> f32 {
    let cap = match race {
        Some(216 | 472) => 8.0,
        Some(141) => 3.0,
        _ => return yaw,
    };
    if !(seconds.is_finite() && seconds > 0.0) {
        return yaw;
    }
    let most =
        cap * seconds / eq_client_assets::falls::STEP_SECONDS * std::f32::consts::TAU / 512.0;
    yaw.clamp(-most, most)
}

/// Samples horizontal look before locomotion. An online absolute turn starts
/// from the existing view, and offline the input turns the orbit directly.
pub(super) fn turn(
    look: Res<MouseLook>,
    (online, controller): (
        Res<online::OnlineState>,
        Option<Res<crate::motion::Controls>>,
    ),
    options: Res<options::OptionsState>,
    mut aim: ResMut<MouseAim>,
    (mut motion, scripted): (
        MessageReader<MouseMotion>,
        Option<Res<crate::script::WorldInput>>,
    ),
    mut cameras: Query<&mut OrbitCamera, Without<FreeCamera>>,
    (windows, time): (Query<&Window, With<PrimaryWindow>>, Option<Res<Time>>),
) {
    aim.horizontal = None;
    aim.heading = None;
    let acquired = std::mem::take(&mut aim.acquired);
    if !look.held {
        motion.clear();
        return;
    }
    let horizontal = world_motion(&mut motion, scripted.as_deref()).x;
    if let Ok(mut camera) = cameras.single_mut() {
        let yaw = -horizontal
            * options
                .options
                .turn_per_pixel(screen_width(windows.single().ok()));
        let yaw = mouse_turn_capped(
            yaw,
            online.world().player().map(|player| player.race),
            time.map_or(0.0, |time| time.delta_secs()),
        );
        if online.enabled
            && !look.left
            && options
                .options
                .qol
                .on(eq_client_core::qol::Fix::MeleePositioning)
            && controller
                .as_deref()
                .is_some_and(|controller| controller.melee_camera_locked(online.world()))
        {
            camera.yaw += yaw;
        } else if online.enabled && online.world().seat_holds_facing() {
            // A seat holds the body's facing; the look turns the view
            // round them and aims nothing.
            camera.yaw += yaw;
        } else if online.enabled {
            aim.horizontal = Some(yaw);
            if yaw != 0.0 || acquired {
                // [I] Acquiring right look faces along the existing camera.
                // Camera forward is -Z, whereas the actor faces +Z. Use the
                // horizontal sightline, independent of chase/first-person pitch.
                let forward = Quat::from_rotation_y(camera.yaw + yaw) * Vec3::NEG_Z;
                aim.heading = Some(eq_client_core::world_heading(forward.x.atan2(forward.z)));
            }
        } else {
            camera.yaw += yaw;
        }
    }
}

/// Semantic script input and native motion share the camera conversion, but
/// never mix an idle background device stream into an owned script gesture.
fn world_motion(
    motion: &mut MessageReader<MouseMotion>,
    scripted: Option<&crate::script::WorldInput>,
) -> Vec2 {
    if let Some(input) = scripted.filter(|input| input.active) {
        motion.clear();
        input.delta
    } else {
        motion.read().map(|event| event.delta).sum()
    }
}

pub(super) fn spawn_camera(
    commands: &mut Commands,
    placed: Transform,
    radius: f32,
    projection_style: ProjectionStyle,
) {
    let mut orbit = OrbitCamera {
        focus: placed.translation,
        radius,
        yaw: 0.0,
        pitch: CHASE_PITCH,
        pulled: None,
        view: default(),
        look: 0.0,
    };
    // The first zone is entered before this camera exists, so it starts
    // behind the player here; later entries turn it in `Scene::enter`.
    start_behind(&mut orbit, &placed);
    let mut projection = match projection_style {
        ProjectionStyle::Perspective => Projection::Perspective(PerspectiveProjection {
            near: 1.0,
            ..default()
        }),
        ProjectionStyle::Orthographic => {
            Projection::Orthographic(OrthographicProjection::default_3d())
        }
    };
    fit_projection(&mut projection, radius, None);
    commands.spawn((
        Camera3d::default(),
        // The original draws its colours as they are, with no tone curve:
        // zones without a sky are coloured to the engine's own numbers
        // (`docs/zone-lighting.md`), and the same holds on both sides of
        // a zone line. Colour grading (the night's exposure) still applies.
        bevy::core_pipeline::tonemapping::Tonemapping::Linear,
        projection,
        orbit_transform(&orbit),
        orbit,
        sounds::listener(),
    ));
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn orbit_camera(
    collision: Option<Res<Collision>>,
    time: Res<Time>,
    chat: Res<chat::ChatState>,
    items: Res<items::ItemState>,
    inventory: Res<inventory::InventoryState>,
    look: Res<MouseLook>,
    mut motion: MessageReader<MouseMotion>,
    scripted: Option<Res<crate::script::WorldInput>>,
    (wheel, options, settings): (
        Res<windows::pointer::Wheel>,
        Res<options::OptionsState>,
        Option<Res<crate::ViewerSettings>>,
    ),
    online: Res<online::OnlineState>,
    mut cameras: Query<(
        &mut OrbitCamera,
        &mut Transform,
        Option<&mut Projection>,
        Has<FreeCamera>,
    )>,
    players: Query<(&PlayerBody, &Transform), (With<Player>, Without<OrbitCamera>)>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    (pointer, ui): (windows::pointer::Pointer, windows::pointer::PointerUi),
    preview: Option<Res<crate::select_preview::Preview>>,
    controller: Option<Res<crate::motion::Controls>>,
) {
    let player = players.single().ok();
    let body = CameraBody::from_player(player.map(|(body, _)| body));
    let playing = online.selection.is_none()
        && !online.world().is_dead()
        && !online.world().is_unconscious()
        && (!online.enabled || online.world().connected());
    let accepts_input = scripted.as_ref().is_some_and(|input| input.active)
        || !pointer.point().is_some_and(|point| ui.contains(point.at));
    // The drag is the look's ([`look`]): once begun over the world it goes
    // on over the windows until the button is let go.
    let drag = if look.held {
        world_motion(&mut motion, scripted.as_deref())
    } else {
        motion.clear();
        Vec2::ZERO
    };
    // A turn over a window scrolls the window, never the camera too; with
    // the wheel's zoom turned off, it does nothing here.
    let scroll = if !playing
        // A selection gesture can never turn into a world-wheel request,
        // even if the scene changes after this frame's input publication.
        || scripted.as_ref().is_some_and(|input| input.preview.is_some())
        || !accepts_input
        || !options.options.wheel_zoom
        || wheel.surface.is_some()
        || (!scripted.as_ref().is_some_and(|input| input.active)
            && (chat.hovered || items.hovered || inventory.hovered))
    {
        0.0
    } else {
        wheel.lines
    };

    let client = settings.map_or_else(Default::default, |settings| settings.0.installed_client);
    let program = client.camera_limits();
    let limits = program.on_leash(leash(&options.options)).with_tilt(tilt());
    let rise = if options.options.invert_y { -1.0 } else { 1.0 };
    let clip = clip_distance(client, &options.options, online.world());
    let turn = options
        .options
        .turn_per_pixel(screen_width(windows.single().ok()));
    for (mut camera, mut transform, projection, free) in &mut cameras {
        if free {
            let radius = camera.radius;
            let clip = clip.map(|clip| clip + past_program(camera.chase_reach(limits), program));
            if let Some(mut projection) = projection {
                fit_view_projection(&mut projection, radius, clip, false);
            }
            continue;
        }
        if playing
            && online.enabled
            && !controller
                .as_deref()
                .is_some_and(|controller| controller.melee_camera_locked(online.world()))
            && !online.world().generation().supports_heading_snapshots()
            && !online.world().seat_holds_facing()
            && look.held
            && let Some((_, player)) = player
        {
            start_behind(&mut camera, player);
        }
        let world = collision.as_ref().and_then(|world| world.0.as_ref());
        if !playing {
            camera.reset_view();
        }
        // The orthographic view keeps its own pitch and zoom ranges.
        if preview.as_ref().is_some_and(|preview| preview.showing()) {
            // Selection owns its angles and distance, without gameplay's
            // chase clamps or first-person transitions reshaping its frame.
            *transform = preview_orbit(&mut camera, world, body.head, time.delta_secs());
        } else if matches!(projection.as_deref(), Some(Projection::Orthographic(_))) {
            if camera.is_first_person() {
                camera.reset_view();
            }
            top_down(&mut camera, drag.y * turn * rise, (-scroll * 0.12).exp());
            *transform = unobstructed_orbit(&mut camera, world, body.head, None, time.delta_secs());
        } else {
            *transform = camera.attached_view(
                limits,
                drag.y * turn * rise,
                scroll,
                world,
                body,
                time.delta_secs(),
            );
        }
        let radius = camera.radius;
        let reach = if matches!(projection.as_deref(), Some(Projection::Orthographic(_))) {
            radius
        } else {
            camera.chase_reach(limits)
        };
        let clip = clip.map(|clip| clip + past_program(reach, program));
        if let Some(mut projection) = projection {
            let close_upward_orbit =
                camera.pitch > 0.0 && transform.translation.distance_squared(camera.focus) < 4.0;
            fit_view_projection(
                &mut projection,
                radius,
                clip,
                camera.is_first_person() || close_upward_orbit,
            );
        }
    }
}

/// Retains selection's eye pivot and requested distance at any orbit angle.
fn preview_orbit(
    camera: &mut OrbitCamera,
    world: Option<&CollisionWorld>,
    head: f32,
    seconds: f32,
) -> Transform {
    let center = camera.focus;
    place_orbit(
        camera,
        world,
        center + Vec3::Y * head,
        center,
        None,
        seconds,
    )
}

/// Changes visibility on the existing local model/gear hierarchy in the
/// frame the camera enters or leaves first person.
pub(crate) fn show_player(
    cameras: Query<(&OrbitCamera, Has<FreeCamera>)>,
    mut players: Query<&mut Visibility, With<Player>>,
) {
    let hidden = cameras
        .single()
        .is_ok_and(|(camera, free)| !free && camera.is_first_person());
    for mut visibility in &mut players {
        visibility.set_if_neq(if hidden {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

#[cfg(test)]
pub(super) mod testing {
    use super::*;
    use bevy::input::{ButtonState, mouse::mouse_button_input_system};

    pub(crate) fn install_look(app: &mut App) {
        app.init_resource::<MouseLook>()
            .init_resource::<MouseAim>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_message::<MouseButtonInput>()
            .add_message::<MouseMotion>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<bevy::window::WindowFocused>()
            .add_systems(
                PreUpdate,
                (
                    mouse_button_input_system,
                    crate::keys::release_on_focus_loss,
                    look,
                )
                    .chain(),
            );
    }

    pub(crate) fn button(app: &mut App, button: MouseButton, pressed: bool) {
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .unwrap();
        world.write_message(MouseButtonInput {
            button,
            state: if pressed {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
            window,
        });
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "camera/attached/tests.rs"]
mod attached_tests;
