//! Local route guidance. It has no game command, movement or targeting sender.
use crate::chat::commands::{Handled, Line};
use crate::controls_base::Button;
use crate::{
    Collision, Player, PlayerBody, ViewerSettings,
    background::Background,
    chat::{ChatState, system_line},
    online::OnlineState,
    theme,
    windows::{Shown, WindowId},
    zone_navmesh::{GridReason, ZoneNavMesh},
};
use bevy::prelude::*;
use eq_client_assets::ui::InstalledClient;
use eq_client_core::{
    SpawnKind,
    movement::{
        CollisionWorld, GridNavigator, MAX_GROUNDED_STEP, Navigator, PathProgress, Scope,
        SearchRequest, navmesh::MeshNavigator,
    },
    world::{ClientWorld, Spawn},
};
use eq_client_state::{ask, asks::Asks};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const REACH: f32 = 6.0;
const MOVED: f32 = 6.0;
const SEARCH_BUDGET: usize = 500;

/// A `/find`, for the zone entry it was typed in.
pub(crate) struct Request {
    pub(crate) admission: Option<u64>,
    pub(crate) words: String,
}
ask!(Request, Replaces, SessionEnds, AnyWorld);

/// `/find` goes before any command is spelled out: a short form of it is a
/// game master's command.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let words = line.words("find")?.to_owned();
    let world = line.online.world();
    let admission = line
        .outbox
        .script_world(world)
        .map_or(world.session_id(), |script| Some(script.admission_id));
    Some(line.ask(Request { admission, words }))
}

#[derive(Resource, Default)]
pub(crate) struct Guide {
    remote: Option<u64>,
    pub(crate) end_remote: Option<u64>,
    target: Option<Target>,
    job: Background<Option<Vec<Vec2>>>,
    cancel: Option<Arc<AtomicBool>>,
    generation: Option<u64>,
    planned: Option<Vec3>,
    /// Whether the player was told that the zone's map is still being built.
    waits: bool,
    points: Vec<Vec2>,
    revision: u64,
}

#[derive(Component)]
pub(crate) struct EndFind;

struct Target {
    admission: u64,
    zone: String,
    spawn: u16,
    incarnation: u64,
}

impl Guide {
    fn clear(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.job.clear();
        self.target = None;
        self.planned = None;
        self.generation = None;
        self.waits = false;
        if !self.points.is_empty() {
            self.points.clear();
            self.revision += 1;
        }
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    pub(super) fn points(&self) -> &[Vec2] {
        &self.points
    }

    pub(crate) fn active(&self) -> bool {
        self.target.is_some() || self.remote.is_some()
    }

    pub(crate) fn remote_status(&mut self, admission: Option<u64>) {
        self.remote = admission;
    }

    pub(crate) fn end(&mut self, chat: &mut ChatState) {
        if let Some(admission) = self.remote.take() {
            self.end_remote = Some(admission);
        }
        self.end_local(chat);
    }

    fn end_local(&mut self, chat: &mut ChatState) {
        if self.target.is_some() {
            self.clear();
            chat.history.push(system_line("Route guide ended."));
        }
    }
}

fn eligible(world: &ClientWorld, spawn: &Spawn) -> bool {
    matches!(spawn.state.kind, SpawnKind::Npc | SpawnKind::Player)
        && !world.is_player(spawn.state.spawn_id)
        && !world.hides_by_body(&spawn.state)
        && !world.refuses_target(&spawn.state)
        && world.can_see(&spawn.state)
}

fn named<'a>(world: &'a ClientWorld, words: &str) -> Result<&'a Spawn, &'static str> {
    let display_words = words.replace('_', " ");
    let literal = |spawn: &&Spawn| spawn.state.name.eq_ignore_ascii_case(words);
    let display = |spawn: &&Spawn| {
        eq_client_core::entities::display_name(&spawn.state.name)
            .eq_ignore_ascii_case(&display_words)
    };
    let candidates = || {
        world
            .spawns()
            .values()
            .filter(|spawn| eligible(world, spawn))
    };
    let one = |matches: &mut dyn Iterator<Item = &'a Spawn>| {
        let first = matches.next();
        if matches.next().is_some() {
            Err("More than one visible character has that name. Use the full spawn name.")
        } else {
            Ok(first)
        }
    };
    if let Some(exact) = one(&mut candidates().filter(literal))? {
        return Ok(exact);
    }
    one(&mut candidates().filter(display))?.ok_or("No visible character here has that name.")
}

fn begin(guide: &mut Guide, world: &ClientWorld, chat: &mut ChatState, request: &Request) {
    if request.admission != world.session_id() {
        return;
    }
    let words = request.words.trim();
    if words.eq_ignore_ascii_case("off") {
        guide.end_local(chat);
        return;
    }
    if words.is_empty() {
        chat.history.push(system_line(
            "Use /find <name> for a route or /find off to end it.",
        ));
        return;
    }
    let Some(admission) = request.admission.filter(|_| world.in_world()) else {
        chat.refuse("Find needs a character in the world.");
        return;
    };
    match named(world, words) {
        Ok(spawn) => {
            guide.clear();
            guide.target = Some(Target {
                admission,
                zone: world.zone().to_owned(),
                spawn: spawn.state.spawn_id,
                incarnation: spawn.incarnation,
            });
            let name = eq_client_core::entities::display_name(&spawn.state.name);
            chat.history
                .push(system_line(format!("Finding a route to {name}.")));
        }
        Err(reason) => chat.refuse(reason),
    }
}

/// Where a character stands: under its model, on the floor there.
pub(super) fn goal(
    world: &ClientWorld,
    spawn: &Spawn,
    client: InstalledClient,
    floors: &CollisionWorld,
) -> Vec3 {
    let drawn = crate::entities::Drawn::of(
        client,
        world,
        (spawn.state.race, spawn.state.gender, spawn.state.size),
    );
    let reported = Vec3::from_array(eq_client_core::render_position(spawn.state.position));
    let soles = reported - Vec3::Y * drawn.feet();
    Vec3::new(
        soles.x,
        eq_client_core::grounded_soles(floors, soles, drawn.size),
        soles.z,
    )
}

fn plan(
    navigator: &dyn Navigator,
    collision: &CollisionWorld,
    request: SearchRequest,
    cancel: &AtomicBool,
) -> Option<Vec<Vec2>> {
    let start = request.start;
    let mut search = navigator.search(request);
    while !cancel.load(Ordering::Relaxed) {
        match search.advance(collision, SEARCH_BUDGET) {
            PathProgress::Searching => {}
            PathProgress::Found(path) => {
                return Some(
                    std::iter::once(start)
                        .chain(path)
                        .map(|point| {
                            super::map_point(eq_client_core::world_position(point.to_array(), 0.0))
                        })
                        .collect(),
                );
            }
            PathProgress::Failed => return None,
        }
    }
    None
}

fn fail(guide: &mut Guide, chat: &mut ChatState, why: &'static str) {
    guide.clear();
    chat.refuse(why);
}

/// The path is for a snapshot of the endpoints. It is withdrawn if its
/// destination moves or the underlying world changes.
pub(super) fn update(
    online: Res<OnlineState>,
    settings: Res<ViewerSettings>,
    (collision, meshes): (Option<Res<Collision>>, Option<Res<ZoneNavMesh>>),
    player: Query<(&Transform, &PlayerBody), With<Player>>,
    (mut chat, mut asks): (ResMut<ChatState>, ResMut<Asks>),
    (mut shown, mut guide): (ResMut<Shown>, ResMut<Guide>),
    end_buttons: crate::clicks::Clicks<EndFind>,
) {
    let world = online.world();
    if let Some(request) = asks.take::<Request>() {
        begin(&mut guide, world, &mut chat, &request);
    }
    if end_buttons.any() {
        guide.end(&mut chat);
        return;
    }
    let Some(target) = guide.target.as_ref() else {
        return;
    };
    let Some(spawn) = world.spawn(target.spawn).filter(|spawn| {
        world.in_world()
            && world.session_id() == Some(target.admission)
            && world.zone() == target.zone
            && spawn.incarnation == target.incarnation
            && eligible(world, spawn)
    }) else {
        guide.clear();
        return;
    };
    if online.scene_loading() {
        return;
    }
    let Some(floors) = collision
        .as_deref()
        .and_then(|collision| collision.0.as_ref())
    else {
        fail(
            &mut guide,
            &mut chat,
            "This zone has no collision data for a route.",
        );
        return;
    };
    let Ok((transform, body)) = player.single() else {
        return;
    };
    let client = settings.0.installed_client;
    let reported = Vec3::from_array(eq_client_core::render_position(spawn.state.position));
    let generation = meshes.as_deref().map(ZoneNavMesh::generation);

    if let Some(planned) = guide.planned
        && (!reported.is_finite()
            || planned.distance_squared(reported) > MOVED * MOVED
            || generation != guide.generation)
    {
        fail(
            &mut guide,
            &mut chat,
            "The destination or map changed. Type /find again to update the route.",
        );
        return;
    }
    if let Some(result) = guide.job.poll(world.session_id()) {
        match result {
            Some(points) if points.len() > 1 => {
                guide.points = points;
                guide.revision += 1;
                shown.open(WindowId::Map);
                let name = eq_client_core::entities::display_name(&spawn.state.name);
                chat.history
                    .push(system_line(format!("The map shows the route to {name}.")));
            }
            Some(_) => {
                guide.clear();
                chat.history
                    .push(system_line("You are already near that destination."));
            }
            None => fail(
                &mut guide,
                &mut chat,
                "No walkable route reaches that destination.",
            ),
        }
        return;
    }
    if guide.planned.is_some() {
        return;
    }
    let started = start(
        &mut guide,
        world,
        (spawn, reported),
        (transform, body),
        (floors, meshes.as_deref()),
        client,
    );
    match started {
        Err(reason) => fail(&mut guide, &mut chat, reason),
        Ok(false) if !std::mem::replace(&mut guide.waits, true) => {
            chat.history.push(system_line(
                "This zone's map for routes is still being built. Your route comes after that.",
            ));
        }
        Ok(_) => {}
    }
}

/// Starts the search. Not yet, says a false, while the zone's map is being
/// built.
fn start(
    guide: &mut Guide,
    world: &ClientWorld,
    (spawn, reported): (&Spawn, Vec3),
    (transform, body): (&Transform, &PlayerBody),
    (floors, meshes): (&CollisionWorld, Option<&ZoneNavMesh>),
    client: InstalledClient,
) -> Result<bool, &'static str> {
    let admission = world
        .session_id()
        .ok_or("Find needs a character in the world.")?;
    let navigator: Box<dyn Navigator> = match meshes
        .map(|meshes| meshes.for_zone_walker(world.zone(), meshes.walker_size(*body, client)))
    {
        Some(Ok(mesh)) => Box::new(MeshNavigator::new(mesh)),
        Some(Err(GridReason::Building)) => return Ok(false),
        Some(Err(GridReason::Disabled)) | None => Box::new(GridNavigator),
        Some(Err(reason)) => return Err(reason.describe()),
    };
    let start = transform.translation - Vec3::Y * body.feet_offset;
    if !start.is_finite() || !reported.is_finite() || !body.height.is_finite() {
        return Err("Find needs a known start and destination.");
    }
    let destination = goal(world, spawn, client, floors);
    if !destination.is_finite() {
        return Err("Find needs a known destination.");
    }
    let collision = eq_client_movement::body_model::route_world(client, floors);
    let cancel = Arc::new(AtomicBool::new(false));
    guide.cancel = Some(Arc::clone(&cancel));
    guide.planned = Some(reported);
    guide.generation = meshes.map(ZoneNavMesh::generation);
    let body_height = body.height;
    let ducks = crate::motion::stance::ducked(client, world, body);
    // The player steers: up what their own stride takes, and off no ledge.
    let ledges = eq_client_movement::ledges(client, world, body, 0.0);
    guide.job.start(admission, move || {
        plan(
            navigator.as_ref(),
            &collision,
            SearchRequest {
                start,
                goal: destination,
                reach: REACH,
                goal_height: Some(MAX_GROUNDED_STEP),
                height: body_height,
                doors: Vec::new(),
                pads: std::sync::Arc::default(),
                lifts: std::sync::Arc::default(),
                ledges,
                swims: None,
                ducks,
                body: None,
                scope: Scope::Whole,
            },
            &cancel,
        )
    });
    Ok(true)
}

/// The cancel action appears on the map only while a guide exists.
pub(super) fn present(
    mut commands: Commands,
    canvases: Query<Entity, With<super::MapCanvas>>,
    controls: Query<Entity, With<EndFind>>,
    guide: Res<Guide>,
) {
    if !guide.active() {
        for control in &controls {
            commands.entity(control).despawn();
        }
    } else if controls.is_empty()
        && let Ok(canvas) = canvases.single()
    {
        commands.entity(canvas).with_child((
            Button,
            EndFind,
            ZIndex(18),
            BackgroundColor(theme::BUTTON),
            Node {
                position_type: PositionType::Absolute,
                right: px(8),
                bottom: px(8),
                padding: UiRect::axes(px(8), px(4)),
                ..default()
            },
            children![(theme::text(
                "End Find",
                theme::Size::Small,
                theme::INK_BRIGHT
            ),)],
        ));
    }
}

#[cfg(test)]
mod tests;
