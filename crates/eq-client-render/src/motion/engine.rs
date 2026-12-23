//! The engine's side of movement: what its systems borrow from the engine,
//! how a frame is read from that into plain values, and how the decided
//! frame is drawn. Nothing here decides a move.
use super::{
    Attack, Controls, Drawn, InputReads, KeyFacts, Look, Online, Pointer, StepState, Viewing,
    boats, melee, step,
};
use crate::{
    OrbitCamera, Player, PlayerBody,
    camera::{MouseAim, MouseLook},
    online,
};
use bevy::prelude::*;
use eq_client_core::movement::keys::{Act, ActSet};
use eq_client_core::world::ClientWorld;

/// What the engine lends the input system for a frame. The system reads it
/// once into [`InputReads`] before its first phase, and no phase sees it.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct InputParams<'w, 's> {
    keys: crate::keys::Keys<'w>,
    time: Option<Res<'w, Time>>,
    navigation: Res<'w, crate::navigation::NavigationKeys>,
    online: Res<'w, online::OnlineState>,
    collision: crate::scene_collision::PlayerCollision<'w>,
    options: Res<'w, crate::options::OptionsState>,
    /// The movement sync choice.
    movement_sync: Option<Res<'w, crate::options::MovementSync>>,
    /// The lifts a rider can be carried by.
    lifts: Option<Res<'w, crate::doors::LiftReach>>,
    asked: Option<Res<'w, crate::confirm::Asked>>,
    players: Query<
        'w,
        's,
        (
            &'static PlayerBody,
            &'static Transform,
            Option<&'static super::body_model::Selected>,
        ),
        With<Player>,
    >,
    cameras: Query<'w, 's, (&'static OrbitCamera, Has<crate::camera::FreeCamera>)>,
    settings: Res<'w, crate::ViewerSettings>,
    messages: Res<'w, crate::hud::messages::Messages>,
    hud: Option<Res<'w, crate::hud::HudState>>,
    /// The mouse's look and aim.
    look: Option<Res<'w, MouseLook>>,
    aim: Option<Res<'w, MouseAim>>,
    /// The spell names a root is read by.
    spells: Option<Res<'w, crate::spellbook::SpellNames>>,
}

/// The session's side of a frame, read from the engine's online state.
fn session(online: &online::OnlineState) -> Online<'_> {
    Online {
        world: online.world(),
        regions: &online.regions,
        enabled: online.enabled,
        server_placement: online.server_placement(),
        placement_revision: online.placement_revision(),
    }
}

/// What a frame sees of the mouse look: nothing of one that only turns the
/// view.
pub(super) const fn look(look: MouseLook) -> Look {
    Look {
        held: look.held && !look.round(),
        left: look.left,
    }
}

/// What a frame sees of the mouse's aim.
const fn pointer(aim: &MouseAim) -> Pointer {
    Pointer {
        horizontal: aim.horizontal,
        acquired: aim.acquired,
        heading: aim.heading,
        interrupted: aim.interrupted,
    }
}

/// What a frame sees of the camera, or of the look a swimming route strokes
/// with in its place.
fn viewing((camera, detached): (&OrbitCamera, bool), stroke: Option<f32>) -> Viewing {
    Viewing {
        yaw: camera.yaw,
        look: stroke.unwrap_or_else(|| camera.look_pitch()),
        first_person: camera.is_first_person(),
        detached,
    }
}

/// Reads the keys for a frame.
fn key_facts(keys: &crate::keys::Keys, navigation: &crate::navigation::NavigationKeys) -> KeyFacts {
    use crate::keys::movement;
    let mut pressed = ActSet::NONE;
    for act in Act::ALL {
        if keys.pressed(movement::act(act)) {
            pressed.insert(act);
        }
    }
    KeyFacts {
        board: movement::chorded_keyboard(&keys.map, &navigation.sample(&keys.input), &|key| {
            keys.presses.in_chord(key)
        }),
        scripted: movement::commands(keys.scripted()),
        pressed,
        taken: keys.taken(),
        focused: keys.has_keyboard(),
        script_walk: keys.script_walk_available(),
        script_routing: keys.script_routing(),
        script_active: keys.script_active(),
        script_steers: keys.script_steers(),
        script_orbit_keys: keys.script_orbit_keys(),
        scripted_facing: keys.scripted_facing(),
        scripted_guidance: keys.scripted_guidance(),
        script_stride: keys.script_stride(),
        script_drop_policy: keys
            .script_drop_policy()
            .map(|(run, allowed)| (run.clone(), allowed)),
    }
}

// Pure read of this frame's usable permission inputs. The selected body and
// the ordinary controller use the same facts, before choices are updated.
fn movement(params: &InputParams) -> Option<eq_client_core::movement::MovementOptions> {
    let world = params.online.world();
    let wanted = eq_client_core::movement::offered_options(&params.options.options.qol, world);
    params
        .movement_sync
        .as_deref()
        .map_or(Some(wanted), |sync| sync.usable(world.session_id(), wanted))
}

/// Reads the frame from the engine.
fn reads<'a>(
    params: &'a InputParams,
    following: bool,
    collision: Option<&'a eq_client_core::movement::CollisionWorld>,
) -> InputReads<'a> {
    let online = session(&params.online);
    let session = online.world().session_id();
    let qol = &params.options.options.qol;
    let spells = params.spells.as_deref();
    InputReads {
        keys: key_facts(&params.keys, &params.navigation),
        delta: params.time.as_deref().map(Time::delta),
        online,
        collision,
        qol,
        auto_duck: params.options.options.allow_auto_duck,
        auto_stand: params.options.options.allow_auto_stand,
        movement: movement(params),
        lifts: params.lifts.as_deref().map(|lifts| &lifts.0),
        attack: Some(Attack {
            requested: online.world().attack().requested_in(session),
            intent: online.world().attack().intent(),
        }),
        question: params
            .asked
            .as_deref()
            .is_some_and(crate::confirm::Asked::busy),
        spawned: params
            .players
            .single()
            .ok()
            .map(|(body, drawn, _)| (*body, drawn_of(drawn))),
        viewing: params
            .cameras
            .single()
            .ok()
            .map(|camera| viewing(camera, params.keys.scripted_stroke())),
        client: params.settings.0.installed_client,
        resources: params.hud.as_deref().and_then(|hud| hud.resource_estimate),
        look: params.look.as_deref().copied().map(look),
        aim: params.aim.as_deref().map(pointer),
        mounted: crate::posture::on_mount(online.world(), spells),
        levitating: eq_client_movement::levitation::active(
            params.settings.0.installed_client,
            online.world(),
            spells.map(|book| book as &dyn eq_client_core::world::SpellCatalog),
        ),
        rooted: following
            && spells.is_some_and(|spells| {
                crate::speed::rooted(
                    online.world(),
                    spells,
                    crate::speed::ignores_roots(qol, online.world()),
                )
            }),
    }
}

/// What the engine lends the input system to change: the movement state,
/// the chat it tells the player through, the outbox it sends through, and
/// its own two memories. The system hands them to its phases as
/// [`StepState`], and no phase sees this.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct InputChanges<'w, 's> {
    outbox: ResMut<'w, crate::outbox::Outbox>,
    controls: ResMut<'w, Controls>,
    chat: ResMut<'w, crate::chat::ChatState>,
    asks: ResMut<'w, eq_client_state::asks::Asks>,
    /// The session last told to wait for its movement settings.
    told_wait: Local<'s, Option<u64>>,
    input_trace: Local<'s, melee::InputTrace>,
}

/// A script run that fails can no longer steer, so the autorun latch goes
/// with the keys it held, and the character stops rather than running on
/// unattended. It comes off even when the player latched it themselves,
/// before or during the run. A run the player stops, or one that completes,
/// leaves the latch as it is. This acts once, when a run's status first
/// reads Failed: the status is copied every frame while the finished run
/// stays loaded, and a latch the player sets again afterwards stays on.
/// This is this client's rule for its scripts; the program has none.
pub(crate) fn stop_autorun_after_failed_script(
    status: Option<Res<crate::script::RunStatus>>,
    mut seen: Local<Option<(std::sync::Arc<()>, crate::script::Phase)>>,
    mut controls: ResMut<Controls>,
) {
    let Some(status) = status else {
        return;
    };
    let phase = status.phase();
    if seen
        .as_ref()
        .is_some_and(|(run, seen)| std::sync::Arc::ptr_eq(run, status.run()) && *seen == phase)
    {
        return;
    }
    *seen = Some((status.run().clone(), phase));
    if phase == crate::script::Phase::Failed {
        controls.choices.end_autorun();
    }
}

/// Produces at most one in-flight proposal; renderer stalls never accumulate distance.
pub(crate) fn input(params: InputParams, mut changes: InputChanges) {
    let seated = changes.outbox.take_seat_request(params.online.world());
    if seated {
        changes.controls.take_seat();
    }
    let collision = params.collision.view(&params.online);
    let world = params.online.world();
    let source = params
        .players
        .single()
        .ok()
        .and_then(|(_, _, source)| source);
    let query = source.and_then(|source| {
        source.frame(
            session(&params.online),
            &changes.controls,
            (
                params.settings.0.installed_client,
                movement(&params),
                super::body_model::mount_state(world, params.spells.as_deref()),
            ),
        )
    });
    let native_collision = collision
        .as_deref()
        .zip(query)
        .map(|(world, query)| query.world(world));
    let mut reads = reads(
        &params,
        changes.controls.following.is_some(),
        native_collision.as_ref().or(collision.as_deref()),
    );
    if let Some(query) = query
        && let Some((body, _)) = &mut reads.spawned
    {
        body.feet_offset = query.scaled.origin_height;
        body.height = 2.0 * query.scaled.origin_height;
    }
    if seated {
        // The accepted seat follows this frame's earlier key edges. Do not
        // replay an autorun toggle against the still-standing observed world.
        let mut pressed = ActSet::NONE;
        for act in Act::ALL {
            if act != Act::Autorun && reads.keys.pressed.contains(act) {
                pressed.insert(act);
            }
        }
        reads.keys.pressed = pressed;
    }
    let chat = &mut *changes.chat;
    let mut follow_asked = changes
        .asks
        .take()
        .map(|super::Follow| eq_client_movement::FollowAsked);
    let output = step(
        &reads,
        &mut StepState {
            controls: &mut changes.controls,
            follow_asked: &mut follow_asked,
            told_wait: &mut changes.told_wait,
            input_trace: &mut changes.input_trace,
        },
        &*changes.outbox,
    );
    for notice in output.said {
        if let Some(said) = params.messages.notice(notice) {
            chat.history.push(crate::chat::system_line(said));
        }
    }
}

/// Shows the endurance a jump that just took off costs, as [`input`] left it
/// (see [`jump_endurance`]).
pub(crate) fn spend_endurance(
    mut controls: ResMut<Controls>,
    mut online: ResMut<online::OnlineState>,
) {
    if let Some(cost) = controls.vertical.endurance_spent {
        controls.vertical.endurance_spent = None;
        online.spend_endurance(cost);
    }
}

/// Draws the completed ground frame the movement state holds, in place of
/// the playback between samples. False when it holds none.
fn present_ground(
    controls: &mut Controls,
    players: &mut Query<(Entity, &mut Transform), With<Player>>,
    cameras: &mut Query<(&mut OrbitCamera, Has<crate::camera::FreeCamera>)>,
    displayed_mouse: &mut Option<Entity>,
    world: &ClientWorld,
    looks_round: bool,
) -> bool {
    let Some(frame) = controls.ground.current else {
        return false;
    };
    if let Ok((entity, mut placed)) = players.single_mut() {
        // The model is worked on as a plain value and written back once.
        let mut transform = drawn_of(&placed);
        controls.apply_translation_restore(&mut transform);
        transform = frame.drawn;
        let preview = controls.turn.mouse_heading;
        if let Some(heading) = preview {
            transform.rotation = Quat::from_rotation_y(eq_client_core::render_heading(heading));
        }
        let key_follow = controls.present_key_facing(world, &mut transform);
        *displayed_mouse = preview.map(|_| entity);
        controls.display.drawn_pose = Some(frame.pose);
        *placed = transform_of(transform);
        for (mut camera, free) in cameras {
            camera.focus = transform.translation;
            // A retained ground follow flag shares the legacy presenter's
            // camera ownership; it cannot override a target lock's view.
            if key_follow.unwrap_or(frame.follows || preview.is_some())
                && !free
                && !looks_round
                && !controls.melee_camera_locked(world)
            {
                crate::camera::start_behind(&mut camera, &placed);
            }
        }
    }
    true
}

/// Advances the player and follow camera every rendered frame between movement
/// samples. With `eq_client_render::motion::pace` logging at debug, each
/// frame says how fast the model was shown moving, for a sitting's numbers.
pub(crate) fn interpolate(
    time: Res<Time>,
    (online, look): (Res<online::OnlineState>, Option<Res<MouseLook>>),
    mut controls: ResMut<Controls>,
    mut players: Query<(Entity, &mut Transform), With<Player>>,
    mut cameras: Query<(&mut OrbitCamera, Has<crate::camera::FreeCamera>)>,
    mut displayed_mouse: Local<Option<Entity>>,
    real: crate::real_clock::RealClock,
) {
    let looks_round = look.is_some_and(|look| look.round());
    if std::mem::take(&mut controls.display.server_chase_placed) {
        *displayed_mouse = None;
    }
    controls.restore_observed_preview(online.world());
    controls.prepare_translation_restore(online.world());
    if present_ground(
        &mut controls,
        &mut players,
        &mut cameras,
        &mut displayed_mouse,
        online.world(),
        looks_round,
    ) {
        return;
    }
    let preview = controls.turn.mouse_heading;
    if controls.display.visual.is_none()
        && preview.is_none()
        && displayed_mouse.is_none()
        && controls.carrier.riding.is_none()
        && controls.carrier.boat.is_none()
        && controls.carrier.visual_boat.is_none()
        && controls.display.restored_translation.is_none()
        && controls.turn.key_facing.is_none()
        && !controls.turn.restore_key_facing
    {
        return;
    }
    let Ok((entity, mut placed)) = players.single_mut() else {
        *displayed_mouse = None;
        return;
    };
    // The model is worked on as a plain value and written back once, below.
    let mut transform = drawn_of(&placed);
    let had_preview = displayed_mouse.take() == Some(entity);
    controls.apply_translation_restore(&mut transform);
    let pace = controls
        .display
        .visual
        .as_ref()
        .map(|_| (time.delta_secs(), transform.translation));
    let advanced_in_boat =
        controls.display.visual.is_some() && controls.carrier.visual_boat.is_some();
    let follow_heading = controls.advance_display(time.delta_secs(), &mut transform);
    // A rising lift carries the drawn model on its floor between samples,
    // as the program draws its rider; the samples sent are unchanged.
    if let Some((door, at, sent)) = controls.carrier.riding {
        let floor = sent + online.world().doors().lifts().rise(door, at, real.now());
        transform.translation.y = transform.translation.y.max(floor);
    }
    controls.carry_display(online.world().carriers(), advanced_in_boat, &mut transform);
    if let Some(heading) = preview {
        // An older queued pose never overwrites the latest local mouse orientation.
        transform.rotation = Quat::from_rotation_y(eq_client_core::render_heading(heading));
        *displayed_mouse = Some(entity);
    } else if had_preview && let Some(player) = online.world().player() {
        // A withdrawn or interrupted preview must not leave its pose behind.
        let rotation =
            Quat::from_rotation_y(eq_client_core::render_heading(player.position.heading));
        transform.rotation = rotation;
        let visual_rotation = controls.carrier.visual_boat.map_or(rotation, |frame| {
            boats::to_local(frame.pose, Drawn::default().with_rotation(rotation)).rotation
        });
        if let Some(visual) = controls.display.visual.as_mut() {
            visual.face(visual_rotation);
        }
    }
    let key_follow = controls.present_key_facing(online.world(), &mut transform);
    // Both measurements are the drawn world-space root. A carrier queue
    // temporarily writes local coordinates until the carry above restores
    // them; measuring there would compare different coordinate frames.
    if let Some((seconds, before)) = pace
        && seconds > 0.0
    {
        let moved = transform.translation - before;
        debug!(
            target: "eq_client_render::motion::pace",
            seconds,
            shown_speed = moved.with_y(0.0).length() / seconds,
            waiting = controls.display.visual.as_ref().map_or(0, |visual| visual.queue.len()),
            "Shown pace"
        );
    }
    *placed = transform_of(transform);
    for (mut camera, free) in &mut cameras {
        camera.focus = transform.translation;
        let follow = key_follow.unwrap_or(follow_heading || preview.is_some() || had_preview);
        if follow && !free && !looks_round && !controls.melee_camera_locked(online.world()) {
            crate::camera::start_behind(&mut camera, &placed);
        }
    }
}

/// The engine's transform of the player as the plain value movement keeps.
pub(crate) const fn drawn_of(transform: &Transform) -> Drawn {
    Drawn {
        translation: transform.translation,
        rotation: transform.rotation,
        scale: transform.scale,
    }
}

/// The plain value movement keeps as the engine's transform of the player.
pub(crate) const fn transform_of(drawn: Drawn) -> Transform {
    Transform {
        translation: drawn.translation,
        rotation: drawn.rotation,
        scale: drawn.scale,
    }
}

/// The host's liquid test for an ability press, the one the session's
/// Fishing check takes (read R15c), made at the press from the zone's
/// collision and the player's position then, so no movement pass needs to
/// have run since a zone-in, a revival or while the load inputs are unknown.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Liquid<'w, 's> {
    collision: Option<Res<'w, crate::Collision>>,
    bodies: Query<'w, 's, &'static crate::PlayerBody, With<crate::Player>>,
}

impl Liquid<'_, '_> {
    /// Whether the player's feet stand in a liquid now. With no zone
    /// collision loaded, or no player body yet, the client cannot tell, and
    /// it answers false: the press goes out and the server's own check
    /// decides, rather than a refusal the program would not give on dry
    /// land.
    pub(crate) fn feet_in(&self, world: &ClientWorld) -> bool {
        feet_in_liquid(
            self.collision
                .as_deref()
                .and_then(|collision| collision.0.as_ref()),
            self.bodies.single().ok(),
            world,
        )
    }
}

/// Whether the player's feet stand in a liquid of this collision world.
fn feet_in_liquid(
    collision: Option<&eq_client_core::movement::CollisionWorld>,
    body: Option<&crate::PlayerBody>,
    world: &ClientWorld,
) -> bool {
    collision
        .zip(body)
        .zip(world.player())
        .is_some_and(|((collision, body), player)| {
            let origin = Vec3::from_array(eq_client_core::render_position(player.position));
            collision.in_liquid(origin - Vec3::Y * body.feet_offset)
        })
}

#[cfg(test)]
mod liquid_tests {
    use super::feet_in_liquid;
    use crate::online::{OnlineState, testing};
    use eq_client_assets::regions::{Liquid, ZoneRegions};
    use eq_client_core::movement::CollisionWorld;

    /// A press reads the water from the collision and the player's place
    /// then, so a movement pass that returned early (just zoned in,
    /// revived, or load inputs unknown) does not leave it dry.
    #[test]
    fn a_press_in_water_finds_the_water_without_a_movement_pass() {
        let pool = CollisionWorld::new([[
            [-20.0, -20.0, -20.0],
            [0.0, -20.0, 20.0],
            [20.0, -20.0, -20.0],
        ]])
        .unwrap()
        .with_liquids(crate::scene_collision::ZoneLiquids(
            ZoneRegions::test_liquid_surface(0.0, Liquid::Water).with_titanium_liquids(),
        ));
        let body = crate::PlayerBody {
            feet_offset: 3.0,
            height: 6.0,
            size: 6.0,
        };
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 1, testing::player(7));
        testing::place(&mut online, crate::world_position([0.0, -5.0, 0.0], 0.0));
        assert!(feet_in_liquid(Some(&pool), Some(&body), online.world()));
        // With no zone collision the client cannot tell: the press goes out.
        assert!(!feet_in_liquid(None, Some(&body), online.world()));
        testing::place(&mut online, crate::world_position([0.0, 10.0, 0.0], 0.0));
        assert!(!feet_in_liquid(Some(&pool), Some(&body), online.world()));
    }
}
