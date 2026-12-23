//! The chase camera's orbit: where it sits around the player, how far its
//! view reaches, and how geometry pulls it in. Zoom changes the view, never
//! the player's heading. The input that moves it stays in the renderer.
use bevy::prelude::*;
use eq_client_core::movement::CollisionWorld;
use eq_client_movement::behind;

/// The chase camera's orbit around the player.
#[derive(Component)]
pub struct OrbitCamera {
    /// Body center before the view chooses its pivot.
    pub focus: Vec3,
    /// Requested distance along the sightline, before collision pulls it in.
    pub radius: f32,
    /// The orbit's heading, in radians.
    pub yaw: f32,
    /// The orbit's tilt, in radians, downward negative.
    pub pitch: f32,
    /// The distance shown while a roof or wall holds the camera short of
    /// `radius`; None once it is back out at the chosen zoom.
    pub pulled: Option<f32>,
    /// The attached view it shows.
    pub view: View,
    /// The character's look pitch in radians, upward positive: the
    /// program's spawn +0x5c (read R13 d), which Look Up and Look Down move
    /// in every view, the first-person view shows, and a swim stroke
    /// follows (R33, R37 d). The chase view does not show it (6.422).
    pub look: f32,
}
/// The chase view's pitch as it first opens: a little above the player,
/// looking down past them. Inferred, item 6.240; [`chase`] holds it to the
/// program's height limit at the opening distance.
pub const CHASE_PITCH: f32 = -20.0_f32.to_radians();

/// Turns the camera to start behind a placed player, looking the way they
/// face, keeping the pitch and zoom the player chose.
pub fn start_behind(camera: &mut OrbitCamera, placed: &Transform) {
    camera.yaw = behind(placed.rotation.to_euler(EulerRot::YXZ).0);
}
/// The head above the body center and the feet below it, in world units.
#[derive(Clone, Copy)]
pub struct CameraBody {
    /// The head line above the body center.
    pub head: f32,
    /// The feet below it; None for no body.
    pub feet: Option<f32>,
}

impl CameraBody {
    /// The camera's head line and feet for a player's body; none without one.
    #[must_use]
    pub fn from_player(body: Option<&eq_client_movement::PlayerBody>) -> Self {
        Self {
            head: body.map_or(0., |body| body.height * HEAD_LINE),
            feet: body.map(|body| body.feet_offset),
        }
    }
}

impl CameraBody {
    /// Shared eye point for chase and first person, shortened by low ceilings.
    pub fn eye(self, center: Vec3, world: Option<&CollisionWorld>) -> Vec3 {
        let head = self.head.max(0.0);
        let eye = world
            .and_then(|world| world.ray_distance(center, Vec3::Y, head))
            .map_or(head, |hit| (hit - 0.1).max(0.0));
        center + Vec3::Y * eye
    }
}
/// Stops short of looking straight down so the view keeps its heading.
pub const MAX_CHASE_PITCH: f32 = eq_client_assets::camera::FREE_CHASE_PITCH_DEGREES.to_radians();

impl OrbitCamera {
    /// How far behind the pivot the camera sits, along the ground.
    pub fn behind_distance(&self) -> f32 {
        self.radius * self.pitch.cos()
    }

    /// The chase camera's distance as its tilt measures it, which the wheel
    /// moves, the snap into first person measures and the far plane
    /// follows: behind the player along the ground for the program's height
    /// model, along the sightline for the free tilt, whose camera may sit
    /// almost straight above or below the eyes.
    pub fn chase_reach(&self, limits: eq_client_assets::camera::CameraLimits) -> f32 {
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
pub fn chase(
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
pub fn leash(options: &eq_client_core::options::Options) -> eq_client_assets::camera::ChaseLeash {
    if options.qol.on(eq_client_core::qol::Fix::LongChaseCamera) {
        eq_client_assets::camera::ChaseLeash::Long
    } else {
        eq_client_assets::camera::ChaseLeash::Program
    }
}

/// Mouse look always permits full chase tilt, independent of saved settings.
pub const fn tilt() -> eq_client_assets::camera::ChaseTilt {
    eq_client_assets::camera::ChaseTilt::Free
}

/// How much farther out than the program lets its chase camera go a camera
/// `radius` behind the player is, if at all. The far plane moves out by as
/// much, so on the long leash the scene around the player draws as far as
/// it would with the camera at the program's limit, and the player never
/// drops past the far plane. Within the program's limit it is nothing, and
/// the far plane is the program's.
pub fn past_program(radius: f32, program: eq_client_assets::camera::CameraLimits) -> f32 {
    (radius - program.chase_distance.1).max(0.0)
}

/// How far the scene is drawn, terrain, objects and spawns alike, by the
/// installed client's far plane rule with the player's clip plane setting;
/// None while the zone has given no far clip.
pub fn clip_distance(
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
pub fn top_down(camera: &mut OrbitCamera, tilt: f32, zoom: f32) {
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
pub fn far_plane(radius: f32, clip: Option<f32>) -> f32 {
    clip.map_or(radius * 10.0, |clip| clip.max(NEAREST_FAR))
}

/// The nearest the far plane comes, twice the near plane's distance, so a
/// clip of nothing still leaves the view a depth.
pub const NEAREST_FAR: f32 = 2.0;

/// Whether `point` lies past the camera's far plane: deeper along the view
/// than its far distance, the test that leaves a model out of the view.
/// Only a perspective view has one; an orthographic view shows the whole
/// scene it orbits.
pub fn past_far(projection: &Projection, view: &Transform, point: Vec3) -> bool {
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
pub fn corner_reach(projection: &Projection) -> Option<f32> {
    let Projection::Perspective(perspective) = projection else {
        return None;
    };
    let tall = (perspective.fov / 2.0).tan();
    let wide = tall * perspective.aspect_ratio;
    Some(tall.mul_add(tall, wide.mul_add(wide, 1.0)).sqrt())
}

/// Whether the view already reaches as far as it should; an orthographic
/// view, which looks down on the whole scene, follows only the orbit.
pub fn fitted(projection: &Projection, radius: f32, clip: Option<f32>) -> bool {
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
pub fn fit_projection(projection: &mut Projection, radius: f32, clip: Option<f32>) {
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

/// How near a view shows what is in front of it, and in a close view.
const NEAR: f32 = 1.0;
const CLOSE_NEAR: f32 = 0.1;
/// The nearest the near plane comes. The view's depth has no far end, so it
/// loses nothing by a nearer plane.
const LEAST_NEAR: f32 = 0.001;

/// The near plane's distance, `near` at most, that keeps the whole plane on
/// the camera's side of any water or lava: `clear` gives the share of the way
/// from the eye to a corner that is free of a drawn surface. A plane across
/// the surface cuts it away in front of the camera, and what lies beyond
/// shows there as if it were dry.
fn near_plane(
    perspective: &PerspectiveProjection,
    view: &Transform,
    near: f32,
    clear: impl Fn(Vec3, Vec3) -> f32,
) -> f32 {
    /// A little short of the surface, which the plane would cut on touching.
    const SHORT: f32 = 0.98;
    let tall = near * (perspective.fov / 2.0).tan();
    let wide = tall * perspective.aspect_ratio;
    let share = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
        .map(|(x, y)| {
            let corner = view.rotation * Vec3::new(x * wide, y * tall, -near);
            clear(view.translation, corner)
        })
        .into_iter()
        .fold(1.0, f32::min);
    if share < 1.0 {
        (near * share * SHORT).max(LEAST_NEAR)
    } else {
        near
    }
}

/// Fits scene reach and leaves nearby surfaces visible in a close view and
/// at the surface of a liquid.
pub fn fit_view_projection(
    projection: &mut Projection,
    radius: f32,
    clip: Option<f32>,
    close: bool,
    view: &Transform,
    clear: impl Fn(Vec3, Vec3) -> f32,
) {
    if !fitted(projection, radius, clip) {
        fit_projection(projection, radius, clip);
    }
    if let Projection::Perspective(perspective) = projection {
        let near = if close { CLOSE_NEAR } else { NEAR };
        perspective.near = near_plane(perspective, view, near, clear);
    }
}

/// Where the camera sits on its orbit, with nothing pulling it in.
#[must_use]
pub fn orbit_transform(camera: &OrbitCamera) -> Transform {
    orbit_pose(camera, camera.focus)
}

/// The camera on its orbit around `pivot`, looking at it.
#[must_use]
pub fn orbit_pose(camera: &OrbitCamera, pivot: Vec3) -> Transform {
    let rotation = Quat::from_euler(EulerRot::YXZ, camera.yaw, camera.pitch, 0.0);
    let position = pivot + rotation * Vec3::new(0.0, 0.0, camera.radius);
    Transform::from_translation(position).with_rotation(rotation)
}

/// Body-centered framing for the top-down view, with a second ray at the head.
pub fn unobstructed_orbit(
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
pub fn place_orbit(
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
pub const HEAD_LINE: f32 = 0.4;

/// Pulls the camera in when the line from the other body point is blocked,
/// recasting along the shortened line a bounded number of times.
pub fn clear_sightline(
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
pub const PULLED_DONE: f32 = 0.05;

/// The camera's eased-out time constant: about 95% of the way back in 0.3 s.
pub const PULL_OUT_SECONDS: f32 = 0.1;

/// The shown distance one frame on: in at once to `allowed`, so geometry
/// never sits between the camera and the player; out toward it eased, so
/// it never passes `allowed` however long the frame.
pub fn eased_distance(shown: f32, allowed: f32, seconds: f32) -> f32 {
    if allowed <= shown {
        allowed
    } else {
        shown + (allowed - shown) * (1.0 - (-seconds.max(0.0) / PULL_OUT_SECONDS).exp())
    }
}

/// Snap in before reaching the chase floor. The outward step clears the
/// threshold by more than one normal wheel notch.
pub const SNAP_DISTANCE_SCALE: f32 = 2.0;
/// How far past the snap distance a wheel turn out of first person sets the
/// chase camera, at least.
pub const RETURN_DISTANCE_SCALE: f32 = 1.25;

/// The attached view a camera shows.
#[derive(Clone, Copy, Default)]
pub enum View {
    /// Behind the player, on the orbit.
    #[default]
    Chase,
    /// First person, looking at the character's own pitch
    /// ([`OrbitCamera::look`]).
    FirstPerson,
}

impl OrbitCamera {
    /// The attached view retained by this camera, independent of a detached view.
    pub const fn view_name(&self) -> &'static str {
        match self.view {
            View::Chase => "chase",
            View::FirstPerson => "first_person",
        }
    }

    /// Attached pitch; first-person look has its own installed-client limits.
    pub const fn view_pitch(&self) -> f32 {
        match self.view {
            View::FirstPerson => self.look,
            View::Chase => self.pitch,
        }
    }

    /// The character's look pitch in radians, upward positive.
    pub const fn look_pitch(&self) -> f32 {
        self.look
    }

    /// Whether it shows the first-person view.
    #[must_use]
    pub fn is_first_person(&self) -> bool {
        matches!(self.view, View::FirstPerson)
    }

    /// Puts a test's camera in first person, level, as the wheel would.
    #[cfg(any(test, feature = "testing"))]
    pub const fn look_first_person_for_test(&mut self) {
        self.view = View::FirstPerson;
        self.look = 0.0;
    }

    /// Returns to the chosen chase frame on a placement/lifetime change or
    /// an explicit script/preview frame, clearing collision easing as well.
    /// The character's look pitch stays; see [`Self::level_look`].
    pub fn reset_view(&mut self) {
        self.view = View::Chase;
        self.pulled = None;
    }

    /// Levels the character's look pitch, as each zone entry makes the
    /// player's spawn anew (inferred, recording checklist 6.480). Besides
    /// this, Center View in first person and a wheel change of view level
    /// it, so a pitch set in the chase view, where it does not show, stays
    /// until one of them.
    pub fn level_look(&mut self) {
        self.look = 0.0;
    }

    /// Switches on wheel input before collision shortens the chase view.
    /// First-person look keeps its own pitch and preserves the chase angle.
    pub fn attached_view(
        &mut self,
        limits: eq_client_assets::camera::CameraLimits,
        tilt: f32,
        scroll: f32,
        world: Option<&CollisionWorld>,
        body: CameraBody,
        seconds: f32,
    ) -> Transform {
        let center = self.focus;
        let eye = body.eye(center, world);
        let zoom = (-scroll * 0.12).exp();
        // The chase camera's distance behind the player, which the wheel
        // moves and the snap into first person measures.
        let distance = self.chase_reach(limits);
        let snap_distance = limits.chase_distance.0 * SNAP_DISTANCE_SCALE;
        let (tilt, zoom) = if let View::FirstPerson = self.view {
            if scroll >= 0.0 {
                let limit = limits.look_pitch_degrees.to_radians();
                self.look = (self.look - tilt).clamp(-limit, limit);
                return self.first_person_pose(self.look, eye);
            }

            // Place the chase camera this frame so the avatar can be drawn
            // immediately. Large outward turns still zoom past the gap. The
            // program's zoom hand-off levels the character's pitch on the
            // way out (0x4946ac, read R39 D).
            self.view = View::Chase;
            self.look = 0.0;
            let outward = snap_distance * zoom.max(RETURN_DISTANCE_SCALE);
            (0.0, outward / distance)
        } else {
            (tilt, zoom)
        };
        chase(self, limits, tilt, zoom);

        // Only an inward wheel input changes mode. Collision pulling the
        // camera close, or a script choosing a close frame, is not a zoom.
        if scroll > 0.0 && distance * zoom <= snap_distance {
            self.pulled = None;
            // On the way in the program copies its camera's pitch, whose
            // match to this chase pitch is unread, so the view opens level
            // as before (inferred, recording checklist 6.480).
            self.view = View::FirstPerson;
            self.look = 0.0;
            return self.first_person_pose(0.0, eye);
        }

        let clearance = body.feet.map(|feet| feet + (eye.y - center.y));
        place_orbit(self, world, eye, center, clearance, seconds)
    }

    /// Yaw and pitch define a rotation even when looking straight up or down.
    pub fn first_person_pose(&self, pitch: f32, eye: Vec3) -> Transform {
        Transform::from_translation(eye).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            self.yaw,
            pitch,
            0.0,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The heights over the water, at height 0, that the near plane's
    /// corners stand at, and its distance.
    fn plane(height: f32, pitch: f32, close: bool) -> ([f32; 4], f32) {
        let mut projection = Projection::Perspective(PerspectiveProjection {
            aspect_ratio: 16.0 / 9.0,
            ..default()
        });
        let view = Transform::from_xyz(3.0, height, -7.0).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            0.8,
            pitch.to_radians(),
            0.0,
        ));
        fit_view_projection(&mut projection, 35.0, None, close, &view, |eye, reach| {
            let end = eye.y + reach.y;
            if (eye.y >= 0.0) == (end >= 0.0) {
                1.0
            } else {
                eye.y / (eye.y - end)
            }
        });
        let Projection::Perspective(view_of) = &projection else {
            panic!("a perspective view")
        };
        let tall = view_of.near * (view_of.fov / 2.0).tan();
        let wide = tall * view_of.aspect_ratio;
        let corners = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
            .map(|(x, y)| (view * Vec3::new(x * wide, y * tall, -view_of.near)).y);
        (corners, view_of.near)
    }

    /// A camera that sinks slowly through the water sees the sheet right in
    /// front of it all the way: with the near plane across the sheet, the
    /// part between shows dry and clear, for near a second.
    #[test]
    fn the_near_plane_stays_on_the_cameras_side_of_the_water() {
        for pitch in [-89.0, -30.0, -8.0, 0.0, 20.0, 89.0] {
            for close in [false, true] {
                for step in 1..=300_i16 {
                    for height in [0.005, -0.005].map(|one| one * f32::from(step)) {
                        let (corners, near) = plane(height, pitch, close);
                        assert!(
                            corners.iter().all(|corner| corner * height > 0.0),
                            "{height} {pitch}: {corners:?}"
                        );
                        assert!(near <= if close { CLOSE_NEAR } else { NEAR });
                    }
                }
            }
        }
    }

    #[test]
    fn the_near_plane_keeps_its_distance_away_from_the_water() {
        for (height, pitch) in [(1.2, -8.0), (-1.2, -8.0), (0.1, 60.0), (-0.1, -60.0)] {
            assert_eq!(plane(height, pitch, false).1.to_bits(), NEAR.to_bits());
            assert_eq!(plane(height, pitch, true).1.to_bits(), CLOSE_NEAR.to_bits());
        }
        // Its floor, on the surface itself.
        assert!(plane(1e-6, -8.0, false).1 >= LEAST_NEAR);
    }
}
