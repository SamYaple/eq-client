use super::*;
use crate::keys::Holder;
use eq_client_core::{CharacterChoice, WorldEvent, creation::Rules};
use std::sync::mpsc::{Receiver, sync_channel};

pub(super) fn setup() -> (Editor, OnlineState, Outbox, Receiver<ClientCommand>) {
    let mut online = OnlineState::new(true);
    online.selection = Some(Selection::new(7, vec![]).with_creation(Some(Rules::EqMac)));
    let mut editor = Editor::default();
    editor.open(online.selection.as_ref().unwrap(), online.world());
    let form = editor.form.as_mut().unwrap();
    form.draft.name = "testhero".into();
    form.draft.allocate();
    let (tx, rx) = sync_channel(1);
    (editor, online, Outbox::new(Some(tx)), rx)
}

#[test]
fn offline_face_preview_shows_the_portrait_without_a_page_change() {
    use crate::creation_preview::{Figure, Preview};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::{camera::RenderTarget, mesh::skinning::SkinnedMeshInverseBindposes};
    use eq_client_world::staged::StoreNames;

    let (_, mut online, outbox, rx) = setup();
    online.selection = Some(Selection::new(1, vec![]).with_creation(Some(Rules::Classic)));
    let mut draft = Draft::new(Rules::Classic, None, 0);
    draft.name = "Testhero".into();
    draft.character.face = 1;
    let mut app = crate::testing::app();
    app.init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .insert_resource(online)
        .insert_resource(outbox)
        .insert_resource(Editor::default())
        .add_systems(Update, present.in_set(crate::Stage::Input));
    crate::creation_preview::register(&mut app);
    let _news = crate::preview::install(
        &mut app,
        crate::Preview {
            creation: Some(draft.clone()),
            ..default()
        },
    )
    .unwrap();

    app.update();
    // Complete just the archive load with a small model. Keep the production
    // camera, mesh preparation, form, and portrait binding.
    let stages = app
        .world_mut()
        .run_system_once(|names: StoreNames| names.stages())
        .unwrap();
    app.world_mut()
        .resource_mut::<Preview>()
        .stage_portrait(&draft.character, &stages);
    app.update();
    let world = app.world_mut();
    let preview = world.resource::<Preview>();
    assert!(
        preview.close && preview.status.is_empty(),
        "{}",
        preview.status
    );
    let image = preview.image.clone();
    assert_ne!(image, Handle::default());
    assert_eq!(world.query::<&Figure>().iter(world).count(), 1);
    assert!(
        world
            .query::<(&Camera, &RenderTarget)>()
            .iter(world)
            .any(|(camera, target)| {
                camera.is_active
                    && matches!(target, RenderTarget::Image(handle) if handle.handle == image)
            })
    );
    assert_eq!(
        world
            .query::<&ImageNode>()
            .iter(world)
            .filter(|node| node.image == image)
            .count(),
        1
    );
    let form = world.resource::<Editor>().form.as_ref().unwrap();
    assert_eq!(form.draft.character.face, 1);
    assert_eq!(form.page, 1);
    assert!(!form.typing);
    assert!(rx.try_recv().is_err());
}

#[test]
fn name_generation_obeys_policy_and_never_creates_a_character() {
    let (mut editor, mut online, outbox, rx) = setup();
    let form = editor.form.as_mut().unwrap();
    form.generate(1, &online, &outbox);
    assert_ne!(form.draft.name, "testhero");
    assert!(form.generating.is_none());
    assert!(rx.try_recv().is_err());
    form.draft.rules = Rules::Titanium;
    form.generate(2, &online, &outbox);
    form.generate(3, &online, &outbox);
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::GenerateName {
            selection_id: 7,
            request_id: 2,
            race: 1,
            gender: 0
        }
    ));
    assert!(rx.try_recv().is_err());
    crate::online::testing::news(
        &mut online,
        [WorldEvent::NameSuggestion {
            selection_id: 7,
            request_id: 1,
            name: Some("Stalehero".into()),
        }],
    );
    editor.refresh(&mut online);
    assert_eq!(editor.form.as_ref().unwrap().generating, Some(2));
    crate::online::testing::news(
        &mut online,
        [WorldEvent::NameSuggestion {
            selection_id: 7,
            request_id: 2,
            name: Some("Freshhero".into()),
        }],
    );
    editor.refresh(&mut online);
    let form = editor.form.as_mut().unwrap();
    assert_eq!(form.draft.name, "Freshhero");
    assert!(form.generating.is_none());
    form.generate(4, &online, &outbox);
    rx.try_recv().unwrap();
    form.submit(&online, &outbox);
    assert!(
        matches!(rx.try_recv().unwrap(), ClientCommand::CreateCharacter { character, .. } if character.name == "Freshhero")
    );
    crate::online::testing::news(
        &mut online,
        [WorldEvent::NameSuggestion {
            selection_id: 7,
            request_id: 4,
            name: Some("Latehero".into()),
        }],
    );
    editor.refresh(&mut online);
    assert_eq!(editor.form.as_ref().unwrap().draft.name, "Freshhero");
}

#[test]
fn a_disabled_generator_and_full_queue_preserve_the_players_name() {
    let (mut editor, online, outbox, rx) = setup();
    let form = editor.form.as_mut().unwrap();
    form.generator_enabled = false;
    form.generate(1, &online, &outbox);
    assert_eq!(form.draft.name, "testhero");
    form.generator_enabled = true;
    form.draft.rules = Rules::Classic;
    form.generate(2, &online, &outbox);
    form.generating = None; // Manual editing cancels attribution of the reply.
    form.draft.name = "Chosenhero".into();
    form.generate(3, &online, &outbox);
    assert!(form.generating.is_none());
    assert_eq!(form.draft.name, "Chosenhero");
    assert!(rx.try_recv().is_ok());
    form.generate(4, &online, &outbox);
    assert_eq!(form.generating, Some(4));
}

#[test]
fn submit_once_refusal_keeps_the_draft_and_retry_uses_the_same_list() {
    let (mut editor, mut online, outbox, rx) = setup();
    let form = editor.form.as_mut().unwrap();
    let draft = form.draft.clone();
    form.submit(&online, &outbox);
    form.submit(&online, &outbox);
    let sent = rx.try_recv().unwrap();
    assert!(
        matches!(&sent, ClientCommand::CreateCharacter { selection_id: 7, character } if character.name == "Testhero")
    );
    assert!(rx.try_recv().is_err());
    crate::online::testing::news(
        &mut online,
        [WorldEvent::CharacterCreation {
            name: "Testhero".into(),
            outcome: CreationOutcome::NameRefused,
        }],
    );
    editor.refresh(&mut online);
    let form = editor.form.as_mut().unwrap();
    assert!(form.pending.is_none());
    assert_eq!(form.draft, draft);
    assert_ne!(form.message, "");
    form.submit(&online, &outbox);
    assert_eq!(rx.try_recv().unwrap(), sent);
    // The old refusal cannot reject the newly submitted attempt.
    editor.refresh(&mut online);
    assert!(editor.form.as_ref().unwrap().pending.is_some());
}

#[test]
fn a_full_queue_leaves_the_form_editable_and_retryable() {
    let (mut editor, online, _, _) = setup();
    let (tx, rx) = sync_channel(1);
    tx.try_send(ClientCommand::SelectCharacter {
        selection_id: 6,
        slot: 0,
        player_trade: eq_client_core::exchange::PlayerTrade::Everyone,
    })
    .unwrap();
    let outbox = Outbox::new(Some(tx));
    let form = editor.form.as_mut().unwrap();
    form.submit(&online, &outbox);
    assert!(form.pending.is_none());
    assert_ne!(form.message, "");
    rx.try_recv().unwrap();
    form.submit(&online, &outbox);
    assert!(form.pending.is_some());
    assert!(matches!(
        rx.try_recv().unwrap(),
        ClientCommand::CreateCharacter {
            selection_id: 7,
            ..
        }
    ));
}

#[test]
fn success_requires_the_new_list_and_selects_without_entering() {
    let (mut editor, mut online, outbox, rx) = setup();
    editor.form.as_mut().unwrap().submit(&online, &outbox);
    rx.try_recv().unwrap();
    crate::online::testing::news(
        &mut online,
        [WorldEvent::CharacterCreation {
            name: "Testhero".into(),
            outcome: CreationOutcome::Created,
        }],
    );
    editor.refresh(&mut online);
    assert!(editor.active());
    online.selection = Some(
        Selection::new(
            8,
            vec![CharacterChoice {
                slot: 4,
                name: "Testhero".into(),
                level: Some(1),
                zone_id: Some(1),
                look: None,
            }],
        )
        .with_creation(Some(Rules::EqMac)),
    );
    editor.refresh(&mut online);
    assert!(!editor.active());
    let selection = online.selection.as_ref().unwrap();
    assert_eq!(selection.chosen(), Some(4));
    assert!(!selection.entering());
    assert!(rx.try_recv().is_err());
}

#[test]
fn stale_list_and_disconnection_close_the_form_without_sending() {
    let (mut editor, mut online, outbox, rx) = setup();
    online.selection = Some(Selection::new(8, vec![]).with_creation(Some(Rules::EqMac)));
    editor.form.as_mut().unwrap().submit(&online, &outbox);
    assert!(rx.try_recv().is_err());
    editor.refresh(&mut online);
    assert!(!editor.active());
    editor.open(online.selection.as_ref().unwrap(), online.world());
    online.selection = None;
    editor.refresh(&mut online);
    assert!(!editor.active());
}

#[test]
fn full_or_unsupported_character_lists_cannot_open_creation() {
    let mut editor = Editor::default();
    let world = ClientWorld::default();
    editor.open(&Selection::new(1, vec![]), &world);
    assert!(!editor.active());
    let characters = (0..8)
        .map(|slot| CharacterChoice {
            slot,
            name: format!("Example{slot}"),
            level: Some(1),
            zone_id: None,
            look: None,
        })
        .collect();
    editor.open(
        &Selection::new(1, characters).with_creation(Some(Rules::Titanium)),
        &world,
    );
    assert!(!editor.active());
}

#[test]
fn typing_is_claimed_and_enter_visits_review_before_submitting() {
    let (mut editor, online, outbox, rx) = setup();
    editor.form.as_mut().unwrap().draft.name.clear();
    let mut app = crate::testing::app();
    app.init_resource::<crate::creation_preview::Preview>();
    app.insert_resource(editor)
        .insert_resource(online)
        .insert_resource(outbox)
        .add_message::<KeyboardInput>()
        .add_systems(Update, (claim, input, present).chain());
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .set(Holder::Script, true);
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::KeyX,
        logical_key: Key::Character("x".into()),
        state: bevy::input::ButtonState::Pressed,
        text: Some("x".into()),
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
    assert_eq!(
        app.world()
            .resource::<Editor>()
            .form
            .as_ref()
            .unwrap()
            .draft
            .name,
        ""
    );
    app.world_mut()
        .resource_mut::<crate::keys::Typing>()
        .set(Holder::Script, false);
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::KeyN,
        logical_key: Key::Character("newhero".into()),
        state: bevy::input::ButtonState::Pressed,
        text: Some("newhero".into()),
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
    assert_eq!(
        app.world()
            .resource::<Editor>()
            .form
            .as_ref()
            .unwrap()
            .draft
            .name,
        "newhero"
    );
    assert!(
        app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::CharacterCreate)
    );
    for page in [1, 2, 3] {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert_eq!(
            app.world().resource::<Editor>().form.as_ref().unwrap().page,
            page
        );
        assert!(rx.try_recv().is_err());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.update();
    assert!(
        matches!(rx.try_recv().unwrap(), ClientCommand::CreateCharacter { character, .. } if character.name == "Newhero")
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    assert!(
        app.world().resource::<Editor>().active(),
        "a sent creation cannot be cancelled locally"
    );
}

#[test]
fn escape_cancels_locally_and_keeps_the_frame_claimed() {
    let (editor, online, outbox, rx) = setup();
    let mut app = crate::testing::app();
    app.init_resource::<crate::creation_preview::Preview>();
    app.insert_resource(editor)
        .insert_resource(online)
        .insert_resource(outbox)
        .add_message::<KeyboardInput>()
        .add_systems(Update, (claim, input, present).chain());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    assert!(!app.world().resource::<Editor>().active());
    assert!(
        app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::CharacterCreate)
    );
    assert!(rx.try_recv().is_err());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.update();
    assert!(
        !app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::CharacterCreate)
    );
}
