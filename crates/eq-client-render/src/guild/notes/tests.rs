use super::super::management::tests::{member, online, queue};
use super::*;
use crate::keys::Holder;
use crate::online::testing;
use eq_client_core::{WorldEvent, guild::GuildUpdate, listing::GuildRank};

fn selection(world: &ClientWorld) -> Selection {
    Selection::new(world, "Namedmember").unwrap()
}

#[test]
fn guild_public_note_request_waits_for_received_row_and_rechecks_rank_and_selection() {
    let (outbox, rx) = queue();
    for rank in [
        GuildRank::Leader,
        GuildRank::Officer,
        GuildRank::Member,
        GuildRank::Other(17),
    ] {
        let mut online = online(rank, GuildRank::Member);
        let selected = selection(online.world());
        let mut state = State::default();
        state.select(online.world(), Some(&selected));
        "Ready".clone_into(&mut state.editor.public);
        state.save(Field::Public, online.world(), &outbox, Instant::now());
        if matches!(rank, GuildRank::Officer | GuildRank::Leader) {
            let ClientCommand::Guild(command) = rx.try_recv().unwrap() else {
                panic!("expected guild update");
            };
            assert_eq!(
                command.command,
                GuildCommand::SetPublicNote {
                    guild_id: 3,
                    name: "Namedmember".into(),
                    note: "Ready".into()
                }
            );
            assert_eq!(online.world().guild_member_note("Namedmember"), Some(""));
            testing::news(
                &mut online,
                [WorldEvent::Guild(GuildUpdate::MemberNote {
                    guild_id: 3,
                    name: "Namedmember".into(),
                    note: "Received".into(),
                })],
            );
            state.select(online.world(), Some(&selected));
            assert_eq!(state.editor.public, "Received");
        }
        assert!(rx.try_recv().is_err());
        testing::news(
            &mut online,
            [WorldEvent::Guild(GuildUpdate::Members(vec![]))],
        );
        state.save(Field::Public, online.world(), &outbox, Instant::now());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn guild_personal_note_and_offline_filter_survive_restart_only_in_the_viewing_profile() {
    let mut online = online(GuildRank::Member, GuildRank::Officer);
    testing::news(
        &mut online,
        [WorldEvent::WorldName {
            short_name: "First".into(),
        }],
    );
    testing::news(
        &mut online,
        [WorldEvent::Guild(GuildUpdate::Members(vec![member(
            "Namedmember",
            GuildRank::Officer,
        )]))],
    );
    let selected = selection(online.world());
    let dir = std::env::temp_dir().join(format!("eq-guild-notes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let settings = crate::ViewerSettings(crate::ViewerConfig {
        settings_directory: Some(dir.clone()),
        ..default()
    });
    let now = Instant::now();
    let (outbox, rx) = queue();
    let mut state = State::default();
    state.follow(online.world(), &settings, now);
    state.select(online.world(), Some(&selected));
    "Only mine".clone_into(&mut state.editor.personal);
    state.show_offline = false;
    state.save(Field::Personal, online.world(), &outbox, now);
    let mut loaded = State::default();
    loaded.follow(online.world(), &settings, now);
    loaded.select(online.world(), Some(&selected));
    assert_eq!(loaded.editor.personal, "Only mine");
    assert!(!loaded.show_offline());
    assert!(rx.try_recv().is_err());
    testing::news(
        &mut online,
        [WorldEvent::WorldName {
            short_name: "Second".into(),
        }],
    );
    loaded.follow(online.world(), &settings, now);
    assert!(loaded.show_offline());
    assert_eq!(loaded.personal, BTreeMap::new());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn guild_note_controls_use_the_same_window_ids_in_both_layouts() {
    let mut app = App::new();
    app.add_systems(Startup, |mut commands: Commands| {
        commands
            .spawn_empty()
            .with_children(|frame| controls(frame, 640., 400.));
    });
    app.update();
    let mut ids: Vec<_> = app
        .world_mut()
        .query::<&crate::skinned::SkinId>()
        .iter(app.world())
        .map(|button| button.id.clone())
        .collect();
    ids.sort();
    assert_eq!(
        ids,
        [
            "PersonalInput",
            "PublicInput",
            "ShowOfflineButton",
            "UpdatePersonalButton",
            "UpdatePublicButton"
        ]
    );
}

#[test]
fn guild_public_field_uses_the_normal_click_text_and_update_routes() {
    use crate::clicks::testing::click;
    use eq_client_core::stamp::Stamped;
    let mut app = crate::testing::app();
    let online = online(GuildRank::Officer, GuildRank::Member);
    let mut managed = management::State::default();
    managed.selected = Some(selection(online.world()));
    let (outbox, rx) = queue();
    app.insert_resource(online)
        .insert_resource(managed)
        .insert_resource(outbox)
        .add_message::<KeyboardInput>()
        .add_systems(
            Update,
            (
                super::super::roster::window,
                update,
                crate::spellbook::search::focus,
                focus,
                crate::spellbook::search::capture,
                edit,
            )
                .chain(),
        );
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Guild);
    app.update();
    let button = |app: &mut App, name: &str| {
        let world = app.world_mut();
        world
            .query::<(Entity, &crate::skinned::SkinId)>()
            .iter(world)
            .find(|(_, button)| button.window == WindowId::Guild && button.id == name)
            .unwrap()
            .0
    };
    let field = button(&mut app, "PublicInput");
    click(&mut app, field);
    assert!(app.world().resource::<Typing>().has(Holder::GuildNote));
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::Slash,
        logical_key: Key::Character("/".into()),
        text: Some("/".into()),
        repeat: false,
        state: bevy::input::ButtonState::Pressed,
        window: Entity::PLACEHOLDER,
    });
    app.update();
    assert_eq!(app.world().resource::<State>().editor.public, "/");
    assert!(rx.try_recv().is_err());
    let save = button(&mut app, "UpdatePublicButton");
    click(&mut app, save);
    assert!(
        matches!(rx.try_recv(),Ok(ClientCommand::Guild(Stamped{command:GuildCommand::SetPublicNote{ref name,ref note,..},..})) if name=="Namedmember" && note=="/")
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn public_note_needs_a_positive_rank_on_the_viewers_own_roster_row() {
    let (outbox, rx) = queue();
    for row in [
        None,
        Some(GuildRank::Member),
        Some(GuildRank::Other(9)),
        Some(GuildRank::Leader),
    ] {
        let mut online = online(GuildRank::Officer, GuildRank::Member);
        let mut members = vec![member("Namedmember", GuildRank::Member)];
        if let Some(rank) = row {
            members.push(member("EXAMPLE", rank));
        }
        testing::news(
            &mut online,
            [WorldEvent::Guild(GuildUpdate::Members(members))],
        );
        let mut state = State::default();
        state.select(online.world(), Some(&selection(online.world())));
        state.save(Field::Public, online.world(), &outbox, Instant::now());
        assert_eq!(rx.try_recv().is_ok(), row == Some(GuildRank::Leader));
    }
}
