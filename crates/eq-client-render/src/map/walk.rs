//! Walking somewhere picked on the map. The walk itself is a script's: this
//! only chooses where it goes, starts it, and says how it ended. The option
//! is off unless the player turns it on, and the original client has nothing
//! like it.
use super::{
    MapCanvas, MapView, controls,
    entities::{self, Identity, Marker, entity},
    find,
    landmarks::Landmarks,
    map_point, navigation,
    panel::{OpenPanel, Panel},
    travel,
};
use crate::changes::Show;
use crate::{
    Collision, Player, PlayerBody, ViewerSettings,
    chat::{ChatState, system_line},
    online::OnlineState,
    options::OptionsState,
    script::{
        ClickTarget, Named, Phase, PlaceDestination, Request, RunControl, RunStatus, Script, Step,
        map_walk,
    },
    tooltip::Tooltip,
    windows::pointer::{Point, Pointer, PointerUi},
    zone_ways::ZoneWays,
};
use bevy::prelude::*;
use eq_client_core::{
    Capability, WorldPosition, atlas,
    movement::{CollisionWorld, MAX_GROUNDED_STEP},
    qol::Fix,
    world::ClientWorld,
};
use std::{collections::BTreeSet, sync::Arc};

/// How near the walk ends to a spot of ground or a saved place.
const REACH: f32 = 4.0;
/// How near it ends to a character, so as not to stand inside them.
const REACH_CHARACTER: f32 = 10.0;

/// What the player picked on the map.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Goal {
    /// A bare spot, as the map draws it: which floor is the walk's to choose.
    Spot(Vec2),
    /// A character, where they stand as the walk begins.
    Character(Identity),
    /// A saved place: its name, and the position a player there has.
    Landmark(String, [f32; 3]),
    /// Another zone, to just inside it.
    Zone(u16),
}

impl Goal {
    /// The character with this id now, if the world has them and they are not
    /// the player.
    pub(crate) fn character(world: &ClientWorld, id: u16) -> Option<Self> {
        entity(world, id)
            .filter(|known| !known.own)
            .map(|known| Self::Character(known.identity()))
    }
}

/// The walk the player asked for from the map, and the way it is taking.
#[derive(Resource, Default)]
pub(crate) struct MapWalk {
    asked: Option<Goal>,
    stopping: bool,
    walk: Option<Walk>,
    points: Vec<Vec2>,
    revision: u64,
}

/// The walk under way: a run this map started, or a step of the script whose
/// click asked for it. Nothing else may be taken for it.
struct Walk {
    run: Arc<()>,
    /// Whether it is a step of a script that goes on after it.
    scripted: bool,
    /// The zone it is in now, by its admission and name.
    within: (Option<u64>, String),
    /// Whether it goes on through other zones.
    trip: bool,
    /// Where it goes, as chat names it.
    name: String,
    /// Whether another walk takes this one's place, so its end goes unsaid.
    replaced: bool,
}

impl MapWalk {
    /// A walk under way along these map points.
    #[cfg(test)]
    pub(super) fn preview(points: &[Vec2]) -> Self {
        Self {
            walk: Some(Walk {
                run: Arc::default(),
                scripted: false,
                within: (Some(1), String::new()),
                trip: false,
                name: String::new(),
                replaced: false,
            }),
            points: points.to_vec(),
            revision: 1,
            ..default()
        }
    }

    /// Takes what was asked for.
    #[cfg(test)]
    pub(super) fn asked(&mut self) -> Option<Goal> {
        self.asked.take()
    }

    /// Asks for a walk there, in place of any walk under way.
    pub(crate) fn ask(&mut self, goal: Goal) {
        self.asked = Some(goal);
    }

    /// Asks the walk under way to end.
    pub(crate) fn stop(&mut self) {
        self.stopping = true;
    }

    /// Whether this map started this run.
    fn started(&self, script: &Script) -> bool {
        self.walk
            .as_ref()
            .is_some_and(|walk| !walk.scripted && Arc::ptr_eq(&walk.run, script.status().run()))
    }

    pub(crate) fn active(&self) -> bool {
        self.walk.is_some()
    }

    /// The way the walk takes, from where it was last planned to its end.
    pub(crate) fn points(&self) -> &[Vec2] {
        &self.points
    }

    /// Counts changes of [`Self::points`].
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    fn draw(&mut self, points: Vec<Vec2>) {
        if self.points != points {
            self.points = points;
            self.revision += 1;
        }
    }

    fn end(&mut self) -> Option<Walk> {
        self.draw(Vec::new());
        self.walk.take()
    }

    /// Follows the route as it is planned again. Waypoints already passed
    /// stay drawn, so the map is not drawn anew at each.
    fn follow(&mut self, from: Vec3, ahead: impl DoubleEndedIterator<Item = Vec3>) {
        let mut ahead: Vec<_> = ahead.map(on_map).collect();
        if ahead.is_empty() || self.points.ends_with(&ahead) {
            return;
        }
        ahead.insert(0, on_map(from));
        self.draw(ahead);
    }
}

fn on_map(point: Vec3) -> Vec2 {
    map_point(eq_client_core::world_position(point.to_array(), 0.0))
}

/// Whether the player may walk from the map: the option, where the server
/// type lists gameplay departures.
pub(super) fn allowed(online: &OnlineState, options: &OptionsState) -> bool {
    let world = online.world();
    options.options.qol.on(Fix::WalkFromMap)
        && world.can(Capability::GameplayDepartures)
        && world.in_world()
}

/// The place whose floor is at `soles`, or the floor the walk finds at that
/// spot where there is none: a flyer's, or one a place typed by hand misses.
fn place(floors: Option<&CollisionWorld>, soles: Vec3, height: f32) -> PlaceDestination {
    let at = eq_client_core::world_position(soles.to_array(), 0.0);
    let held = floors.is_none_or(|floors| {
        floors
            .ground(soles, MAX_GROUNDED_STEP, MAX_GROUNDED_STEP)
            .is_some()
            || floors.in_swimmable_water(soles, height)
    });
    if held {
        PlaceDestination::Coordinates([at.x, at.y, at.z])
    } else {
        PlaceDestination::Picked([at.x, at.y])
    }
}

struct Destination {
    walk: Step,
    name: String,
}

fn destination(
    goal: Goal,
    world: &ClientWorld,
    body: PlayerBody,
    floors: Option<&CollisionWorld>,
    client: eq_client_assets::ui::InstalledClient,
    ways: Option<&mut ZoneWays>,
) -> Result<Destination, String> {
    match goal {
        Goal::Spot(at) => Ok(Destination {
            walk: map_walk::to_place(PlaceDestination::Picked([-at.x, -at.y]), REACH),
            name: "the spot you picked".into(),
        }),
        Goal::Character(who) => {
            let spawn = world
                .spawn(who.id)
                .filter(|spawn| who.is(spawn))
                .ok_or("They are no longer there.")?;
            let floors = floors.ok_or("This zone has no ground to walk on yet.")?;
            Ok(Destination {
                walk: map_walk::to_place(
                    place(
                        Some(floors),
                        find::goal(world, spawn, client, floors),
                        body.height,
                    ),
                    REACH_CHARACTER,
                ),
                name: eq_client_core::entities::display_name(&spawn.state.name),
            })
        }
        Goal::Landmark(name, [x, y, z]) => {
            let origin = Vec3::from_array(eq_client_core::render_position(WorldPosition {
                x,
                y,
                z,
                heading: 0.0,
            }));
            Ok(Destination {
                walk: map_walk::to_place(
                    place(floors, origin - Vec3::Y * body.feet_offset, body.height),
                    REACH,
                ),
                name,
            })
        }
        Goal::Zone(zone) => {
            let name = atlas::name(zone);
            let here = world.zone_number();
            if here == Some(zone) {
                return Err(format!("You are already in {name}."));
            }
            // Until the installed maps are read, the walk finds out itself.
            if let (Some(here), Some(ways)) = (here, ways)
                && ways.maps_read()
                && !ways.atlas.ways(here, &BTreeSet::new()).reach(zone)
            {
                return Err(travel::unknown(zone));
            }
            Ok(Destination {
                walk: map_walk::to_zone(zone),
                name,
            })
        }
    }
}

fn standing_up(world: &ClientWorld) -> bool {
    world
        .player()
        .and_then(|player| world.posture(player.spawn_id))
        .is_none_or(|posture| posture == eq_client_core::PostureState::Standing)
}

/// Starts the walk asked for, and ends the one under way when it is over.
pub(crate) fn update(
    mut commands: Commands,
    (online, options, settings, collision): (
        Res<OnlineState>,
        Res<OptionsState>,
        Res<ViewerSettings>,
        Option<Res<Collision>>,
    ),
    players: Query<(&Transform, &PlayerBody), With<Player>>,
    (mut script, status, mut control): (Option<ResMut<Script>>, Res<RunStatus>, ResMut<RunControl>),
    mut controls: ResMut<crate::motion::Controls>,
    (mut chat, mut map): (ResMut<ChatState>, ResMut<MapWalk>),
    (mut open, mut ways): (ResMut<OpenPanel>, Option<ResMut<ZoneWays>>),
) {
    let map = &mut *map;
    let player = players.single().ok();
    watch(
        map,
        &online,
        (
            script.as_deref(),
            script.as_deref().map_or(&*status, Script::status),
        ),
        player.map(|(at, body)| at.translation - Vec3::Y * body.feet_offset),
        &mut chat,
    );
    let allowed = allowed(&online, &options);
    // Between two zones a walk through them is in no world, and goes on.
    let between = map.walk.as_ref().is_some_and(|walk| walk.trip)
        && !online.world().in_world()
        && options.options.qol.on(Fix::WalkFromMap);
    let stop = std::mem::take(&mut map.stopping) || !(allowed || between);
    if !allowed {
        map.asked = None;
    }
    // Input in a frame is the script's or the player's, never both, so a
    // click the script did not make is the player's.
    if map.asked.is_some()
        && script.as_deref().is_some_and(|script| {
            script.status().phase().active() && !script.points() && !map.started(script)
        })
    {
        map.asked = None;
        chat.refuse("A script is running; stop it before you walk from the map.");
    }
    if let Some(walk) = map.walk.as_mut()
        && (stop || map.asked.is_some())
    {
        // The run lets go of what it holds before another takes its place.
        walk.replaced |= !stop;
        control.request_for(&walk.run, Request::Stop);
        return;
    }
    if script
        .as_deref()
        .is_some_and(|script| !script.status().phase().active())
    {
        // It ended, and leaves by the next frame.
        return;
    }
    let Some(goal) = map.asked.take() else {
        return;
    };
    if !standing_up(online.world()) {
        chat.refuse("You must be standing to walk there.");
        return;
    }
    let world = online.world();
    let (Some(admission), Some((_, body))) = (world.session_id(), player) else {
        return;
    };
    let floors = collision
        .as_deref()
        .and_then(|collision| collision.0.as_ref());
    let trip = matches!(goal, Goal::Zone(_));
    let ways = ways.as_mut().map(DetectChangesMut::bypass_change_detection);
    let client = settings.0.installed_client;
    let to = match destination(goal, world, *body, floors, client, ways) {
        Ok(to) => to,
        Err(reason) => {
            chat.refuse(reason);
            return;
        }
    };
    chat.history.push(system_line(format!(
        "You start walking to {}. Move to stop.",
        to.name
    )));
    if trip {
        // The map shows the way instead.
        open.close(Panel::Travel);
    }
    let started = if let Some(script) = script.as_deref_mut() {
        script.walk_next(to.walk);
        None
    } else {
        Some(Script::walk_from_map(to.walk, &settings.0, online.enabled))
    };
    let Some(run) = started.as_ref().or(script.as_deref()) else {
        return;
    };
    map.walk = Some(Walk {
        run: run.status().run().clone(),
        scripted: started.is_none(),
        within: (Some(admission), world.zone().to_owned()),
        trip,
        name: to.name,
        replaced: false,
    });
    // The walk does the running, and must be able to stand still for a door.
    controls.choices.end_autorun();
    if let Some(script) = started {
        commands.insert_resource(script.status().clone());
        commands.insert_resource(RunControl::default());
        commands.insert_resource(script);
    }
}

/// Follows the walk under way, and says how it ended.
fn watch(
    map: &mut MapWalk,
    online: &OnlineState,
    (script, status): (Option<&Script>, &RunStatus),
    feet: Option<Vec3>,
    chat: &mut ChatState,
) {
    let world = online.world();
    let within = (world.session_id(), world.zone());
    if let Some(walk) = &mut map.walk
        && walk.trip
        && (walk.within.0, walk.within.1.as_str()) != within
    {
        // The way drawn was the zone's before.
        walk.within = (within.0, within.1.to_owned());
        map.draw(Vec::new());
    }
    let Some(walk) = &map.walk else { return };
    let ours = Arc::ptr_eq(&walk.run, status.run());
    let here = walk.trip || (walk.within.0, walk.within.1.as_str()) == within && world.in_world();
    let under_way =
        status.phase().active() && (!walk.scripted || script.is_some_and(Script::walks_from_map));
    if ours && here && under_way {
        if let (Some(script), Some(feet)) = (script, feet) {
            map.follow(feet, script.way_ahead());
        }
        return;
    }
    let walk = map.end().expect("checked above");
    if !ours || walk.replaced {
        return;
    }
    if walk.trip && (world.is_dead() || world.ended()) {
        return;
    }
    if !here {
        // Dying and leaving the world say so themselves.
        if !world.is_dead() && (world.pending_transfer().is_some() || world.zone() != walk.within.1)
        {
            chat.history.push(system_line(format!(
                "You leave the zone, so your walk to {} ends.",
                walk.name
            )));
        }
        return;
    }
    let reason = status
        .events()
        .back()
        .map_or("", |event| event.message.as_str());
    chat.history.push(system_line(match status.phase() {
        // A script goes on once its walk is over.
        phase if phase == Phase::Completed || phase.active() => format!("You reach {}.", walk.name),
        Phase::Failed if reason != map_walk::TAKEN_OVER => {
            let reason = match reason {
                eq_client_movement::drops::TOO_HIGH => "the drop would hurt you",
                other => other,
            };
            format!("You stop walking to {}: {reason}.", walk.name)
        }
        _ => "You stop walking.".into(),
    }));
}

/// The map's own buttons for a walk.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Walks to the character pinned in the inspector.
    Pinned,
    /// Walks to the landmark selected in the list.
    Landmark,
    /// Ends the walk under way.
    Stop,
}

/// A control that is hidden while the option is off.
#[derive(Component)]
pub(crate) struct Optional;

/// A button that starts a walk, hidden while the option is off.
pub(crate) fn button(action: Action, label: &str) -> impl Bundle {
    (
        action,
        Optional,
        Named(ClickTarget::MapWalk(action == Action::Landmark)),
        controls::button(label),
        Tooltip("Walk there by yourself. Any movement key stops you.".into()),
    )
}

pub(crate) fn actions(
    clicks: crate::clicks::Clicks<Action>,
    (online, view, landmarks): (Res<OnlineState>, Res<MapView>, Res<Landmarks>),
    mut map: ResMut<MapWalk>,
) {
    let world = online.world();
    for action in clicks.iter() {
        let goal = match action {
            Action::Stop => {
                map.stop();
                continue;
            }
            Action::Pinned => entities::selected(world, &view)
                .and_then(|pinned| Goal::character(world, pinned.identity().id)),
            Action::Landmark => landmarks
                .selected()
                .map(|(name, at)| Goal::Landmark(name.to_owned(), at)),
        };
        if let Some(goal) = goal {
            map.ask(goal);
        }
    }
}

/// A right press on the map, which picks a place when it is let go there.
pub(crate) struct Press {
    canvas: Entity,
    at: Vec2,
    /// The character whose marker it began on.
    on: Option<u16>,
    /// Which pointer holds it.
    scripted: bool,
}

/// How far the pointer may move in a click, in logical pixels.
const STILL: f32 = 3.0;

/// A right-click walks to the character or the spot under the pointer. The
/// left button keeps every use it has: pinning, panning, picking labels.
pub(crate) fn pick(
    mouse: Res<ButtonInput<MouseButton>>,
    (online, options, view): (Res<OnlineState>, Res<OptionsState>, Res<MapView>),
    canvases: Query<(Entity, &ComputedNode, &UiGlobalTransform), With<MapCanvas>>,
    (surfaces, markers): (navigation::Surfaces, Query<&Marker>),
    (ui, pointer): (PointerUi, Pointer),
    mut press: Local<Option<Press>>,
    mut map: ResMut<MapWalk>,
) {
    let point = pointer.point().zip(canvases.single().ok()).and_then(
        |(Point { at, scripted }, (canvas, node, transform))| {
            Some((
                at,
                scripted,
                canvas,
                navigation::local(at, transform, node)?,
            ))
        },
    );
    let Some((cursor, scripted, canvas, at)) = point else {
        *press = None;
        return;
    };
    if mouse.just_pressed(MouseButton::Right) {
        *press = ui
            .top_at(cursor)
            .filter(|surface| surfaces.contains(*surface))
            .map(|surface| Press {
                canvas,
                at,
                on: markers.get(surface).ok().map(|marker| marker.0),
                scripted,
            });
    }
    if mouse.pressed(MouseButton::Right) {
        return;
    }
    let Some(press) = press.take().filter(|press| {
        press.canvas == canvas
            && press.scripted == scripted
            && press.at.distance(at) <= STILL
            && mouse.just_released(MouseButton::Right)
    }) else {
        return;
    };
    let world = online.world();
    if view.admission != world.session_id() || !allowed(&online, &options) {
        return;
    }
    let goal = press
        .on
        .and_then(|id| Goal::character(world, id))
        .or_else(|| Some(Goal::Spot(view.projection?.point(press.at))));
    if let Some(goal) = goal {
        map.ask(goal);
    }
}

/// Which of the buttons is Stop Walking.
type IsStop = (With<Action>, Without<Optional>);

/// Shows the buttons that start a walk while the option is on, and Stop
/// Walking while one is under way.
pub(crate) fn present(
    mut commands: Commands,
    (online, options): (Res<OnlineState>, Res<OptionsState>),
    (view, map): (Res<MapView>, Res<MapWalk>),
    canvases: Query<Entity, With<MapCanvas>>,
    mut optional: Query<&mut Node, With<Optional>>,
    mut stops: Query<(Entity, &mut Node), IsStop>,
) {
    // Over the pinned details, or over End Find.
    let bottom = px(if view.selected.is_some() { 100 } else { 40 });
    let allowed = allowed(&online, &options);
    for mut node in &mut optional {
        node.show(allowed);
    }
    let mut stop = false;
    for (button, mut node) in &mut stops {
        if map.active() {
            stop = true;
            if node.bottom != bottom {
                node.bottom = bottom;
            }
        } else {
            commands.entity(button).despawn();
        }
    }
    if map.active()
        && !stop
        && let Ok(canvas) = canvases.single()
    {
        commands.entity(canvas).with_children(|canvas| {
            canvas
                .spawn((Action::Stop, controls::button("Stop Walking"), ZIndex(18)))
                .insert(Node {
                    position_type: PositionType::Absolute,
                    right: px(8),
                    bottom,
                    padding: UiRect::axes(px(8), px(4)),
                    ..default()
                });
        });
    }
}

/// What a character's marker on the map is, but for how it looks.
#[cfg(test)]
pub(crate) fn marker_for_test(id: u16) -> impl Bundle {
    (
        crate::controls_base::Button,
        Marker(id),
        entities::Action::Select(id),
    )
}

#[cfg(test)]
mod tests;
