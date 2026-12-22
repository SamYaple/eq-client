use super::*;
use bevy::ecs::system::RunSystemOnce;
use eq_client_assets::characters::Attachment;
use eq_client_core::{
    WorldEvent,
    outfit::{TextureSlot, WearChange},
};

#[test]
fn a_told_hand_change_redresses_the_avatar_and_paperdoll_in_the_same_zone() {
    use crate::item_models::{ItemLibrary, Shape};
    use crate::online::{OnlineState, testing};

    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.appearance.materials[TextureSlot::Primary.index()] = 42;
    testing::admit(&mut online, 5, player);

    let mut world = World::new();
    let figures = [character(&mut world), character(&mut world)];
    let mut library = ItemLibrary::default();
    for name in ["IT42", "IT43"] {
        library.insert(
            name,
            Shape {
                primitives: Vec::new(),
                bounds: None,
                flat: false,
                actor_emitters: std::sync::Arc::default(),
                rig: None,
            },
        );
    }
    world.insert_resource(library);
    world.insert_resource(crate::ViewerSettings::default());
    world.insert_resource(crate::options::OptionsState::new(&default()));
    world.init_resource::<Wardrobe>();
    world.insert_resource(online);
    let held = |world: &World, figure| {
        let character = world
            .get::<crate::character::AnimatedCharacter>(figure)
            .unwrap();
        let held = character.held[0].as_ref().unwrap();
        (held.entity, held.number)
    };
    world.run_system_once(dress).unwrap();
    let before = figures.map(|figure| held(&world, figure));
    assert_eq!(before.map(|(_, model)| model), [42; 2]);

    received(
        &mut world.resource_mut::<OnlineState>(),
        &[(TextureSlot::Primary, 43)],
    );
    world.run_system_once(dress).unwrap();
    assert_eq!(figures.map(|figure| held(&world, figure).1), [43; 2]);
    assert!(
        before
            .into_iter()
            .all(|(entity, _)| world.get_entity(entity).is_err())
    );
}

#[test]
fn each_admission_is_told_which_generation_of_model_the_player_has() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::{ClientCommand, settings::SettingCommand, stamp::Stamped};
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    let mut world = World::new();
    let player = character(&mut world);
    let _paperdoll = character(&mut world);
    world.entity_mut(player).insert(crate::Player);
    world.insert_resource(crate::outbox::Outbox::new(Some(sender)));
    let mut online = OnlineState::new(true);
    testing::admit(&mut online, 1, testing::player(7));
    testing::connect(&mut online, true);
    world.insert_resource(online);
    let tell = world.register_system(tell_model);
    let told = |world: &mut World| {
        world.run_system(tell).unwrap();
        receiver
            .try_iter()
            .map(|command| match command {
                ClientCommand::Setting(Stamped {
                    stamp,
                    command: SettingCommand::TellArmor { on },
                }) => (stamp.session_id, on),
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(told(&mut world), [(1, false)]);
    assert_eq!(told(&mut world), []);
    let mut character = world
        .get_mut::<crate::character::AnimatedCharacter>(player)
        .unwrap();
    Arc::make_mut(&mut character.asset).set_luclin(true);
    assert_eq!(told(&mut world), [(1, true)]);
    {
        let mut online = world.resource_mut::<OnlineState>();
        testing::admit(&mut online, 2, testing::player(7));
        testing::connect(&mut online, true);
    }
    assert_eq!(told(&mut world), [(2, true)]);
}

#[test]
fn a_luclin_model_keeps_its_base_look_while_a_classic_one_wears_the_helm() {
    use crate::online::{OnlineState, testing};
    use Visibility::{Hidden, Inherited};
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    player.appearance.materials[TextureSlot::Head.index()] = 1;
    testing::admit(&mut online, 5, player);
    let mut world = World::new();
    crate::character::testing::stores(&mut world);
    // A model with a bare head and a helmed one beside its body.
    let mut asset = eq_client_assets::characters::CharacterAsset::testing_pieces(&[
        Piece::Body(0),
        Piece::Head(0),
        Piece::Head(1),
    ]);
    let classic = crate::character::testing::prepared_from(&mut world, asset.clone());
    asset.set_luclin(true);
    let luclin = crate::character::testing::prepared_from(&mut world, asset);
    let roots =
        [&classic, &luclin].map(|prepared| crate::character::testing::drawn(&mut world, prepared));
    world.insert_resource(crate::item_models::ItemLibrary::default());
    world.insert_resource(crate::ViewerSettings::default());
    world.insert_resource(crate::options::OptionsState::new(&default()));
    world.init_resource::<Wardrobe>();
    world.insert_resource(online);
    world.run_system_once(dress).unwrap();
    let shown = |world: &World, root| {
        let character = world
            .get::<crate::character::AnimatedCharacter>(root)
            .unwrap();
        let parts: Vec<_> = character.parts.iter().map(|part| part.entity).collect();
        (
            character.dressed.is_some(),
            parts
                .into_iter()
                .map(|part| world.get::<Visibility>(part).copied().unwrap())
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        shown(&world, roots[0]),
        (true, vec![Inherited, Hidden, Inherited])
    );
    assert_eq!(
        shown(&world, roots[1]),
        (true, vec![Inherited, Inherited, Hidden])
    );
}

fn character(world: &mut World) -> Entity {
    crate::character::testing::stores(world);
    let prepared = crate::character::testing::prepared(world);
    let root = crate::character::testing::drawn(world, &prepared);
    world
        .get_mut::<crate::character::AnimatedCharacter>(root)
        .unwrap()
        .attachments = [
        Some(Mat4::from_translation(Vec3::X)),
        Some(Mat4::from_translation(Vec3::Y)),
        Some(Mat4::from_translation(Vec3::Z)),
    ];
    root
}

fn received(online: &mut crate::online::OnlineState, changes: &[(TextureSlot, u32)]) -> Appearance {
    crate::online::testing::news(
        online,
        changes.iter().map(|&(slot, material)| {
            WorldEvent::WearChange(WearChange {
                spawn_id: 7,
                slot,
                material,
                tint: None,
            })
        }),
    );
    worn(None, None, online.world(), true).0.1
}

fn draw_held(world: &mut World, root: Entity, look: Appearance) {
    let ready = world
        .run_system_once(
            move |mut commands: Commands,
                  mut characters: Query<&mut crate::character::AnimatedCharacter>| {
                hold(
                    &mut commands,
                    &mut characters.get_mut(root).unwrap(),
                    &look,
                    |name| {
                        assert!(["IT42", "IT43", "IT205"].contains(&name));
                        Asset::Ready(Arc::new(crate::item_models::Shape {
                            primitives: Vec::new(),
                            bounds: None,
                            flat: false,
                            actor_emitters: std::sync::Arc::default(),
                            rig: None,
                        }))
                    },
                )
            },
        )
        .unwrap();
    assert!(ready);
}

#[test]
fn received_wear_models_attach_to_the_right_hand_and_shield_and_clear_on_removal() {
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 5, crate::online::testing::player(7));
    let mut world = World::new();
    let root = character(&mut world);
    let look = received(
        &mut online,
        &[
            (TextureSlot::Primary, 42),
            (TextureSlot::Secondary, 205),
            (TextureSlot::Chest, 3),
        ],
    );
    assert_eq!(look.material(TextureSlot::Chest), 3);
    draw_held(&mut world, root, look);
    let drawn = world
        .get::<crate::character::AnimatedCharacter>(root)
        .unwrap();
    let primary = drawn.held[0].as_ref().unwrap();
    let secondary = drawn.held[1].as_ref().unwrap();
    assert_eq!((primary.number, primary.point), (42, Attachment::RightHand));
    assert_eq!(
        (secondary.number, secondary.point),
        (205, Attachment::Shield)
    );
    let (primary, secondary) = (primary.entity, secondary.entity);
    assert_eq!(
        world.get::<Transform>(primary).unwrap().translation,
        Vec3::X
    );
    assert_eq!(
        world.get::<Transform>(secondary).unwrap().translation,
        Vec3::Z
    );
    assert_eq!(
        *world.get::<Visibility>(primary).unwrap(),
        Visibility::Inherited
    );
    assert_eq!(
        *world.get::<Visibility>(secondary).unwrap(),
        Visibility::Inherited
    );
    let look = received(
        &mut online,
        &[(TextureSlot::Primary, 0), (TextureSlot::Secondary, 0)],
    );
    assert_eq!(look.material(TextureSlot::Chest), 3);
    draw_held(&mut world, root, look);
    assert!(world.get_entity(primary).is_err());
    assert!(world.get_entity(secondary).is_err());
    assert!(
        world
            .get::<crate::character::AnimatedCharacter>(root)
            .unwrap()
            .held
            .iter()
            .all(Option::is_none)
    );
}

#[test]
fn received_secondary_replacement_moves_to_the_left_hand_and_preserves_the_primary() {
    let mut online = crate::online::OnlineState::new(true);
    crate::online::testing::admit(&mut online, 5, crate::online::testing::player(7));
    let mut world = World::new();
    let root = character(&mut world);
    let look = received(
        &mut online,
        &[(TextureSlot::Primary, 42), (TextureSlot::Secondary, 205)],
    );
    draw_held(&mut world, root, look);
    let drawn = world
        .get::<crate::character::AnimatedCharacter>(root)
        .unwrap();
    let primary = drawn.held[0].as_ref().unwrap().entity;
    let shield = drawn.held[1].as_ref().unwrap().entity;
    let look = received(&mut online, &[(TextureSlot::Secondary, 43)]);
    draw_held(&mut world, root, look);
    assert!(world.get_entity(shield).is_err());
    let drawn = world
        .get::<crate::character::AnimatedCharacter>(root)
        .unwrap();
    assert_eq!(drawn.held[0].as_ref().unwrap().entity, primary);
    let secondary = drawn.held[1].as_ref().unwrap();
    assert_eq!(
        (secondary.number, secondary.point),
        (43, Attachment::LeftHand)
    );
    assert_eq!(
        world
            .get::<Transform>(secondary.entity)
            .unwrap()
            .translation,
        Vec3::Y
    );
}

#[test]
fn unchanged_wear_rebuilds_a_dyed_base_after_the_wardrobe_reopens() {
    use crate::online::{OnlineState, testing};
    let mut online = OnlineState::new(true);
    let mut player = testing::player(7);
    let tint = [12, 35, 180];
    player.appearance.tints[TextureSlot::Chest.index()] = Some(tint);
    testing::admit(&mut online, 5, player);
    let mut world = World::new();
    crate::character::testing::stores(&mut world);
    let mut asset = CharacterAsset::testing();
    asset.materials[0] = Some("TSTCH0101_MDF".into());
    let prepared = crate::character::testing::prepared_from(&mut world, asset);
    let root = crate::character::testing::drawn(&mut world, &prepared);
    world.insert_resource(online);
    world.insert_resource(crate::ViewerSettings::default());
    world.insert_resource(crate::options::OptionsState::new(&default()));
    world.init_resource::<crate::item_models::ItemLibrary>();
    world.init_resource::<Wardrobe>();
    let actor = world
        .get::<crate::character::AnimatedCharacter>(root)
        .unwrap();
    let part = actor.parts[0].entity;
    let base = actor.parts[0].base.clone();
    let drawn = |world: &World| {
        world
            .get::<MeshMaterial3d<StandardMaterial>>(part)
            .unwrap()
            .0
            .clone()
    };
    let mut previous = None;
    for red in [7, 33] {
        // A successful scene refresh retains the base handle, swaps its
        // image in place and retires the derived material cache.
        let image = world
            .resource_mut::<Assets<Image>>()
            .add(crate::create_image(1, 1, vec![red, 0, 0, 255]));
        world
            .resource_mut::<Assets<StandardMaterial>>()
            .get_mut(&base)
            .unwrap()
            .base_color_texture = Some(image.clone());
        if previous.is_some() {
            world.resource_mut::<Wardrobe>().clear();
        }
        world.run_system_once(dress).unwrap();
        let current = drawn(&world);
        assert_ne!(current, base);
        let material = world
            .resource::<Assets<StandardMaterial>>()
            .get(&current)
            .unwrap();
        assert_eq!(material.base_color, Color::srgb_u8(12, 35, 180));
        assert_eq!(material.base_color_texture.as_ref(), Some(&image));
        assert_ne!(previous.as_ref(), Some(&current));
        world.run_system_once(dress).unwrap();
        assert_eq!(drawn(&world), current);
        previous = Some(current);
    }
}

#[test]
fn a_pending_texture_refresh_keeps_the_remote_helm_until_a_head_change() {
    let mut world = World::new();
    let root = character(&mut world);
    let mut actor = world
        .get_mut::<crate::character::AnimatedCharacter>(root)
        .unwrap();
    let mut look = Appearance::default();
    finish_look(&mut actor, (look, true), 1, true);
    // The server changed the show flag without changing the head.
    let visible = shown_helm(true, actor.dressed.as_ref(), &look, false);
    assert!(visible);
    finish_look(&mut actor, (look, visible), 2, false);
    assert_eq!(actor.dressed_generation, 1);
    assert!(shown_helm(true, actor.dressed.as_ref(), &look, false));
    finish_look(&mut actor, (look, visible), 2, true);
    assert_eq!(actor.dressed_generation, 2);
    look.materials[TextureSlot::Head.index()] = 1;
    assert!(!shown_helm(true, actor.dressed.as_ref(), &look, false));
}

#[test]
fn reordering_texture_packs_refreshes_an_unchanged_ground_item() {
    check_retained_item::<crate::ground::GroundEntity>();
}

#[test]
fn reordering_texture_packs_refreshes_an_unchanged_held_item() {
    check_retained_item::<crate::character::HeldItem>();
}

fn check_retained_item<T: Component>() {
    use crate::online::{OnlineState, testing};
    use eq_client_core::ground::{GroundObject, ObjectUpdate};

    let mut state = OnlineState::new(true);
    let mut player = testing::player(7);
    player.appearance.materials[TextureSlot::Primary.index()] = 42;
    testing::admit(&mut state, 5, player);
    testing::objects(
        &mut state,
        &ObjectUpdate::Spawn(GroundObject {
            drop_id: 71,
            model: "IT42_ACTORDEF".into(),
            position: default(),
            object_type: 0,
        }),
    );
    let mut world = World::new();
    let root = character(&mut world);
    world.insert_resource(state);
    world.insert_resource(crate::ViewerSettings::default());
    world.insert_resource(crate::options::OptionsState::new(&default()));
    world.init_resource::<crate::doors::Models>();
    world.init_resource::<crate::item_models::ItemLibrary>();
    world.init_resource::<Wardrobe>();

    let mut packs = vec![String::from("first"), String::from("second")];
    let mut retained = None;
    for (step, ink) in [
        Color::WHITE,
        Color::BLACK,
        Color::WHITE,
        Color::srgb(0.3, 0.3, 0.3),
        Color::srgb(0.5, 0.5, 0.5),
        Color::srgb(0.8, 0.8, 0.8),
    ]
    .into_iter()
    .enumerate()
    {
        if step == 4 {
            packs.clear();
        }
        if matches!(step, 3 | 5) {
            // Explicit reload after editing a selected pack or the installation
            // in place, without a change of name or selection order.
            world
                .resource_mut::<crate::item_models::ItemLibrary>()
                .reload_graphics(&packs);
        }
        world
            .resource_mut::<crate::ViewerSettings>()
            .0
            .graphics_packs
            .clone_from(&packs);
        world.run_system_once(crate::item_models::poll).unwrap();
        supply_item(&mut world, ink);
        world.run_system_once(crate::item_models::refresh).unwrap();
        world.run_system_once(poll_materials).unwrap();
        world.run_system_once(crate::ground::reconcile).unwrap();
        world.run_system_once(dress).unwrap();

        assert_eq!(
            world.resource::<OnlineState>().world().session_id(),
            Some(5)
        );
        assert!(
            world
                .get::<crate::character::AnimatedCharacter>(root)
                .is_some()
        );
        let children = world
            .query_filtered::<&Children, With<T>>()
            .single(&world)
            .unwrap();
        assert_eq!(children.len(), 1);
        assert_eq!(*retained.get_or_insert(children[0]), children[0]);
        let drawn = world
            .get::<MeshMaterial3d<StandardMaterial>>(children[0])
            .unwrap();
        let material = world
            .resource::<Assets<StandardMaterial>>()
            .get(&drawn.0)
            .unwrap();
        assert_eq!(material.base_color, ink, "selected {packs:?}");
        if step < 2 {
            packs.reverse();
        }
    }
}

// Supply a completed decode at the existing library seam. The material's ink
// distinguishes two looks for the same geometry without a device or files.
fn supply_item(world: &mut World, ink: Color) {
    use crate::item_models::{ItemLibrary, Shape};

    let material = world
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial {
            base_color: ink,
            ..default()
        });
    world.resource_mut::<ItemLibrary>().insert(
        "IT42",
        Shape {
            primitives: vec![(Handle::default(), material)],
            bounds: None,
            flat: false,
            actor_emitters: Arc::default(),
            rig: None,
        },
    );
}
