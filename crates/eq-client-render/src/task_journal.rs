//! The Quest Journal in the skin's own window (`TaskWnd`), as the Titanium
//! program fills it (0x56043e, checklist 6.567): the task and the quests the
//! player holds, the chosen one's steps and description, and the quests they
//! have finished.
//!
//! - The tasks are listed first and the quests after them, each by title,
//!   with a blank row between the two. A row turns red in its last two
//!   minutes (0x55e850). The choice is kept by the task, and is the first row
//!   until the player makes one.
//! - Steps are listed by stage, with a blank row before each later stage. A
//!   step not open yet shows only the program's question marks (0x55ed77).
//! - Remove asks first and gives the question ten seconds (inferred). The
//!   entry stays until the server takes it out (0x560556).
//! - Choosing a finished quest asks the server for its steps (0x56069a).
//!   The session takes one such request a second, so a quest chosen sooner
//!   waits its turn, and one that hears nothing asks twice more.
//! - The server's description can ask for the window to open; its key,
//!   Alt+Q, opens and closes it.
//!
//! Titanium's own column sorting, the monster missions and the shared tasks
//! have no part here: `EQEmu` sends this client no shared tasks. Where the
//! session takes no task requests, the journal is read only. The tasks'
//! words are the server's and are shown here only, never logged.
use crate::{
    Slot,
    clicks::Clicks,
    confirm::{Asked, Question},
    dialogs::stml,
    hud::messages::Messages,
    online::OnlineState,
    outbox::{Needs, Outbox},
    skinned::{Bound, Labelled, Listing},
    spellbook::SpellNames,
    task_offer::{self, TaskRow},
    task_words, theme,
    windows::{Shown, Stack, WindowId},
};
use bevy::{ecs::system::EntityCommands, prelude::*};
use eq_client_core::{
    Capability,
    tasks::{DoneStep, Objective, Step, TaskCommand, TaskEntry, TaskJournal, TaskKind, TaskSlot},
    world::ClientWorld,
};
use eq_client_script::parse::TaskList;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WINDOW: WindowId = WindowId::TaskJournal;
/// How long Remove's question waits for an answer (inferred).
const QUESTION_WAITS: Duration = Duration::from_secs(10);
/// How long after one request for a finished quest's steps the next may go:
/// over the second the session keeps between two.
const ASKS_EVERY: Duration = Duration::from_millis(1500);
/// How often the chosen finished quest's steps are asked for in all.
const ASKS: u8 = 3;
/// A task with less than this many seconds left is shown in red.
const HURRY: u64 = 120;

const TASK_INK: Color = Color::srgb_u8(0xdc, 0xdc, 0x80);
const HURRY_INK: Color = Color::srgb_u8(0xff, 0, 0);
const DONE_INK: Color = Color::srgb_u8(0, 0xff, 0);
const HIDDEN_INK: Color = Color::srgb_u8(0x80, 0x80, 0x80);

/// The program's strings for the journal's own words.
mod string {
    pub(super) const HIDDEN: u32 = 3474;
    pub(super) const UNLIMITED: u32 = 3475;
    pub(super) const DONE: u32 = 3476;
    pub(super) const REWARD: u32 = 3477;
    pub(super) const EXPERIENCE: u32 = 138;
    /// Platinum, gold, silver and copper, each with its amount.
    pub(super) const COINS: [u32; 4] = [2409, 2410, 2411, 2412];
    pub(super) const OPTIONAL: u32 = 6115;
    pub(super) const ANY_ZONE: u32 = 13205;
}

/// What the program asks before it removes an entry, by its kind; nothing
/// once the entry is gone.
pub(crate) fn question(
    world: &ClientWorld,
    question: Question,
    messages: Option<&Messages>,
) -> String {
    let Some(entry) = asked_entry(world, question) else {
        return String::new();
    };
    let title = &entry.description.title;
    let id = match entry.description.at.kind {
        TaskKind::Task => 8995,
        TaskKind::Quest => 8997,
    };
    messages
        .and_then(|messages| messages.formatted(id, std::slice::from_ref(title)))
        .unwrap_or_else(|| format!("Remove {title} from your journal?"))
}

/// Which entry the player chose: its slot and its task, which outlast the
/// server's telling it again in the next zone.
type Chosen = (TaskSlot, u32);

/// The finished list a choice in it was made on: the admission's and which.
type FinishedList = (Option<u64>, u64);

/// What the player chose in the journal, and what waits for an answer.
#[derive(Resource, Debug, Default)]
pub(crate) struct Selection {
    /// The admission and count of the last opening the server asked for.
    opened: (Option<u64>, u64),
    chosen: Option<Chosen>,
    /// The finished task chosen, by its place in the list it was chosen in.
    finished: Option<(FinishedList, u32)>,
    /// How often the chosen finished task's steps were asked for.
    asks: u8,
    /// When any finished task's steps were last asked for.
    asked: Option<Duration>,
    /// Remove's question, and when it was asked.
    removing: Option<(Question, Instant)>,
}

/// The finished list the world holds now.
fn finished_list(world: &ClientWorld) -> FinishedList {
    (world.session_id(), world.task_journal().listed())
}

fn chosen(entry: &TaskEntry) -> Chosen {
    (entry.description.at, entry.description.task_id)
}

/// The entries in the window's order: the tasks, then the quests, each by
/// title.
pub(crate) fn ordered(journal: &TaskJournal) -> Vec<&TaskEntry> {
    let mut entries: Vec<_> = journal.entries().iter().collect();
    entries.sort_by_key(|entry| {
        let description = &entry.description;
        (
            description.at.kind == TaskKind::Quest,
            description.title.to_lowercase(),
            description.at.slot,
        )
    });
    entries
}

impl Selection {
    /// The entry whose steps and description show: the player's choice while
    /// the journal holds it, else the first row's.
    fn entry<'a>(&self, journal: &'a TaskJournal) -> Option<&'a TaskEntry> {
        journal
            .entries()
            .iter()
            .find(|entry| self.chosen == Some(chosen(entry)))
            .or_else(|| ordered(journal).first().copied())
    }

    /// The chosen finished task's place, while the list it was chosen in
    /// stands.
    fn finished(&self, world: &ClientWorld) -> Option<u32> {
        self.finished
            .and_then(|(list, index)| (list == finished_list(world)).then_some(index))
    }

    /// Chooses a finished task, for a click or a script.
    fn finish(&mut self, list: FinishedList, index: u32) {
        if self.finished != Some((list, index)) {
            self.finished = Some((list, index));
            self.asks = 0;
        }
    }

    /// Asks for the chosen finished task's steps while they haven't come. A
    /// request that couldn't go counts too, so its refusal isn't said forever.
    fn ask(&mut self, world: &ClientWorld, outbox: &Outbox, now: Duration) {
        let Some(index) = self.finished(world) else {
            return;
        };
        if self.asks < ASKS
            && self.asked.is_none_or(|asked| now >= asked + ASKS_EVERY)
            && world.task_journal().history(index).is_none()
            && world.can(Capability::Tasks)
        {
            self.asks += 1;
            self.asked = Some(now);
            let _ = task_offer::send(world, outbox, TaskCommand::AskHistory { index });
        }
    }
}

/// Which of the window's lists this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    /// The tasks and quests held.
    Held,
    /// The chosen one's steps.
    Steps,
    /// The quests finished.
    Finished,
    /// The chosen finished one's steps.
    DoneSteps,
}

/// What a click on a row chooses.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Entry(TaskSlot, u32),
    Finished(u32),
}

/// A row as drawn; without cells it is a blank one.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    cells: Vec<String>,
    ink: Color,
    chosen: bool,
    row: Option<Row>,
}

/// One of the window's lists.
#[derive(Component, Clone, Debug)]
pub(crate) struct Rows {
    list: List,
    /// Each column's width, from the left.
    columns: Vec<f32>,
    drawn: Vec<Line>,
}

/// The window's text box, with the markup it last showed.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct Details(String);

/// The Remove button.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct RemoveButton;

/// The request timer beside the tasks. The program shows a timer the server
/// starts; this client hears of none, so it stays at rest.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct RequestTimer;

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn held_lines(
    journal: &TaskJournal,
    selection: &Selection,
    now: u64,
    messages: &Messages,
) -> Vec<Line> {
    let showing = selection.entry(journal).map(chosen);
    let mut lines: Vec<Line> = Vec::new();
    let mut last = None;
    for entry in ordered(journal) {
        let description = &entry.description;
        let at = description.at;
        let row = Some(Row::Entry(at, description.task_id));
        if last.replace(at.kind).is_some_and(|last| last != at.kind) {
            // A click on the blank row chooses the one below it.
            lines.push(Line {
                cells: Vec::new(),
                ink: Color::WHITE,
                chosen: false,
                row,
            });
        }
        let left = entry.seconds_left(now);
        let (letter, ink) = match at.kind {
            TaskKind::Task => ("T", TASK_INK),
            TaskKind::Quest => ("Q", Color::WHITE),
        };
        lines.push(Line {
            cells: vec![
                letter.to_owned(),
                description.title.clone(),
                left.map_or_else(
                    || messages.text(string::UNLIMITED, "Unlimited"),
                    |left| task_offer::clock(u32::try_from(left).unwrap_or(u32::MAX)),
                ),
            ],
            ink: if left.is_some_and(|left| left < HURRY) {
                HURRY_INK
            } else {
                ink
            },
            chosen: showing == Some(chosen(entry)),
            row,
        });
    }
    lines
}

/// A step's words with a capital first, as the journal shows them.
fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

fn zone_words(zone: i32, messages: &Messages) -> String {
    if zone == 0 {
        messages.text(string::ANY_ZONE, "All")
    } else {
        task_words::zone(zone).map_or_else(|| format!("Zone {zone}"), str::to_owned)
    }
}

fn objective_words(
    objective: &Objective,
    messages: &Messages,
    spells: Option<&SpellNames>,
) -> String {
    task_words::step(
        task_words::Step {
            activity_type: objective.activity_type,
            target: &objective.target_name,
            items: &objective.item_list,
            goal: objective.goal,
            skill: objective.skill_id,
            spell: objective.spell_id,
            words: &objective.description,
        },
        messages,
        spells,
    )
}

fn step_lines(entry: &TaskEntry, messages: &Messages, spells: Option<&SpellNames>) -> Vec<Line> {
    let mut steps: Vec<_> = entry.steps.values().collect();
    steps.sort_by_key(|step| (step.group, step.activity_id));
    let mut lines: Vec<Line> = Vec::new();
    let mut last = None;
    for step in steps {
        if last
            .replace(step.group)
            .is_some_and(|last| last != step.group)
        {
            lines.push(Line {
                cells: Vec::new(),
                ink: Color::WHITE,
                chosen: false,
                row: None,
            });
        }
        let hidden = || messages.text(string::HIDDEN, "???");
        let (cells, ink) = match &step.step {
            Step::Hidden { .. } => (vec![hidden(), String::new(), hidden()], HIDDEN_INK),
            Step::Shown(objective) => {
                let mut words = capital(&objective_words(objective, messages, spells));
                if objective.optional {
                    let optional = messages.text(string::OPTIONAL, "(Optional)");
                    words = format!("{} {words}", optional.trim_end());
                }
                let done = objective.done >= objective.goal;
                (
                    vec![
                        words,
                        if done {
                            messages.text(string::DONE, "Done")
                        } else {
                            format!("{}/{}", objective.done, objective.goal)
                        },
                        zone_words(objective.zone_id, messages),
                    ],
                    if done { DONE_INK } else { Color::WHITE },
                )
            }
        };
        lines.push(Line {
            cells,
            ink,
            chosen: false,
            row: None,
        });
    }
    lines
}

fn finished_lines(journal: &TaskJournal, finished: Option<u32>) -> Vec<Line> {
    let zone = jiff::tz::TimeZone::system();
    (0..)
        .zip(journal.completed())
        .map(|(index, task)| Line {
            cells: vec![
                "Q".to_owned(),
                task.title.clone(),
                crate::story::ctime(i64::from(task.completed_at), &zone),
            ],
            ink: Color::WHITE,
            chosen: finished == Some(index),
            row: Some(Row::Finished(index)),
        })
        .collect()
}

fn done_lines(steps: &[DoneStep], messages: &Messages) -> Vec<Line> {
    let signed = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
    steps
        .iter()
        .map(|step| Line {
            cells: vec![
                capital(&task_words::step(
                    task_words::Step {
                        activity_type: signed(step.activity_type),
                        target: &step.target_name,
                        items: &step.item_list,
                        goal: signed(step.goal),
                        // The server doesn't name these for a finished step.
                        skill: -1,
                        spell: 0,
                        words: &step.description,
                    },
                    messages,
                    None,
                )),
                messages.text(string::DONE, "Done"),
                zone_words(signed(step.zone_id), messages),
            ],
            ink: DONE_INK,
            chosen: false,
            row: None,
        })
        .collect()
}

/// The chosen entry's text as the box takes it (0x55e9ed): its description
/// as its steps stand, then its reward.
fn markup(entry: &TaskEntry, messages: &Messages, spells: Option<&SpellNames>) -> String {
    let step = |number: u32| {
        let step = entry.steps.get(&number.checked_sub(1)?)?;
        let Step::Shown(objective) = &step.step else {
            return None;
        };
        Some(task_words::Described {
            words: objective_words(objective, messages, spells),
            done: objective.done >= objective.goal,
        })
    };
    let mut text = task_words::describe(&entry.description.description, step);
    text.push_str("<br><br>");
    let rewards = &entry.description.rewards;
    let given: Vec<String> = [
        coins(rewards.coin_copper, messages),
        if rewards.experience {
            messages.text(string::EXPERIENCE, "You gain experience.")
        } else {
            String::new()
        },
        rewards.text.clone(),
    ]
    .into_iter()
    .filter(|words| !words.is_empty())
    .collect();
    if rewards.listed && !given.is_empty() {
        text.push_str(&messages.text(string::REWARD, "Reward:<br>"));
        for words in given {
            text.push_str(&words);
            text.push_str("<br>");
        }
    }
    text
}

/// A reward's coins, the largest first.
fn coins(copper: u32, messages: &Messages) -> String {
    [
        (copper / 1000, "platinum"),
        (copper / 100 % 10, "gold"),
        (copper / 10 % 10, "silver"),
        (copper % 10, "copper"),
    ]
    .into_iter()
    .zip(string::COINS)
    .filter(|((count, _), _)| *count != 0)
    .map(|((count, name), id)| {
        messages.official(id, &[count.to_string()], &format!("{count} {name}"))
    })
    .collect::<Vec<_>>()
    .join(", ")
}

/// Opens the window when the server's description asks for it.
fn follow(
    online: Res<OnlineState>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    mut selection: ResMut<Selection>,
) {
    let world = online.world();
    let session = world.session_id();
    let journal = world.task_journal();
    let asked = (session, journal.open_asked());
    if selection.opened != asked {
        selection.opened = asked;
        if asked.1 != 0 {
            shown.open(WINDOW);
            stack.raise(WINDOW);
        }
    }
}

/// Chooses the clicked row, asks the server for the chosen finished task's
/// steps, and asks the player before the chosen entry is removed.
fn buttons(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    mut selection: ResMut<Selection>,
    mut dialog: ResMut<Asked>,
    rows: Query<(&Interaction, &Row), Changed<Interaction>>,
    remove: Clicks<RemoveButton>,
    time: Res<Time<Real>>,
) {
    let world = online.world();
    for (interaction, row) in &rows {
        if *interaction != Interaction::Pressed {
            continue;
        }
        match *row {
            Row::Entry(at, task_id) => selection.chosen = Some((at, task_id)),
            Row::Finished(index) => selection.finish(finished_list(world), index),
        }
    }
    selection.ask(world, &outbox, time.elapsed());
    let entry = selection
        .entry(world.task_journal())
        .map(|entry| entry.generation);
    if remove.any()
        && let (Some(session_id), Some(generation)) = (world.session_id(), entry)
    {
        let question = Question::RemoveTask {
            session_id,
            generation,
        };
        if dialog.ask(question) {
            selection.removing = Some((question, Instant::now()));
        }
    }
}

/// Removes the entry once the player says Yes. The question goes with its
/// entry, and after its ten seconds.
fn answer(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    mut selection: ResMut<Selection>,
    mut dialog: ResMut<Asked>,
) {
    let Some((question, since)) = selection.removing else {
        return;
    };
    let entry = asked_entry(online.world(), question);
    if let Some(yes) = dialog.answer(question) {
        selection.removing = None;
        if yes && let Some(entry) = entry {
            let _ = remove(online.world(), &outbox, entry);
        }
    } else if dialog.question() != Some(question) {
        selection.removing = None;
    } else if entry.is_none() || since.elapsed() >= QUESTION_WAITS {
        dialog.withdraw();
        selection.removing = None;
    }
}

fn remove(
    world: &ClientWorld,
    outbox: &Outbox,
    entry: &TaskEntry,
) -> Result<(), crate::outbox::Refusal> {
    let command = TaskCommand::Cancel {
        generation: entry.generation,
        at: entry.description.at,
    };
    task_offer::send(world, outbox, command)
}

/// The entry Remove's question is about, while the journal holds it.
pub(crate) fn asked_entry(world: &ClientWorld, question: Question) -> Option<&TaskEntry> {
    let Question::RemoveTask {
        session_id,
        generation,
    } = question
    else {
        return None;
    };
    (world.session_id() == Some(session_id))
        .then(|| world.task_journal().entry(generation))
        .flatten()
}

/// Removes the journal's entry of this task for a script, without a question.
pub(crate) fn script_remove(
    task_id: u32,
    admission: Option<u64>,
    outbox: &Outbox,
    world: &ClientWorld,
) -> Result<(), String> {
    admitted(admission, world)?;
    let entry = world
        .task_journal()
        .entries()
        .iter()
        .find(|entry| entry.description.task_id == task_id)
        .ok_or("the journal doesn't hold this task")?;
    remove(world, &outbox.for_script(admission), entry).map_err(|refusal| refusal.text().to_owned())
}

/// Chooses the last time this task was finished for a script, as a click on
/// its row does, and the journal asks for its steps.
pub(crate) fn script_history(
    task_id: u32,
    admission: Option<u64>,
    commands: &mut Commands,
    world: &ClientWorld,
) -> Result<(), String> {
    admitted(admission, world)?;
    if !world.can(Capability::Tasks) {
        return Err("this session takes no task requests".into());
    }
    let index = (0..)
        .zip(world.task_journal().completed())
        .filter_map(|(index, task)| (task.task_id == task_id).then_some(index))
        .last()
        .ok_or("the finished list doesn't have this task")?;
    let list = finished_list(world);
    commands.queue(move |world: &mut World| {
        world.resource_mut::<Selection>().finish(list, index);
    });
    Ok(())
}

/// Whether a script's admission still stands.
fn admitted(admission: Option<u64>, world: &ClientWorld) -> Result<(), String> {
    if admission.is_some_and(|admission| world.session_id() != Some(admission)) {
        return Err("the task step's admission has ended".into());
    }
    Ok(())
}

const ROW_HEIGHT: f32 = 16.0;

/// Draws each list again when what it shows changes. A closed window has no
/// lists, so it costs nothing.
fn fill(
    mut commands: Commands,
    online: Res<OnlineState>,
    selection: Res<Selection>,
    (messages, spells): (Res<Messages>, Option<Res<SpellNames>>),
    mut lists: Query<(Entity, &mut Rows)>,
) {
    let journal = online.world().task_journal();
    for (entity, mut list) in &mut lists {
        let wanted = match list.list {
            List::Held => held_lines(journal, &selection, unix_now(), &messages),
            List::Steps => selection.entry(journal).map_or_else(Vec::new, |entry| {
                step_lines(entry, &messages, spells.as_deref())
            }),
            List::Finished => finished_lines(journal, selection.finished(online.world())),
            List::DoneSteps => selection
                .finished(online.world())
                .and_then(|index| journal.history(index))
                .map_or_else(Vec::new, |history| done_lines(&history.steps, &messages)),
        };
        if list.drawn == wanted {
            continue;
        }
        commands.entity(entity).despawn_children();
        let choices = match list.list {
            List::Held => Some(TaskList::Held),
            List::Finished => Some(TaskList::Finished),
            List::Steps | List::DoneSteps => None,
        };
        let mut places = 0..;
        for line in &wanted {
            let mut drawn = commands.spawn((
                Node {
                    height: px(ROW_HEIGHT),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(if line.chosen {
                    theme::BUTTON
                } else {
                    Color::NONE
                }),
                ChildOf(entity),
            ));
            if let Some(row) = line.row {
                drawn.insert((Button, row));
                // A script counts the tasks, not the blank rows.
                if !line.cells.is_empty()
                    && let Some((list, index)) = choices.zip(places.next())
                {
                    drawn.insert(TaskRow { list, index });
                }
            }
            let drawn = drawn.id();
            crate::list_cells::colored(
                &mut commands,
                drawn,
                line.cells.iter().cloned(),
                list.columns.iter().copied(),
                line.ink,
            );
        }
        list.drawn = wanted;
    }
}

/// Shows the chosen entry's description and reward.
fn details(
    mut commands: Commands,
    online: Res<OnlineState>,
    selection: Res<Selection>,
    (messages, spells): (Res<Messages>, Option<Res<SpellNames>>),
    mut boxes: Query<(Entity, &mut Details)>,
    mut timers: Query<&mut Text, With<RequestTimer>>,
) {
    for mut timer in &mut timers {
        if timer.0 != "00:00" {
            "00:00".clone_into(&mut timer.0);
        }
    }
    for (entity, mut shown) in &mut boxes {
        let wanted = selection
            .entry(online.world().task_journal())
            .map_or_else(String::new, |entry| {
                markup(entry, &messages, spells.as_deref())
            });
        if shown.0 != wanted {
            stml::show(&mut commands, entity, stml::Source::Task, &wanted);
            shown.0 = wanted;
        }
    }
}

/// How the window binds its skin's lists, text and buttons.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn tabs(&self) -> Option<crate::skinned::TabRules> {
        Some(crate::skinned::TabRules::default())
    }

    fn stretches_pages(&self) -> bool {
        true
    }

    fn resizing(&self) -> Option<crate::skinned::Resizing> {
        Some(crate::skinned::Resizing::Declared)
    }

    fn resizes_lists(&self) -> bool {
        true
    }

    fn list(&self, id: &str, _owner: WindowId) -> Option<Listing> {
        list(id).map(|_| Listing::Window)
    }

    fn list_rows(&self, id: &str, columns: Vec<f32>, rows: &mut EntityCommands<'_>) {
        if let Some(list) = list(id) {
            rows.insert(Rows {
                list,
                columns,
                drawn: Vec::new(),
            });
        }
    }

    fn text_words(&self, id: Option<&str>, _owner: WindowId, words: &mut EntityCommands<'_>) {
        if id == Some("TASK_Description") {
            words.insert(Details::default());
        }
    }

    fn label(&self, name: &str, _owner: WindowId) -> Option<Labelled> {
        (name == "TASK_TaskTimer").then(|| Labelled::carries(RequestTimer).first())
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<Bound> {
        (id == "TASK_AbandonButton")
            .then(|| Bound::carries(RemoveButton).and(Needs::Capability(Capability::Tasks)))
    }
}

fn list(id: &str) -> Option<List> {
    Some(match id {
        "TASK_TaskList" => List::Held,
        "TASK_TaskElementList" => List::Steps,
        "QUEST_TaskList" => List::Finished,
        "QUEST_TaskElementList" => List::DoneSteps,
        _ => return None,
    })
}

/// The window's state, without its systems.
pub(crate) fn state(app: &mut App) {
    app.init_resource::<Selection>();
}

/// Registers the window: the server or its key opens it, and its lists,
/// text and Remove follow the journal.
pub(crate) struct TaskJournalPlugin;

impl Plugin for TaskJournalPlugin {
    fn build(&self, app: &mut App) {
        state(app);
        app.add_systems(
            Update,
            (
                (buttons, answer).chain().in_set(Slot::Buttons),
                follow.in_set(Slot::Opening),
                (fill, details).in_set(Slot::Fill),
            ),
        );
    }
}
