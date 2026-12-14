use super::*;
use crate::keys::Holder;
use crate::{
    clicks::testing::click,
    online::testing::{admit, player},
};
use eq_client_core::{ClientCommand, who::WhoCommand};
use std::sync::mpsc::{Receiver, sync_channel};

fn app() -> (App, Receiver<ClientCommand>) {
    let mut app = crate::testing::app();
    let (sender, received) = sync_channel(8);
    let mut online = OnlineState::new(true);
    admit(&mut online, 11, player(12));
    app.insert_resource(online)
        .insert_resource(Outbox::new(Some(sender)))
        .init_resource::<WindowState>()
        .add_systems(Update, (input, fill).chain());
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Friends);
    (app, received)
}

fn action(app: &mut App, id: &str) {
    let control = app
        .world_mut()
        .spawn((Button, Action::named(id).unwrap()))
        .id();
    click(app, control);
}

fn add(app: &mut App, page: Page, name: &str) {
    app.world_mut().resource_mut::<WindowState>().pages[page.index()].draft = name.into();
    action(
        app,
        match page {
            Page::Friends => "AddButton",
            Page::Ignore => "IgnoreAddButton",
        },
    );
}

fn row(app: &mut App, id: &str) -> Entity {
    let world = app.world_mut();
    world
        .query::<(Entity, &SkinId)>()
        .iter(world)
        .find_map(|(entity, skin)| {
            (skin.window == WindowId::Friends && skin.id == id).then_some(entity)
        })
        .unwrap()
}

#[test]
fn friends_rows_contact_the_first_selected_without_sending_and_who_uses_the_selection() {
    let (mut app, received) = app();
    app.world_mut().spawn(Rows::new(Page::Friends));
    add(&mut app, Page::Friends, "Alpha");
    add(&mut app, Page::Friends, "Beta");
    action(&mut app, "WhoButton");
    assert!(
        matches!(received.try_recv().unwrap(), ClientCommand::Who(request)
        if matches!(&request.command, WhoCommand::Friends { names } if names.as_slice() == ["Alpha", "Beta"]))
    );
    let beta = row(&mut app, "FriendRow_2");
    click(&mut app, beta);
    action(&mut app, "WhoButton");
    assert!(
        matches!(received.try_recv().unwrap(), ClientCommand::Who(request)
        if matches!(&request.command, WhoCommand::All { filter } if filter.text == "beta"))
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    let alpha = row(&mut app, "FriendRow_1");
    click(&mut app, alpha);
    action(&mut app, "ContactButton");
    assert_eq!(app.world().resource::<ChatState>().draft(), "/tell Alpha ");
    assert!(app.world().resource::<Typing>().composing);
    assert!(received.try_recv().is_err());
    action(&mut app, "WhoButton");
    assert!(
        matches!(received.try_recv().unwrap(), ClientCommand::Who(request)
        if matches!(&request.command, WhoCommand::Friends { names } if names.as_slice() == ["Alpha", "Beta"]))
    );
    action(&mut app, "DeleteButton");
    assert_eq!(
        app.world()
            .resource::<ChatState>()
            .contacts
            .lists
            .friends
            .names(),
        [] as [String; 0]
    );
}

#[test]
fn ignored_rows_toggle_through_the_chat_list_and_delete_only_current_selections() {
    let (mut app, received) = app();
    app.world_mut().spawn(Rows::new(Page::Ignore));
    add(&mut app, Page::Friends, "Alpha");
    for name in ["Alpha", "Beta", "Gamma"] {
        add(&mut app, Page::Ignore, name);
    }
    let alpha = row(&mut app, "IgnoreRow_1");
    click(&mut app, alpha);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ShiftLeft);
    let gamma = row(&mut app, "IgnoreRow_3");
    click(&mut app, gamma);
    // A slash command may have already removed one of these names.
    app.world_mut()
        .resource_mut::<ChatState>()
        .contacts
        .lists
        .ignored
        .toggle("Beta", ENTRY_LIMIT);
    action(&mut app, "IgnoreDeleteButton");
    let chat = app.world().resource::<ChatState>();
    assert_eq!(chat.contacts.lists.ignored.names(), [] as [String; 0]);
    assert_eq!(chat.contacts.lists.friends.names(), ["Alpha"]);
    assert!(chat.contacts.changed);
    assert!(received.try_recv().is_err());
    add(&mut app, Page::Friends, "aLpHa");
    assert_eq!(
        app.world()
            .resource::<ChatState>()
            .contacts
            .lists
            .friends
            .names(),
        [] as [String; 0]
    );
}

#[test]
fn closing_or_switching_character_releases_the_field_and_old_choices() {
    let (mut app, _) = app();
    app.add_systems(Update, focus.before(input));
    app.world_mut().resource_mut::<WindowState>().editing = Some(Page::Ignore);
    app.world_mut().resource_mut::<WindowState>().pages[1]
        .selected
        .push("Alpha".into());
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::Friends);
    app.update();
    assert!(!app.world().resource::<Typing>().has(Holder::Contacts));
    assert_eq!(
        app.world().resource::<WindowState>().pages[1].selected,
        [] as [String; 0]
    );
    {
        let mut state = app.world_mut().resource_mut::<WindowState>();
        state.profile = Some(CharacterProfile {
            world: "old".into(),
            character: "old".into(),
        });
        state.pages[1].draft = "Old character".into();
    }
    app.update();
    assert_eq!(app.world().resource::<WindowState>().pages[1].draft, "");
}

#[test]
fn friend_controls_and_rows_are_named_for_the_skin_and_script() {
    assert_eq!(WindowId::named("friends"), Some(WindowId::Friends));
    assert_eq!(
        Page::field(WindowId::Friends, Some("NameInput")),
        Some(Page::Friends)
    );
    assert_eq!(
        Page::field(WindowId::Friends, Some("IgnoreNameInput")),
        Some(Page::Ignore)
    );
    assert_eq!(Page::field(WindowId::Guild, Some("NameInput")), None);
    for id in [
        "IgnoreAddButton",
        "AddButton",
        "DeleteButton",
        "ContactButton",
        "WhoButton",
        "IgnoreDeleteButton",
    ] {
        assert!(Action::named(id).is_some());
    }
    for id in [
        "FW_FriendsPage",
        "FW_IgnorePage",
        "NameInput",
        "IgnoreNameInput",
        "FriendRow_1",
        "IgnoreRow_100",
        "ContactButton",
        "WhoButton",
        "AddButton",
        "DeleteButton",
        "IgnoreAddButton",
        "IgnoreDeleteButton",
    ] {
        let script = format!(r#"click("button", "friends", "{id}")"#);
        assert!(
            crate::script::Program::parse(&script, std::path::Path::new(".")).is_ok(),
            "{script}"
        );
    }
    assert_eq!(Page::Friends.row_id(99), "FriendRow_100");
    assert_eq!(Page::Ignore.row_id(1), "IgnoreRow_2");
}

#[test]
fn typing_into_an_authored_field_and_enter_use_the_same_add_route_as_its_button() {
    use bevy::{input::ButtonState, window::PrimaryWindow};
    let (mut app, received) = app();
    app.add_message::<KeyboardInput>()
        .add_systems(Update, (focus, edit).chain().before(input));
    let field = app.world_mut().spawn((Button, Page::Ignore)).id();
    crate::clicks::testing::press(&mut app, Some(field));
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    for (logical_key, key_code, text) in [
        (
            Key::Character("a".into()),
            KeyCode::KeyA,
            Some("Alpha".into()),
        ),
        (Key::Enter, KeyCode::Enter, None),
    ] {
        app.world_mut().write_message(KeyboardInput {
            logical_key,
            key_code,
            text,
            state: ButtonState::Pressed,
            repeat: false,
            window,
        });
    }
    app.update();
    let chat = app.world().resource::<ChatState>();
    assert_eq!(chat.contacts.lists.ignored.names(), ["Alpha"]);
    assert_eq!(chat.contacts.lists.friends.names(), [] as [String; 0]);
    assert!(!app.world().resource::<Typing>().gameplay_available());
    assert!(received.try_recv().is_err());
}
