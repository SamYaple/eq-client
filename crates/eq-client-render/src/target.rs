//! Target selection never moves, attacks, casts, or sends chat.
mod aim_points;
mod door_click;
mod help;
mod keyboard;
pub(super) mod marker;
pub(super) mod picking;
pub(crate) mod raid_row;
mod world_drop;
use super::{entities::NearbyEntities, online::OnlineState};
use crate::theme::{self, Size};
use crate::{keys::Act, outbox::Outbox};
use bevy::{prelude::*, window::PrimaryWindow};
use door_click::{Door, DoorClicks};
use eq_client_assets::ui::{ClickMiss, InstalledClient, SpawnPick, TargetByName};
use eq_client_core::targets::TargetCommand;
use eq_client_core::{ClientCommand, SpawnKind, targeting::cycle};
use picking::PosedBox;

#[derive(Component)]
pub(super) struct TargetPanel;
#[derive(Component)]
pub(super) struct TargetName;
#[derive(Component)]
pub(super) struct TargetDetails;
#[derive(Component)]
pub(super) struct TargetHp;

/// Creates an always-visible compact target panel.
pub(super) fn spawn(commands: &mut Commands) {
    let frame = commands
        .spawn((
            super::hud::HudRoot,
            TargetPanel,
            GlobalZIndex(super::windows::Layer::Hud.base()),
            super::windows::placed(
                super::windows::WindowId::Target,
                Node {
                    width: px(280),
                    padding: UiRect::all(px(10)),
                    border: UiRect::all(px(1)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(5),
                    ..default()
                },
            ),
            theme::surface(),
        ))
        .id();
    super::windows::passive(commands, frame);
    super::windows::identify(commands, frame, super::windows::WindowId::Target);
    commands.entity(frame).with_children(|panel| {
        centered_line(
            panel,
            Node::default(),
            (
                TargetName,
                Text::new("No target"),
                theme::bold_font(Size::Heading),
                TextColor(theme::INK_WARM),
            ),
        );
        panel
            .spawn((
                Node {
                    height: px(5),
                    width: percent(100),
                    ..default()
                },
                BackgroundColor(theme::WELL),
            ))
            .with_children(|bar| {
                bar.spawn((
                    TargetHp,
                    Node {
                        height: percent(100),
                        width: percent(0),
                        ..default()
                    },
                    BackgroundColor(theme::HP),
                ));
            });
        centered_line(
            panel,
            Node::default(),
            (
                TargetDetails,
                theme::text("Click or Tab to select", Size::Small, theme::INK),
            ),
        );
    });
}

/// Centers a line in its box. Auto margins absorb spare room and leave an
/// oversized name at the left edge so clipping keeps the start readable.
pub(super) fn centered_line(parent: &mut ChildSpawnerCommands, bounds: Node, text: impl Bundle) {
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..bounds
        })
        .with_child((
            text,
            Node {
                flex_shrink: 0.0,
                margin: UiRect::axes(Val::Auto, px(0)),
                ..default()
            },
            TextLayout::new(Justify::Left, LineBreak::NoWrap),
        ));
}

/// Picks visible model triangles or cycles the stable ID order of nearby rendered entities.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)]
pub(super) fn input(
    scene: Scene,
    mut scripted: ResMut<ScenePointer>,
    (mut attempted, mut native_keys): (Local<bool>, Local<keyboard::TargetKeys>),
    mut door_clicks: Local<DoorClicks>,
    mut world_drop: Local<world_drop::WorldDrop>,
    keys: super::keys::Keys,
    mouse: Res<ButtonInput<MouseButton>>,
    (native, mut native_order): (
        Option<Res<Messages<bevy::input::mouse::MouseButtonInput>>>,
        Local<bevy::ecs::message::MessageCursor<bevy::input::mouse::MouseButtonInput>>,
    ),
    windows: Query<&Window, With<PrimaryWindow>>,
    mut online: ResMut<OnlineState>,
    mut chat: ResMut<super::chat::ChatState>,
    outbox: ResMut<Outbox>,
    (ui, escape, target_clear, presses, mut trade, messages, options): (
        super::windows::pointer::PointerUi,
        Res<super::escape::Escape>,
        Option<Res<super::escape::TargetClear>>,
        Res<super::hud::hotbar::carry::Presses>,
        ResMut<super::trade::TradeState>,
        Option<Res<super::hud::messages::Messages>>,
        Option<Res<crate::options::OptionsState>>,
    ),
    (mut inventory, asked, look, mut raid_target): (
        ResMut<crate::inventory::InventoryState>,
        Res<crate::confirm::Asked>,
        Option<Res<crate::camera::MouseLook>>,
        Option<ResMut<raid_row::Pending>>,
    ),
    real: crate::real_clock::RealClock,
) {
    // Drain even while a question/UI owns input, so old native edges cannot
    // return after ownership changes. Unlike ButtonInput, messages retain
    // down/up and up/down order within one rendered frame.
    let native_edges: Vec<_> = native.as_ref().map_or_else(Vec::new, |native| {
        native_order
            .read(native)
            .filter(|event| windows.get(event.window).is_ok() && event.button == MouseButton::Left)
            .map(|event| event.state.is_pressed())
            .collect()
    });
    native_keys.observe(online.world());
    // Drain each deliberate row request once, even while another request or
    // a question owns the frame. Never replay it after ownership changes.
    let settings = scene.settings.as_ref();
    let rule = settings.map_or(TargetByName::Nearest, |settings| {
        settings.0.installed_client.target_by_name()
    });
    let row_requested = raid_target
        .as_deref_mut()
        .and_then(|pending| pending.take(&online, keys.safe_locked(), rule));
    let requested = chat.requested_target.take().or(row_requested);
    // The server's answer to an assist names a spawn it knows near the one
    // assisted, which may lie past the drawn ones.
    let assisted = online
        .take_assisted()
        .filter(|id| online.world().spawn(*id).is_some() || online.world().is_player(*id));
    // The world forgets the target when the connection drops or the player dies.
    if !online.world().connected() || online.world().is_dead() {
        door_clicks.cancel();
        world_drop.cancel();
        return;
    }
    if asked.question().is_some() || asked.has_pending_answer() {
        door_clicks.cancel();
        world_drop.cancel();
        return;
    }
    let ids = targetable(scene.nearby.rendered.keys().copied(), &online);
    let own_id = online.world().player().map(|player| player.spawn_id);
    // A target lasts until its spawn despawns, is replaced or turns invisible, however
    // far away it goes; drawing range only limits what can be clicked or cycled.
    let invalid = online.world().target_stale() && !online.world().target().server_selected;
    let current = online.world().target().selected;
    let mut proposal = invalid.then_some(None);
    if !*attempted
        && settings
            .is_some_and(|s| s.0.validation == Some(super::ValidationAction::TargetNearestPlayer))
        && let Some(player) = online.world().player()
    {
        let origin = Vec3::from_array(eq_client_core::render_position(player.position));
        let nearest = ids
            .iter()
            .filter_map(|id| {
                let spawn = &online.world().spawns()[id].state;
                if spawn.kind != SpawnKind::Player || *id == player.spawn_id {
                    return None;
                }
                let position = Vec3::from_array(eq_client_core::render_position(spawn.position));
                Some((*id, position.distance_squared(origin)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id);
        if let Some(id) = nearest {
            *attempted = true;
            proposal = Some(Some(id));
            info!("One-shot target: selecting nearby player spawn {id}");
        }
    }
    // A script's scene click points with the script's pointer, never the
    // real one; the gates are the same (checklist 6.587).
    let request = scripted.request;
    let cursor = windows.single().ok().and_then(|window| {
        let at = match &request {
            Some(request) => Some(request.at?),
            None => window.cursor_position(),
        }?;
        let physical = at * window.scale_factor();
        // The script's pointer is its own input, so only a window over
        // it blocks it, never the script's ownership of the input.
        let covered = if request.is_some() {
            ui.covers(physical)
        } else {
            ui.contains(physical)
        };
        (keys.escape_free() && !presses.taken() && !chat.hovered && !covered).then_some(at)
    });
    let door_cursor = cursor.filter(|_| {
        !mouse.pressed(MouseButton::Right)
            && !mouse.just_pressed(MouseButton::Right)
            && !keys.pressed(Act::Use)
    });
    let now = real.now();
    let local_drop = crate::generations::installed(scene.client()).local_ground_drop
        && (online
            .world()
            .can(eq_client_core::Capability::GroundDropping));
    let cursor_gesture = local_drop
        && online
            .world()
            .inventory()
            .items()
            .contains_key(&eq_client_core::inventory::InventorySlot::CURSOR);
    let world_cursor = cursor.filter(|cursor| {
        local_drop
            && scene.in_view(*cursor)
            && online.enabled
            && online.in_world()
            && keys.window_focused()
            && !keys.input.just_pressed(KeyCode::Escape)
            && !mouse.pressed(MouseButton::Right)
            && !mouse.just_released(MouseButton::Right)
            && !keys.pressed(Act::Use)
            && look.as_ref().is_none_or(|look| !look.held && !look.left)
            && asked.question().is_none()
            && !asked.has_pending_answer()
    });
    let native_spawn = world_cursor
        .and_then(|cursor| scene.pick(&online, cursor, false))
        .map(|picked| choose(scene.client().spawn_pick(), &picked.spawns, None, None));
    let identity = local_drop
        .then(|| world_drop::Cursor::current(online.world()))
        .flatten();
    // The native type fallthrough follows the droppability test. Keep the
    // ordinary door press alive until release chooses a spawn or the world.
    // The submission-only historical cursor basis cannot consume an otherwise
    // positively checked excluded-item door gesture.
    let plain_world = world_cursor.is_some()
        && online
            .world()
            .prepare_cursor_drop_input()
            .is_ok_and(|drop| world_drop::plain_world(&drop.command.item));
    let mut edges = native_edges;
    if request.is_some() || edges.is_empty() {
        edges.clear();
        if mouse.just_pressed(MouseButton::Left) {
            edges.push(true);
        }
        if mouse.just_released(MouseButton::Left) {
            edges.push(false);
        }
    }
    let (owned, release) = world_drop.track(
        world_cursor.is_some(),
        request.is_some(),
        identity.as_ref(),
        &edges,
        now,
    );
    if owned {
        if !plain_world {
            door_clicks.cancel();
        }
        if scripted.request.is_some() {
            // Ownership lets the ordinary script release; this is not a
            // submission or server-outcome receipt.
            scripted.acted = true;
        }
        if !release && (!plain_world || edges.contains(&false)) {
            door_clicks.cancel();
            return;
        }
        // Spawn priority is evaluated only after validating the captured
        // cursor identity, and before its ground-drop eligibility.
        if release && !plain_world && !matches!(native_spawn, Some(Choice::Spawn(..))) {
            if let Ok(drop) = online.world().prepare_cursor_drop() {
                if !world_drop::plain_world(&drop.command.item) {
                    // A named script scene target must not authorize a
                    // different destructive action at the same point.
                    if let Some(wanted) = request.as_ref().map(|request| request.thing)
                        && !matches!(wanted, Thing::World(..))
                    {
                        scripted.refused = Some(wanted.covered().to_owned());
                        return;
                    }
                    inventory.request_world_drop(drop);
                    if scripted.request.is_some() {
                        scripted.acted = true;
                    }
                    return;
                }
            } else {
                if scripted.request.is_some() {
                    scripted.acted = true;
                }
                return;
            }
        } else if release && matches!(native_spawn, Some(Choice::Spawn(..))) {
            door_clicks.cancel();
        }
    }
    if cursor_gesture && !plain_world {
        door_clicks.cancel();
    }
    let left_click = if owned || cursor_gesture {
        release
    } else {
        mouse.just_pressed(MouseButton::Left)
    };
    let door_release = door_clicks.track(online.world().session_id(), door_cursor, &mouse, now);
    if let Some(name) = requested {
        let rule = settings.as_ref().map_or(TargetByName::Nearest, |s| {
            s.0.installed_client.target_by_name()
        });
        match rule {
            // Titanium (read R49-33 b): an empty name says 0x33d3; any other
            // looks over every known spawn, drawn or not, and a name that
            // matches none sends the target naming no one, with no line.
            // Spawns this client can't target are skipped, Adam's call, a
            // labelled departure from the program's look over all of them.
            TargetByName::Nearest if name.is_empty() => {
                let said = messages.as_ref().map_or_else(
                    || super::chat::Said::own(EMPTY_TARGET_NAME),
                    |messages| messages.said_text(EMPTY_TARGET_LINE, EMPTY_TARGET_NAME),
                );
                chat.refuse(said.typed(EMPTY_TARGET_COLOUR));
            }
            TargetByName::Nearest => {
                let known = targetable(
                    online
                        .world()
                        .spawns()
                        .keys()
                        .copied()
                        .collect::<Vec<_>>()
                        .into_iter(),
                    &online,
                );
                proposal = Some(named(rule, &known, &online, &name));
            }
            TargetByName::Shortest if name.is_empty() => chat.refuse(EMPTY_TARGET_NAME.to_owned()),
            TargetByName::Shortest => match named(rule, &ids, &online, &name) {
                Some(id) => proposal = Some(Some(id)),
                None => chat.refuse(format!("No nearby target named {name}")),
            },
        }
    } else if let Some(id) = assisted {
        proposal = Some(Some(id));
    } else if ((*escape == super::escape::Escape::Target
        || target_clear.as_ref().is_some_and(|clear| clear.0))
        && !keys.safe_locked())
        || keys.pressed(Act::ClearTarget)
    {
        // Titanium's key 200 says its line only when it drops a target
        // (0x4619cd); the other generations' are unread.
        let says_cleared = crate::generations::installed(scene.client()).says_target_cleared;
        if current.is_some() && says_cleared {
            let said = messages.as_ref().map_or_else(
                || super::chat::Said::own(TARGET_CLEARED_WORDS),
                |messages| messages.said_text(TARGET_CLEARED_LINE, TARGET_CLEARED_WORDS),
            );
            chat.history
                .push(super::chat::system_line(said.typed(TARGET_CLEARED_COLOUR)));
        }
        proposal = Some(None);
    } else if keys.pressed(Act::TargetSelf) {
        proposal = own_id.map(|own| {
            Some(
                if crate::generations::installed(scene.client()).self_key_cycles_pet
                    && current == own_id
                {
                    keyboard::owned_pet(&online, own).unwrap_or(own)
                } else {
                    own
                },
            )
        });
    } else if let Some(action) = keyboard::TargetKeys::pressed(&keys) {
        native_keys.apply(action, &mut online, &outbox);
        return;
    } else if let Some(act) = keys.first([Act::TargetNext, Act::TargetPrevious]) {
        proposal = Some(cycle(&ids, current, act == Act::TargetPrevious));
    } else if keys.pressed(Act::Use)
        && super::interact::by_ray(&online, &super::interact::qol(options.as_deref()))
    {
        if let Some(chosen) = use_key(&scene, &mut online, &outbox, &mut trade, now) {
            proposal = Some(Some(chosen));
        }
    } else if let Some(cursor) = cursor
        && (door_release
            || left_click
            || plain_world && mouse.just_pressed(MouseButton::Left)
            || mouse.just_pressed(MouseButton::Right))
        && let Some(Picked {
            choice,
            spawns,
            door_point,
        }) = scene.pick(&online, cursor, door_cursor.is_some())
    {
        let client = scene.client();
        let choice = if local_drop && release {
            match choose(client.spawn_pick(), &spawns, None, None) {
                spawn @ Choice::Spawn(..) => spawn,
                _ => choice,
            }
        } else {
            choice
        };
        // A script's click acts only on what it named: anything else the
        // pick finds there now refuses it, and nothing is done.
        if let Some(wanted) = request.as_ref().map(|request| request.thing) {
            if !wanted.is(choice) {
                scripted.refused = Some(wanted.covered().to_owned());
                door_clicks.cancel();
                return;
            }
            scripted.acted = true;
        }
        let picked_door = match choice {
            Choice::Door(door) => Some(door),
            _ => None,
        };
        if door_release
            && let Some(id) = door_clicks.release(picked_door, cursor, now)
            && let Some((_, point)) = door_point.filter(|(picked, _)| *picked == id)
        {
            super::doors::click(id, point, &online, &outbox, now);
        }
        if mouse.just_pressed(MouseButton::Left) {
            door_clicks.press(picked_door, cursor, now);
        }
        if left_click || mouse.just_pressed(MouseButton::Right) {
            report_click(cursor, &spawns, choice);
            match choice {
                // Clicking an item on the ground picks it up and keeps the target.
                Choice::Item(drop_id) if left_click => {
                    if let Some(line) = super::ground::use_object(drop_id, &mut online, &outbox) {
                        chat.history.push(super::chat::system_line(line));
                    }
                }
                // A spawn the program will not interact with by its body
                // type: nothing at all (R44, 0x4a7356).
                Choice::Spawn(id, _) if !interacts(&online, id) => {}
                Choice::Spawn(id, _) if mouse.just_pressed(MouseButton::Right) => {
                    // Use the clicked entity without changing the current
                    // target. The trade path falls back to consideration.
                    trade.right_click(online.world(), id);
                }
                // One the target setter refuses by body type keeps the
                // current target, with no line and nothing sent (R44).
                Choice::Spawn(id, _) if refused_by_body(&online, id) => {}
                Choice::Spawn(id, _) => {
                    if left_click
                        && options
                            .as_ref()
                            .is_some_and(|state| state.options.target_click_help)
                        && let Some(messages) = messages.as_deref()
                    {
                        help::describe(online.world(), id, messages, &mut chat);
                    }
                    // An NPC clicked with an item on the cursor is asked to
                    // take it, as well as targeted.
                    if let Err(super::give::OfferFailure::Refused(refusal)) =
                        super::give::offer(id, &mut online, &outbox)
                    {
                        outbox.refused(refusal);
                    }
                    proposal = Some(Some(id));
                }
                Choice::Nothing if left_click => {
                    match client.click_miss() {
                        // Nothing is sent; a stale target is still dropped.
                        ClickMiss::KeepTarget => {}
                        ClickMiss::ClearTarget => proposal = Some(None),
                    }
                }
                Choice::Door(_) | Choice::Item(_) | Choice::Nothing => (),
            }
        }
    } else if door_release || mouse.just_pressed(MouseButton::Left) {
        door_clicks.cancel();
    }
    let Some(selected) = proposal else {
        return;
    };
    select(&mut online, &outbox, selected);
}

/// The Use key, as key command 0x10 casts it (read R49-19, checklist
/// 6.609, and its follow-ups): the scene's own click pick through the
/// centre of the 3D view (0x494ac5).
/// - **A spawn** is targeted (0x4a6f0e). Then, if it is an NPC, or no
///   target stands afterwards, it gets what a right click does (0x4a7356).
///   A player or corpse that became the target is only targeted.
/// - **No spawn:** a door on the same ray gets a click at the hit point,
///   whose reach the session judges (0x49812e). Nothing else is reached:
///   not an item on the ground nor a world container, which open by their
///   own clicks.
/// - **Neither:** nothing happens and nothing is said.
///
/// Gives the spawn to target, if any. The program's pick skips its own
/// actor, its mount and "not pickable" actors ([I] the last two); this
/// skips what a mouse click skips.
fn use_key(
    scene: &Scene,
    online: &mut OnlineState,
    outbox: &Outbox,
    trade: &mut super::trade::TradeState,
    now: std::time::Instant,
) -> Option<u16> {
    let centre = scene.centre()?;
    // 0x494ac5: the first actor on the ray, doors aside.
    match scene.pick(online, centre, false)?.choice {
        // A spawn the program will not interact with by its body type:
        // nothing at all, as for a click (R44).
        Choice::Spawn(id, _) if !interacts(online, id) => None,
        Choice::Spawn(id, _) => {
            // One the target setter refuses by body type keeps the current
            // target (R44).
            let refused = refused_by_body(online, id);
            let npc = online
                .world()
                .spawn(id)
                .is_some_and(|spawn| spawn.state.kind == SpawnKind::Npc);
            // 0x4a7356 runs for an NPC, or where no target stands after
            // the targeting.
            if npc || (refused && online.world().target().selected.is_none()) {
                trade.right_click(online.world(), id);
            }
            (!refused).then_some(id)
        }
        // 0x49812e: the same ray, mapped to a door only, with its hit
        // point. An item on the ground is never reached by this key.
        Choice::Door(_) | Choice::Item(_) | Choice::Nothing => {
            let picked = scene.pick(online, centre, true)?;
            if let (Choice::Door(door), Some((id, point))) = (picked.choice, picked.door_point)
                && door.id == id
            {
                super::doors::click(id, point, online, outbox, now);
            }
            None
        }
    }
}

/// Shared submission for scene, keyboard and map choices. A failed send never
/// changes the local target; choosing the current target sends nothing again.
pub(crate) fn select(online: &mut OnlineState, outbox: &Outbox, selected: Option<u16>) {
    if let Err(refusal) = try_select(online, outbox, selected, None) {
        outbox.refused(refusal);
    }
}

/// Selects a spawn and reports queue refusal to callers with their own status.
pub(super) fn try_select(
    online: &mut OnlineState,
    outbox: &Outbox,
    selected: Option<u16>,
    expected_pet: Option<eq_client_core::pets::PetIdentity>,
) -> Result<(), crate::outbox::Refusal> {
    if selected == online.world().target().selected && !online.world().target_stale() {
        return Ok(());
    }
    let request_id = online.world().next_target_request();
    // Offline, the choice is the viewer's alone; online, the outbox says
    // why a choice did not leave.
    if online.enabled {
        outbox.try_post(online.world(), |stamp| {
            ClientCommand::Target(stamp.on(TargetCommand::Select {
                request_id,
                spawn_id: selected,
                expected_pet,
            }))
        })?;
    }
    // A choice sent says nothing, as in the official client.
    online.select_target(selected);
    Ok(())
}

/// What the scene's click pick reads besides the cursor: the camera, what
/// is drawn, and what stands in the way.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Scene<'w, 's> {
    settings: Option<Res<'w, super::ViewerSettings>>,
    // The world camera; the paperdoll's camera films the inventory figure.
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<super::OrbitCamera>>,
    picker: picking::Picker<'w, 's>,
    doors: Query<
        'w,
        's,
        (
            Entity,
            &'static super::doors::DoorEntity,
            &'static Transform,
            &'static Visibility,
        ),
    >,
    door_models: Option<Res<'w, super::doors::Models>>,
    ground: Query<'w, 's, (&'static super::ground::GroundEntity, &'static Transform)>,
    collision: Option<Res<'w, super::Collision>>,
    nearby: Res<'w, NearbyEntities>,
}

/// What a click at one point of the view picks, and the spawns it weighed.
struct Picked {
    choice: Choice,
    spawns: Vec<Candidate>,
    /// Where the pointer's ray hit the picked door as drawn: the program
    /// measures a click's reach from there (read R16b, R16e; 6.530).
    door_point: Option<(u8, Vec3)>,
}

impl Scene<'_, '_> {
    fn in_view(&self, point: Vec2) -> bool {
        self.cameras
            .single()
            .ok()
            .filter(|(camera, _)| camera.is_active)
            .and_then(|(camera, _)| camera.logical_viewport_rect())
            .is_some_and(|viewport| viewport.contains(point))
    }

    fn client(&self) -> InstalledClient {
        self.settings
            .as_ref()
            .map_or_else(InstalledClient::default, |s| s.0.installed_client)
    }

    /// The pick a click at this point of the view makes, the player's or a
    /// script's alike: the nearest drawn thing the ray reaches with nothing
    /// solid in front, by the installed generation's rule. None without a
    /// world camera or a ray through the point.
    fn pick(&self, online: &OnlineState, cursor: Vec2, with_doors: bool) -> Option<Picked> {
        let (camera, camera_transform) = self.cameras.single().ok()?;
        if !camera.is_active {
            return None;
        }
        let ray = camera.viewport_to_world(camera_transform, cursor).ok()?;
        // A click meets every drawn spawn it could target, and also the ones
        // the program's target setter refuses by body type, which then keep
        // the current target (program read R44: the pick 0x494ac5 takes
        // them, and 0x4a6f0e puts the previous target back).
        let clickable = clickable(self.nearby.rendered.keys().copied(), online);
        let blocked = |distance: f32, ignore_door: Option<u8>| {
            self.collision
                .as_ref()
                .and_then(|collision| collision.0.as_ref())
                .and_then(|world| match ignore_door {
                    Some(door) => world.without_doors(&[door]).ray_distance(
                        ray.origin,
                        *ray.direction,
                        distance,
                    ),
                    None => world.ray_distance(ray.origin, *ray.direction, distance),
                })
                .is_some_and(|obstruction| obstruction + 0.01 < distance)
        };
        let rule = self.client().spawn_pick();
        let shown = |point: Vec3| camera.world_to_viewport(camera_transform, point).ok();
        let spawns: Vec<Candidate> = clickable
            .iter()
            .map(|id| {
                let pick = self.picker.pick(self.nearby.rendered[id], ray);
                Candidate {
                    id: *id,
                    hit: pick.hit.filter(|distance| !blocked(*distance, None)),
                    posed: pick.posed.and_then(|posed| {
                        let distance = posed.entry(ray).filter(|d| !blocked(*d, None))?;
                        let offset = shown(posed.middle())?.distance(cursor);
                        Some(PosedHit { distance, offset })
                    }),
                    shown: pick.posed.and_then(|posed| shown_rect(&posed, shown)),
                }
            })
            .collect();
        let item = super::ground::hit(
            ray,
            self.ground.iter(),
            crate::outbox::offered(online.world(), eq_client_core::Capability::WorldContainers),
        )
        .filter(|hit| !blocked(hit.1, None));
        let door = if let Some(models) = self.door_models.as_ref().filter(|_| with_doors) {
            self.doors
                .iter()
                .filter_map(|(entity, door, transform, visibility)| {
                    let (distance, point) =
                        super::doors::hit_point(ray, door, transform, *visibility, models)
                            .filter(|(d, _)| !blocked(*d, Some(door.id)))?;
                    Some((
                        Door {
                            entity,
                            id: door.id,
                        },
                        distance,
                        point,
                    ))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)))
        } else {
            None
        };
        Some(Picked {
            choice: choose(
                rule,
                &spawns,
                item,
                door.map(|(door, distance, _)| (door, distance)),
            ),
            spawns,
            door_point: door.map(|(door, _, point)| (door.id, point)),
        })
    }

    /// Reuse the midpoint's posed geometry to fit script samples to the
    /// projected target. The corners supply only a sampling domain, never a
    /// clickable proxy; an unreliable projection leaves the viewport fallback.
    fn spawn_aim(&self, id: u16) -> (Vec<Vec2>, Option<Rect>) {
        let Some(root) = self.nearby.rendered.get(&id) else {
            return (Vec::new(), None);
        };
        let Ok((camera, transform)) = self.cameras.single() else {
            return (Vec::new(), None);
        };
        let ray = Ray3d::new(Vec3::ZERO, Dir3::Y);
        let Some(posed) = self.picker.pick(*root, ray).posed else {
            return (Vec::new(), None);
        };
        let shown = |point| {
            camera
                .world_to_viewport(transform, point)
                .ok()
                .filter(|at| at.is_finite())
        };
        let middle = shown(posed.middle()).into_iter().collect();
        (middle, shown_rect(&posed, shown))
    }

    /// Bounded samples of this spawn's drawn faces, clipped to the active
    /// viewport and spatially distributed before any additional scene rays.
    /// A triangle crossing the camera plane is conservatively skipped; the
    /// normal pick must still confirm a triangle hit at every accepted point.
    fn spawn_faces(&self, id: u16, extent: Option<Rect>) -> Vec<Vec2> {
        let Some(root) = self.nearby.rendered.get(&id) else {
            return Vec::new();
        };
        let Ok((camera, transform)) = self.cameras.single() else {
            return Vec::new();
        };
        if !camera.is_active {
            return Vec::new();
        }
        let Some(viewport) = camera.logical_viewport_rect() else {
            return Vec::new();
        };
        let Some(mut points) = aim_points::Faces::fitted(viewport, extent) else {
            return Vec::new();
        };
        self.picker.drawn_faces(*root, |triangle| {
            if triangle.iter().any(|at| !at.is_finite()) {
                return;
            }
            let [Ok(a), Ok(b), Ok(c)] = triangle.map(|at| camera.world_to_viewport(transform, at))
            else {
                return;
            };
            points.visit([a, b, c]);
        });
        points.finish()
    }

    /// The centre of the world camera's 3D view rectangle, in the window's
    /// logical pixels, where the Use key casts its ray (read R49-19: the
    /// middle of the view's left, right, top and bottom).
    fn centre(&self) -> Option<Vec2> {
        let (camera, _) = self.cameras.single().ok()?;
        Some(camera.logical_viewport_rect()?.center())
    }

    /// Where on the view a click may name this thing, best first: the
    /// middle of what the pick tests of it (a spawn's posed box, an
    /// object's pick box, a door's pick mesh), and for a door then points
    /// on its drawn faces ([`super::doors::aim_points`]), projected. Empty
    /// when it isn't drawn; a point behind the camera is left out.
    fn aim(&self, thing: Thing) -> Vec<Vec2> {
        match thing {
            Thing::World(x, y) => return vec![Vec2::new(f32::from(x), f32::from(y))],
            Thing::Spawn(id) => return self.spawn_aim(id).0,
            Thing::Object(_) | Thing::Door(_) => {}
        }
        let Ok((camera, camera_transform)) = self.cameras.single() else {
            return Vec::new();
        };
        let points = match thing {
            Thing::World(..) | Thing::Spawn(_) => unreachable!("coordinates handled above"),
            Thing::Object(drop_id) => self
                .ground
                .iter()
                .find_map(|(entity, transform)| super::ground::middle(entity, transform, drop_id))
                .into_iter()
                .collect(),
            Thing::Door(id) => self
                .door_models
                .as_ref()
                .and_then(|models| {
                    self.doors
                        .iter()
                        .find_map(|(_, door, transform, visibility)| {
                            (door.id == id).then(|| {
                                super::doors::aim_points(door, transform, *visibility, models)
                            })
                        })
                })
                .unwrap_or_default(),
        };
        points
            .into_iter()
            .filter_map(|point| camera.world_to_viewport(camera_transform, point).ok())
            .collect()
    }
}

impl Scene<'_, '_> {
    /// Why a click at `at`, a thing's middle on the view, picks something
    /// else: what it picks, and for a door what its ray met of the door and
    /// what solid stands nearer. For a script's report only.
    fn missed(&self, thing: Thing, at: Vec2, choice: Choice) -> String {
        let picks = match choice {
            Choice::Spawn(id, _) => format!("spawn {id}"),
            Choice::Item(id) => format!("object {id}"),
            Choice::Door(door) => format!("door {}", door.id),
            Choice::Nothing => "nothing".to_owned(),
        };
        let Thing::Door(id) = thing else {
            return format!("a click at its middle picks {picks}");
        };
        let ray = self
            .cameras
            .single()
            .ok()
            .and_then(|(camera, transform)| camera.viewport_to_world(transform, at).ok());
        let models = self.door_models.as_ref();
        let met = ray.zip(models).and_then(|(ray, models)| {
            self.doors
                .iter()
                .find_map(|(_, door, transform, visibility)| {
                    (door.id == id)
                        .then(|| super::doors::hit_point(ray, door, transform, *visibility, models))
                        .flatten()
                })
        });
        let Some((distance, _)) = met else {
            return format!(
                "a click at its middle picks {picks}; the ray there misses the door's drawn faces"
            );
        };
        let solid = ray.and_then(|ray| {
            self.collision
                .as_ref()
                .and_then(|collision| collision.0.as_ref())
                .and_then(|world| {
                    world
                        .without_doors(&[id])
                        .ray_distance(ray.origin, *ray.direction, distance)
                })
        });
        match solid {
            Some(nearer) if nearer + 0.01 < distance => format!(
                "a click at its middle picks {picks}; the ray meets the door at {distance:.1} \
                 but something solid at {nearer:.1}"
            ),
            _ => format!(
                "a click at its middle picks {picks}; the ray meets the door at {distance:.1}"
            ),
        }
    }
}

/// A thing in the scene a script names for a click (checklist 6.587).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Thing {
    /// A logical window point, still subject to viewport, UI and scene input.
    World(u16, u16),
    Spawn(u16),
    /// An object on the ground, by its drop id.
    Object(u32),
    Door(u8),
}

impl Thing {
    /// Whether a click's pick names this thing.
    const fn is(self, choice: Choice) -> bool {
        match (self, choice) {
            (Self::World(..), _) => true,
            (Self::Spawn(wanted), Choice::Spawn(id, _)) => wanted == id,
            (Self::Object(wanted), Choice::Item(id)) => wanted == id,
            (Self::Door(wanted), Choice::Door(door)) => wanted == door.id,
            _ => false,
        }
    }

    /// Why a click can't name it from here.
    pub(crate) const fn covered(self) -> &'static str {
        match self {
            Self::World(..) => "that world point is covered or off the view",
            Self::Spawn(_) => "that spawn is covered or off screen from here",
            Self::Object(_) => "that object is covered or off screen from here",
            Self::Door(_) => "that door is covered or off screen from here",
        }
    }
}

/// A script's scene click this frame: what it names and where its pointer
/// is. The script sets it every frame of the click and the scene takes it,
/// so a run that stops leaves the scene its real pointer at once.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SceneRequest {
    pub(crate) thing: Thing,
    /// The script pointer, once it is on its way; None while aiming.
    pub(crate) at: Option<Vec2>,
}

/// The scene's side of a script's scene click (checklist 6.587).
#[derive(Resource, Default, Debug)]
pub(crate) struct ScenePointer {
    /// This frame's request, which the scene takes.
    pub(crate) request: Option<SceneRequest>,
    /// Where the click would land, checked with the scene's own pick, or
    /// why it can't: written each frame a request names a thing.
    pub(crate) aim: Option<Result<Vec2, String>>,
    /// A press whose pick named something else: nothing was done.
    pub(crate) refused: Option<String>,
    /// A press whose pick named the thing and acted.
    pub(crate) acted: bool,
}

/// Checks where a script's scene click would land, under no window and
/// with the ordinary pick naming it. Tries the midpoint first, then bounded
/// drawn-face samples for spawns whose midpoint fails. Runs after the
/// scene's input, which read the pointer, and takes the request.
pub(super) fn aim(
    scene: Scene,
    online: Res<OnlineState>,
    mut scripted: ResMut<ScenePointer>,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui: super::windows::pointer::PointerUi,
) {
    let Some(thing) = scripted.request.take().map(|request| request.thing) else {
        return;
    };
    let refuse = |why: String| format!("{}: {why}", thing.covered());
    let (points, extent) = match thing {
        Thing::Spawn(id) => scene.spawn_aim(id),
        _ => (scene.aim(thing), None),
    };
    let doors = matches!(thing, Thing::Door(_));
    // Why a click at one point can't name it, or None where it can.
    let check = |at: Vec2, face: bool| -> Option<String> {
        let Ok(window) = windows.single() else {
            return Some("there is no window".to_owned());
        };
        let point = if face { "a face sample" } else { "its middle" };
        let size = window.size();
        if at.x < 0.0 || at.y < 0.0 || at.x >= size.x || at.y >= size.y {
            return Some(format!(
                "{point} shows at ({:.0}, {:.0}), off the window",
                at.x, at.y
            ));
        }
        if ui.covers(at * window.scale_factor()) {
            return Some(format!(
                "a window covers {point} at ({:.0}, {:.0})",
                at.x, at.y
            ));
        }
        if !scene.in_view(at) {
            return Some("the point is outside the 3D view".to_owned());
        }
        match scene.pick(&online, at, doors) {
            None => Some("the view casts no ray there".to_owned()),
            Some(picked) if thing.is(picked.choice) => {
                if face && !matches!(picked.choice, Choice::Spawn(_, Found::Triangles)) {
                    Some("the point does not hit that spawn's drawn triangles".to_owned())
                } else {
                    None
                }
            }
            Some(picked) => Some(scene.missed(thing, at, picked.choice)),
        }
    };
    let mut first = None;
    let mut verdict = None;
    for at in &points {
        match check(*at, false) {
            None => {
                verdict = Some(Ok(*at));
                break;
            }
            Some(why) => {
                first.get_or_insert(why);
            }
        }
    }
    // Only a failed spawn midpoint does the extra mesh work. Cheap point
    // deduplication and all window/UI gates precede each normal scene ray.
    let mut faces = 0;
    if verdict.is_none()
        && let Thing::Spawn(id) = thing
    {
        let mut tried = points.clone();
        for at in scene.spawn_faces(id, extent) {
            if tried.iter().any(|prior| prior.distance_squared(at) <= 0.25) {
                continue;
            }
            tried.push(at);
            faces += 1;
            if check(at, true).is_none() {
                verdict = Some(Ok(at));
                break;
            }
        }
    }
    let verdict = verdict.unwrap_or_else(|| {
        let why = match first {
            None => "it isn't drawn, or is behind the camera".to_owned(),
            Some(why) if points.len() > 1 => format!(
                "{why}; nor does a click at any of {} points on its drawn faces",
                points.len() - 1
            ),
            Some(why) => why,
        };
        Err(refuse(if faces > 0 {
            format!("{why}; no usable drawn-triangle point among {faces} additional face samples")
        } else {
            why
        }))
    });
    scripted.aim = Some(verdict);
}

/// What a click's ray meets of one targetable spawn, line of sight
/// already checked.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Candidate {
    id: u16,
    /// World distance to its nearest drawn triangle hit, if seen.
    hit: Option<f32>,
    /// Its posed box, if the ray enters it where it is seen.
    posed: Option<PosedHit>,
    /// The screen rectangle its posed box covers, for the debug line only.
    shown: Option<Rect>,
}

/// A ray entering a spawn's posed box.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PosedHit {
    /// World distance to where the ray enters the box.
    distance: f32,
    /// Screen distance from the cursor to the box's middle, in logical pixels.
    offset: f32,
}

/// How a spawn was found by a click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Triangles,
    PosedBox,
}

/// What a click in the 3D view picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Spawn(u16, Found),
    /// An object on the ground, by its drop id.
    Item(u32),
    Door(Door),
    Nothing,
}

/// The click's pick by the installed generation's rule: the nearest drawn
/// triangle, a ground item or door nearer than it; then, by
/// [`SpawnPick::TrianglesThenPosedBox`], the posed box whose middle shows
/// nearest the cursor, a tie going to the nearer. A ground item the ray
/// hits beats a spawn found only by its box.
fn choose(
    rule: SpawnPick,
    spawns: &[Candidate],
    item: Option<(u32, f32)>,
    door: Option<(Door, f32)>,
) -> Choice {
    let exact = spawns
        .iter()
        .filter_map(|spawn| Some((spawn.id, spawn.hit?)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((door, distance)) = door
        && exact.is_none_or(|(_, spawn)| distance < spawn)
        && item.is_none_or(|(_, item)| distance < item)
    {
        return Choice::Door(door);
    }
    match (exact, item) {
        (exact, Some((drop_id, distance))) if exact.is_none_or(|(_, nearer)| distance < nearer) => {
            return Choice::Item(drop_id);
        }
        (Some((id, _)), _) => return Choice::Spawn(id, Found::Triangles),
        (None, _) => {}
    }
    if rule != SpawnPick::TrianglesThenPosedBox {
        return Choice::Nothing;
    }
    spawns
        .iter()
        .filter_map(|spawn| Some((spawn.id, spawn.posed?)))
        .min_by(|(_, a), (_, b)| {
            a.offset
                .total_cmp(&b.offset)
                .then(a.distance.total_cmp(&b.distance))
        })
        .map_or(Choice::Nothing, |(id, _)| {
            Choice::Spawn(id, Found::PosedBox)
        })
}

/// The screen rectangle a posed box covers; None when a corner lies off the
/// view's front.
fn shown_rect(posed: &PosedBox, shown: impl Fn(Vec3) -> Option<Vec2>) -> Option<Rect> {
    posed
        .corners()
        .into_iter()
        .map(shown)
        .try_fold(None::<Rect>, |rect, point| {
            let point = point?;
            Some(Some(
                rect.map_or(Rect::from_corners(point, point), |rect| {
                    rect.union_point(point)
                }),
            ))
        })
        .flatten()
}

/// Logical pixels from a point to a screen rectangle, 0 inside it.
fn outside(rect: Rect, point: Vec2) -> f32 {
    (point.clamp(rect.min, rect.max) - point).length()
}

/// A debug line for each click in the 3D view, to measure misses: what it
/// picked and how, and, for the spawn whose shown box lies nearest the
/// cursor, how far outside that box the click landed and the box's size on
/// screen. Spawn ids and screen pixels only. Off unless the log filter asks
/// for the entities module at debug level.
fn report_click(cursor: Vec2, spawns: &[Candidate], choice: Choice) {
    let nearest = spawns
        .iter()
        .filter_map(|spawn| {
            let rect = spawn.shown?;
            Some((spawn.id, outside(rect, cursor), rect.size()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let triangles = spawns.iter().filter(|spawn| spawn.hit.is_some()).count();
    let boxes = spawns.iter().filter(|spawn| spawn.posed.is_some()).count();
    if let Some((id, off, size)) = nearest {
        debug!(
            target: "eq_client_render::entities",
            "click at ({:.0}, {:.0}) picked {choice:?}; triangles hit {triangles}, boxes entered \
             {boxes}; nearest shown box spawn {id}, {off:.1} px outside, {:.0}x{:.0} px",
            cursor.x, cursor.y, size.x, size.y,
        );
    } else {
        debug!(
            target: "eq_client_render::entities",
            "click at ({:.0}, {:.0}) picked {choice:?}; triangles hit {triangles}, boxes entered \
             {boxes}; no box shown",
            cursor.x, cursor.y,
        );
    }
}

/// Drawn spawns the player may target: visible ones within the zone's far clip.
/// The official client targets nothing past its clip plane, and servers log a
/// target beyond it as a possible cheat; drawn spawns may linger a little past it.
fn targetable(rendered: impl Iterator<Item = u16>, online: &OnlineState) -> Vec<u16> {
    rendered
        .filter(|id| unavailable(online, *id).is_none())
        .collect()
}

/// Drawn spawns a click may meet: the targetable ones and the ones the
/// program's target setter refuses by body type.
fn clickable(rendered: impl Iterator<Item = u16>, online: &OnlineState) -> Vec<u16> {
    rendered
        .filter(|id| match unavailable(online, *id) {
            None => true,
            Some(reason) => reason == REFUSED_BY_BODY,
        })
        .collect()
}

/// Whether the program's target setter refuses this spawn by its body type.
fn refused_by_body(online: &OnlineState, id: u16) -> bool {
    online
        .world()
        .spawn(id)
        .is_some_and(|spawn| online.world().refuses_target(&spawn.state))
}

/// Whether the program interacts with this spawn at all, by its body type.
fn interacts(online: &OnlineState, id: u16) -> bool {
    online
        .world()
        .spawn(id)
        .is_none_or(|spawn| online.world().interacts_with(&spawn.state))
}

/// Why a spawn the program's target setter refuses by its body type cannot
/// be chosen: only this client's own windows, such as the map's Target
/// button, say it. The program's paths refuse in silence (program read R44),
/// and so do this client's click, cycle and `/target` (the last two
/// inferred until their handlers are read, recording checklist 6.486).
pub(crate) const REFUSED_BY_BODY: &str = "This entity cannot be targeted";

/// Why a known entity cannot be newly selected from a local interface. Map
/// visibility does not grant targeting through invisibility or past the clip.
pub(crate) fn unavailable(online: &OnlineState, id: u16) -> Option<&'static str> {
    let world = online.world();
    if world.is_dead() {
        return Some(crate::outbox::Refusal::Dead.text());
    }
    if !world.in_world() {
        return Some(crate::outbox::Refusal::Away.text());
    }
    if online.enabled && !world.can(eq_client_core::Capability::Targeting) {
        return Some(crate::outbox::UNAVAILABLE);
    }
    if world.is_player(id) {
        return None;
    }
    let Some(spawn) = world.spawn(id) else {
        return Some("This entity is no longer present");
    };
    if !world.can_see(&spawn.state) {
        return Some("This entity is invisible");
    }
    if matches!(spawn.state.kind, SpawnKind::Unknown(_)) {
        return Some("This entity type cannot be targeted");
    }
    if world
        .far_clip()
        .zip(world.player())
        .is_some_and(|(clip, player)| {
            !eq_client_core::entities::within(player.position, spawn.state.position, clip)
        })
    {
        return Some("Beyond the zone's targeting range");
    }
    // Last, so that a refused spawn a click may still meet is otherwise
    // targetable ([`clickable`]).
    if world.refuses_target(&spawn.state) {
        return Some(REFUSED_BY_BODY);
    }
    None
}

/// The spawn `/target <query>` picks, by the installed generation's rule;
/// underscores in the query already read as spaces.
fn named(rule: TargetByName, ids: &[u16], online: &OnlineState, query: &str) -> Option<u16> {
    match rule {
        TargetByName::Nearest => nearest_named(ids, online, query),
        TargetByName::Shortest => shortest_named(online, query),
    }
}

/// Titanium's `/target` with no name: line 0x33d3, colour 0x111 (read
/// R49-33 b), in these words where the installation lacks it.
const EMPTY_TARGET_LINE: u32 = 0x33d3;
/// The line key 200, `CLEAR_TARGET`, says when it drops a target, and its
/// chat colour (read g18-g16-leftovers); Escape runs the key too.
const TARGET_CLEARED_LINE: u32 = 12375;
const TARGET_CLEARED_COLOUR: u32 = 0x111;
/// This client's words for it, where the installation lacks the line.
const TARGET_CLEARED_WORDS: &str = "You no longer have a target.";
const EMPTY_TARGET_COLOUR: u32 = 0x111;
const EMPTY_TARGET_NAME: &str = "Use /target Name";

/// Titanium checks the full server name first, ignoring ASCII case.
/// Otherwise it takes the nearest prefix match, including names with
/// a numeric suffix. The caller supplies eligible spawns and reads
/// underscores in the query as spaces.
fn nearest_named(ids: &[u16], online: &OnlineState, query: &str) -> Option<u16> {
    // The admitted actor need not also have an entry in the zone's spawn map.
    // Only the full current name gets this route; other prefixes use the list.
    if let Some(player) = online.world().player().filter(|player| {
        player.name.replace('_', " ").eq_ignore_ascii_case(query)
            && unavailable(online, player.spawn_id).is_none()
    }) {
        return Some(player.spawn_id);
    }
    if let Some(exact) = ids.iter().copied().find(|id| {
        online.world().spawn(*id).is_some_and(|spawn| {
            spawn
                .state
                .name
                .replace('_', " ")
                .eq_ignore_ascii_case(query)
        })
    }) {
        return Some(exact);
    }
    let query = query.to_lowercase();
    let corpse_query = query.replace('`', "'");
    let origin = online
        .world()
        .player()
        .map(|player| Vec3::from_array(eq_client_core::render_position(player.position)));
    ids.iter()
        .filter_map(|id| {
            let spawn = &online.world().spawn(*id)?.state;
            let (name, query) =
                if matches!(spawn.kind, SpawnKind::PlayerCorpse | SpawnKind::NpcCorpse) {
                    (
                        std::borrow::Cow::Owned(spawn.name.replace('`', "'")),
                        &corpse_query,
                    )
                } else {
                    (std::borrow::Cow::Borrowed(spawn.name.as_str()), &query)
                };
            let shown = eq_client_core::entities::display_name(&name).to_lowercase();
            let full = name.replace('_', " ").to_lowercase();
            (shown.starts_with(query) || full.starts_with(query)).then(|| {
                let position = Vec3::from_array(eq_client_core::render_position(spawn.position));
                (
                    *id,
                    origin.map_or(0.0, |origin| position.distance_squared(origin)),
                )
            })
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// A name as the TAKP program compares it: digits and '#' dropped, '_' read
/// as a space, and case ignored (TAKP read T6).
fn cleaned(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_ascii_digit() && *c != '#')
        .map(|c| {
            if c == '_' {
                ' '
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

/// `EQMac` (TAKP read T6): any known visible spawn at any range whose cleaned
/// name starts with the cleaned text; the shortest name wins, and a tie goes
/// to the lowest spawn ID (inferred, checklist 6.313).
fn shortest_named(online: &OnlineState, query: &str) -> Option<u16> {
    let query = cleaned(query);
    online
        .world()
        .spawns()
        .iter()
        .filter(|(_, spawn)| !spawn.state.invisible)
        .filter_map(|(id, spawn)| {
            let name = cleaned(&spawn.state.name);
            name.starts_with(&query).then_some((*id, name.len()))
        })
        // `min_by_key` keeps the first of equals, and the map runs by ID.
        .min_by_key(|(_, length)| *length)
        .map(|(id, _)| id)
}

/// Own reserve presentation is valid only for a current available self-target.
/// This uses the existing signed own count, not an actor cache or life-state guess.
fn own_hp_gauge(
    world: &eq_client_core::world::ClientWorld,
) -> Option<eq_client_core::world::HpGauge> {
    if world.target_stale()
        || !world
            .target()
            .selected
            .is_some_and(|id| world.is_player(id))
    {
        return None;
    }
    world.hit_point_gauge()
}

/// Restore ordinary target color whenever the own reserve is inapplicable.
fn own_hp_tint(world: &eq_client_core::world::ClientWorld) -> Option<Color> {
    own_hp_gauge(world)?;
    crate::unconscious::hp_tint(world)
}

/// Shows server-supplied target identity and HP; unknown HP is never shown as full.
pub(super) fn update(
    online: Res<OnlineState>,
    combat: Option<Res<super::combat::CombatState>>,
    mut texts: Query<(&mut Text, Option<&TargetName>, Option<&TargetDetails>)>,
    mut bars: Query<(&mut Node, Option<&mut BackgroundColor>), With<TargetHp>>,
) {
    let chosen = online.world().target();
    let spawn = chosen
        .selected
        .filter(|_| !online.world().target_stale())
        .and_then(|id| online.world().spawn(id).map(|spawn| &spawn.state));
    let own = online
        .world()
        .player()
        .filter(|player| chosen.selected == Some(player.spawn_id));
    let hp = chosen
        .selected
        .filter(|_| !online.world().target_stale())
        .and_then(|id| online.world().health(id))
        .or_else(|| own.and_then(|player| player.hp_percent));
    let health = format!("HP {}", hp.map_or_else(|| "--".into(), |v| format!("{v}%")));
    for (mut text, name, details) in &mut texts {
        if name.is_some() {
            text.0 = spawn.map_or_else(
                || {
                    if own.is_some() {
                        "You".into()
                    } else if chosen.selected.is_some() {
                        "Target unavailable".into()
                    } else {
                        "No target".into()
                    }
                },
                |s| eq_client_core::entities::display_name(&s.name),
            );
        }
        if details.is_some() {
            text.0 = spawn.map_or_else(
                || own.map_or_else(String::new, |_| joined(&["You", &health])),
                |s| {
                    let kind = match s.kind {
                        SpawnKind::Player => "Player",
                        SpawnKind::Npc => "NPC",
                        _ => "Corpse",
                    };
                    let attacking = combat.as_ref().is_some_and(|combat| combat.auto_attack);
                    let doing = if attacking { "Attacking" } else { "" };
                    let pending = if online.enabled && !chosen.sent {
                        "Target pending"
                    } else {
                        ""
                    };
                    joined(&[kind, &health, doing, pending])
                },
            );
        }
    }
    let own_fraction = own_hp_gauge(online.world())
        .and_then(|_| crate::skinned::hit_point_fraction(online.world(), None));
    let width = own_fraction.map_or(f32::from(hp.unwrap_or(0)), |fraction| fraction * 100.0);
    let tint = own_hp_tint(online.world()).unwrap_or(theme::HP);
    for (mut bar, color) in &mut bars {
        bar.width = percent(width);
        if let Some(mut color) = color {
            color.0 = tint;
        }
    }
}

/// Writes the target keys into the target window's tooltip from the key map,
/// so the help follows the bindings; the window itself shows only facts.
pub(super) fn key_help(
    map: Res<crate::keys::KeyMap>,
    mut commands: Commands,
    panels: Query<(Entity, Option<&crate::tooltip::Tooltip>), With<TargetPanel>>,
) {
    let help = map.help(&[
        (Act::TargetNext, "next target"),
        (Act::TargetPrevious, "previous"),
        (Act::TargetSelf, "yourself"),
        (Act::Consider, "consider"),
        (Act::Attack, "attack"),
        (Act::Hail, "hail"),
        (Act::Trade, "trade"),
        (Act::Loot, "loot"),
    ]);
    let help = format!("Click: target | {help} | Esc: clear");
    for (panel, tooltip) in &panels {
        if tooltip.is_none_or(|tooltip| tooltip.0 != help) {
            commands
                .entity(panel)
                .insert(crate::tooltip::Tooltip(help.clone()));
        }
    }
}

/// The target window's facts on one line, leaving out the empty ones.
fn joined(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("   ")
}

/// How the target window binds its skin: the target's name (label 28) is
/// its one bold line, centered in its box.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn own_hp_gauge(
        &self,
        world: &eq_client_core::world::ClientWorld,
    ) -> Option<eq_client_core::world::HpGauge> {
        own_hp_gauge(world)
    }

    fn centers(&self, kind: Option<u32>) -> bool {
        kind == Some(28)
    }
}

#[cfg(test)]
mod tests;
