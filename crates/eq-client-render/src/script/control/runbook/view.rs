//! The in-world view of the harness's reports.
use crate::controls_base::Interaction;
use bevy::{
    prelude::*,
    text::{Justify, LineBreak},
};

use super::{
    super::{Bridge, files::RunbookExport},
    Row, State, admission_id,
};
use crate::{
    login::{FrontEnd, Screen},
    online::OnlineState,
    script::{Phase, Request, RunControl, RunStatus},
    theme::{self, Size},
    windows::{self, Shown, WindowId, pointer::TakesWheel},
};

#[derive(Component)]
struct Root;
#[derive(Component)]
enum Heading {
    Title,
    Progress,
    Health,
    Export,
}
#[derive(Component)]
struct Rows;

/// Run ID, producer revision and number of script checkpoints rendered.
type DisplayedRun = (u64, u64, usize);
#[derive(Component)]
struct ExportButton {
    displayed_run: Option<u64>,
}
/// Pauses the running script, with or without a checklist, and resumes it.
#[derive(Component)]
struct PauseButton;

pub(in crate::script::control) fn install(app: &mut App) {
    app.add_systems(Startup, spawn)
        .add_systems(Update, open_on_start.in_set(crate::Stage::Input))
        .add_systems(Update, (export, pause).in_set(crate::Stage::Input))
        .add_systems(Update, refresh.in_set(crate::Stage::Present));
}

/// Opens the window, in front, whenever the harness starts a Runbook, so
/// whoever watches can see a run is in use. Only a start opens it: once the
/// player closes it, it stays closed until the next start. It takes no
/// keyboard focus; being the newest window, Escape closes it first.
fn open_on_start(
    bridge: Res<Bridge>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<windows::Stack>),
    mut opened: Local<Option<u64>>,
) {
    let started = bridge.runbook.as_ref().map(|run| run.id);
    if started.is_none() || started == *opened {
        return;
    }
    *opened = started;
    shown.open(WindowId::Runbook);
    stack.raise(WindowId::Runbook);
}

fn spawn(mut commands: Commands) {
    let frame = windows::resizable_frame(
        &mut commands,
        WindowId::Runbook,
        Node {
            display: Display::None,
            // Keep room for wrapped headings, a scrollable list and the footer.
            min_width: px(240),
            min_height: px(260),
            // No maximum: the frame's resize drag and saved size are the
            // drawn size, so dragging an edge never moves the window instead.
            flex_direction: FlexDirection::Column,
            ..default()
        },
        Vec2::new(380.0, 360.0),
        u64::from_be_bytes(*b"runbook1"),
    );
    commands.entity(frame).insert(Root).with_children(|frame| {
        frame
            .spawn(Node {
                flex_grow: 1.0,
                min_width: px(0),
                min_height: px(0),
                padding: UiRect::all(px(8)),
                row_gap: px(6),
                flex_direction: FlexDirection::Column,
                ..default()
            })
            .with_children(|body| {
                body.spawn((
                    Heading::Title,
                    theme::text("No checklist loaded", Size::Heading, theme::INK_BRIGHT),
                    TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
                ));
                body.spawn((
                    Heading::Progress,
                    theme::text("Harness reports appear here.", Size::Small, theme::INK),
                    TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
                ));
                body.spawn((
                    Heading::Health,
                    theme::text(
                        "Waiting for the control channel",
                        Size::Small,
                        theme::INK_DIM,
                    ),
                    TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
                ));
                body.spawn((
                    Heading::Export,
                    theme::text("", Size::Small, theme::INK_DIM),
                    TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
                ));
                body.spawn((
                    Rows,
                    TakesWheel,
                    windows::KeepsPress,
                    ScrollPosition::default(),
                    Node {
                        flex_grow: 1.0,
                        min_width: px(0),
                        min_height: px(0),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(4),
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                ));
                body.spawn(Node {
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: px(6),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                })
                .with_children(|footer| {
                    theme::button_with(
                        footer,
                        ExportButton {
                            displayed_run: None,
                        },
                        "Export JSON",
                        Size::Small,
                    );
                    theme::button_with(footer, PauseButton, "Pause", Size::Small);
                    theme::button_with(
                        footer,
                        crate::skinned::Closes(WindowId::Runbook),
                        "Close",
                        Size::Small,
                    );
                });
            });
    });
}

fn export(
    clicks: crate::clicks::Clicks<ExportButton>,
    mut bridge: ResMut<Bridge>,
    (front, online, shown): (Res<FrontEnd>, Res<OnlineState>, Res<Shown>),
    (mouse, mut pressed_run): (Res<ButtonInput<MouseButton>>, Local<Option<u64>>),
    mut button: Query<(&ExportButton, Ref<Interaction>, &mut BackgroundColor)>,
) {
    let runbook_id = bridge.runbook.as_ref().map(|run| run.id);
    let Ok((button, interaction, mut color)) = button.single_mut() else {
        return;
    };
    let usable =
        runbook_id.is_some() && button.displayed_run == runbook_id && !bridge.ui_export.busy();
    color.set_if_neq(BackgroundColor(theme::button(usable, false, *interaction)));
    let open = shown.displayed(WindowId::Runbook) && front.screen(&online) == Screen::World;
    if mouse.just_pressed(MouseButton::Left) {
        *pressed_run =
            if open && usable && interaction.is_changed() && *interaction == Interaction::Pressed {
                button.displayed_run
            } else {
                None
            };
    }
    if mouse.just_released(MouseButton::Left) {
        let pressed = pressed_run.take();
        if open
            && usable
            && pressed == runbook_id
            && clicks.any()
            && let Some(id) = pressed
        {
            let _ = bridge.export_runbook(id, RunbookExport::Window, admission_id(&online));
        }
    }
}

/// Pauses and resumes the running script. The button is greyed out while no
/// script runs.
fn pause(
    clicks: crate::clicks::Clicks<PauseButton>,
    (status, mut control): (Res<RunStatus>, ResMut<RunControl>),
    mut button: Query<(&Interaction, &mut BackgroundColor, &Children), With<PauseButton>>,
    mut words: Query<(&mut Text, &mut TextColor)>,
) {
    let Ok((interaction, mut color, children)) = button.single_mut() else {
        return;
    };
    let usable = status.phase().active();
    let paused = status.phase() == Phase::Paused;
    color.set_if_neq(BackgroundColor(theme::button(usable, false, *interaction)));
    let label = if paused { "Resume" } else { "Pause" };
    let ink = if usable {
        theme::INK_BRIGHT
    } else {
        theme::INK_DIM
    };
    for child in children {
        if let Ok((mut text, mut color)) = words.get_mut(*child) {
            color.set_if_neq(TextColor(ink));
            if text.0 != label {
                label.clone_into(&mut text.0);
            }
        }
    }
    if usable && clicks.any() {
        let request = if paused {
            Request::Resume
        } else {
            Request::Pause
        };
        control.request_for(status.run(), request);
    }
}

fn refresh(
    mut commands: Commands,
    bridge: Res<Bridge>,
    (front, online, shown, mut export_button): (
        Res<FrontEnd>,
        Res<OnlineState>,
        Res<Shown>,
        Query<&mut ExportButton>,
    ),
    mut previous: Local<Option<DisplayedRun>>,
    mut root: Query<&mut Node, With<Root>>,
    mut headings: Query<(&Heading, &mut Text)>,
    mut list: Query<(Entity, &mut ScrollPosition), With<Rows>>,
) {
    let Ok(mut root) = root.single_mut() else {
        return;
    };
    let open = shown.displayed(WindowId::Runbook) && front.screen(&online) == Screen::World;
    let display = if open { Display::Flex } else { Display::None };
    if root.display != display {
        root.display = display;
    }
    let Ok((parent, mut scroll)) = list.single_mut() else {
        return;
    };
    if !open {
        return;
    }
    let run = bridge.runbook.as_ref();
    if let Ok(mut button) = export_button.single_mut() {
        button.displayed_run = run.map(|run| run.id);
    }
    for (heading, mut text) in &mut headings {
        match heading {
            Heading::Health => {
                let health = match bridge.channel_health() {
                    "ready" => "Control files exchanged",
                    "io_error" => "Control file I/O failed",
                    "request_error" => "Invalid control request",
                    "stalled" => "Control exchange stalled",
                    "closed" => "Control channel closed",
                    _ => "Waiting for the control channel",
                };
                let value = admission_id(&online).map_or_else(
                    || health.to_owned(),
                    |id| format!("{health} · Admission #{id}"),
                );
                if text.0 != value {
                    text.0 = value;
                }
            }
            Heading::Export => {
                let status = run.map_or("", |run| bridge.ui_export.label(run));
                if text.0 != status {
                    status.clone_into(&mut text.0);
                }
            }
            _ => (),
        }
    }
    let Some(run) = run else { return };
    let key = (run.id, run.revision, run.marks().len());
    if *previous == Some(key) {
        return;
    }
    if previous.is_none_or(|(id, ..)| id != run.id) {
        *scroll = ScrollPosition::default();
    }
    *previous = Some(key);
    let counts = run.counts();
    for (heading, mut text) in &mut headings {
        match heading {
            Heading::Title => run.title().clone_into(&mut text.0),
            Heading::Progress => {
                text.0 = format!(
                    "Harness run #{} · {} pending · {} running · {} blocked · {} skipped · {} passed · {} failed{}",
                    run.id,
                    counts.pending,
                    counts.running,
                    counts.blocked,
                    counts.skipped,
                    counts.passed,
                    counts.failed,
                    if counts.health() == "complete" {
                        " · All rows reported"
                    } else {
                        ""
                    },
                );
            }
            _ => (),
        }
    }
    commands
        .entity(parent)
        .despawn_children()
        .with_children(|list| {
            for row in run.rows() {
                let marked = run.marks().iter().any(|(item, _)| item == row.item.id());
                draw_row(list, row, marked);
            }
        });
}

fn draw_row(list: &mut ChildSpawnerCommands, row: &Row, marked: bool) {
    let report = row.report();
    let (status, ink) = match report.map(|report| report.state) {
        Some(State::Running) => ("[…] Running", theme::INK_BRIGHT),
        Some(State::Blocked) => ("[!] Blocked", theme::INK_WARM),
        Some(State::Skipped) => ("[–] Skipped", theme::INK_DIM),
        Some(State::Passed) => ("[x] Passed", theme::AGREED),
        Some(State::Failed) => ("[!] Failed", theme::INK_WARM),
        None => ("[ ] Pending", theme::INK),
    };
    list.spawn((
        Node {
            width: percent(100),
            min_width: px(0),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(px(6), px(4)),
            ..default()
        },
        BackgroundColor(theme::INSET),
    ))
    .with_children(|entry| {
        entry.spawn((
            theme::text(format!("{status} · {}", row.item.label), Size::Body, ink),
            TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
        ));
        if marked {
            entry.spawn(theme::text(
                "Script checkpoint reached",
                Size::Small,
                theme::INK,
            ));
        }
        if let Some(note) = report.and_then(|report| report.note.as_ref()) {
            entry.spawn((
                theme::text(note.as_str(), Size::Small, theme::INK),
                TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
            ));
        }
        if let Some(evidence) = report.and_then(|report| report.evidence.as_ref()) {
            entry.spawn((
                theme::text(
                    format!(
                        "Reported evidence · {} · {}",
                        evidence.kind.label(),
                        evidence.reference
                    ),
                    Size::Small,
                    theme::INK_DIM,
                ),
                TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
            ));
        }
        if let Some(id) = report.and_then(|report| report.admission_id) {
            entry.spawn((
                theme::text(
                    format!("Report scoped to admission #{id}"),
                    Size::Small,
                    theme::INK_DIM,
                ),
                TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
            ));
        }
    });
}
