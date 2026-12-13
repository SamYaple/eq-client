//! Normal local editing with shaped numeric ink and unchanged input ownership.
use super::*;
use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    window::PrimaryWindow,
};

fn key(app: &mut App, logical_key: Key, text: Option<&str>) {
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().write_message(KeyboardInput {
        logical_key,
        key_code: KeyCode::Digit0,
        state: ButtonState::Pressed,
        text: text.map(Into::into),
        repeat: false,
        window,
    });
    app.update();
    app.update();
}

fn replace(app: &mut App, field: Field, value: &str) {
    let control = named(app, field.id()).unwrap();
    click(app, control);
    assert!(app.world().resource::<crate::keys::Typing>().bazaar);
    key(app, Key::Delete, None);
    key(app, Key::Character("0".into()), Some(value));
}

pub(super) fn exercise(app: &mut App, received: &mpsc::Receiver<ClientCommand>, scale: f32) {
    for field in [
        Field::MinPrice,
        Field::MaxPrice,
        Field::MinLevel,
        Field::MaxLevel,
    ] {
        for value in ["0", "70", "88", ""] {
            replace(app, field, value);
            assert_values_visible(app, scale, &[(field, value)], false);
            assert!(
                received.try_recv().is_err(),
                "Editing must not send a request"
            );
        }
        if matches!(field, Field::MinPrice | Field::MaxPrice) {
            replace(app, field, "888888888888");
            // Keep the ordinary ten-byte editor bound. Long values clip only
            // horizontally, with every glyph on the same visible line.
            assert_values_visible(app, scale, &[(field, "8888888888")], true);
            key(app, Key::Backspace, None);
            assert_values_visible(app, scale, &[(field, "888888888")], true);
            assert!(received.try_recv().is_err());
        }
    }
    key(app, Key::Escape, None);
    assert!(!app.world().resource::<crate::keys::Typing>().bazaar);
    assert!(received.try_recv().is_err());
}

fn numeric_layout(app: &mut App) {
    let world = app.world_mut();
    let mut fields = world.query::<(Entity, &crate::bazaar::Words)>();
    for (entity, words) in fields.iter(world) {
        let layout = world.get::<TextLayout>(entity).unwrap();
        let parent = world.get::<ChildOf>(entity).unwrap().parent();
        let node = world.get::<Node>(parent).unwrap();
        if words.0 == Field::Name {
            assert_eq!(layout.linebreak, LineBreak::WordBoundary);
            assert!(world.get::<ScrolledText>(parent).is_some());
        } else {
            assert_eq!(layout.linebreak, LineBreak::NoWrap);
            assert_eq!(node.align_items, AlignItems::Center);
            assert_eq!(node.overflow, Overflow::clip());
            assert!(world.get::<ScrolledText>(parent).is_none());
        }
    }
}

#[test]
fn bazaar_numeric_all_four_fields_keep_typed_ink_and_local_editing_at_both_scales() {
    for scale in [1.0, 1.5] {
        for height in [20.0, 44.0] {
            let (mut app, received) = custom(height, scale, false);
            numeric_layout(&mut app);
            exercise(&mut app, &received, scale);
        }
    }
}

#[test]
fn bazaar_numeric_fallback_fields_keep_their_existing_layout_and_editing() {
    let (mut app, received) = fixture(Path::new("missing-numeric-skin"), "missing", None);
    let fields: Vec<_> = app
        .world_mut()
        .query::<(Entity, &crate::bazaar::Words)>()
        .iter(app.world())
        .map(|(entity, words)| (entity, words.0))
        .collect();
    assert_eq!(fields.len(), 5);
    for (entity, field) in fields {
        let before = app.world().get::<Node>(entity).unwrap().clone();
        let font = app.world().get::<TextFont>(entity).unwrap().clone();
        replace(&mut app, field, "88");
        assert_eq!(app.world().get::<Node>(entity).unwrap(), &before);
        assert_eq!(app.world().get::<TextFont>(entity).unwrap(), &font);
        assert_eq!(app.world().get::<Text>(entity).unwrap().0, "88");
        assert!(received.try_recv().is_err());
    }
}
