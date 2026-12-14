use super::*;
use crate::keys::Holder;
use crate::script::Step;
use bevy::input_focus::FocusCause;

#[test]
fn workbench_startup_opens_only_when_the_editor_is_explicitly_requested() {
    use crate::script::{InputMode, Program};
    for editor in [false, true] {
        for mode in [InputMode::Attended, InputMode::Background] {
            for controlled in [false, true] {
                for scripted in [false, true] {
                    let mut app = crate::testing::app();
                    app.world_mut().resource_mut::<crate::ViewerSettings>().0 =
                        crate::ViewerConfig {
                            script_editor: editor,
                            script_input_mode: mode,
                            script_control: controlled.then(|| PathBuf::from("new-control")),
                            script: scripted.then(|| {
                                Program::parse("wait(1)\n", std::path::Path::new(".")).unwrap()
                            }),
                            script_path: scripted.then(|| PathBuf::from("scenario.eqscript")),
                            ..default()
                        };
                    // Production construction, without running native graphics or input.
                    seed(&mut app);
                    assert_eq!(
                        app.world().resource::<Shown>().displayed(WindowId::Scripts),
                        editor,
                        "editor={editor}, mode={mode:?}, control={controlled}, script={scripted}"
                    );
                    if scripted {
                        assert_eq!(
                            app.world().resource::<Workbench>().document.text,
                            "wait(1)\n"
                        );
                        assert_eq!(app.world().resource::<Workbench>().tab, Tab::Execution);
                    }
                }
            }
        }
    }
}

#[test]
fn run_controls_are_icons_named_by_tooltip_above_both_script_areas() {
    let mut app = crate::testing::app();
    app.init_resource::<Workbench>()
        .init_resource::<InputFocus>()
        .init_resource::<Assets<Font>>()
        .init_resource::<Assets<Image>>()
        .init_resource::<RunStatus>()
        .init_resource::<RunControl>()
        .init_resource::<crate::escape::Escape>()
        .add_systems(Startup, view::spawn)
        .add_systems(Update, view::refresh);
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Scripts);
    app.update();
    let mut buttons = app.world_mut().query::<(
        &view::Action,
        &crate::tooltip::Tooltip,
        &BackgroundColor,
        &Children,
    )>();
    let mut seen = Vec::new();
    let mut lengths = 0;
    for (action, tooltip, color, children) in buttons.iter(app.world()) {
        // The run length selector is text: it names the length.
        if matches!(action, view::Action::Length) {
            lengths += 1;
            continue;
        }
        let usable = matches!(action, view::Action::Run | view::Action::RunToCursor);
        assert_eq!(
            color.0,
            crate::theme::button(usable, false, Interaction::None),
            "{}",
            tooltip.0
        );
        assert!(
            children
                .iter()
                .all(|child| app.world().get::<ImageNode>(child).is_some()),
            "{} is drawn as an icon",
            tooltip.0
        );
        // Its icon is bright only while it can be pressed.
        let icon = app
            .world()
            .get::<view::IconOf>(children[0])
            .copied()
            .unwrap();
        let shown = app.world().get::<ImageNode>(children[0]).unwrap().color;
        assert_eq!(shown, icon.tint(usable), "{}", tooltip.0);
        seen.push(tooltip.0.clone());
    }
    seen.sort();
    assert_eq!(lengths, 2, "a run length selector beside each set");
    // One set over the editor's script and one over the run's source.
    assert_eq!(
        seen,
        [
            "Pause",
            "Pause",
            "Resume",
            "Resume",
            "Run",
            "Run",
            "Run to cursor",
            "Run to cursor",
            "Step into",
            "Step into",
            "Step out",
            "Step out",
            "Step over",
            "Step over",
            "Stop",
            "Stop",
        ]
    );
}

#[test]
fn a_paused_run_takes_its_run_to_cursor_line_from_a_click_on_the_execution_source() {
    let source = "wait(1)\n\nwait(1)\nwait(1)\n";
    let mut app = crate::testing::app();
    app.init_resource::<Workbench>()
        .init_resource::<InputFocus>()
        .init_resource::<Assets<Font>>()
        .init_resource::<Assets<Image>>()
        .insert_resource(RunStatus::paused_at(source, 1))
        .init_resource::<RunControl>()
        .init_resource::<crate::escape::Escape>()
        .add_systems(Startup, view::spawn)
        .add_systems(
            Update,
            (crate::skinned::close, controls, view::refresh, view::scroll).chain(),
        );
    app.world_mut().resource_mut::<Workbench>().document.text = source.into();
    app.world_mut().resource_mut::<Workbench>().tab = Tab::Execution;
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Scripts);
    app.update();
    app.update();
    let row = |app: &mut App, line: usize| {
        app.world_mut()
            .query::<(Entity, &view::PickLine)>()
            .iter(app.world())
            .find_map(|(entity, pick)| (pick.0 == line).then_some(entity))
            .unwrap()
    };
    // The next line's marker is drawn, not a glyph the font lacks.
    let first = row(&mut app, 1);
    let marked = app
        .world()
        .get::<Children>(first)
        .unwrap()
        .iter()
        .filter_map(|child| app.world().get::<icons::Marker>(child).copied())
        .collect::<Vec<_>>();
    assert_eq!(marked, [icons::Marker::Next]);
    // The blank line 2 picks the statement after it.
    let blank = row(&mut app, 2);
    crate::clicks::testing::click(&mut app, blank);
    let state = app.world().resource::<Workbench>();
    assert_eq!(state.run_target, Some(3));
    assert_eq!(state.message, "Run to cursor goes to line 3.");
    app.update();
    let picked = row(&mut app, 3);
    assert_eq!(
        app.world().get::<BackgroundColor>(picked).unwrap().0,
        crate::theme::READY
    );
    let run_to = app
        .world_mut()
        .query::<(Entity, &view::Action)>()
        .iter(app.world())
        .find_map(|(entity, action)| matches!(action, view::Action::RunToCursor).then_some(entity))
        .unwrap();
    crate::clicks::testing::click(&mut app, run_to);
    assert_eq!(
        app.world().resource::<RunControl>().pending(),
        Some(Request::RunTo(3))
    );
    // The run holds the line now, so the shading and the note go.
    app.update();
    let state = app.world().resource::<Workbench>();
    assert_eq!(state.run_target, None);
    assert_eq!(state.message, "");
    let picked = row(&mut app, 3);
    assert_ne!(
        app.world().get::<BackgroundColor>(picked).unwrap().0,
        crate::theme::READY
    );
}

#[test]
fn a_run_started_elsewhere_takes_no_line_from_the_editor() {
    let source = "wait(1)\n\nwait(1)\nwait(1)\n";
    let mut app = crate::testing::app();
    app.init_resource::<Workbench>()
        .init_resource::<InputFocus>()
        .init_resource::<Assets<Font>>()
        .init_resource::<Assets<Image>>()
        .insert_resource(RunStatus::paused_at(source, 1))
        .init_resource::<RunControl>()
        .init_resource::<crate::escape::Escape>()
        .add_systems(Startup, view::spawn)
        .add_systems(
            Update,
            (crate::skinned::close, controls, view::refresh, view::scroll).chain(),
        );
    // The document holds other text than the run's.
    app.world_mut().resource_mut::<Workbench>().document.text = "wait(2)\nwait(2)\n".into();
    app.world_mut().resource_mut::<Workbench>().caret_line = Some(2);
    app.world_mut().resource_mut::<Workbench>().tab = Tab::Execution;
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Scripts);
    app.update();
    app.update();
    let blank = app
        .world_mut()
        .query::<(Entity, &view::PickLine)>()
        .iter(app.world())
        .find_map(|(entity, pick)| (pick.0 == 2).then_some(entity))
        .unwrap();
    crate::clicks::testing::click(&mut app, blank);
    let state = app.world().resource::<Workbench>();
    assert_eq!(state.run_target, None);
    assert_eq!(state.message, FOREIGN_RUN);
    app.world_mut().resource_mut::<Workbench>().message.clear();
    let run_to = app
        .world_mut()
        .query::<(Entity, &view::Action)>()
        .iter(app.world())
        .find_map(|(entity, action)| matches!(action, view::Action::RunToCursor).then_some(entity))
        .unwrap();
    crate::clicks::testing::click(&mut app, run_to);
    assert_eq!(app.world().resource::<RunControl>().pending(), None);
    assert_eq!(app.world().resource::<Workbench>().message, FOREIGN_RUN);
}

#[test]
fn dots_changed_while_paused_redraw_the_execution_source() {
    let source = "wait(1)\nwait(1)\n";
    let mut app = crate::testing::app();
    app.init_resource::<Workbench>()
        .init_resource::<InputFocus>()
        .init_resource::<Assets<Font>>()
        .init_resource::<Assets<Image>>()
        .insert_resource(RunStatus::paused_at(source, 1))
        .init_resource::<RunControl>()
        .init_resource::<crate::escape::Escape>()
        .add_systems(Startup, view::spawn)
        .add_systems(
            Update,
            (crate::skinned::close, controls, view::refresh, view::scroll).chain(),
        );
    app.world_mut().resource_mut::<Workbench>().document.text = source.into();
    app.world_mut().resource_mut::<Workbench>().tab = Tab::Execution;
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Scripts);
    app.update();
    app.update();
    let markers = |app: &mut App, line: usize| {
        let row = app
            .world_mut()
            .query::<(Entity, &view::PickLine)>()
            .iter(app.world())
            .find_map(|(entity, pick)| (pick.0 == line).then_some(entity))
            .unwrap();
        app.world()
            .get::<Children>(row)
            .map(|children| {
                children
                    .iter()
                    .filter_map(|child| app.world().get::<icons::Marker>(child).copied())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    assert_eq!(markers(&mut app, 2), []);
    // Same line, same phase: only the dots differ.
    app.world_mut()
        .insert_resource(RunStatus::paused_at(source, 1).with_breakpoints(&[2]));
    app.update();
    assert_eq!(markers(&mut app, 2), [icons::Marker::Dot]);
}

#[test]
fn a_run_shows_the_editor_and_the_wheel_scrolls_the_execution_source() {
    let source = "wait(1)\n".repeat(60);
    let mut app = crate::testing::app();
    app.init_resource::<Workbench>()
        .init_resource::<InputFocus>()
        .init_resource::<Assets<Font>>()
        .init_resource::<Assets<Image>>()
        .insert_resource(RunStatus::paused_at(&source, 30))
        .init_resource::<RunControl>()
        .init_resource::<crate::escape::Escape>()
        .init_resource::<crate::windows::pointer::Wheel>()
        .add_systems(Startup, view::spawn)
        .add_systems(
            Update,
            (crate::skinned::close, controls, view::refresh, view::scroll).chain(),
        );
    app.world_mut().resource_mut::<Workbench>().document.text = source.clone();
    app.world_mut().resource_mut::<Workbench>().tab = Tab::Execution;
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Scripts);
    app.update();
    app.update();
    let shown = |app: &mut App| {
        app.world_mut()
            .query::<&view::PickLine>()
            .iter(app.world())
            .map(|pick| pick.0)
            .min()
            .unwrap()
    };
    let following = shown(&mut app);
    assert!(following > 1 && following <= 30, "{following}");
    // A wheel turned up over the source shows earlier lines.
    let surface = app
        .world_mut()
        .query_filtered::<Entity, With<view::SourceLines>>()
        .single(app.world())
        .unwrap();
    *app.world_mut()
        .resource_mut::<crate::windows::pointer::Wheel>() = crate::windows::pointer::Wheel {
        pixels: 54.0,
        lines: 3.0,
        surface: Some(surface),
    };
    app.update();
    *app.world_mut()
        .resource_mut::<crate::windows::pointer::Wheel>() =
        crate::windows::pointer::Wheel::default();
    app.update();
    assert_eq!(shown(&mut app), following - 3);
    // The next step follows the run again.
    app.world_mut()
        .insert_resource(RunStatus::paused_at(&source, 31));
    app.update();
    app.update();
    assert_eq!(shown(&mut app), following + 1);
    // The Editor tab opens during the run.
    let editor = app
        .world_mut()
        .query::<(Entity, &view::Action)>()
        .iter(app.world())
        .find_map(|(entity, action)| {
            matches!(action, view::Action::Tab(Tab::Editor)).then_some(entity)
        })
        .unwrap();
    app.insert_resource(Script::from_program(
        crate::script::Program::parse(&source, std::path::Path::new(".")).unwrap(),
    ));
    crate::clicks::testing::click(&mut app, editor);
    assert_eq!(app.world().resource::<Workbench>().tab, Tab::Editor);
}

#[test]
fn views_build_and_run_uses_an_immutable_buffer_snapshot() {
    let mut app = crate::testing::app();
    app.init_resource::<Workbench>()
        .init_resource::<InputFocus>()
        .init_resource::<Assets<Font>>()
        .init_resource::<Assets<Image>>()
        .init_resource::<RunStatus>()
        .init_resource::<RunControl>()
        .init_resource::<crate::escape::Escape>()
        .add_systems(Startup, view::spawn)
        .add_systems(
            Update,
            (crate::skinned::close, controls, view::refresh, view::scroll).chain(),
        );
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Scripts);
    app.update();
    let files = app
        .world_mut()
        .query::<(Entity, &view::Action)>()
        .iter(app.world())
        .find_map(|(entity, action)| {
            matches!(action, view::Action::ToggleLibrary).then_some(entity)
        })
        .unwrap();
    crate::clicks::testing::click(&mut app, files);
    assert_eq!(
        app.world_mut()
            .query_filtered::<&Node, With<view::LibraryPane>>()
            .single(app.world())
            .unwrap()
            .display,
        Display::None
    );
    crate::clicks::testing::click(&mut app, files);
    assert_eq!(
        app.world_mut()
            .query_filtered::<&Node, With<view::LibraryPane>>()
            .single(app.world())
            .unwrap()
            .display,
        Display::Flex
    );
    let run = app
        .world_mut()
        .query::<(Entity, &view::Action)>()
        .iter(app.world())
        .find_map(|(entity, action)| matches!(action, view::Action::Run).then_some(entity))
        .unwrap();
    let source = app.world().resource::<Workbench>().document.text.clone();
    crate::clicks::testing::click(&mut app, run);
    assert_eq!(app.world().resource::<Script>().status().source(), source);
    app.world_mut().resource_mut::<Workbench>().document.text = "wait(10)\n".into();
    assert_eq!(app.world().resource::<Script>().status().source(), source);
    app.world_mut().resource_mut::<Workbench>().tab = Tab::Help;
    app.update();
    assert!(app.world().contains_resource::<Script>());
    let close = app
        .world_mut()
        .query_filtered::<Entity, With<crate::skinned::Closes>>()
        .single(app.world())
        .unwrap();
    assert!(app.world().get::<crate::windows::Minimize>(close).is_none());
    crate::clicks::testing::click(&mut app, close);
    assert!(!app.world().resource::<Shown>().displayed(WindowId::Scripts));
    assert_eq!(app.world().resource::<Script>().status().source(), source);
    assert_eq!(
        app.world().resource::<Workbench>().document.text,
        "wait(10)\n"
    );
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Scripts);
    app.update();
    let root = app
        .world_mut()
        .query_filtered::<&Node, With<view::Root>>()
        .single(app.world())
        .unwrap();
    assert_eq!(root.display, Display::Flex);
}

#[test]
fn replacing_a_dirty_document_requires_an_explicit_discard() {
    let mut state = Workbench::default();
    state.document.text.push_str("wait(50)\n");
    let text = state.document.text.clone();
    state.replace(Replace::New);
    assert!(state.confirm.is_some());
    assert_eq!(state.document.text, text);
    state.confirm = None; // Cancel is lossless.
    assert_eq!(state.document.text, text);
    state.replace_now(Replace::New);
    assert_eq!(state.document.text, "");
}

#[test]
fn failed_or_stale_file_loads_do_not_replace_the_document() {
    let mut app = App::new();
    app.init_resource::<Workbench>().add_systems(Update, poll);
    let text = app.world().resource::<Workbench>().document.text.clone();
    app.world_mut()
        .resource_mut::<Workbench>()
        .job
        .start(0, || FileResult::Open(Err("missing".into())));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.world().resource::<Workbench>().busy() {
        app.update();
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    let state = app.world().resource::<Workbench>();
    assert_eq!(state.document.text, text);
    assert_eq!(state.message, "missing");
    let mut state = app.world_mut().resource_mut::<Workbench>();
    state.job.start(0, || {
        FileResult::Open(Ok(("old.eqscript".into(), "wait(1)".into())))
    });
    state.generation = 1;
    app.update();
    assert_eq!(app.world().resource::<Workbench>().document.text, text);
}

#[test]
fn an_editor_has_exclusive_keyboard_focus_and_hiding_releases_it() {
    let mut app = crate::testing::app();
    app.init_resource::<Workbench>()
        .init_resource::<InputFocus>()
        .add_systems(Update, claim_keyboard);
    let field = app
        .world_mut()
        .spawn((view::Field::Source, Interaction::None))
        .id();
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Scripts);
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(field, FocusCause::Pressed);
    app.update();
    assert!(
        app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::Script)
    );
    *app.world_mut().get_mut::<Interaction>(field).unwrap() = Interaction::Hovered;
    {
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.press(MouseButton::Left);
        mouse.release(MouseButton::Left);
    }
    app.update();
    assert!(
        app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::Script)
    );
    app.world_mut()
        .resource_mut::<Shown>()
        .close(WindowId::Scripts);
    app.update();
    assert!(
        !app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::Script)
    );
    assert!(app.world().resource::<InputFocus>().get().is_none());
}

#[test]
fn a_paused_runs_source_keeps_the_keyboard_from_the_game() {
    let mut app = crate::testing::app();
    app.init_resource::<Workbench>()
        .init_resource::<InputFocus>()
        .insert_resource(Script::new(vec![Step::Wait(std::time::Duration::from_secs(1))]).paused())
        .add_systems(Update, (release_running_editor, claim_keyboard).chain());
    app.world_mut()
        .resource_mut::<Shown>()
        .open(WindowId::Scripts);
    let source = app
        .world_mut()
        .spawn((view::Field::Source, Interaction::None))
        .id();
    let path = app
        .world_mut()
        .spawn((view::Field::Path, Interaction::None))
        .id();
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(source, FocusCause::Pressed);
    app.update();
    // The read-only source keeps the keys, so Backspace can't open the map.
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(source));
    assert!(
        app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::Script)
    );
    // The name field is not the run's, so it never takes them.
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(path, FocusCause::Pressed);
    app.update();
    assert!(app.world().resource::<InputFocus>().get().is_none());
    assert!(
        !app.world()
            .resource::<crate::keys::Typing>()
            .has(Holder::Script)
    );
}

#[test]
fn a_running_script_cannot_type_into_its_source() {
    let mut app = App::new();
    app.init_resource::<Workbench>()
        .init_resource::<InputFocus>()
        .insert_resource(Script::new(vec![Step::Wait(
            std::time::Duration::from_secs(1),
        )]))
        .add_systems(Update, release_running_editor);
    let field = app.world_mut().spawn(view::Field::Source).id();
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(field, FocusCause::Pressed);
    app.update();
    assert!(app.world().resource::<InputFocus>().get().is_none());
}
