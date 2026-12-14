//! Script pointer and key events enter the same form and one-flight sender.
use super::{background, frame_at, laid_out};
use crate::keys::Holder;
use crate::{
    outbox::Outbox,
    script::{InputMode, Phase, Program, RunStatus, Script},
    skinned::SkinId,
    windows::{Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_core::{ClientCommand, bazaar::BazaarCommand};
use std::{path::Path, sync::mpsc, time::Instant};

fn fixture(frame_layout: bool) -> (App, mpsc::Receiver<ClientCommand>) {
    let (mut app, _) = background(Vec::new());
    app.add_plugins((
        bevy::app::TaskPoolPlugin::default(),
        bevy::asset::AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
        bevy::text::TextPlugin,
    ));
    // The hit fixture supplies bounds, but caret navigation still needs the
    // same styles and shaped editor layout the UI builds in production.
    app.add_systems(
        PostUpdate,
        (
            bevy::ui::widget::update_editable_text_styles,
            bevy::ui::widget::update_editable_text_layout,
        )
            .chain()
            .after(bevy::text::EditableTextSystems)
            .in_set(bevy::ui::UiSystems::PostLayout),
    );
    let (sender, received) = mpsc::sync_channel(8);
    app.insert_resource(crate::bazaar::test_online(Instant::now()))
        .insert_resource(Outbox::new(Some(sender)));
    crate::systems::configure_stages(&mut app);
    crate::bazaar::install(&mut app);
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::BazaarSearch);
    // Establish the admission and ordinary fallback controls before starting
    // the run, as WaitOnline does. Only layout is supplied by the CPU fixture.
    frame_at(&mut app, 0);
    if frame_layout {
        let frame = {
            let world = app.world_mut();
            world
                .query::<(Entity, &WindowId)>()
                .iter(world)
                .find_map(|(entity, id)| (*id == WindowId::BazaarSearch).then_some(entity))
                .unwrap()
        };
        // The real fallback clips its children. Measuring only the children
        // leaves a zero-sized ancestor that correctly refuses the first click.
        app.world_mut().entity_mut(frame).insert((
            InheritedVisibility::VISIBLE,
            ComputedNode {
                size: Vec2::new(530.0, 516.0),
                ..default()
            },
            UiGlobalTransform::from_xy(365.0, 308.0),
            bevy::ui::ComputedStackIndex(1),
        ));
    }
    for (id, point, stack) in [
        ("BZR_ItemNameInput", Vec2::new(363.0, 109.0), 10),
        ("BZR_QueryButton", Vec2::new(168.0, 252.0), 11),
    ] {
        let entity = {
            let world = app.world_mut();
            world
                .query::<(Entity, &SkinId)>()
                .iter(world)
                .find_map(|(entity, skin)| {
                    (skin.window == WindowId::BazaarSearch && skin.id == id).then_some(entity)
                })
                .unwrap()
        };
        app.world_mut()
            .entity_mut(entity)
            .insert(laid_out(point, 40.0, stack));
    }
    (app, received)
}

#[test]
fn bazaar_script_pointer_text_enter_and_query_use_normal_input_and_submit_once() {
    let program = Program::parse(
        r#"
click("button", "bazaar", "BZR_ItemNameInput")
press("s")
press("s")
press("enter")
press("enter")
click("button", "bazaar", "BZR_QueryButton")
"#,
        Path::new("."),
    )
    .unwrap();
    for frame_layout in [false, true] {
        let (mut app, received) = fixture(frame_layout);
        app.insert_resource(
            Script::from_program(program.clone()).input_mode(InputMode::Background),
        );
        for ms in (10..=2_000).step_by(10) {
            frame_at(&mut app, ms);
        }
        let status = app.world().resource::<RunStatus>();
        let sent: Vec<_> = received.try_iter().collect();
        if !frame_layout {
            assert_eq!(status.phase(), Phase::Failed, "{status:?}");
            assert!(
                status
                    .events
                    .iter()
                    .any(|event| event.message.contains("click target is covered")),
                "{status:?}"
            );
            assert!(sent.is_empty(), "{sent:?}");
            continue;
        }
        assert_eq!(status.phase(), Phase::Completed, "{status:?}");
        assert!(
            matches!(sent.as_slice(),[ClientCommand::Bazaar(request)] if matches!(&request.command,BazaarCommand::Search {criteria} if criteria.name=="ss" && criteria.max_level==Some(70) && criteria.max_platinum.is_none())),
            "{status:?}: {sent:?}"
        );
    }
}

#[test]
fn bazaar_script_caret_middle_deletion_and_escape_keep_the_normal_single_dispatch() {
    let program = Program::parse(
        r#"
click("button", "bazaar", "BZR_ItemNameInput")
press("a")
press("b")
press("c")
press("left")
press("backspace")
press("x")
press("enter")
press("escape")
"#,
        Path::new("."),
    )
    .unwrap();
    let (mut app, received) = fixture(true);
    app.insert_resource(Script::from_program(program).input_mode(InputMode::Background));
    for ms in (10..=3_000).step_by(10) {
        frame_at(&mut app, ms);
    }
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Completed, "{status:?}");
    let sent: Vec<_> = received.try_iter().collect();
    assert!(
        matches!(sent.as_slice(), [ClientCommand::Bazaar(request)] if matches!(&request.command, BazaarCommand::Search { criteria } if criteria.name == "axc")),
        "{status:?}: {sent:?}"
    );
    assert_eq!(
        app.world()
            .resource::<crate::bazaar::Form>()
            .words(crate::bazaar::Field::Name),
        "axc"
    );
    assert!(
        app.world_mut()
            .query::<(&crate::bazaar::Words, &bevy::text::TextLayoutInfo)>()
            .iter(app.world())
            .any(|(words, layout)| words.0 == crate::bazaar::Field::Name
                && !layout.glyphs.is_empty()),
        "Caret control requires an actually shaped name"
    );
    assert!(
        !app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::Bazaar)
    );
}

#[test]
fn bazaar_script_numeric_edit_escape_and_slash_reopen_use_the_normal_window_path() {
    let (mut app, received) = fixture(true);
    app.add_systems(Update, crate::chat::input.in_set(crate::Stage::Typing));
    app.add_systems(
        Update,
        (crate::escape::route, crate::windows::toggle)
            .chain()
            .in_set(crate::Stage::Route),
    );
    let field = {
        let world = app.world_mut();
        world
            .query::<(Entity, &SkinId)>()
            .iter(world)
            .find_map(|(entity, skin)| {
                (skin.window == WindowId::BazaarSearch && skin.id == "BZR_MinPriceInput")
                    .then_some(entity)
            })
            .unwrap()
    };
    app.world_mut()
        .entity_mut(field)
        .insert(laid_out(Vec2::new(168.0, 153.0), 40.0, 12));
    let program = Program::parse(
        r#"
click("button", "bazaar", "BZR_MinPriceInput")
press("ctrl+a")
press("4")
press("2")
press("escape")
press("escape")
slash("bazaar")
"#,
        Path::new("."),
    )
    .unwrap();
    app.insert_resource(Script::from_program(program).input_mode(InputMode::Background));
    let mut saw_edited = false;
    let mut saw_closed = false;
    let mut saw_blurred_still_open = false;
    for ms in (10..=3_000).step_by(10) {
        frame_at(&mut app, ms);
        let form = app.world().resource::<crate::bazaar::Form>();
        let displayed = app
            .world()
            .resource::<Shown>()
            .displayed(WindowId::BazaarSearch);
        saw_edited |= form.words(crate::bazaar::Field::MinPrice) == "42";
        saw_closed |= !displayed;
        saw_blurred_still_open |= displayed
            && app
                .world()
                .resource::<crate::keys::Typing>()
                .escape_consumed;
    }
    let status = app.world().resource::<RunStatus>();
    assert_eq!(status.phase(), Phase::Completed, "{status:?}");
    assert!(
        saw_edited && saw_closed && saw_blurred_still_open,
        "{status:?}"
    );
    assert!(
        app.world()
            .resource::<Shown>()
            .displayed(WindowId::BazaarSearch)
    );
    let form = app.world().resource::<crate::bazaar::Form>();
    for (field, expected) in [
        (crate::bazaar::Field::MinPrice, "0"),
        (crate::bazaar::Field::MaxPrice, ""),
        (crate::bazaar::Field::MinLevel, "1"),
        (crate::bazaar::Field::MaxLevel, "70"),
    ] {
        assert_eq!(form.words(field), expected);
    }
    assert!(received.try_recv().is_err());
}
