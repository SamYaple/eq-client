//! Items on the ground and world containers, drawn with the installed models.
//! Which object a click or key press means is decided in
//! `eq_client_core::ground`; whether a pickup may be sent, in the network session.
use crate::asset_loads::Asset;
use crate::item_models::{ItemLibrary, bounds};
use bevy::prelude::*;
use eq_client_core::ground::{GroundObject, ObjectKind};
use eq_client_core::items::ItemCommand;
use eq_client_core::movement::CollisionWorld;
use eq_client_core::tradeskills::ContainerCommand;
use std::collections::BTreeMap;

/// Objects are drawn this close to the player, as doors are.
pub const DRAW_RADIUS: f32 = 240.0;
/// What an item without an installed model shows: the small bag servers use
/// by default.
const DEFAULT_ITEM_MODEL: &str = "IT63";

/// How far above the floor found under it an arriving object is drawn
/// (Titanium 0x45f9e8).
const ABOVE_FLOOR: f32 = 0.5;

/// The height each object of the zone is drawn at, settled once.
#[derive(Default)]
pub struct Heights {
    /// The admission these objects came in.
    admission: Option<u64>,
    objects: BTreeMap<u32, (GroundObject, f32)>,
}

impl Heights {
    /// Settles the objects new to the table. Titanium looks for a floor under
    /// an object that arrives while the player is in the zone, and draws it
    /// above that floor (0x45f9e8, the search 0x439f26). A lift is a floor
    /// then, but nothing looks again when it moves away. With no floor found,
    /// and for the objects that came with the zone (0x496b5a), the height the
    /// server sent stands. The object's own position never changes.
    fn settle(&mut self, state: &crate::online::OnlineState, collision: Option<&CollisionWorld>) {
        let world = state.world();
        let arrived = self.admission == world.session_id();
        self.admission = world.session_id();
        let table = world.objects().entries();
        self.objects
            .retain(|id, (object, _)| arrived && table.get(id) == Some(&*object));
        for object in table.values() {
            self.objects.entry(object.drop_id).or_insert_with(|| {
                let sent = Vec3::from_array(eq_client_core::render_position(object.position));
                let floor = collision
                    .filter(|_| arrived)
                    .and_then(|collision| collision.find_path_floor(sent));
                (
                    object.clone(),
                    floor.map_or(sent.y, |floor| floor + ABOVE_FLOOR),
                )
            });
        }
    }
}

/// An object on the ground as drawn.
#[derive(Component)]
pub struct GroundEntity {
    object: GroundObject,
    /// Where a click picks it up, in model space; None for fixtures.
    pick: Option<(Vec3, Vec3)>,
}

/// An item on the ground at its entity's origin, two units across, for
/// other modules' tests.
#[cfg(any(test, feature = "testing"))]
pub fn testing_item(drop_id: u32) -> GroundEntity {
    GroundEntity {
        object: GroundObject {
            drop_id,
            model: "IT63_ACTORDEF".into(),
            position: eq_client_core::WorldPosition::default(),
            object_type: 0,
        },
        pick: Some((Vec3::splat(-1.0), Vec3::ONE)),
    }
}

fn placement(object: &GroundObject, height: f32) -> Transform {
    let sent = Vec3::from_array(eq_client_core::render_position(object.position));
    Transform::from_translation(sent.with_y(height)).with_rotation(Quat::from_rotation_y(
        eq_client_core::static_yaw(object.position.heading),
    ))
}

/// Draws the objects near the player: a model the zone ships with first, then
/// an installed item model; items without one show the default bag, and
/// fixtures without one are not drawn. Each stands at its settled height.
pub fn reconcile(
    mut commands: Commands,
    settings: Res<eq_client_state::ViewerSettings>,
    state: Res<crate::online::OnlineState>,
    zone_models: Option<Res<crate::doors::Models>>,
    (collision, mut heights): (
        Option<Res<crate::scene_collision::Collision>>,
        Local<Heights>,
    ),
    mut library: ResMut<ItemLibrary>,
    rendered: Query<(Entity, &GroundEntity)>,
) {
    heights.settle(
        &state,
        collision
            .as_ref()
            .and_then(|collision| collision.0.as_ref()),
    );
    let mut wanted = BTreeMap::new();
    if state.world().connected()
        && zone_models.is_some()
        && let Some(player) = state.world().player()
    {
        let origin = Vec3::from_array(eq_client_core::render_position(player.position));
        for object in state.world().objects().entries().values() {
            let position = Vec3::from_array(eq_client_core::render_position(object.position));
            if position.distance_squared(origin) <= DRAW_RADIUS * DRAW_RADIUS {
                wanted.insert(object.drop_id, object);
            }
        }
    }
    for (entity, drawn) in &rendered {
        // A changed placement or model is drawn again from scratch.
        if wanted.get(&drawn.object.drop_id) == Some(&&drawn.object) {
            wanted.remove(&drawn.object.drop_id);
        } else {
            commands.entity(entity).despawn();
        }
    }
    let directory = settings.0.eq_directory.as_deref();
    for object in wanted.into_values() {
        let key = eq_client_assets::model_key(&object.model);
        let item = object.kind() == ObjectKind::Item;
        let zone = zone_models.as_ref().and_then(|models| models.0.get(&key));
        let (equipment, bounds) = if let Some(model) = zone {
            let points = model.collision.iter().flatten();
            (None, bounds(points))
        } else {
            let (name, shape) = match library.shape(&key, directory) {
                Asset::Ready(shape) => (key.as_str(), shape),
                Asset::Missing if item => match library.shape(DEFAULT_ITEM_MODEL, directory) {
                    Asset::Ready(shape) => (DEFAULT_ITEM_MODEL, shape),
                    Asset::Pending | Asset::Missing => continue,
                },
                Asset::Pending | Asset::Missing => continue,
            };
            let bounds = shape.bounds;
            (Some((name, shape)), bounds)
        };
        let pick = if item || eq_client_core::ground::station_candidate(object) {
            let (min, max) = bounds.unwrap_or((Vec3::ZERO, Vec3::ZERO));
            let (min, max) = eq_client_core::ground::pick_box(min, max);
            Some((min, max))
        } else {
            None
        };
        commands
            .spawn((
                crate::scene::SceneEntity,
                GroundEntity {
                    object: object.clone(),
                    pick,
                },
                placement(object, heights.objects[&object.drop_id].1),
                Visibility::Inherited,
            ))
            .with_children(|parent| {
                if let Some((name, shape)) = equipment {
                    for surface in shape.surfaces(name) {
                        parent.spawn(surface);
                    }
                } else if let Some(model) = zone {
                    for (mesh, material) in &model.primitives {
                        parent.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone())));
                    }
                }
            });
    }
}

/// The nearest drawn item a ray passes through, with its distance.
pub fn hit<'a>(
    ray: Ray3d,
    drawn: impl Iterator<Item = (&'a GroundEntity, &'a Transform)>,
    world_containers: bool,
) -> Option<(u32, f32)> {
    drawn
        .filter_map(|(entity, transform)| {
            if !world_containers && eq_client_core::ground::station_candidate(&entity.object) {
                return None;
            }
            let (min, max) = entity.pick?;
            let inverse = transform.to_matrix().inverse();
            let origin = inverse.transform_point3(ray.origin);
            let direction = inverse.transform_vector3(*ray.direction);
            let distance = eq_client_core::ground::ray_box(origin, direction, min, max)?;
            Some((entity.object.drop_id, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The middle of the box a click on this object tests, in the world, if
/// it is the object with this drop id and has one.
pub fn middle(entity: &GroundEntity, transform: &Transform, drop_id: u32) -> Option<Vec3> {
    if entity.object.drop_id != drop_id {
        return None;
    }
    let (min, max) = entity.pick?;
    Some(transform.transform_point((min + max) / 2.0))
}

/// Uses an object: asks to pick an item up, or to open a world container
/// such as a forge; the session checks the cursor and reach and answers with
/// the result. The chat line the player reads when they cannot use anything
/// now; the outbox shows its own refusals.
pub fn use_object(
    drop_id: u32,
    state: &mut crate::online::OnlineState,
    outbox: &eq_client_state::outbox::Outbox,
) -> Option<String> {
    if !state.in_world() {
        return Some("You can't pick anything up right now.".into());
    }
    let container = state
        .world()
        .objects()
        .entries()
        .get(&drop_id)
        .is_some_and(eq_client_core::ground::station_candidate);
    if container && state.world().pending_container_open().is_some() {
        return Some("Wait for the previous station open result.".into());
    }
    // The outbox says a refusal itself.
    let posted = outbox.post(state.world(), |stamp| {
        if container {
            eq_client_core::ClientCommand::Container(stamp.on(ContainerCommand::Open { drop_id }))
        } else {
            eq_client_core::ClientCommand::Item(stamp.on(ItemCommand::PickUp { drop_id }))
        }
    });
    if posted.is_ok() {
        state.ask_container(drop_id);
    }
    None
}

/// A refused pickup as a chat line, such as "Too far away to pick that up."
pub fn refusal(reason: &str) -> String {
    let mut characters = reason.trim_end_matches('.').chars();
    characters.next().map_or_else(String::new, |first| {
        format!("{}{}.", first.to_uppercase(), characters.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(drop_id: u32, model: &str, x: f32) -> GroundObject {
        GroundObject {
            drop_id,
            model: model.into(),
            position: eq_client_core::WorldPosition { x, ..default() },
            object_type: 0,
        }
    }

    fn online() -> crate::online::OnlineState {
        let mut state = crate::online::OnlineState::new(true);
        eq_client_state::online::testing::admit(
            &mut state,
            11,
            eq_client_core::PlayerState {
                name: "Example".into(),
                titanium_environment: None,
                titanium_profile_type: None,
                titanium_profile_expansions: None,
                titanium_aa_game_master: None,
                base_attributes: None,
                spawn_id: 1,
                race: 1,
                class: None,
                deity: None,
                skills: None,
                practice_points: None,
                languages: None,
                intoxication: None,
                disciplines: None,
                gender: 0,
                level: 1,
                position: default(),
                mana: 0,
                endurance: None,
                spell_refresh_ms: None,
                memorized_spells: [None; 8],
                size: 6.0,
                walk_speed: 0.0,
                run_speed: 0.0,
                hp_percent: None,
                appearance: eq_client_core::outfit::Appearance::default(),
                listing: eq_client_core::listing::Listing::default(),
                name_parts: eq_client_core::names::NameParts::default(),
                posture: None,
            },
        );
        state
    }

    fn app(state: crate::online::OnlineState) -> App {
        let mut library = ItemLibrary::default();
        library.insert(
            "IT63",
            crate::item_models::Shape {
                primitives: vec![(Handle::default(), Handle::default())],
                bounds: Some((Vec3::new(-0.3, 0.0, -0.3), Vec3::new(0.3, 0.8, 0.3))),
                flat: false,
                actor_emitters: std::sync::Arc::default(),
                rig: None,
            },
        );
        let mut app = App::new();
        app.insert_resource(eq_client_state::ViewerSettings(default()))
            .insert_resource(state)
            .insert_resource(crate::doors::Models::default())
            .insert_resource(library)
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Update, reconcile);
        app
    }

    fn drawn(app: &mut App) -> Vec<u32> {
        let mut query = app.world_mut().query::<&GroundEntity>();
        let mut ids: Vec<_> = query
            .iter(app.world())
            .map(|entity| entity.object.drop_id)
            .collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn nearby_objects_are_drawn_and_leave_with_the_table() {
        use eq_client_core::ground::ObjectUpdate;
        let mut state = online();
        for update in [
            object(71, "IT63_ACTORDEF", 10.0),
            // No installed model: an item shows the default bag.
            object(72, "IT999999_ACTORDEF", 20.0),
            // A fixture without a model is not drawn.
            object(73, "A FIXTURE 1", 30.0),
            object(74, "IT63_ACTORDEF", DRAW_RADIUS + 1.0),
        ] {
            eq_client_state::online::testing::objects(&mut state, &ObjectUpdate::Spawn(update));
        }
        let mut app = app(state);
        app.update();
        assert_eq!(drawn(&mut app), [71, 72]);
        // Both the actual IT63 and the fallback must remember the bag.
        let world = app.world_mut();
        let mut surfaces = world.query::<&crate::item_models::Surface>();
        assert_eq!(
            surfaces
                .iter(world)
                .filter(|surface| surface.model.as_ref() == "IT63")
                .count(),
            2
        );
        let mut state = app.world_mut().resource_mut::<crate::online::OnlineState>();
        eq_client_state::online::testing::objects(
            &mut state,
            &ObjectUpdate::Remove {
                drop_id: 71,
                taken_by: Some(1),
            },
        );
        app.update();
        assert_eq!(drawn(&mut app), [72]);
        eq_client_state::online::testing::connect(
            &mut app.world_mut().resource_mut::<crate::online::OnlineState>(),
            false,
        );
        app.update();
        assert_eq!(drawn(&mut app), Vec::<u32>::new());
    }

    /// Two triangles 40 units square at this height, facing up.
    fn square(height: f32) -> Vec<[[f32; 3]; 3]> {
        let (a, b) = (-20.0, 20.0);
        vec![
            [[a, height, a], [b, height, b], [b, height, a]],
            [[a, height, a], [a, height, b], [b, height, b]],
        ]
    }

    #[test]
    fn an_arriving_item_rests_above_the_floor_and_stays_when_a_lift_leaves() {
        use crate::scene_collision::Collision;
        use eq_client_core::doors::Solidity;
        use eq_client_core::ground::ObjectUpdate;
        use eq_client_core::movement::CollisionMesh;
        let dropped = |drop_id, z| {
            let mut dropped = object(drop_id, "IT63_ACTORDEF", 0.0);
            dropped.position.z = z;
            ObjectUpdate::Spawn(dropped)
        };
        let lift = |app: &mut App, height| {
            let deck = std::sync::Arc::new(CollisionMesh::new(square(height)).unwrap());
            let mut collision = app.world_mut().resource_mut::<Collision>();
            let world = collision.0.as_mut().unwrap();
            world.set_door_obstacles_with(vec![(4, deck, Solidity::BOTH)]);
        };
        let heights = |app: &mut App| {
            let mut query = app.world_mut().query::<(&GroundEntity, &Transform)>();
            query
                .iter(app.world())
                .map(|(entity, at)| (entity.object.drop_id, at.translation.y))
                .collect::<BTreeMap<_, _>>()
        };
        let near = |height: f32, wanted: f32| (height - wanted).abs() < 0.01;

        let mut state = online();
        // It came with the zone: the sent height stands.
        eq_client_state::online::testing::objects(&mut state, &dropped(71, 3.0));
        let mut app = app(state);
        let ground = CollisionWorld::new(square(0.0)).unwrap();
        app.insert_resource(Collision(Some(ground)));
        lift(&mut app, 50.0);
        app.update();
        assert!(near(heights(&mut app)[&71], 3.0));

        // One sent to the ground under the lift, one to the rider's height,
        // one under every floor.
        let mut state = app.world_mut().resource_mut::<crate::online::OnlineState>();
        for update in [dropped(72, 0.1), dropped(73, 53.0), dropped(74, -9.0)] {
            eq_client_state::online::testing::objects(&mut state, &update);
        }
        app.update();
        let drawn = heights(&mut app);
        assert!(near(drawn[&72], 0.5), "{drawn:?}");
        assert!(near(drawn[&73], 50.5), "{drawn:?}");
        assert!(near(drawn[&74], -9.0), "{drawn:?}");
        // The object keeps the sent place, which the pickup's reach reads.
        let state = app.world().resource::<crate::online::OnlineState>();
        assert!(near(
            state.world().objects().entries()[&73].position.z,
            53.0
        ));

        // The lift goes down, and the item hangs where it was; walking out
        // of sight of it and back looks for no floor either.
        lift(&mut app, 10.0);
        app.update();
        assert_eq!(heights(&mut app), drawn);
        for connected in [false, true] {
            let mut state = app.world_mut().resource_mut::<crate::online::OnlineState>();
            eq_client_state::online::testing::connect(&mut state, connected);
            app.update();
        }
        assert_eq!(heights(&mut app), drawn);
    }

    #[test]
    fn clicks_pick_the_nearest_item_the_ray_passes_through() {
        let bag = |drop_id, x| {
            (
                GroundEntity {
                    object: object(drop_id, "IT63_ACTORDEF", 0.0),
                    pick: Some(eq_client_core::ground::pick_box(
                        Vec3::new(-0.3, 0.0, -0.3),
                        Vec3::new(0.3, 0.8, 0.3),
                    )),
                },
                Transform::from_xyz(x, 0.0, 0.0),
            )
        };
        let near = bag(1, 5.0);
        let far = bag(2, 10.0);
        let fixture = (
            GroundEntity {
                object: object(3, "A FIXTURE 1", 0.0),
                pick: None,
            },
            Transform::from_xyz(2.0, 0.0, 0.0),
        );
        let entities = [&near, &far, &fixture];
        let along_x = Ray3d::new(Vec3::new(0.0, 0.4, 0.0), Dir3::X);
        let (id, distance) = hit(
            along_x,
            entities.iter().map(|(entity, at)| (entity, at)),
            true,
        )
        .unwrap();
        assert_eq!(id, 1);
        // The small bag's box is widened to the minimum pick size.
        let half = eq_client_core::ground::MIN_PICK_SIZE / 2.0;
        assert!((distance - (5.0 - half)).abs() < 1e-4);
        let above = Ray3d::new(Vec3::new(0.0, 5.0, 0.0), Dir3::X);
        assert!(
            hit(
                above,
                entities.iter().map(|(entity, at)| (entity, at)),
                true
            )
            .is_none()
        );
    }

    #[test]
    fn a_carried_offer_does_not_pick_a_station_in_front_of_an_item() {
        let mut station = object(1, "FORGE", 0.0);
        station.object_type = 17;
        let station = GroundEntity {
            object: station,
            pick: Some((Vec3::ZERO, Vec3::ONE)),
        };
        let item = GroundEntity {
            object: object(2, "IT63_ACTORDEF", 0.0),
            pick: Some((Vec3::ZERO, Vec3::ONE)),
        };
        let at_station = Transform::from_xyz(2.0, 0.0, 0.0);
        let at_item = Transform::from_xyz(5.0, 0.0, 0.0);
        let ray = Ray3d::new(Vec3::new(0.0, 0.5, 0.5), Dir3::X);
        let entries = [(&station, &at_station), (&item, &at_item)];
        assert_eq!(
            hit(ray, entries.into_iter(), false).map(|hit| hit.0),
            Some(2)
        );
        assert_eq!(
            hit(ray, entries.into_iter(), true).map(|hit| hit.0),
            Some(1)
        );
    }

    #[test]
    fn item_click_registers_solicitation_only_after_successful_enqueue() {
        use eq_client_core::ground::{ContainerView, ObjectUpdate};
        for available in [false, true] {
            let mut state = online();
            eq_client_state::online::testing::objects(
                &mut state,
                &ObjectUpdate::Spawn(object(71, "IT63_ACTORDEF", 0.0)),
            );
            let (sender, queue) = std::sync::mpsc::sync_channel(1);
            let outbox = eq_client_state::outbox::Outbox::new(available.then_some(sender));
            let _ = use_object(71, &mut state, &outbox);
            assert_eq!(queue.try_recv().is_ok(), available);
            assert_eq!(state.world().pending_container_open(), None);
            eq_client_state::online::testing::objects(
                &mut state,
                &ObjectUpdate::Container(ContainerView {
                    player_id: 1,
                    drop_id: 71,
                    open: true,
                    object_type: 17,
                    icon: 1,
                    name: "Forge".into(),
                }),
            );
            assert_eq!(state.world().container().is_some(), available);
        }
    }

    #[test]
    fn ordinary_barrel_reopen_uses_new_enqueues_after_actual_release() {
        use eq_client_core::ground::{ContainerView, ObjectUpdate};
        let mut state = online();
        eq_client_state::online::testing::objects(
            &mut state,
            &ObjectUpdate::Spawn(object(71, "IT63_ACTORDEF", 0.0)),
        );
        let (sender, queue) = std::sync::mpsc::sync_channel(1);
        let outbox = eq_client_state::outbox::Outbox::new(Some(sender));
        let view = || ContainerView {
            player_id: 1,
            drop_id: 71,
            open: true,
            object_type: 19,
            icon: 1,
            name: "Barrel".into(),
        };
        let _ = use_object(71, &mut state, &outbox);
        assert!(matches!(
            queue.try_recv().unwrap(),
            eq_client_core::ClientCommand::Item(_)
        ));
        eq_client_state::online::testing::objects(&mut state, &ObjectUpdate::Container(view()));
        assert!(state.world().container().is_some());
        outbox
            .post(state.world(), |stamp| {
                eq_client_core::ClientCommand::Container(
                    stamp.on(ContainerCommand::Close { drop_id: 71 }),
                )
            })
            .unwrap();
        assert!(matches!(
            queue.try_recv().unwrap(),
            eq_client_core::ClientCommand::Container(_)
        ));
        state.close_container();
        eq_client_state::online::testing::news(
            &mut state,
            [eq_client_core::WorldEvent::Inventory(
                eq_client_core::inventory::InventoryUpdate::WorldEmptied,
            )],
        );
        let _ = use_object(71, &mut state, &outbox);
        assert!(matches!(
            queue.try_recv().unwrap(),
            eq_client_core::ClientCommand::Item(_)
        ));
        eq_client_state::online::testing::objects(&mut state, &ObjectUpdate::Container(view()));
        assert!(state.world().container().is_some());
    }

    #[test]
    fn refusals_read_as_sentences() {
        assert_eq!(
            refusal("too far away to pick that up"),
            "Too far away to pick that up."
        );
        assert_eq!(
            refusal("Wait for scribing to finish"),
            "Wait for scribing to finish."
        );
        assert_eq!(refusal(""), "");
    }
}
