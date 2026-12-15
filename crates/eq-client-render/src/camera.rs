//! Chase camera placement, input arbitration and collision-aware zoom.
mod attached;
mod look_keys;
pub(super) mod shake;
pub(super) use crate::motion::{behind, camera_relative_direction};
use crate::{
    Collision, Player, PlayerBody, ProjectionStyle, chat, inventory, items, online, options,
    sounds, windows,
};
use bevy::input::mouse::{MouseButtonInput, MouseMotion};
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowFocused};
use eq_client_core::movement::CollisionWorld;
pub(crate) use look_keys::look_keys;
#[derive(Component)]
pub(super) struct OrbitCamera {
    /// Body center before the view chooses its pivot.
    pub(super) focus: Vec3,
    /// Requested distance along the sightline, before collision pulls it in.
    pub(super) radius: f32,
    pub(super) yaw: f32,
    pub(super) pitch: f32,
    /// The distance shown while a roof or wall holds the camera short of
    /// `radius`; None once it is back out at the chosen zoom.
    pub(super) pulled: Option<f32>,
    pub(super) view: attached::View,
    /// The character's look pitch in radians, upward positive: the
    /// program's spawn +0x5c (read R13 d), which Look Up and Look Down move
    /// in every view, the first-person view shows, and a swim stroke
    /// follows (R33, R37 d). The chase view does not show it (6.422).
    pub(super) look: f32,
}

/// A detached view. Its transform is the camera's alone; the orbit keeps
/// following the real player so returning never changes the player's position.
#[derive(Component)]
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
    mut motion: MessageReader<MouseMotion>,
    mut cameras: Query<(&mut FreeCamera, &mut Transform)>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    use crate::keys::Act;
    let drag = if look.held && keys.focused() {
        motion.read().map(|event| event.delta).sum::<Vec2>()
    } else {
        motion.clear();
        Vec2::ZERO
    };
    let (mut movement, mut turning) = (Vec3::ZERO, 0.0);
    if keys.focused() {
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
}

impl MouseLook {
    /// Both native and script world gestures capture right only from an
    /// available world press, and release the captured look together.
    pub(crate) fn right(&mut self, down: bool, available: bool, world: bool) {
        if down {
            self.held = available && world;
        } else {
            *self = Self::default();
        }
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
    /// Focus, admission or exclusive input ownership changed.
    pub(crate) interrupted: bool,
}

#[derive(Default)]
pub(crate) struct LookOwnership {
    admission: Option<u64>,
    /// A captured left press stays hidden from UI and world clicks through
    /// release, even if the right button ends the look first.
    left: bool,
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
    mut focus: MessageReader<WindowFocused>,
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
    let mut focused = window.is_some_and(|(_, window)| window.focused);
    for event in focus.read() {
        focused &= Some(event.window) != primary || event.focused;
    }
    let admission = online.world().session_id();
    let playing = online.selection.is_none()
        && !online.world().is_dead()
        && !online.world().is_unconscious()
        && (!online.enabled || online.world().connected());
    let available =
        focused && playing && !script.is_some_and(|script| script.background_owns_input());
    aim.acquired = false;
    aim.interrupted = !available || ownership.admission != admission;
    if aim.interrupted {
        *look = MouseLook::default();
    }
    ownership.admission = admission;
    let over_ui = window
        .and_then(|(_, window)| window.physical_cursor_position())
        .is_some_and(|cursor| ui.contains(cursor));
    let free = !over_ui && !chat.hovered && !items.hovered && !inventory.hovered;
    let mut mask_left = ownership.left;
    for event in events.read().filter(|event| Some(event.window) == primary) {
        match (event.button, event.state.is_pressed()) {
            (MouseButton::Right, down) => {
                look.right(down, available, free);
                if down && look.held {
                    aim.acquired = true;
                }
            }
            (MouseButton::Left, true) => {
                look.left = look.held;
                ownership.left = look.left;
                mask_left = ownership.left;
            }
            (MouseButton::Left, false) => {
                look.left = false;
                ownership.left = false;
            }
            _ => {}
        }
    }
    if !focused {
        ownership.left = false;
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
        } else if online.enabled && online.world().camp_holds_facing() {
            // A camp's countdown holds the body's facing; the look turns
            // the view round them and aims nothing.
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

/// The chase view's pitch as it first opens: a little above the player,
/// looking down past them. Inferred, item 6.240; [`chase`] holds it to the
/// program's height limit at the opening distance.
pub(super) const CHASE_PITCH: f32 = -20.0_f32.to_radians();

/// Turns the camera to start behind a placed player, looking the way they
/// face, keeping the pitch and zoom the player chose.
pub(super) fn start_behind(camera: &mut OrbitCamera, placed: &Transform) {
    camera.yaw = behind(placed.rotation.to_euler(EulerRot::YXZ).0);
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
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        projection,
        orbit_transform(&orbit),
        orbit,
        sounds::listener(),
    ));
}

/// The head above the body center and the feet below it, in world units.
#[derive(Clone, Copy)]
struct CameraBody {
    head: f32,
    feet: Option<f32>,
}

impl CameraBody {
    fn from_player(body: Option<&crate::PlayerBody>) -> Self {
        Self {
            head: body.map_or(0., |body| body.height * HEAD_LINE),
            feet: body.map(|body| body.feet_offset),
        }
    }
}

impl CameraBody {
    /// Shared eye point for chase and first person, shortened by low ceilings.
    fn eye(self, center: Vec3, world: Option<&CollisionWorld>) -> Vec3 {
        let head = self.head.max(0.0);
        let eye = world
            .and_then(|world| world.ray_distance(center, Vec3::Y, head))
            .map_or(head, |hit| (hit - 0.1).max(0.0));
        center + Vec3::Y * eye
    }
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
    ui: windows::pointer::PointerUi,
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
        || windows.single().is_ok_and(|window| {
            window.focused
                && !window
                    .physical_cursor_position()
                    .is_some_and(|cursor| ui.contains(cursor))
        });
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
            && !online.world().camp_holds_facing()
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

/// Stops short of looking straight down so the view keeps its heading.
const MAX_CHASE_PITCH: f32 = eq_client_assets::camera::FREE_CHASE_PITCH_DEGREES.to_radians();

impl OrbitCamera {
    /// How far behind the pivot the camera sits, along the ground.
    pub(super) fn behind_distance(&self) -> f32 {
        self.radius * self.pitch.cos()
    }

    /// The chase camera's distance as its tilt measures it, which the wheel
    /// moves, the snap into first person measures and the far plane
    /// follows: behind the player along the ground for the program's height
    /// model, along the sightline for the free tilt, whose camera may sit
    /// almost straight above or below the eyes.
    pub(super) fn chase_reach(&self, limits: eq_client_assets::camera::CameraLimits) -> f32 {
        match limits.chase_tilt {
            eq_client_assets::camera::ChaseTilt::Program => self.behind_distance(),
            eq_client_assets::camera::ChaseTilt::Free => self.radius,
        }
    }
}

/// The program's chase camera sits a distance behind the player's eyes and
/// a height above them, each held within its range on every update, and
/// tilts down at the player from there (Titanium 0x570d81, read N2; the R5
/// audit's C1), so it never drops below eye level and never looks up. A
/// drag tilts the view, which moves the height at the current distance; the
/// wheel moves the camera along its sightline, its distance on the selected
/// leash, until a limit holds the height or the distance.
/// The camera's pitch and radius are that height and distance's angle and
/// sightline. That is the program's tilt ([`ChaseTilt::Program`]); on this
/// client always uses free tilt ([`ChaseTilt::Free`]): a drag turns the
/// camera around the eyes as far as straight up or down and the wheel
/// moves it along its sightline, whatever its height.
///
/// [`ChaseTilt::Program`]: eq_client_assets::camera::ChaseTilt::Program
/// [`ChaseTilt::Free`]: eq_client_assets::camera::ChaseTilt::Free
pub(super) fn chase(
    camera: &mut OrbitCamera,
    limits: eq_client_assets::camera::CameraLimits,
    tilt: f32,
    zoom: f32,
) {
    let (least_distance, most_distance) = limits.chase_distance;
    if let eq_client_assets::camera::ChaseTilt::Free = limits.chase_tilt {
        camera.pitch = (camera.pitch - tilt).clamp(-MAX_CHASE_PITCH, MAX_CHASE_PITCH);
        camera.radius = (camera.radius * zoom).clamp(least_distance, most_distance);
        return;
    }
    let behind = camera.radius * camera.pitch.clamp(-MAX_CHASE_PITCH, 0.0).cos();
    // The tilt's height at the distance the drag began from.
    let wanted = (camera.pitch - tilt).clamp(-MAX_CHASE_PITCH, 0.0);
    let height = behind * (-wanted).tan();
    let distance = (behind * zoom).clamp(least_distance, most_distance);
    // The wheel moves the camera along its sightline, height and distance
    // alike, until a limit holds one of them.
    let height = if behind > f32::EPSILON {
        height * distance / behind
    } else {
        height
    };
    let (least_height, _) = limits.chase_height;
    let most_height = limits.most_chase_height(distance).max(least_height);
    let height = height.clamp(least_height, most_height);
    camera.pitch = -height.atan2(distance);
    camera.radius = distance.hypot(height);
}

/// How far behind the player the player lets the chase camera go: this
/// client's long range unless they turned the quality-of-life setting off
/// ([`eq_client_core::qol::Fix::LongChaseCamera`]), else the program's.
pub(crate) fn leash(
    options: &eq_client_core::options::Options,
) -> eq_client_assets::camera::ChaseLeash {
    if options.qol.on(eq_client_core::qol::Fix::LongChaseCamera) {
        eq_client_assets::camera::ChaseLeash::Long
    } else {
        eq_client_assets::camera::ChaseLeash::Program
    }
}

/// Mouse look always permits full chase tilt, independent of saved settings.
pub(crate) const fn tilt() -> eq_client_assets::camera::ChaseTilt {
    eq_client_assets::camera::ChaseTilt::Free
}

/// How much farther out than the program lets its chase camera go a camera
/// `radius` behind the player is, if at all. The far plane moves out by as
/// much, so on the long leash the scene around the player draws as far as
/// it would with the camera at the program's limit, and the player never
/// drops past the far plane. Within the program's limit it is nothing, and
/// the far plane is the program's.
fn past_program(radius: f32, program: eq_client_assets::camera::CameraLimits) -> f32 {
    (radius - program.chase_distance.1).max(0.0)
}

/// How far the scene is drawn, terrain, objects and spawns alike, by the
/// installed client's far plane rule with the player's clip plane setting;
/// None while the zone has given no far clip.
pub(crate) fn clip_distance(
    client: eq_client_assets::ui::InstalledClient,
    options: &eq_client_core::options::Options,
    world: &eq_client_core::world::ClientWorld,
) -> Option<f32> {
    client
        .camera_limits()
        .far_plane
        .distance(options.clip_share(), (world.min_clip(), world.far_clip()))
}

/// Moves the top-down orthographic view, which only this client has: it
/// tilts by `tilt` radians within its own pitch range and zooms by `zoom`
/// within its own distances, as every camera did before the chase camera
/// took the program's limits.
pub(super) fn top_down(camera: &mut OrbitCamera, tilt: f32, zoom: f32) {
    camera.pitch = (camera.pitch - tilt).clamp(-1.45, -0.15);
    camera.radius = (camera.radius * zoom).clamp(20.0, 20_000.0);
}

/// How far the view reaches from the camera: the clip distance, as the
/// program gives the camera itself its far clip (0x43c78f, program read
/// N7), never nearer than [`NEAREST_FAR`]; or, where the zone gives no clip,
/// ten times the orbit distance, so zooming out never pushes the scene past
/// the far plane.
///
/// The far plane here is a cull, not a cut: the view's projection has no
/// far side, so the engine leaves out a model whose whole box lies past the
/// plane and draws one that crosses it whole, where the program's camera
/// cuts it at the plane (recording checklist 6.342).
fn far_plane(radius: f32, clip: Option<f32>) -> f32 {
    clip.map_or(radius * 10.0, |clip| clip.max(NEAREST_FAR))
}

/// The nearest the far plane comes, twice the near plane's distance, so a
/// clip of nothing still leaves the view a depth.
const NEAREST_FAR: f32 = 2.0;

/// Whether `point` lies past the camera's far plane: deeper along the view
/// than its far distance, the test that leaves a model out of the view.
/// Only a perspective view has one; an orthographic view shows the whole
/// scene it orbits.
pub(crate) fn past_far(projection: &Projection, view: &Transform, point: Vec3) -> bool {
    match projection {
        Projection::Perspective(perspective) => {
            (point - view.translation).dot(*view.forward()) > perspective.far
        }
        Projection::Orthographic(_) | Projection::Custom(_) => false,
    }
}

/// How much farther than its depth a perspective view sees at its corners,
/// where the line of sight is longest: a point at the far plane's depth in
/// a corner of the view lies this many times the far distance from the
/// camera. None for other views.
pub(crate) fn corner_reach(projection: &Projection) -> Option<f32> {
    let Projection::Perspective(perspective) = projection else {
        return None;
    };
    let tall = (perspective.fov / 2.0).tan();
    let wide = tall * perspective.aspect_ratio;
    Some(tall.mul_add(tall, wide.mul_add(wide, 1.0)).sqrt())
}

/// Whether the view already reaches as far as it should; an orthographic
/// view, which looks down on the whole scene, follows only the orbit.
fn fitted(projection: &Projection, radius: f32, clip: Option<f32>) -> bool {
    match projection {
        Projection::Perspective(perspective) => {
            perspective.far.to_bits() == far_plane(radius, clip).to_bits()
        }
        Projection::Orthographic(orthographic) => {
            orthographic.scale.to_bits() == (radius / 400.0).to_bits()
        }
        Projection::Custom(_) => true,
    }
}

/// Keeps the view's depth, and an orthographic view's scale, in step with the
/// orbit distance and the clip distance.
fn fit_projection(projection: &mut Projection, radius: f32, clip: Option<f32>) {
    match projection {
        Projection::Perspective(perspective) => perspective.far = far_plane(radius, clip),
        Projection::Orthographic(orthographic) => {
            let far = far_plane(radius, None);
            orthographic.scale = radius / 400.0;
            orthographic.near = -far;
            orthographic.far = far;
        }
        Projection::Custom(_) => (),
    }
}

/// Fits scene reach and leaves nearby surfaces visible in a close view.
fn fit_view_projection(projection: &mut Projection, radius: f32, clip: Option<f32>, close: bool) {
    if !fitted(projection, radius, clip) {
        fit_projection(projection, radius, clip);
    }
    if let Projection::Perspective(perspective) = projection {
        perspective.near = if close { 0.1 } else { 1.0 };
    }
}

pub(super) fn orbit_transform(camera: &OrbitCamera) -> Transform {
    orbit_pose(camera, camera.focus)
}

fn orbit_pose(camera: &OrbitCamera, pivot: Vec3) -> Transform {
    let rotation = Quat::from_euler(EulerRot::YXZ, camera.yaw, camera.pitch, 0.0);
    let position = pivot + rotation * Vec3::new(0.0, 0.0, camera.radius);
    Transform::from_translation(position).with_rotation(rotation)
}

/// Body-centered framing for the top-down view, with a second ray at the head.
pub(super) fn unobstructed_orbit(
    camera: &mut OrbitCamera,
    collision: Option<&CollisionWorld>,
    head: f32,
    feet: Option<f32>,
    seconds: f32,
) -> Transform {
    let center = camera.focus;
    place_orbit(
        camera,
        collision,
        center,
        center + Vec3::Y * head,
        feet,
        seconds,
    )
}

/// Shortens the sightline to keep the camera on the player's side of geometry.
/// Also checks a ray from the other body point and preserves the chosen zoom
/// as the camera eases back out. The floor bound is relative to the pivot.
fn place_orbit(
    camera: &mut OrbitCamera,
    collision: Option<&CollisionWorld>,
    pivot: Vec3,
    other_origin: Vec3,
    clearance_below_pivot: Option<f32>,
    seconds: f32,
) -> Transform {
    let mut pose = orbit_pose(camera, pivot);
    let distance = camera.radius;
    if distance <= 0.001 {
        camera.pulled = None;
        return pose;
    }
    let direction = *pose.back();
    let requested = match clearance_below_pivot {
        Some(clearance) if direction.y < 0.0 => {
            distance.min((clearance - 0.1).max(0.0) / -direction.y)
        }
        _ => distance,
    };
    let allowed = collision.map_or(requested, |world| {
        let along_pivot = world
            .ray_distance(pivot, direction, requested)
            .map_or(requested, |hit| (hit - 0.5).max(0.0));
        clear_sightline(world, pivot, other_origin, direction, along_pivot).min(along_pivot)
    });
    camera.pulled = camera
        .pulled
        .map(|shown| eased_distance(shown, allowed, seconds))
        .or((allowed < requested).then_some(allowed))
        .filter(|shown| requested - shown > PULLED_DONE);
    let shown = camera.pulled.unwrap_or(allowed);
    if shown < distance {
        pose.translation = pivot + direction * shown;
    }
    pose
}

/// Where the head line starts, as a share of the body's height above its
/// middle: near the top of the head.
pub(super) const HEAD_LINE: f32 = 0.4;

/// Pulls the camera in when the line from the other body point is blocked,
/// recasting along the shortened line a bounded number of times.
fn clear_sightline(
    world: &CollisionWorld,
    pivot: Vec3,
    other_origin: Vec3,
    direction: Vec3,
    along_pivot: f32,
) -> f32 {
    let mut distance = along_pivot;
    for _ in 0..3 {
        let line = pivot + direction * distance - other_origin;
        let length = line.length();
        if length <= 0.001 {
            break;
        }
        let Some(hit) = world.ray_distance(other_origin, line / length, length) else {
            break;
        };
        distance = (distance * (hit - 0.5).max(0.0) / length).max(0.01);
    }
    distance
}

/// How close to the chosen radius an easing camera counts as back out.
const PULLED_DONE: f32 = 0.05;

/// The camera's eased-out time constant: about 95% of the way back in 0.3 s.
const PULL_OUT_SECONDS: f32 = 0.1;

/// The shown distance one frame on: in at once to `allowed`, so geometry
/// never sits between the camera and the player; out toward it eased, so
/// it never passes `allowed` however long the frame.
pub(super) fn eased_distance(shown: f32, allowed: f32, seconds: f32) -> f32 {
    if allowed <= shown {
        allowed
    } else {
        shown + (allowed - shown) * (1.0 - (-seconds.max(0.0) / PULL_OUT_SECONDS).exp())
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
            .add_message::<WindowFocused>()
            .add_systems(PreUpdate, (mouse_button_input_system, look).chain());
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
