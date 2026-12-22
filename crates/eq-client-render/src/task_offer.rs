//! The tasks an NPC offers, in the skin's task select window
//! (`TaskSelectWnd`), as the Titanium program shows them (checklist 6.560).
//!
//! - An offer opens the window with its first task chosen and shown
//!   (0x55bf0e). The list gives each task's title and how long it may take:
//!   the seconds as hours, minutes and seconds, or a word for the code the
//!   server sends in their place. The text box shows the chosen task's
//!   description and the zone it begins in (0x55bbcc).
//! - Accept takes the chosen task. Decline All, the close box and Escape all
//!   hide the program's window, and hiding it answers with no task
//!   (0x55bdc8), so each of them declines the offer here.
//! - Twice a second the program looks for the giver, and hides the window
//!   once they are gone or more than 60 units away, height left out
//!   (0x55bb5e), which declines too. A quest on the player or on an item
//!   offers in the player's own name, so they are the giver and never leave.
//!   An offer in no spawn's name is declined at the first look.
//! - The next offer replaces the window's, and starts again from its first
//!   task. A press made on the earlier offer answers nothing: each answer
//!   names the offer it was made on.
//!
//! Where the session takes no task requests, the offer is shown and its
//! buttons are greyed out. The task's words are the server's and are shown
//! here only, never logged; each request logs its ids.
use crate::controls_base::{Button, Interaction};
use crate::{
    Slot,
    clicks::Clicks,
    dialogs::stml,
    hud::messages::Messages,
    online::OnlineState,
    outbox::{Needs, Outbox},
    skinned::{Bound, Listing},
    spellbook::SpellNames,
    task_journal, task_words, theme,
    windows::{Shown, Stack, WindowId},
};
use bevy::{ecs::system::EntityCommands, prelude::*};
use eq_client_core::{
    Capability, ClientCommand,
    tasks::{OfferedTask, TaskCommand, TaskOffer},
    world::ClientWorld,
};
use eq_client_script::parse::{TaskList, TaskRequest};
use std::time::Duration;

const WINDOW: WindowId = WindowId::TaskOffer;
/// The string that names the zone a task begins in, with its own line breaks
/// and color.
const BEGINS_IN: u32 = 6029;

/// How often the window looks for the giver, and how far away they may be.
const LOOKS: Duration = Duration::from_millis(500);
const REACH: f32 = 60.0;

/// The offer the window shows, and the task chosen in it.
#[derive(Resource, Debug, Default)]
pub(crate) struct Choice {
    /// The admission and generation of the offer the window opened for.
    opened: Option<(u64, u64)>,
    /// The chosen task's place in the offer.
    index: usize,
    /// When the window next looks for the giver.
    looks: Duration,
}

impl Choice {
    /// The offer the window shows, while it is still the world's.
    fn offer<'a>(&self, world: &'a ClientWorld) -> Option<&'a TaskOffer> {
        world
            .task_offer()
            .filter(|offer| self.opened == Some((offer.session_id, offer.generation)))
    }

    /// The chosen task of the offer the window shows.
    fn task<'a>(&self, world: &'a ClientWorld) -> Option<&'a OfferedTask> {
        self.offer(world)?.offers.tasks.get(self.index)
    }
}

/// A button of the window.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Takes the chosen task.
    Accept,
    /// Takes none.
    Decline,
}

/// A task's row in either task window by its list and its place there, for a
/// script's click.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TaskRow {
    pub(crate) list: TaskList,
    pub(crate) index: usize,
}

/// A row of the window's list: an offered task, by its place in the offer.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Row(usize);

/// Sends one task request, from either task window or a script, and logs it
/// by its ids. A refusal is said in chat.
pub(crate) fn send(
    world: &ClientWorld,
    outbox: &Outbox,
    command: TaskCommand,
) -> Result<(), crate::outbox::Refusal> {
    let request = format!("{command:?}");
    outbox.post(world, |stamp| ClientCommand::Task(stamp.on(command)))?;
    info!(request, "Task request sent");
    Ok(())
}

/// Sends an answer to this offer, and closes it here once sent. A refusal is
/// said in chat and leaves the offer open.
pub(crate) fn answer(
    online: &mut OnlineState,
    outbox: &Outbox,
    generation: u64,
    command: TaskCommand,
) -> Result<(), crate::outbox::Refusal> {
    send(online.world(), outbox, command)?;
    online.close_task_offer(generation);
    Ok(())
}

/// Chooses the clicked row's task, and answers the offer as the clicked
/// button says.
fn buttons(
    mut online: ResMut<OnlineState>,
    outbox: ResMut<Outbox>,
    mut choice: ResMut<Choice>,
    rows: Query<(&Interaction, &Row), Changed<Interaction>>,
    answers: Clicks<Answer>,
) {
    for (interaction, Row(index)) in &rows {
        if *interaction == Interaction::Pressed && choice.index != *index {
            choice.index = *index;
        }
    }
    let Some(clicked) = answers.iter().next().copied() else {
        return;
    };
    let Some(generation) = choice.offer(online.world()).map(|offer| offer.generation) else {
        return;
    };
    let command = match clicked {
        Answer::Accept => {
            let Some(task) = choice.task(online.world()) else {
                return;
            };
            TaskCommand::Accept {
                generation,
                task_id: task.task_id,
            }
        }
        Answer::Decline => TaskCommand::DeclineAll { generation },
    };
    let _ = answer(&mut online, &outbox, generation, command);
}

/// Whether the one who made this offer is still by the player.
fn giver_near(world: &ClientWorld, offer: &TaskOffer) -> bool {
    let Some((giver, player)) = u16::try_from(offer.offers.giver).ok().zip(world.player()) else {
        return false;
    };
    giver == player.spawn_id
        || world.spawn(giver).is_some_and(|giver| {
            eq_client_core::entities::within_level(player.position, giver.state.position, REACH)
        })
}

/// Keeps the window with the offer: a new offer opens it on its first task,
/// and it closes once the offer or its giver is gone. Closing the window declines the
/// offer, as in the program; where the session takes no answer, it only puts
/// the offer away.
fn window(
    mut online: ResMut<OnlineState>,
    outbox: ResMut<Outbox>,
    (mut shown, mut stack): (ResMut<Shown>, ResMut<Stack>),
    mut choice: ResMut<Choice>,
    time: Res<Time<Real>>,
) {
    let world = online.world();
    let now = time.elapsed();
    let offer = world.task_offer();
    let offered = offer.map(|offer| (offer.session_id, offer.generation));
    match offered {
        Some((_, generation)) if offered == choice.opened => {
            if shown.is_open(WINDOW) {
                if now < choice.looks {
                    return;
                }
                choice.looks = now + LOOKS;
                if offer.is_some_and(|offer| giver_near(world, offer)) {
                    return;
                }
                shown.close(WINDOW);
            }
            if world.can(Capability::Tasks) {
                let _ = send(world, &outbox, TaskCommand::DeclineAll { generation });
            }
            online.close_task_offer(generation);
            *choice = Choice::default();
        }
        Some(_) => {
            *choice = Choice {
                opened: offered,
                index: 0,
                looks: now + LOOKS,
            };
            shown.open(WINDOW);
            stack.raise(WINDOW);
        }
        None if choice.opened.is_some() => {
            shown.close(WINDOW);
            *choice = Choice::default();
        }
        None => {}
    }
}

/// A script's answer to the offer of the current admission, or its request
/// about the journal.
pub(crate) fn script_answer(
    request: TaskRequest,
    admission: Option<u64>,
    commands: &mut Commands,
    outbox: &Outbox,
    online: &mut OnlineState,
) -> Result<(), String> {
    let accepted = match request {
        TaskRequest::Accept(task_id) => Some(task_id),
        TaskRequest::Decline => None,
        TaskRequest::Remove(task_id) => {
            return task_journal::script_remove(task_id, admission, outbox, online.world());
        }
        TaskRequest::History(task_id) => {
            return task_journal::script_history(task_id, admission, commands, online.world());
        }
    };
    let offer = online
        .world()
        .task_offer()
        .filter(|offer| admission.is_none_or(|admission| offer.session_id == admission))
        .ok_or("no NPC offers a task now")?;
    let generation = offer.generation;
    let command = match accepted {
        Some(task_id) if offer.task(task_id).is_none() => {
            return Err("the current offer doesn't have this task".into());
        }
        Some(task_id) => TaskCommand::Accept {
            generation,
            task_id,
        },
        None => TaskCommand::DeclineAll { generation },
    };
    answer(online, &outbox.for_script(admission), generation, command)
        .map_err(|refusal| refusal.text().to_owned())
}

/// The window's list of tasks.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct Rows {
    /// Each column's width, from the left.
    columns: Vec<f32>,
    /// What each row says, and the row chosen, as last drawn.
    drawn: Option<(Vec<[String; 2]>, usize)>,
}

/// The window's text box, which shows the chosen task.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct Details {
    /// Whether it was drawn yet.
    drawn: bool,
    /// The chosen task as last drawn.
    task: Option<OfferedTask>,
}

/// How long a task may take: hours, minutes and seconds, or the word for the
/// server's code where it sends no seconds (0x55bf0e).
pub(crate) fn duration(seconds: u32, code: u32, messages: &Messages) -> String {
    if seconds == 0 {
        let (id, fallback) = match code {
            1 => (6038, "Short"),
            2 => (6037, "Medium"),
            3 => (6036, "Long"),
            _ => (3475, "Unlimited"),
        };
        return messages.text(id, fallback);
    }
    clock(seconds)
}

/// Seconds as the task windows write them: hours, minutes and seconds.
pub(crate) fn clock(seconds: u32) -> String {
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    format!("{:02}:{:02}:{seconds:02}", minutes / 60, minutes % 60)
}

const ROW_HEIGHT: f32 = 16.0;

/// Draws the offered tasks in the list whenever they or the choice change.
fn fill(
    mut commands: Commands,
    online: Res<OnlineState>,
    choice: Res<Choice>,
    messages: Res<Messages>,
    mut lists: Query<(Entity, &mut Rows, &mut ScrollPosition)>,
) {
    if lists.is_empty() {
        return;
    }
    let tasks = choice
        .offer(online.world())
        .map_or(&[][..], |offer| &offer.offers.tasks);
    let wanted: Vec<[String; 2]> = tasks
        .iter()
        .map(|task| {
            [
                task.title.clone(),
                duration(task.duration_seconds, task.duration_code, &messages),
            ]
        })
        .collect();
    for (entity, mut list, mut scroll) in &mut lists {
        if list
            .drawn
            .as_ref()
            .is_some_and(|(rows, index)| *rows == wanted && *index == choice.index)
        {
            continue;
        }
        if list.drawn.as_ref().is_none_or(|(rows, _)| *rows != wanted) {
            scroll.0 = Vec2::ZERO;
        }
        commands.entity(entity).despawn_children();
        for (index, cells) in wanted.iter().enumerate() {
            let line = commands
                .spawn((
                    Button,
                    Row(index),
                    TaskRow {
                        list: TaskList::Offered,
                        index,
                    },
                    Node {
                        height: px(ROW_HEIGHT),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(if index == choice.index {
                        theme::BUTTON
                    } else {
                        Color::NONE
                    }),
                    ChildOf(entity),
                ))
                .id();
            crate::list_cells::text(
                &mut commands,
                line,
                cells.iter().cloned(),
                list.columns.iter().copied(),
            );
        }
        list.drawn = Some((wanted.clone(), choice.index));
    }
}

/// The chosen task's text as the box takes it (0x55bbcc): its description,
/// with nothing done yet, and the zone it begins in where its first step
/// names one. The program shows no steps or reward here.
fn markup(task: &OfferedTask, messages: &Messages, spells: Option<&SpellNames>) -> String {
    let step = |number: u32| {
        let step = task.steps.iter().find(|step| step.index + 1 == number)?;
        Some(task_words::Described {
            words: task_words::step(
                task_words::Step {
                    activity_type: step.activity_type,
                    target: &step.target_name,
                    items: &step.item_list,
                    goal: step.goal,
                    skill: step.skill_id,
                    spell: step.spell_id,
                    words: &step.description,
                },
                messages,
                spells,
            ),
            done: false,
        })
    };
    let mut text = task_words::describe(&task.description, step);
    if let Some(zone) = task
        .steps
        .iter()
        .find(|step| step.index == 0 && task_words::known(step.activity_type))
        .and_then(|step| task_words::zone(step.zone_id))
    {
        text.push_str(
            &messages
                .formatted(BEGINS_IN, &[zone.to_owned()])
                .unwrap_or_else(|| format!("<br><br>This task begins in {zone}.")),
        );
    }
    text
}

/// Shows the chosen task in the text box, from its top.
fn details(
    mut commands: Commands,
    online: Res<OnlineState>,
    choice: Res<Choice>,
    (messages, spells): (Res<Messages>, Option<Res<SpellNames>>),
    mut boxes: Query<(Entity, &mut Details, &ChildOf)>,
    mut scrolls: Query<&mut ScrollPosition>,
) {
    let task = choice.task(online.world());
    for (entity, mut shown, parent) in &mut boxes {
        if !messages.is_changed() && shown.drawn && shown.task.as_ref() == task {
            continue;
        }
        shown.drawn = true;
        shown.task = task.cloned();
        if let Ok(mut scroll) = scrolls.get_mut(parent.parent()) {
            scroll.0 = Vec2::ZERO;
        }
        let markup = task.map_or_else(String::new, |task| {
            markup(task, &messages, spells.as_deref())
        });
        stml::show(&mut commands, entity, stml::Source::Task, &markup);
    }
}

/// How the window binds its skin's list, text and buttons.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn list(&self, id: &str, _owner: WindowId) -> Option<Listing> {
        (id == "TaskList").then_some(Listing::Window)
    }

    fn list_rows(&self, _id: &str, columns: Vec<f32>, rows: &mut EntityCommands<'_>) {
        rows.insert(Rows {
            columns,
            drawn: None,
        });
    }

    fn resizes_lists(&self) -> bool {
        true
    }

    fn resizing(&self) -> Option<crate::skinned::Resizing> {
        Some(crate::skinned::Resizing::Declared)
    }

    fn text_words(&self, id: Option<&str>, _owner: WindowId, words: &mut EntityCommands<'_>) {
        if id == Some("Description") {
            words.insert(Details::default());
        }
    }

    fn button(&self, id: &str, _owner: WindowId) -> Option<Bound> {
        let answer = match id {
            "AcceptButton" => Answer::Accept,
            "DeclineButton" => Answer::Decline,
            _ => return None,
        };
        Some(Bound::carries(answer).and(Needs::Capability(Capability::Tasks)))
    }
}

/// The window's state, without its systems.
pub(crate) fn state(app: &mut App) {
    app.init_resource::<Choice>();
}

/// Registers the window: an offer opens it, its buttons answer, and its list
/// and text follow the choice.
pub(crate) struct TaskOfferPlugin;

impl Plugin for TaskOfferPlugin {
    fn build(&self, app: &mut App) {
        state(app);
        app.add_systems(
            Update,
            (
                buttons.in_set(Slot::Buttons),
                window.in_set(Slot::Opening),
                (fill, details).in_set(Slot::Fill),
            ),
        );
    }
}
