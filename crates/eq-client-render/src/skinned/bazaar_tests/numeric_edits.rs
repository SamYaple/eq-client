//! Normal local editing with shaped numeric ink and unchanged input ownership.
use super::*;
use crate::keys::Holder;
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
    assert!(
        app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::Bazaar)
    );
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    for (logical_key, state) in [
        (Key::Control, ButtonState::Pressed),
        (Key::Character("a".into()), ButtonState::Pressed),
        (Key::Control, ButtonState::Released),
    ] {
        app.world_mut().write_message(KeyboardInput {
            logical_key,
            key_code: KeyCode::KeyA,
            state,
            text: None,
            repeat: false,
            window,
        });
    }
    key(app, Key::Backspace, None);
    // Individual ordinary presses exercise the native accepted prefix limit.
    // Bulk/paste rejection is independently tested without truncation.
    for c in value.chars() {
        key(
            app,
            Key::Character(c.to_string().into()),
            Some(&c.to_string()),
        );
    }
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
            replace(app, field, "8888888888");
            // Ten-plus physical digits accept only the native seven-digit
            // prefix. Every glyph remains vertically inside the final clip.
            assert_values_visible(app, scale, &[(field, "8888888")], true);
            key(app, Key::Backspace, None);
            assert_values_visible(app, scale, &[(field, "888888")], true);
            assert!(received.try_recv().is_err());
        }
    }
    // Exercise middle editing/caret visibility on the actual installed face
    // too, through the same helper used by each installed scale/skin control.
    replace(app, Field::MinPrice, "1234567");
    caret_visible(app, Field::MinPrice);
    key(app, Key::Home, None);
    key(app, Key::ArrowRight, None);
    key(app, Key::ArrowRight, None);
    key(app, Key::Backspace, None);
    assert_eq!(
        app.world().resource::<Form>().words(Field::MinPrice),
        "134567"
    );
    caret_visible(app, Field::MinPrice);
    key(app, Key::Delete, None);
    assert_eq!(
        app.world().resource::<Form>().words(Field::MinPrice),
        "14567"
    );
    key(app, Key::End, None);
    caret_visible(app, Field::MinPrice);
    assert_values_visible(app, scale, &[(Field::MinPrice, "14567")], true);
    key(app, Key::Escape, None);
    assert!(
        !app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::Bazaar)
    );
    assert!(received.try_recv().is_err());
}

fn numeric_layout(app: &mut App) {
    let world = app.world_mut();
    let mut fields = world.query::<(Entity, &crate::bazaar::Words)>();
    for (entity, words) in fields.iter(world) {
        let layout = world.get::<TextLayout>(entity).unwrap();
        let parent = world.get::<ChildOf>(entity).unwrap().parent();
        let node = world.get::<Node>(parent).unwrap();
        assert_eq!(layout.linebreak, LineBreak::NoWrap);
        assert_eq!(node.align_items, AlignItems::Center);
        assert_eq!(node.overflow, Overflow::clip());
        assert!(world.get::<ScrolledText>(parent).is_none());
        assert_eq!(world.get::<Pickable>(entity), Some(&Pickable::IGNORE));
        assert_eq!(
            world
                .get::<bevy::text::EditableText>(entity)
                .unwrap()
                .max_characters,
            Some(words.0.limit())
        );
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
    shaping(&mut app, 1.0);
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
        assert_eq!(
            app.world()
                .get::<bevy::text::EditableText>(entity)
                .unwrap()
                .value()
                .to_string(),
            "88"
        );
        assert!(received.try_recv().is_err());
    }
}

fn caret_visible(app: &mut App, field: Field) -> f32 {
    app.update();
    app.update();
    let entity = app
        .world_mut()
        .query::<(Entity, &crate::bazaar::Words)>()
        .iter(app.world())
        .find_map(|(entity, words)| (words.0 == field).then_some(entity))
        .unwrap();
    let world = app.world();
    let node = world.get::<ComputedNode>(entity).unwrap();
    let layout = world.get::<TextLayoutInfo>(entity).unwrap();
    let (visible, caret) = layout.cursor.expect("Actual shaped caret geometry");
    assert!(visible);
    let scroll = world
        .get::<bevy::text::EditableText>(entity)
        .unwrap()
        .viewport
        .offset;
    let global = Affine2::from(*world.get::<UiGlobalTransform>(entity).unwrap());
    let transform = global * Affine2::from_translation(node.content_box().min - scroll);
    let bounds = glyph_rect(transform, caret);
    let viewport = glyph_rect(global, node.content_box());
    let clip = world
        .get::<CalculatedClip>(entity)
        .unwrap()
        .clip_rect()
        .intersect(viewport);
    assert!(
        bounds.min.x >= clip.min.x - 0.01 && bounds.max.x <= clip.max.x + 0.01,
        "Caret {bounds:?}, final clip {clip:?}"
    );
    assert_eq!(scroll.y, 0.0);
    scroll.x
}

#[test]
fn bazaar_single_line_middle_edits_keep_a_shaped_caret_visible_without_sending() {
    for scale in [1.0, 1.5] {
        let (mut app, received) = custom_width(20.0, scale, false, 32.0);
        replace(&mut app, Field::MinPrice, "1234567890");
        assert_eq!(
            app.world().resource::<Form>().words(Field::MinPrice),
            "1234567"
        );
        assert!(caret_visible(&mut app, Field::MinPrice) > 0.0);
        key(&mut app, Key::Home, None);
        assert_eq!(caret_visible(&mut app, Field::MinPrice), 0.0);
        key(&mut app, Key::ArrowRight, None);
        key(&mut app, Key::ArrowRight, None);
        key(&mut app, Key::Backspace, None);
        assert_eq!(
            app.world().resource::<Form>().words(Field::MinPrice),
            "134567"
        );
        caret_visible(&mut app, Field::MinPrice);
        key(&mut app, Key::Delete, None);
        assert_eq!(
            app.world().resource::<Form>().words(Field::MinPrice),
            "14567"
        );
        key(&mut app, Key::Character("9".into()), Some("9"));
        assert_eq!(
            app.world().resource::<Form>().words(Field::MinPrice),
            "194567"
        );
        caret_visible(&mut app, Field::MinPrice);
        key(&mut app, Key::End, None);
        assert!(caret_visible(&mut app, Field::MinPrice) > 0.0);
        key(&mut app, Key::Backspace, None);
        assert_eq!(
            app.world().resource::<Form>().words(Field::MinPrice),
            "19456"
        );
        key(&mut app, Key::Escape, None);
        assert!(
            !app.world()
                .resource::<crate::keys::Typing>()
                .has(Holder::Bazaar)
        );
        assert!(received.try_recv().is_err());
    }
}

#[test]
fn bazaar_single_line_atomic_overlength_and_disallowed_input_never_become_a_shorter_query() {
    let (mut app, received) = custom(44.0, 1.0, false);
    replace(&mut app, Field::MaxPrice, "12");
    // An atomic insertion is not a sequence of individual accepted presses.
    key(&mut app, Key::Character("0".into()), Some("1234567890"));
    assert_eq!(app.world().resource::<Form>().words(Field::MaxPrice), "12");
    key(&mut app, Key::Character("a".into()), Some("a"));
    assert_eq!(app.world().resource::<Form>().words(Field::MaxPrice), "12");
    replace(&mut app, Field::MinLevel, "701234");
    assert_eq!(app.world().resource::<Form>().words(Field::MinLevel), "70");
    assert!(received.try_recv().is_err());
}

#[test]
fn bazaar_single_line_name_limit_scrolls_without_replacing_query_or_field_geometry() {
    for scale in [1.0, 1.5] {
        let (mut app, received) = custom(20.0, scale, false);
        replace(&mut app, Field::Name, &"x".repeat(31));
        assert_eq!(
            app.world().resource::<Form>().words(Field::Name),
            "x".repeat(30)
        );
        assert!(caret_visible(&mut app, Field::Name) > 0.0);
        key(&mut app, Key::Home, None);
        assert_eq!(caret_visible(&mut app, Field::Name), 0.0);
        key(&mut app, Key::Delete, None);
        assert_eq!(
            app.world().resource::<Form>().words(Field::Name),
            "x".repeat(29)
        );
        assert!(received.try_recv().is_err());
    }
}
