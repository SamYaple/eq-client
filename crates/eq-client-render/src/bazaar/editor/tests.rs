//! Pure policy and translation controls; real shaping controls live with skins.
use super::*;
use bevy::input::ButtonState;

fn key(logical_key: Key, text: Option<&str>, state: ButtonState) -> KeyboardInput {
    KeyboardInput {
        key_code: KeyCode::Digit1,
        logical_key,
        text: text.map(Into::into),
        state,
        repeat: false,
        window: Entity::PLACEHOLDER,
    }
}

#[test]
fn bazaar_single_line_limits_and_numeric_character_admission_are_distinct_from_search_criteria() {
    assert_eq!(Field::Name.limit(), 30);
    for field in [
        Field::MinPrice,
        Field::MaxPrice,
        Field::MinLevel,
        Field::MaxLevel,
    ] {
        assert_eq!(
            field.limit(),
            if matches!(field, Field::MinPrice | Field::MaxPrice) {
                7
            } else {
                2
            }
        );
        for c in "0123456789".chars() {
            assert!(field.accepts(c));
        }
        for c in " -+.,a\n\t".chars() {
            assert!(!field.accepts(c));
        }
    }
    assert!(Field::Name.accepts('é'));
    assert!(!Field::Name.accepts('\n'));
}

#[test]
fn bazaar_single_line_uses_caret_deletion_and_never_translates_withdrawn_edges() {
    let plain = [false; 4];
    assert!(matches!(
        translate(&key(Key::Backspace, None, ButtonState::Pressed), plain),
        Some(TextEdit::Backspace)
    ));
    assert!(matches!(
        translate(&key(Key::Delete, None, ButtonState::Pressed), plain),
        Some(TextEdit::Delete)
    ));
    assert!(matches!(
        translate(&key(Key::ArrowLeft, None, ButtonState::Pressed), plain),
        Some(TextEdit::Left(false))
    ));
    assert!(matches!(
        translate(
            &key(Key::ArrowRight, None, ButtonState::Pressed),
            [false, true, false, false]
        ),
        Some(TextEdit::Right(true))
    ));
    assert!(
        translate(
            &key(Key::Character("1".into()), None, ButtonState::Released),
            plain
        )
        .is_none()
    );
    assert!(translate(&key(Key::Enter, None, ButtonState::Pressed), plain).is_none());
}

#[test]
fn bazaar_single_line_ctrl_chords_do_not_type_or_leak_modifiers() {
    let ctrl = [true, false, false, false];
    assert!(matches!(
        translate(
            &key(Key::Character("a".into()), Some("a"), ButtonState::Pressed),
            ctrl
        ),
        Some(TextEdit::SelectAll)
    ));
    assert!(matches!(
        translate(
            &key(Key::Character("v".into()), Some("v"), ButtonState::Pressed),
            ctrl
        ),
        Some(TextEdit::Paste)
    ));
    assert!(
        translate(
            &key(Key::Character("q".into()), Some("q"), ButtonState::Pressed),
            ctrl
        )
        .is_none()
    );
    assert!(matches!(
        translate(
            &key(Key::Character("1".into()), Some("1"), ButtonState::Pressed),
            [false; 4]
        ),
        Some(TextEdit::Insert(_))
    ));
}

#[test]
fn bazaar_single_line_reveals_actual_caret_bounds_at_end_middle_and_start() {
    let at = |x| Rect::from_corners(Vec2::new(x, 0.0), Vec2::new(x + 1.0, 16.0));
    assert_eq!(reveal(0.0, 40.0, at(99.0), 100.0), 60.0);
    assert_eq!(reveal(60.0, 40.0, at(20.0), 100.0), 20.0);
    assert_eq!(reveal(20.0, 40.0, at(0.0), 100.0), 0.0);
    assert_eq!(reveal(0.0, 140.0, at(99.0), 100.0), 0.0);
}

#[test]
fn bazaar_single_line_external_overlength_drafts_remain_rejected_without_truncation() {
    let mut form = Form::default();
    *form.words_mut(Field::Name) = "x".repeat(31);
    assert!(form.criteria().is_err());
    assert_eq!(form.words(Field::Name), "x".repeat(31));
    *form.words_mut(Field::Name) = "a".into();
    *form.words_mut(Field::MinLevel) = "070".into();
    assert!(form.criteria().is_err());
    assert_eq!(form.words(Field::MinLevel), "070");
}

fn editing_app(field: Field) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins((
        bevy::app::TaskPoolPlugin::default(),
        bevy::asset::AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
        bevy::text::TextPlugin,
    ))
    .init_resource::<Time<Real>>()
    .add_systems(
        PostUpdate,
        (
            bevy::ui::widget::update_editable_text_styles,
            bevy::ui::widget::update_editable_text_layout,
        )
            .chain()
            .after(bevy::text::EditableTextSystems),
    );
    let mut form = Form::default();
    *form.words_mut(field) = "12".into();
    form.editing = Some(field);
    app.insert_resource(form)
        .init_resource::<FontCx>()
        .init_resource::<LayoutCx>()
        .init_resource::<Clipboard>()
        .init_resource::<ButtonInput<Key>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<Typing>()
        .add_message::<KeyboardInput>()
        .add_systems(Update, (synchronize, edit).chain());
    let entity = app
        .world_mut()
        .spawn((
            Node::default(),
            ComputedNode {
                size: Vec2::new(240.0, 24.0),
                ..default()
            },
            TextLayoutInfo::default(),
            Line {
                field,
                scope: None,
                mirrored: "12".into(),
                active: true,
            },
            EditableText {
                max_characters: Some(field.limit()),
                ..EditableText::new("12")
            },
        ))
        .id();
    // A carried-over clipboard read can only complete after the widget's
    // constructor edits and real font/layout setup have had a frame to run.
    for _ in 0..3 {
        app.update();
    }
    app.world_mut()
        .get_mut::<EditableText>(entity)
        .unwrap()
        .queue_edit(TextEdit::TextEnd(false));
    app.update();
    assert!(
        !app.world()
            .get::<TextLayoutInfo>(entity)
            .unwrap()
            .glyphs
            .is_empty()
    );
    assert_eq!(
        app.world()
            .get::<EditableText>(entity)
            .unwrap()
            .pending_edits,
        [] as [TextEdit; 0]
    );
    (app, entity)
}

#[test]
fn bazaar_single_line_paste_is_atomic_bounded_and_cannot_submit() {
    for (pasted, expected) in [
        ("34", "1234"),
        ("1234567890", "12"),
        ("a", "12"),
        ("\n", "12"),
    ] {
        let (mut app, entity) = editing_app(Field::MinPrice);
        // A completed read is injected; this test never reads or writes the OS
        // clipboard and follows the engine's real queued-paste application.
        app.world_mut()
            .get_mut::<EditableText>(entity)
            .unwrap()
            .pending_paste = Some(bevy::clipboard::ClipboardRead::Ready(Ok(pasted.into())));
        app.update();
        assert_eq!(
            app.world().resource::<Form>().words(Field::MinPrice),
            expected
        );
        assert!(!app.world().resource::<Form>().submit);
    }
}

#[test]
fn bazaar_single_line_late_paste_is_discarded_on_blur_switch_replacement_and_admission() {
    for reason in 0..4 {
        let (mut app, entity) = editing_app(Field::Name);
        app.world_mut()
            .get_mut::<EditableText>(entity)
            .unwrap()
            .pending_paste = Some(bevy::clipboard::ClipboardRead::Ready(Ok("late".into())));
        let expected = {
            let mut form = app.world_mut().resource_mut::<Form>();
            match reason {
                0 => form.editing = None,
                1 => form.editing = Some(Field::MaxPrice),
                2 => *form.words_mut(Field::Name) = "replacement".into(),
                _ => {
                    form.follow(
                        7,
                        super::super::tests::online(std::time::Instant::now()).world(),
                    );
                }
            }
            form.words(Field::Name).to_owned()
        };
        app.update();
        let edit = app.world().get::<EditableText>(entity).unwrap();
        assert!(edit.pending_paste.is_none());
        assert_eq!(edit.value().to_string(), expected);
        assert_eq!(app.world().resource::<Form>().words(Field::Name), expected);
        assert!(!app.world().resource::<Form>().submit);
    }
}
