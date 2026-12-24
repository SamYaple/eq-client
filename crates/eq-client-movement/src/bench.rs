//! A bench for running the player's movement with no engine: a world a
//! session admitted the player into, a floor, a keyboard, a clock the test
//! moves, and a sender that keeps what was sent. A test holds keys, runs
//! frames with [`Bench::frame`], and answers the proposals as the session's
//! worker would with [`Bench::accept`] or [`Bench::refuse`].
//!
//! The sender takes every command stamped in the current admission. The
//! renderer's own outbox checks more (capabilities, the spell book); what
//! it refuses is tested there.
//!
//! The keyboard here holds commands, not keys. Which key gives which command,
//! remapped or throttled, is the renderer's key table, and the motion tests
//! that stay in the renderer press real keys through it.
use crate::body_model::{Identity, NativeBody, Observation};
use crate::{
    Attack, Controls, Drawn, FollowAsked, InputReads, KeyFacts, Look, PlayerBody, Pointer,
    RouteStride, StepOutput, StepState, Viewing, melee, step,
};
use eq_client_assets::{regions::RegionKind, ui::InstalledClient};
use eq_client_core::{
    ClientCommand, MovementRequest, PlayerState, Posture, StepCommand, WorldEvent, WorldPosition,
    WorldUpdate,
    movement::{
        CollisionWorld, MotionAnswer,
        keys::{Act, ActSet, Keyboard},
    },
    outbox::{Refusal, Sender},
    qol::Settings,
    stamp::{Admitted, Stamp, Stamped},
    world::{ClientWorld, Link, NoSpells},
    world_position,
};
use glam::{Quat, Vec3};
use session::Session;
use std::{
    cell::{Cell, RefCell},
    sync::mpsc,
    time::{Duration, Instant},
};

pub(crate) mod boat;
mod corners;
mod duck;
mod edge;
pub(crate) mod follow;
pub(crate) mod ladder;
mod leap;
mod ledges;
mod levitation;
mod lift;
pub(crate) mod melee_gate;
pub(crate) mod rest;
pub(crate) mod session;
mod swim;
pub(crate) mod underworld;

/// The session the bench admits the player in.
pub(crate) const SESSION: u64 = 11;
/// The player's spawn.
pub(crate) const PLAYER: u16 = 7;

/// A sender that stamps with the bench's clock and keeps what it is given,
/// or queues it where the test holds the other end.
#[derive(Default)]
pub(crate) struct Sent {
    now: Cell<Option<Instant>>,
    /// How long after its frame began a command is stamped.
    pub(crate) late: Cell<Duration>,
    queue: RefCell<Option<mpsc::SyncSender<ClientCommand>>>,
    commands: RefCell<Vec<ClientCommand>>,
    refusals: RefCell<Vec<Refusal>>,
}

impl Sender for Sent {
    fn peek(&self, world: &ClientWorld) -> Option<Stamp> {
        world.in_world().then_some(())?;
        self.stamp_now(world).ok()
    }

    fn stamp_now(&self, world: &ClientWorld) -> Result<Stamp, Refusal> {
        Ok(Stamp {
            session_id: world.session_id().ok_or(Refusal::NotAdmitted)?,
            created: self.now.get().unwrap_or_else(Instant::now) + self.late.get(),
        })
    }

    fn deliver(&self, world: &ClientWorld, command: ClientCommand) -> Result<(), Refusal> {
        self.check_command(world, &command)?;
        if let Some(queue) = &*self.queue.borrow() {
            return queue.try_send(command).map_err(|refused| match refused {
                mpsc::TrySendError::Full(_) => Refusal::Busy,
                mpsc::TrySendError::Disconnected(_) => Refusal::Ended,
            });
        }
        self.commands.borrow_mut().push(command);
        Ok(())
    }

    fn refused(&self, refusal: Refusal) {
        self.refusals.borrow_mut().push(refusal);
    }

    fn check_command(&self, world: &ClientWorld, _: &ClientCommand) -> Result<(), Refusal> {
        world.session_id().map(|_| ()).ok_or(Refusal::NotAdmitted)
    }

    fn posture_allowed(&self, _: &ClientWorld, _: Posture) -> bool {
        true
    }
}

/// A human player, 6 units tall, with this spawn at this position.
pub(crate) fn player(spawn_id: u16, position: WorldPosition) -> PlayerState {
    PlayerState {
        name: "Example".into(),
        titanium_environment: None,
        titanium_profile_type: None,
        titanium_profile_expansions: None,
        titanium_aa_game_master: None,
        base_attributes: None,
        deity: None,
        class: Some(1),
        spawn_id,
        race: 1,
        gender: 0,
        level: 1,
        position,
        mana: 0,
        endurance: Some(0),
        skills: None,
        practice_points: None,
        languages: None,
        intoxication: None,
        disciplines: None,
        spell_refresh_ms: None,
        memorized_spells: [None; 8],
        size: 6.0,
        walk_speed: 0.0,
        run_speed: 0.0,
        hp_percent: Some(100),
        appearance: eq_client_core::outfit::Appearance::default(),
        listing: eq_client_core::listing::Listing::default(),
        name_parts: eq_client_core::names::NameParts::default(),
        posture: None,
    }
}

/// The admission and form a model is read for.
pub(crate) fn model_identity(world: &ClientWorld) -> Option<Identity> {
    Some(Identity {
        session: world.session_id()?,
        class: world.player()?.class?,
        form: world.player_form()?,
    })
}

/// Two triangles of level floor at this height, 2,000 units on a side.
pub(crate) fn floor(height: f32) -> [[[f32; 3]; 3]; 2] {
    let e = 1000.0;
    [
        [[-e, height, -e], [e, height, e], [e, height, -e]],
        [[-e, height, -e], [-e, height, e], [e, height, e]],
    ]
}

/// A script's walk on the bench.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ScriptWalk {
    /// None is under way.
    #[default]
    None,
    /// It holds its own keys, even while a text field owns the player's.
    Own,
    /// It also steers by a route this client chose.
    Routed,
}

/// What a running script holds on the bench.
#[derive(Clone, Default)]
pub(crate) struct BenchScript {
    /// A run is under way.
    pub active: bool,
    /// It steers the player now.
    pub steers: bool,
    /// The movement acts it holds itself.
    pub acts: ActSet,
    /// Its keys are only those melee positioning orbits by.
    pub orbit_keys: ActSet,
    /// The walk it has under way.
    pub walk: ScriptWalk,
    /// The heading its `face` step turns the player to.
    pub faces: Option<f32>,
    /// The heading its walk along a route turns the player toward.
    pub guides: Option<f32>,
    /// Which run it is.
    pub run: std::sync::Arc<()>,
    /// How its walk along a route strides.
    pub stride: RouteStride,
    /// Its choice on damaging drops, with its run's token.
    pub drops: Option<(std::sync::Arc<()>, bool)>,
}

/// The postures a player chose to take by themselves.
#[derive(Clone, Copy, Default)]
pub(crate) struct AutoPosture {
    /// Ducking under low ceilings.
    pub duck: bool,
    /// Standing up again.
    pub stand: bool,
}

/// The movement of one admitted player, run a frame at a time.
pub(crate) struct Bench {
    /// What the session has told the client.
    pub online: Session,
    /// The zone's collision.
    pub collision: CollisionWorld,
    /// The fixes and conveniences chosen.
    pub qol: Settings,
    /// The movement state.
    pub controls: Controls,
    /// The movement keys.
    pub keys: Keyboard,
    /// The player's body, as it was admitted.
    pub body: PlayerBody,
    /// The installed model the player walks as, where a test gives one: each
    /// frame takes its height, and its shape for the posture the session last
    /// told, as the renderer does. Without it the body above stands on the
    /// bare collision.
    pub model: Option<NativeBody>,
    /// Where the player is drawn.
    pub drawn: Drawn,
    /// The camera.
    pub viewing: Viewing,
    /// Auto attack, where a test turns it on.
    pub attack: Option<Attack>,
    /// The installed client the rules are taken from.
    pub client: InstalledClient,
    /// The bench's clock.
    pub now: Instant,
    /// The lifts a rider may stand on: each door's centre and reach, as
    /// the renderer lists them from its drawn doors.
    pub lifts: Option<crate::LiftReach>,
    /// Which postures the player chose to take by themselves.
    pub auto: AutoPosture,
    /// Every line the frames said.
    pub said: Vec<eq_client_core::chat::Notice>,
    /// Whether a text field has the keyboard.
    pub typing: bool,
    /// What the player held as the chat line opened, for the next frame.
    pub taken: ActSet,
    /// The HUD's estimate of mana and endurance, where it has one.
    pub resources: Option<(u32, u32)>,
    /// What a running script holds, where a test runs one.
    pub script: BenchScript,
    /// The mouse's look. None where the engine keeps none.
    pub look: Option<Look>,
    /// The mouse's aim. None where the engine keeps none.
    pub aim: Option<Pointer>,
    /// The frame's length for [`Bench::update`]. None where no clock runs.
    pub delta: Option<Duration>,
    /// A `/follow` the chat took, until the frame answers it.
    pub follow_asked: Option<FollowAsked>,
    told_wait: Option<u64>,
    input_trace: melee::InputTrace,
    pub(crate) sent: Sent,
}

impl Bench {
    /// The normal command sink stamped at this bench's current time.
    pub(crate) fn sender(&self) -> &Sent {
        self.sent.now.set(Some(self.now));
        &self.sent
    }

    /// A Titanium player admitted on this collision with its origin at
    /// `origin` in render space, facing `heading`, granted a run of 6 units
    /// a second, at rest since two seconds ago.
    pub(crate) fn new(collision: CollisionWorld, origin: Vec3, heading: f32) -> Self {
        let now = Instant::now();
        let position = world_position(origin.to_array(), heading);
        let mut bench = Self {
            online: Session::new(true),
            collision,
            qol: Settings::default(),
            controls: Controls::default(),
            keys: Keyboard::default(),
            body: PlayerBody {
                feet_offset: 3.0,
                height: 6.0,
                size: 6.0,
            },
            model: None,
            drawn: Drawn {
                translation: origin,
                rotation: Quat::from_rotation_y(eq_client_core::render_heading(heading)),
                ..Drawn::default()
            },
            viewing: Viewing {
                yaw: eq_client_core::render_heading(heading) + std::f32::consts::PI,
                look: 0.0,
                first_person: false,
                detached: false,
            },
            attack: None,
            client: InstalledClient::Titanium,
            now,
            lifts: None,
            auto: AutoPosture::default(),
            said: Vec::new(),
            typing: false,
            taken: ActSet::NONE,
            resources: None,
            script: BenchScript::default(),
            look: Some(Look::default()),
            aim: Some(Pointer::default()),
            delta: None,
            follow_asked: None,
            told_wait: None,
            input_trace: melee::InputTrace::default(),
            sent: Sent::default(),
        };
        bench.news([WorldEvent::Entered {
            capabilities: eq_client_core::Capability::ALL.to_vec(),
            choices: Vec::new(),
            session_id: SESSION,
            zone: "qeytoqrg".into(),
            player: Box::new(player(PLAYER, position)),
            far_clip: None,
            server: eq_client_core::server_rules::Server::EqEmu,
            zone_id: 0,
        }]);
        bench
            .online
            .apply_at(&WorldUpdate::Connection(Link::Connected), now, &NoSpells);
        bench.controls.test.now = Some(now);
        bench.controls.granted.speed = Some(6.0);
        bench.controls.sample.last_accepted = now.checked_sub(Duration::from_secs(2)).unwrap();
        // The session has heard this body's climb a step, so that the
        // samples are the only commands a test sees.
        bench.controls.vertical.climb_sent = Some((
            SESSION,
            eq_client_assets::falls::TITANIUM.walk_climb(eq_client_assets::falls::EdgeBody {
                race: 1,
                stand_height: 3.0,
                size: 6.0,
                lifted: true,
            }),
        ));
        bench
    }

    /// Applies the session's news to the world and hands what it changes to
    /// the movement state, as the renderer's receiver does: a grant, a
    /// local result for a move, a placement.
    pub(crate) fn news(&mut self, events: impl IntoIterator<Item = WorldEvent>) {
        for event in events {
            let changes = self
                .online
                .apply_at(&WorldUpdate::Game(event), self.now, &NoSpells);
            for reply in &changes.replies {
                match reply {
                    eq_client_core::world::Reply::UnderworldRefused => {
                        self.controls.underworld_refused();
                    }
                    eq_client_core::world::Reply::ZoneLineRefused => {
                        self.controls.crossing_resolved();
                    }
                    _ => {}
                }
            }
            if changes.motion
                && let Some(grant) = self.online.world.motion()
            {
                self.controls
                    .grant(grant, self.online.world.generation().root());
            }
            if let Some(moved) = &changes.moved {
                self.controls.answered(
                    self.online.world.session_id(),
                    moved,
                    Some(self.drawn),
                    self.online.world.carriers(),
                );
            }
            if let Some(landing) = changes.underworld_return {
                self.controls.underworld_landed(landing);
            }
            if changes.placed.is_some() {
                if changes.same_zone_relocation {
                    self.controls.same_zone_landed();
                } else {
                    self.controls.rebase();
                }
            }
        }
    }

    /// Holds the keys bound to these commands down.
    pub(crate) fn hold(&mut self, acts: &[Act]) {
        self.keys.press(ActSet::of(acts));
    }

    /// Lets every key go.
    pub(crate) fn release(&mut self) {
        self.keys.reset_all();
    }

    /// The chat line opens with these commands' keys held.
    pub(crate) fn open_chat(&mut self, held: &[Act]) {
        self.typing = true;
        self.taken = ActSet::of(held);
    }

    /// Runs one frame `span` after the last and hands back what it sent.
    pub(crate) fn frame(&mut self, span: Duration) -> Vec<ClientCommand> {
        self.now += span;
        self.controls.test.now = Some(self.now);
        self.sent.now.set(Some(self.now));
        self.step(Some(span));
        self.keys.clear();
        std::mem::take(&mut *self.sent.commands.borrow_mut())
    }

    /// Runs one frame on the clock the test set, or on the real one, with
    /// the keys left as they are: a key pressed once stays fresh until the
    /// test clears it.
    pub(crate) fn update(&mut self) {
        self.step(self.delta);
    }

    /// Queues what is sent from now on, up to `capacity` commands, for the
    /// test to take from the other end.
    pub(crate) fn queue(&self, capacity: usize) -> mpsc::Receiver<ClientCommand> {
        let (sender, receiver) = mpsc::sync_channel(capacity);
        self.send_to(sender);
        receiver
    }

    /// Sends into this queue from now on.
    pub(crate) fn send_to(&self, queue: mpsc::SyncSender<ClientCommand>) {
        *self.sent.queue.borrow_mut() = Some(queue);
    }

    /// The clock each send is stamped by; the real one until a test sets it.
    pub(crate) fn stamp_at(&self, now: Instant) {
        self.sent.now.set(Some(now));
    }

    fn step(&mut self, delta: Option<Duration>) {
        let mut pressed = ActSet::NONE;
        for acts in self.keys.fresh(ActSet::of(&Act::ALL)) {
            pressed = pressed.with(acts);
        }
        let query = self.model.and_then(|model| model.query(self.observed()?));
        let shaped = query.map(|query| query.world(&self.collision));
        let body = query.map_or(self.body, |query| PlayerBody {
            feet_offset: query.scaled.origin_height,
            height: 2.0 * query.scaled.origin_height,
            ..self.body
        });
        let inputs = InputReads {
            keys: KeyFacts {
                board: self.keys.clone(),
                scripted: self.script.acts,
                pressed,
                taken: std::mem::take(&mut self.taken),
                focused: !self.typing,
                script_walk: self.script.walk != ScriptWalk::None,
                script_routing: self.script.walk == ScriptWalk::Routed,
                script_active: self.script.active,
                script_steers: self.script.steers,
                script_orbit_keys: self.script.orbit_keys,
                scripted_facing: self.script.faces,
                scripted_guidance: self
                    .script
                    .guides
                    .or(self.script.faces)
                    .map(|heading| (heading, self.script.run.clone())),
                script_stride: self.script.stride,
                script_drop_policy: self.script.drops.clone(),
            },
            delta,
            online: self.online.view(),
            collision: Some(shaped.as_ref().unwrap_or(&self.collision)),
            qol: &self.qol,
            auto_duck: self.auto.duck,
            auto_stand: self.auto.stand,
            movement: Some(eq_client_core::movement::offered_options(
                &self.qol,
                &self.online.world,
            )),
            lifts: self.lifts.as_ref(),
            attack: self.attack,
            question: false,
            spawned: Some((body, self.drawn)),
            viewing: Some(self.viewing),
            client: self.client,
            resources: self.resources,
            look: self.look,
            aim: self.aim,
            mounted: false,
            levitating: crate::levitation::active(self.client, &self.online.world, None),
            rooted: false,
        };
        let StepOutput { said } = step(
            &inputs,
            &mut StepState {
                controls: &mut self.controls,
                follow_asked: &mut self.follow_asked,
                told_wait: &mut self.told_wait,
                input_trace: &mut self.input_trace,
            },
            &self.sent,
        );
        self.said.extend(said);
    }

    /// What the installed model's shape depends on, on dry ground in a zone
    /// of the ordinary scale.
    fn observed(&self) -> Option<Observation> {
        let world = &self.online.world;
        Some(Observation {
            identity: model_identity(world)?,
            client: self.client,
            zone_scale: Some(0),
            region: Some(RegionKind::DRY),
            posture: world.posture(world.player()?.spawn_id),
            zone: Some(2),
        })
    }

    /// Runs frames of `span` until one sends a movement request, and hands
    /// that back. Panics after `limit` frames with none.
    pub(crate) fn frames_to_move(
        &mut self,
        span: Duration,
        limit: usize,
    ) -> Stamped<MovementRequest> {
        for _ in 0..limit {
            for command in self.frame(span) {
                if let Some(request) = moved(command) {
                    return request;
                }
            }
        }
        panic!("no movement request in {limit} frames");
    }

    /// Answers a request as a worker that takes it: the player is where it
    /// asked to be.
    pub(crate) fn accept(&mut self, request: &Stamped<MovementRequest>) {
        self.answer(request, request.command.position, None);
    }

    /// Answers a turn as a worker that takes it: the player faces the
    /// heading where the session has them.
    pub(crate) fn accept_turn(&mut self, stamp: Stamp, heading: f32) {
        let held = self
            .online
            .world
            .player()
            .expect("an admitted player")
            .position;
        self.news([WorldEvent::MotionAnswer(Admitted {
            session_id: stamp.session_id,
            event: MotionAnswer::Sent {
                created: stamp.created,
                position: WorldPosition { heading, ..held },
                refused: None,
            },
        })]);
    }

    /// Answers a request as a worker that refuses it: the player stays.
    pub(crate) fn refuse(&mut self, request: &Stamped<MovementRequest>, reason: &str) {
        let stays = self
            .online
            .world
            .player()
            .expect("an admitted player")
            .position;
        self.answer(request, stays, Some(reason.into()));
    }

    fn answer(
        &mut self,
        request: &Stamped<MovementRequest>,
        position: WorldPosition,
        refused: Option<String>,
    ) {
        self.news([WorldEvent::MotionAnswer(Admitted {
            session_id: request.stamp.session_id,
            event: MotionAnswer::Sent {
                created: request.stamp.created,
                position,
                refused,
            },
        })]);
    }

    /// Where the session has the player, in render space.
    pub(crate) fn origin(&self) -> Vec3 {
        Vec3::from_array(eq_client_core::render_position(
            self.online
                .world
                .player()
                .expect("an admitted player")
                .position,
        ))
    }
}

/// The step a command carries, of any kind.
pub(crate) fn stepped(command: ClientCommand) -> Option<Stamped<StepCommand>> {
    match command {
        ClientCommand::Step(step) => Some(step),
        _ => None,
    }
}

/// The movement request a command carries, of the ordinary path or of the
/// ground frames.
pub(crate) fn moved(command: ClientCommand) -> Option<Stamped<MovementRequest>> {
    match command {
        ClientCommand::Step(Stamped {
            stamp,
            command: StepCommand::Move(request) | StepCommand::Ground { request, .. },
        }) => Some(stamp.on(request)),
        _ => None,
    }
}

#[test]
fn a_held_forward_key_walks_the_floor_with_no_engine() {
    let collision = CollisionWorld::new(floor(0.0)).unwrap();
    // Heading 384 faces EQ's -X, as the renderer's own fixture does.
    let mut bench = Bench::new(collision, Vec3::new(0.0, 3.0, 0.0), 384.0);
    let start = bench.origin();
    bench.hold(&[Act::Forward]);
    let frame = Duration::from_micros(16_667);

    let first = bench.frames_to_move(frame, 30);
    assert_eq!(first.stamp.session_id, SESSION);
    bench.accept(&first);
    let after_first = bench.origin();
    assert!(
        (after_first - start).length() > 0.03,
        "the first sample moves the player: {start} to {after_first}"
    );
    assert!((after_first.y - start.y).abs() < 0.01, "and keeps it level");

    let second = bench.frames_to_move(frame, 30);
    bench.accept(&second);
    let after_second = bench.origin();
    let step_one = after_first - start;
    let step_two = after_second - after_first;
    assert!(
        step_one.normalize().dot(step_two.normalize()) > 0.99,
        "both samples go the same way: {step_one} then {step_two}"
    );

    // A refused sample leaves the player where the session has it.
    let third = bench.frames_to_move(frame, 30);
    bench.refuse(&third, "test");
    assert_eq!(bench.origin(), after_second);

    // Nothing held, nothing sent, once the release is settled.
    bench.release();
    let mut quiet = 0;
    for _ in 0..120 {
        let sent: Vec<_> = bench.frame(frame).into_iter().filter_map(moved).collect();
        for request in &sent {
            bench.accept(request);
        }
        quiet = if sent.is_empty() { quiet + 1 } else { 0 };
    }
    assert!(
        quiet >= 30,
        "the player comes to rest: {quiet} quiet frames"
    );
}
