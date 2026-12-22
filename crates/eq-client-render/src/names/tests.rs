use super::*;
use crate::online::{OnlineState, testing};
use eq_client_core::{SpawnKind, SpawnState, WorldEvent};
use eq_client_core::{stamp::Admitted, vision::SightAnswer};

/// A spawn of this kind, named as the server names it, in this guild.
fn spawn(spawn_id: u16, name: &str, kind: SpawnKind, guild: Option<u32>) -> SpawnState {
    SpawnState {
        body_type: None,
        name: name.into(),
        kind,
        listing: eq_client_core::listing::Listing { guild, ..default() },
        ..testing::pet(spawn_id, 0)
    }
}

/// The words of every name drawn, in order.
fn shown(app: &mut App) -> Vec<String> {
    let mut words: Vec<String> = app
        .world_mut()
        .query_filtered::<&Text, With<NameTag>>()
        .iter(app.world())
        .map(|text| text.0.clone())
        .collect();
    words.sort();
    words
}

/// An app drawing the player, a guildmate, a gnoll, the guildmate's
/// corpse and a gnoll pup, none of them placed yet.
fn app() -> App {
    let mut app = crate::testing::app();
    {
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        let mut me = testing::player(1);
        me.listing.guild = Some(7);
        testing::admit(&mut online, 1, me);
        testing::news(
            &mut online,
            [WorldEvent::GuildNames(vec![(7, "Example Guild".into())])],
        );
        testing::spawns(
            &mut online,
            vec![
                spawn(2, "Examplar", SpawnKind::Player, Some(7)),
                spawn(3, "a_gnoll001", SpawnKind::Npc, None),
                spawn(4, "Examplar's_corpse0", SpawnKind::PlayerCorpse, Some(7)),
                // Creatures have no guild to show, whatever they carry.
                spawn(5, "a_gnoll_pup002", SpawnKind::Npc, Some(7)),
            ],
        );
    }
    app.world_mut()
        .spawn((crate::Player, Transform::default(), Overhead(3.0)));
    for id in 2..=5 {
        let root = app
            .world_mut()
            .spawn((Transform::default(), Overhead(3.0)))
            .id();
        app.world_mut()
            .resource_mut::<crate::entities::NearbyEntities>()
            .rendered
            .insert(id, root);
    }
    app.add_systems(Update, (request, update).chain());
    app.update();
    app
}

#[test]
fn names_follow_the_drawn_spawns_and_the_options() {
    let mut app = app();
    let everyone = [
        "Examplar\n<Example Guild>",
        "Examplar's corpse",
        "Example\n<Example Guild>",
        "a gnoll",
        "a gnoll pup",
    ];
    assert_eq!(shown(&mut app), everyone);
    // Without a camera to place them by, none shows yet.
    let mut visible = app
        .world_mut()
        .query_filtered::<&Visibility, With<NameTag>>();
    assert!(
        visible
            .iter(app.world())
            .all(|visibility| *visibility == Visibility::Hidden)
    );

    // Show PC Names governs players and their corpses, Show NPC Names
    // the rest.
    let set = |app: &mut App, pc: bool, npc: bool| {
        let mut options = app
            .world_mut()
            .resource_mut::<crate::options::OptionsState>();
        options.options.pc_names = pc;
        options.options.npc_names = npc;
    };
    set(&mut app, false, true);
    app.update();
    assert_eq!(shown(&mut app), ["a gnoll", "a gnoll pup"]);
    set(&mut app, true, false);
    app.update();
    assert_eq!(shown(&mut app), everyone[..3]);
    set(&mut app, true, true);
    app.update();
    assert_eq!(shown(&mut app), everyone);

    // A spawn no longer drawn loses its name.
    app.world_mut()
        .resource_mut::<crate::entities::NearbyEntities>()
        .rendered
        .remove(&3);
    app.update();
    assert_eq!(
        shown(&mut app),
        [everyone[0], everyone[1], everyone[2], everyone[4]]
    );
}

#[test]
fn first_person_omits_only_the_own_name_at_every_pitch() {
    use eq_client_assets::ui::InstalledClient;
    for client in [
        InstalledClient::Titanium,
        InstalledClient::EqMac,
        InstalledClient::Rof2,
    ] {
        let mut app = app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .installed_client = client;
        let camera = app
            .world_mut()
            .spawn(crate::OrbitCamera {
                focus: Vec3::ZERO,
                radius: 20.0,
                yaw: 0.0,
                pitch: 0.0,
                // A wall pulling chase to the eye is still third person.
                pulled: Some(0.0),
                view: default(),
                look: 0.0,
            })
            .id();
        app.update();
        let everyone = shown(&mut app);
        let others: Vec<_> = everyone
            .iter()
            .filter(|name| !name.starts_with("Example\n"))
            .cloned()
            .collect();
        let other_tags: Vec<_> = app
            .world()
            .resource::<NameTags>()
            .0
            .iter()
            .filter(|(root, _)| !app.world().entity(**root).contains::<crate::Player>())
            .map(|(root, tag)| (*root, *tag))
            .collect();
        for degrees in [-90.0_f32, -45.0, 0.0, 45.0, 90.0] {
            {
                let mut view = app
                    .world_mut()
                    .get_mut::<crate::OrbitCamera>(camera)
                    .unwrap();
                view.look_first_person_for_test();
                view.look = degrees.to_radians();
                view.pitch = view.look;
            }
            app.update();
            assert_eq!(shown(&mut app), others, "{client:?}, pitch {degrees}");
            for (root, tag) in &other_tags {
                assert_eq!(app.world().resource::<NameTags>().0.get(root), Some(tag));
            }
            // Leaving first person recreates the own label with the
            // existing wording/options while keeping every other tag.
            app.world_mut()
                .get_mut::<crate::OrbitCamera>(camera)
                .unwrap()
                .reset_view();
            app.update();
            assert_eq!(shown(&mut app), everyone, "{client:?}, pitch {degrees}");
        }
    }
}

#[test]
fn detaching_from_first_person_keeps_the_own_name_available() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = app();
    crate::keys::testing::install(&mut app);
    crate::keys::testing::bind(
        &mut app,
        crate::keys::Act::FreeCamera,
        crate::keys::Chord::key(KeyCode::F9),
    );
    let everyone = shown(&mut app);
    let mut view = crate::OrbitCamera {
        focus: Vec3::ZERO,
        radius: 20.0,
        yaw: 0.0,
        pitch: 0.0,
        pulled: None,
        view: default(),
        look: 0.0,
    };
    view.look_first_person_for_test();
    let camera = app.world_mut().spawn((view, Transform::default())).id();
    app.update();
    assert!(
        !shown(&mut app)
            .iter()
            .any(|name| name.starts_with("Example\n"))
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::F9);
    app.world_mut()
        .run_system_once(crate::camera::toggle_free)
        .unwrap();
    assert!(
        app.world()
            .entity(camera)
            .contains::<crate::camera::FreeCamera>()
    );
    assert!(
        app.world()
            .get::<crate::OrbitCamera>(camera)
            .unwrap()
            .is_first_person()
    );
    app.update();
    assert_eq!(shown(&mut app), everyone);
}

#[test]
fn a_body_type_the_program_hides_has_no_name_even_to_see_invisible() {
    let mut app = app();
    let mut gnoll = app
        .world()
        .resource::<OnlineState>()
        .world()
        .spawn(3)
        .map(|spawn| spawn.state.clone())
        .unwrap();
    // Above 64 the program's per-spawn update returns early (R44,
    // 0x480409); 11 and 60 are refused as targets but still named.
    for (body_type, named) in [(Some(65), false), (Some(11), true), (None, true)] {
        gnoll.body_type = body_type;
        testing::spawn_entry(
            &mut app.world_mut().resource_mut::<OnlineState>(),
            3,
            gnoll.clone(),
        );
        app.update();
        assert_eq!(
            shown(&mut app).iter().any(|name| name == "a gnoll"),
            named,
            "{body_type:?}"
        );
    }
    gnoll.body_type = Some(67);
    testing::spawn_entry(&mut app.world_mut().resource_mut::<OnlineState>(), 3, gnoll);
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::SightAnswer(Admitted {
            session_id: 1,
            event: SightAnswer::Observer {
                sees_invisible: true,
            },
        })],
    );
    app.update();
    assert!(!shown(&mut app).iter().any(|name| name == "a gnoll"));
    // The QoL fix that shows every spawn shows it too, still refused.
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::ShowInvisible, true);
    app.update();
    assert!(shown(&mut app).iter().any(|name| name == "a gnoll"));
    assert_eq!(
        crate::target::unavailable(app.world().resource::<OnlineState>(), 3),
        Some(eq_client_core::targeting::REFUSED_BY_BODY)
    );
}

#[test]
fn revealed_names_are_marked_without_granting_invisible_targeting() {
    let mut app = app();
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Visibility {
            spawn_id: 3,
            state: eq_client_core::vision::Invisibility::Titanium(1),
        }],
    );
    app.update();
    assert!(
        !shown(&mut app)
            .iter()
            .any(|name| name.contains("a gnoll") && !name.contains("pup"))
    );
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .qol
        .set(eq_client_core::qol::Fix::ShowInvisible, true);
    app.update();
    assert!(shown(&mut app).contains(&"(a gnoll)".to_owned()));
    assert_eq!(
        crate::target::unavailable(app.world().resource::<OnlineState>(), 3),
        Some("This entity is invisible")
    );
    assert!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .spawn(3)
            .unwrap()
            .state
            .invisible
    );
}

#[test]
fn names_take_the_installed_clients_colours() {
    let mut app = app();
    let colour = |app: &mut App, words: &str| {
        app.world_mut()
            .query_filtered::<(&Text, &TextColor), With<NameTag>>()
            .iter(app.world())
            .find(|(text, _)| text.0.starts_with(words))
            .map(|(_, colour)| colour.0)
            .unwrap()
    };
    // Titanium's: players blue, their corpses and creatures teal.
    assert_eq!(colour(&mut app, "Examplar\n"), Color::srgb_u8(61, 107, 220));
    assert_eq!(colour(&mut app, "Examplar's"), Color::srgb_u8(23, 184, 173));
    assert_eq!(colour(&mut app, "a gnoll"), Color::srgb_u8(23, 184, 173));
    // A roleplaying player turns purple.
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::Listing {
            spawn_id: 2,
            change: eq_client_core::listing::ListingChange::Anonymity(
                eq_client_core::listing::Anonymity::Roleplaying,
            ),
        }],
    );
    app.update();
    assert_eq!(colour(&mut app, "Examplar\n"), Color::srgb_u8(133, 72, 156));
    // The Mac-era program uses the same supported categories. Guildmates
    // retain their player colour; corpses and pets are non-players.
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .installed_client = eq_client_assets::ui::InstalledClient::EqMac;
    let mut pet = testing::pet(5, 1);
    pet.name = "Synthetic_pet001".into();
    testing::spawn_entry(&mut app.world_mut().resource_mut::<OnlineState>(), 5, pet);
    app.update();
    assert_eq!(colour(&mut app, "Examplar\n"), Color::srgb_u8(133, 72, 156));
    assert_eq!(colour(&mut app, "Example\n"), Color::srgb_u8(61, 107, 220));
    assert_eq!(colour(&mut app, "Examplar's"), Color::srgb_u8(23, 184, 173));
    assert_eq!(colour(&mut app, "a gnoll"), Color::srgb_u8(23, 184, 173));
    assert_eq!(
        colour(&mut app, "Synthetic pet"),
        Color::srgb_u8(23, 184, 173)
    );
}

#[test]
fn a_name_behind_zone_geometry_hides_with_its_body() {
    let mut app = app();
    // A camera looking down -Z from behind everyone, onto an 800 by 600
    // window.
    let mut camera = Camera::default();
    camera.computed.clip_from_view =
        bevy::math::proj::perspective_infinite_reverse(std::f32::consts::FRAC_PI_4, 4.0 / 3.0, 0.1);
    camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
        physical_size: UVec2::new(800, 600),
        scale_factor: 1.0,
    });
    app.world_mut().spawn((
        camera,
        Transform::from_xyz(0.0, 3.6, 20.0).looking_at(Vec3::new(0.0, 3.6, 0.0), Vec3::Y),
        crate::OrbitCamera {
            focus: Vec3::ZERO,
            radius: 20.0,
            yaw: 0.0,
            pitch: 0.0,
            pulled: None,
            view: default(),
            look: 0.0,
        },
    ));
    // The gnoll stands behind a wall; everyone else in the open.
    let gnoll = app
        .world()
        .resource::<crate::entities::NearbyEntities>()
        .rendered[&3];
    *app.world_mut().get_mut::<Transform>(gnoll).unwrap() = Transform::from_xyz(0.0, 0.0, -10.0);
    let wall = |z: f32| {
        let corner = |x: f32, y: f32| [x, y, z];
        [
            [corner(-5.0, -10.0), corner(5.0, -10.0), corner(5.0, 10.0)],
            [corner(-5.0, -10.0), corner(5.0, 10.0), corner(-5.0, 10.0)],
        ]
    };
    app.insert_resource(crate::Collision(Some(
        eq_client_core::movement::CollisionWorld::new(wall(-5.0)).unwrap(),
    )));
    let visible = |app: &mut App| {
        let mut tags: Vec<(String, bool)> = app
            .world_mut()
            .query_filtered::<(&Text, &Visibility), With<NameTag>>()
            .iter(app.world())
            .map(|(text, visibility)| (text.0.clone(), *visibility == Visibility::Inherited))
            .collect();
        tags.sort();
        tags
    };
    app.update();
    let shown = visible(&mut app);
    assert!(
        shown
            .iter()
            .all(|(words, shown)| *shown == (words != "a gnoll")),
        "{shown:?}"
    );
    // Without the zone's geometry, nothing stands in the way.
    app.insert_resource(crate::Collision(None));
    app.update();
    let shown = visible(&mut app);
    assert!(shown.iter().all(|(_, shown)| *shown), "{shown:?}");
    // With the far plane 25 deep, the gnoll 30 deep is past it, where
    // its model is left out, and so is its name; the rest, 20 deep, show.
    let camera = app
        .world_mut()
        .query_filtered::<Entity, With<crate::OrbitCamera>>()
        .single(app.world())
        .unwrap();
    app.world_mut()
        .entity_mut(camera)
        .insert(Projection::Perspective(PerspectiveProjection {
            far: 25.0,
            ..default()
        }));
    app.update();
    let shown = visible(&mut app);
    assert!(
        shown
            .iter()
            .all(|(words, shown)| *shown == (words != "a gnoll")),
        "{shown:?}"
    );
}

#[test]
fn show_names_and_new_last_names_reword_players() {
    let mut app = app();
    testing::news(
        &mut app.world_mut().resource_mut::<OnlineState>(),
        [WorldEvent::LastName {
            name: "Examplar".into(),
            last_name: "Exemplum".into(),
        }],
    );
    app.update();
    assert_eq!(shown(&mut app)[0], "Examplar Exemplum\n<Example Guild>");
    let ask = |app: &mut App, input: &str| {
        let mut chat = app.world_mut().resource_mut::<crate::chat::ChatState>();
        crate::chat::client_request(input, &mut chat)
    };
    assert_eq!(ask(&mut app, "/shownames 1"), Some(Ok(())));
    app.update();
    assert_eq!(
        shown(&mut app),
        [
            "Examplar",
            "Examplar's corpse",
            "Example",
            "a gnoll",
            "a gnoll pup"
        ]
    );
    let options = app.world().resource::<crate::options::OptionsState>();
    assert_eq!(options.options.show_names, ShowNames::First);
    // Off hides players and their corpses alone.
    assert_eq!(ask(&mut app, "/shownames off"), Some(Ok(())));
    app.update();
    assert_eq!(shown(&mut app), ["a gnoll", "a gnoll pup"]);
    // A level the client cannot read gets the usage line.
    assert_eq!(ask(&mut app, "/shownames 9"), Some(Ok(())));
    app.update();
    let chat = app.world().resource::<crate::chat::ChatState>();
    let said: Vec<String> = chat
        .history
        .lines(eq_client_core::chat::ChatTab::All)
        .into_iter()
        .map(|(_, line)| line.message.text.clone())
        .collect();
    for line in [
        ShowNames::First.announcement().1,
        ShowNames::Off.announcement().1,
        eq_client_core::names::SHOW_NAMES_USAGE_TEXT,
    ] {
        assert!(said.contains(&line.to_owned()), "{said:?}");
    }
}
