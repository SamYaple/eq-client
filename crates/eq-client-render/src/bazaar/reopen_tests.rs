//! Scheduled window routing, numeric drafts and request state stay separate.
use super::*;
use crate::keys::Holder;
use crate::{clicks::testing::click, real_clock::TestNow};
use bevy::{
    input::{ButtonState, keyboard::Key},
    window::PrimaryWindow,
};
use eq_client_core::{ClientCommand, world::BazaarStatus};
use std::sync::mpsc::{Receiver, sync_channel};

const NUMBERS: [Field; 4] = [
    Field::MinPrice,
    Field::MaxPrice,
    Field::MinLevel,
    Field::MaxLevel,
];

fn fixture() -> (App, Receiver<ClientCommand>) {
    let now = Instant::now();
    let mut app = crate::testing::app();
    let (sender, received) = sync_channel(16);
    let mut outbox = Outbox::new(Some(sender));
    outbox.set_test_time(now);
    app.insert_resource(super::tests::online(now))
        .insert_resource(outbox)
        .insert_resource(TestNow(now))
        .init_resource::<bevy::text::FontCx>()
        .init_resource::<bevy::text::LayoutCx>()
        .init_resource::<bevy::clipboard::Clipboard>()
        .add_message::<KeyboardInput>();
    crate::systems::configure_stages(&mut app);
    install(&mut app);
    // Keep frame creation, deferred skin updates and disabled-state painting in
    // the same presentation order as the normal viewer and skin fixtures.
    app.add_systems(
        Update,
        (
            crate::skinned::apply,
            crate::readouts::show,
            crate::skinned::drop_downs,
            crate::skinned::open_lists,
            crate::skinned::show_choices,
            crate::skinned::stand,
            crate::skinned::buttons,
        )
            .chain()
            .after(view::window)
            .in_set(crate::Stage::Present),
    );
    app.add_systems(
        Update,
        crate::chat::input.in_set(crate::keys::Keyboard::Line),
    );
    app.add_systems(
        Update,
        (crate::escape_route::route, crate::windows::toggle)
            .chain()
            .in_set(crate::Stage::Route),
    );
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::BazaarSearch);
    app.update();
    app.update();
    (app, received)
}

fn drafts(app: &mut App) {
    let world = app.world_mut();
    let online = world.remove_resource::<OnlineState>().unwrap();
    let mut form = world.resource_mut::<Form>();
    *form.words_mut(Field::Name) = "Synthetic".into();
    for (field, text) in NUMBERS.into_iter().zip(["12", "345", "7", "49"]) {
        *form.words_mut(field) = text.into();
    }
    form.open_choices(Filter::Class, online.world(), None);
    assert!(form.choose(Filter::Class, 1, online.world()));
    form.open_choices(Filter::Trader, online.world(), None);
    assert!(form.choose(Filter::Trader, 1, online.world()));
    world.insert_resource(online);
    app.update();
}

fn numbers(app: &App) -> [String; 4] {
    NUMBERS.map(|field| app.world().resource::<Form>().words(field).to_owned())
}

fn defaults(app: &App) {
    assert_eq!(numbers(app), ["0", "", "1", "70"].map(str::to_owned));
}

fn displayed(app: &App) -> bool {
    app.world()
        .resource::<Shown>()
        .displayed(WindowId::BazaarSearch)
}

fn slash(app: &mut App) {
    assert!(
        crate::chat::commands::testing::request_in(app, "/bazaar")
            .unwrap()
            .is_ok()
    );
    app.update();
}

fn key(app: &mut App, code: KeyCode, logical_key: Key, alt: bool) {
    key_repeat(app, code, logical_key, alt, false);
}

fn key_repeat(app: &mut App, code: KeyCode, logical_key: Key, alt: bool, repeat: bool) {
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        if alt {
            keys.press(KeyCode::AltLeft);
        }
        keys.press(code);
    }
    app.world_mut().write_message(KeyboardInput {
        key_code: code,
        text: match &logical_key {
            Key::Character(text) => Some(text.clone()),
            _ => None,
        },
        logical_key,
        state: ButtonState::Pressed,
        repeat,
        window,
    });
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
}

#[test]
fn bazaar_escape_and_slash_reopen_reset_only_numeric_drafts_without_sending() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    let before = app.world().resource::<Form>().criteria().unwrap();
    key(&mut app, KeyCode::Escape, Key::Escape, false);
    assert!(!displayed(&app));
    assert_eq!(
        *app.world().resource::<crate::escape::Escape>(),
        crate::escape::Escape::Close(WindowId::BazaarSearch)
    );
    slash(&mut app);
    assert!(displayed(&app));
    defaults(&app);
    let after = app.world().resource::<Form>().criteria().unwrap();
    assert_eq!(after.name, before.name);
    assert_eq!(after.class, before.class);
    assert_eq!(after.trader, before.trader);
    assert_eq!(after.item_type, before.item_type);
    assert_eq!(after.race, before.race);
    assert_eq!(after.stat, before.stat);
    assert_eq!(after.slot, before.slot);
    assert_eq!(after.max_platinum, None);
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_ordinary_toggle_reopen_resets_numbers_but_visible_slash_preserves_them() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    let edited = numbers(&app);
    slash(&mut app);
    assert_eq!(numbers(&app), edited);
    key(&mut app, KeyCode::KeyA, Key::Character("a".into()), true);
    assert!(!displayed(&app));
    key(&mut app, KeyCode::KeyA, Key::Character("a".into()), true);
    assert!(displayed(&app));
    defaults(&app);
    assert_eq!(
        app.world().resource::<Form>().words(Field::Name),
        "Synthetic"
    );
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_reopen_does_not_complete_retry_or_clear_a_pending_request() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    let query = app
        .world_mut()
        .query::<(Entity, &Action)>()
        .iter(app.world())
        .find_map(|(entity, action)| (*action == Action::Query).then_some(entity))
        .unwrap();
    click(&mut app, query);
    assert!(matches!(received.try_recv().unwrap(),
        ClientCommand::Bazaar(request) if matches!(request.command, BazaarCommand::Search { .. })
    ));
    key(&mut app, KeyCode::Escape, Key::Escape, false);
    slash(&mut app);
    defaults(&app);
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .bazaar()
            .status(),
        BazaarStatus::Waiting
    );
    let query = app
        .world_mut()
        .query::<(Entity, &Action)>()
        .iter(app.world())
        .find_map(|(entity, action)| (*action == Action::Query).then_some(entity))
        .unwrap();
    assert!(app.world().get::<Greyed>(query).is_some());
    click(&mut app, query);
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_reopen_replaces_old_editor_text_without_resetting_on_frame_rebuild() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    let old = numbers(&app);
    let frame = app
        .world_mut()
        .query_filtered::<Entity, With<view::Frame>>()
        .single(app.world())
        .unwrap();
    app.world_mut().entity_mut(frame).despawn();
    app.update();
    app.update();
    assert_eq!(numbers(&app), old);
    key(&mut app, KeyCode::Escape, Key::Escape, false);
    slash(&mut app);
    app.update();
    for field in NUMBERS {
        let expected = app.world().resource::<Form>().words(field).to_owned();
        let actual: Vec<_> = app
            .world_mut()
            .query::<(&Words, &bevy::text::EditableText)>()
            .iter(app.world())
            .filter(|(words, _)| words.0 == field)
            .map(|(_, edit)| edit.value().to_string())
            .collect();
        assert_eq!(actual, [expected], "{field:?}");
    }
    defaults(&app);
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_unavailable_open_does_not_reset_drafts_until_a_successful_show() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    let old = numbers(&app);
    app.world_mut()
        .resource_mut::<Shown>()
        .available(WindowId::BazaarSearch, false);
    app.update();
    slash(&mut app);
    assert!(!displayed(&app));
    assert_eq!(numbers(&app), old);
    app.world_mut()
        .resource_mut::<Shown>()
        .available(WindowId::BazaarSearch, true);
    app.update();
    assert!(displayed(&app));
    defaults(&app);
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_first_escape_only_blurs_the_editor_then_a_later_reopen_resets_numbers() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    let field = app
        .world_mut()
        .query::<(Entity, &Field)>()
        .iter(app.world())
        .find_map(|(entity, field)| (*field == Field::MinPrice).then_some(entity))
        .unwrap();
    click(&mut app, field);
    assert_eq!(
        app.world().resource::<Form>().editing,
        Some(Field::MinPrice)
    );
    let old = numbers(&app);
    key(&mut app, KeyCode::Escape, Key::Escape, false);
    assert!(displayed(&app));
    assert!(app.world().resource::<Typing>().escape_taken());
    assert_eq!(numbers(&app), old);
    key(&mut app, KeyCode::Escape, Key::Escape, false);
    assert!(!displayed(&app));
    slash(&mut app);
    defaults(&app);
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_late_close_then_next_frame_toggle_does_not_keep_old_numeric_drafts() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    // A close box runs after input. Reopen with a real key before another
    // settled hidden frame, rather than giving the observer an extra update.
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::BazaarSearch);
    key(&mut app, KeyCode::KeyA, Key::Character("a".into()), true);
    assert!(displayed(&app));
    defaults(&app);
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_escape_and_toggle_in_one_frame_still_initialize_the_reopened_form() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    key(&mut app, KeyCode::KeyA, Key::Character("a".into()), true);
    assert_eq!(
        *app.world().resource::<crate::escape::Escape>(),
        crate::escape::Escape::Close(WindowId::BazaarSearch)
    );
    assert!(displayed(&app));
    defaults(&app);
    assert!(received.try_recv().is_err());
}

fn focus_field(app: &mut App, wanted: Field) {
    let field = app
        .world_mut()
        .query::<(Entity, &Field)>()
        .iter(app.world())
        .find_map(|(entity, field)| (*field == wanted).then_some(entity))
        .unwrap();
    click(app, field);
    assert_eq!(app.world().resource::<Form>().editing, Some(wanted));
    assert!(app.world().resource::<Typing>().has(Holder::Bazaar));
    assert!(!app.world().resource::<Typing>().gameplay_available());
    assert!(!app.world().resource::<Typing>().only_chat_line());
}

#[test]
fn bazaar_editor_enter_submits_once_without_opening_or_submitting_chat() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    focus_field(&mut app, Field::Name);
    key(&mut app, KeyCode::Enter, Key::Enter, false);
    assert!(displayed(&app));
    assert!(!app.world().resource::<Typing>().composing);
    assert!(app.world().resource::<Typing>().has(Holder::Bazaar));
    assert!(matches!(received.try_recv().unwrap(),
        ClientCommand::Bazaar(request) if matches!(request.command, BazaarCommand::Search { .. })
    ));
    assert!(received.try_recv().is_err());
    key_repeat(&mut app, KeyCode::Enter, Key::Enter, false, true);
    assert!(!app.world().resource::<Typing>().composing);
    assert!(received.try_recv().is_err());
    key(&mut app, KeyCode::Escape, Key::Escape, false);
    assert!(displayed(&app));
    assert_eq!(app.world().resource::<Form>().editing, None);
    key(&mut app, KeyCode::Escape, Key::Escape, false);
    assert!(!displayed(&app));
    slash(&mut app);
    defaults(&app);
    assert_eq!(
        app.world()
            .resource::<OnlineState>()
            .world()
            .bazaar()
            .status(),
        BazaarStatus::Waiting
    );
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_editor_typed_slash_stays_in_the_name_instead_of_opening_chat() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    focus_field(&mut app, Field::Name);
    key(&mut app, KeyCode::Slash, Key::Character("/".into()), false);
    assert!(
        app.world()
            .resource::<Form>()
            .words(Field::Name)
            .contains('/')
    );
    assert!(!app.world().resource::<Typing>().composing);
    assert_eq!(app.world().resource::<Form>().editing, Some(Field::Name));
    assert!(displayed(&app));
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_numeric_editor_rejects_typed_slash_without_giving_it_to_chat() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    focus_field(&mut app, Field::MinPrice);
    let before = numbers(&app);
    key(&mut app, KeyCode::Slash, Key::Character("/".into()), false);
    assert_eq!(numbers(&app), before);
    assert!(!app.world().resource::<Typing>().composing);
    assert_eq!(
        app.world().resource::<Form>().editing,
        Some(Field::MinPrice)
    );
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_editor_blur_does_not_keep_escape_or_keys_on_a_later_chat_frame() {
    for (code, logical) in [
        (KeyCode::Enter, Key::Enter),
        (KeyCode::Slash, Key::Character("/".into())),
    ] {
        let (mut app, received) = fixture();
        drafts(&mut app);
        focus_field(&mut app, Field::Name);
        let name = app.world().resource::<Form>().words(Field::Name).to_owned();
        key(&mut app, KeyCode::Escape, Key::Escape, false);
        assert!(displayed(&app));
        assert!(app.world().resource::<Typing>().escape_taken());
        assert!(!app.world().resource::<Typing>().has(Holder::Bazaar));
        app.update();
        assert!(!app.world().resource::<Typing>().escape_taken());
        key(&mut app, code, logical, false);
        assert!(app.world().resource::<Typing>().composing);
        assert!(displayed(&app));
        assert_eq!(app.world().resource::<Form>().words(Field::Name), name);
        assert!(received.try_recv().is_err());
    }
}

#[test]
fn bazaar_editor_hidden_before_chat_cannot_leave_a_stale_escape_claim() {
    let (mut app, received) = fixture();
    drafts(&mut app);
    focus_field(&mut app, Field::Name);
    key(&mut app, KeyCode::Escape, Key::Escape, false);
    assert!(displayed(&app));
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::BazaarSearch);
    app.update();
    assert!(!app.world().resource::<Typing>().has(Holder::Bazaar));
    assert!(!app.world().resource::<Typing>().escape_taken());
    key(&mut app, KeyCode::Enter, Key::Enter, false);
    assert!(app.world().resource::<Typing>().composing);
    assert!(received.try_recv().is_err());
}
