//! Training at a guildmaster, as the official client does: the trade key on
//! the player's own guildmaster asks to train, the answer opens the skin's
//! Training window with the skills the guildmaster teaches, Train practices
//! the chosen one, and Done or closing the window leaves. The session
//! decides what may be practiced; this module keeps the window with the
//! world's training.
use crate::{
    Slot,
    online::OnlineState,
    outbox::Outbox,
    theme,
    windows::{Shown, WindowId},
};
use bevy::prelude::*;
use eq_client_core::abilities::SkillCommand;
use eq_client_core::{
    ClientCommand, Coins,
    training::{PracticePoints, TrainingRequest, TrainingSubject, practice_cost},
    world::ClientWorld,
};

/// Guildmasters' classes: the warrior's 20 to the berserker's 35.
const GUILDMASTERS: std::ops::RangeInclusive<u8> = 20..=35;

/// Whether a spawn of this class trains players: a guildmaster.
pub(crate) fn is_guildmaster(class: Option<u8>) -> bool {
    class.is_some_and(|class| GUILDMASTERS.contains(&class))
}

/// The skill chosen in the Training window's list, which Train practices.
#[derive(Resource, Default)]
pub(crate) struct Chosen(pub(crate) Option<TrainingSubject>);

/// The Training window's state, without its systems.
pub(crate) fn state(app: &mut App) {
    app.init_resource::<Chosen>();
}

/// Registers the Training window: the guildmaster's answer opens it, its
/// buttons act, and its list is filled while it shows.
pub(crate) struct TrainingPlugin;

impl Plugin for TrainingPlugin {
    fn build(&self, app: &mut App) {
        state(app);
        app.add_systems(
            Update,
            (
                buttons.in_set(Slot::Buttons),
                window.in_set(Slot::Opening),
                fill.in_set(Slot::Fill),
            ),
        );
    }
}

/// The Training window's Train button.
#[derive(Component)]
pub(crate) struct TrainButton;

/// A row of the Training window's list: the skill it offers, and its place
/// from the top.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SkillRow {
    pub(crate) subject: TrainingSubject,
    pub(crate) index: usize,
}

/// The Training window's list of skills, which the client fills from the
/// guildmaster's answer and the player's skills.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct SkillRows {
    /// Each column's width, from the left.
    columns: Vec<f32>,
    /// The rows last drawn, to redraw only when one changes.
    drawn: Option<Vec<Row>>,
    /// Inputs last projected; None also covers a newly created window.
    checked: Option<Inputs>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Inputs {
    skills: u64,
    training: u64,
    chosen: Option<TrainingSubject>,
}

impl SkillRows {
    pub(crate) fn new(columns: Vec<f32>) -> Self {
        Self {
            columns,
            drawn: None,
            checked: None,
        }
    }
}

/// A row as drawn: the skill, its name, its value and the next practice's
/// cost, and whether it is the one chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    subject: TrainingSubject,
    name: String,
    value: Option<u32>,
    cost: Option<Coins>,
    chosen: bool,
}

/// The skills the guildmaster teaches, by name, with the player's value and
/// what the next practice costs.
fn rows(
    world: &ClientWorld,
    chosen: Option<TrainingSubject>,
    messages: &crate::hud::messages::Messages,
) -> Vec<Row> {
    let Some(offer) = world.training() else {
        return Vec::new();
    };
    let skills = world
        .player()
        .and_then(|player| player.skills.as_deref())
        .unwrap_or_default();
    let mut rows: Vec<Row> = (0..offer.caps.len())
        .filter_map(|index| {
            let skill = u32::try_from(index).ok()?;
            if offer.cap(skill) == 0 {
                return None;
            }
            let value = skills.get(index).copied();
            Some(Row {
                subject: TrainingSubject::Skill(skill),
                name: eq_client_core::skills::name(skill)
                    .map_or_else(|| format!("Skill {skill}"), str::to_owned),
                value,
                cost: value.map(|value| in_coins(practice_cost(value))),
                chosen: chosen == Some(TrainingSubject::Skill(skill)),
            })
        })
        .collect();
    let common_variant = world
        .language_zero_selector()
        .map(eq_client_core::rules::LanguageZeroSelector::alternate_name);
    rows.extend(
        offer
            .language_caps
            .iter()
            .enumerate()
            .filter_map(|(index, cap)| {
                let language = u8::try_from(index).ok()?;
                let subject = TrainingSubject::Language(language);
                if *cap == 0 || language >= eq_client_core::training::LANGUAGES {
                    return None;
                }
                let value = world.player().and_then(|player| subject.value(player));
                let name = eq_client_assets::skills::SkillRules::language_name_string(
                    language,
                    common_variant,
                )
                .and_then(|id| messages.argument_free(id))
                .map_or_else(|| format!("Language {language}"), str::to_owned);
                Some(Row {
                    subject,
                    name,
                    value,
                    cost: value.map(|value| in_coins(practice_cost(value))),
                    chosen: chosen == Some(subject),
                })
            }),
    );
    rows.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then(left.subject.update_id().cmp(&right.subject.update_id()))
    });
    rows
}

/// A price in copper as the fewest coins: platinum first.
fn in_coins(copper: u64) -> Coins {
    let take = |worth: u64, left: &mut u64| {
        let count = u32::try_from(*left / worth).unwrap_or(u32::MAX);
        *left %= worth;
        count
    };
    let mut left = copper;
    Coins {
        platinum: take(1000, &mut left),
        gold: take(100, &mut left),
        silver: take(10, &mut left),
        copper: take(1, &mut left),
    }
}

/// Sends one training request; a refusal shows in the chat.
fn ask(request: TrainingRequest, world: &ClientWorld, outbox: &Outbox) {
    let _ = outbox.post(world, |stamp| {
        ClientCommand::Skill(stamp.on(SkillCommand::Train { request }))
    });
}

/// Where the Training window stands with the guildmaster it was opened for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Opened {
    /// No training.
    #[default]
    Closed,
    /// Open for this guildmaster.
    For(u16),
    /// Closed by the player, while leaving this guildmaster is under way.
    Leaving(u16),
}

/// Keeps the Training window with the training: it opens when the
/// guildmaster answers and closes when training ends. A window the player
/// closes, with Done or otherwise, leaves, and stays closed until the
/// training has ended.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn window(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    mut shown: ResMut<Shown>,
    mut chosen: ResMut<Chosen>,
    mut opened: Local<Opened>,
    mut seen_revision: Local<u64>,
) {
    let training = online.world().training().map(|offer| offer.trainer);
    let revision = online.world().training_revision();
    // Ended and a fresh offer can both arrive between display frames.
    // A new accepted offer must not inherit the old window's Leaving state.
    if training.is_some() && revision != *seen_revision && matches!(*opened, Opened::Leaving(_)) {
        *opened = Opened::Closed;
    }
    *seen_revision = revision;
    match (training, *opened) {
        (Some(trainer), Opened::For(open) | Opened::Leaving(open)) if open == trainer => {
            if *opened == Opened::For(trainer) && !shown.is_open(WindowId::Training) {
                ask(TrainingRequest::End, online.world(), &outbox);
                *opened = Opened::Leaving(trainer);
            }
        }
        (Some(trainer), _) => {
            shown.open(WindowId::Training);
            *opened = Opened::For(trainer);
            chosen.0 = None;
        }
        (None, Opened::For(_) | Opened::Leaving(_)) => {
            shown.close(WindowId::Training);
            *opened = Opened::Closed;
        }
        (None, Opened::Closed) => (),
    }
}

/// Chooses the clicked row's skill, and practices the chosen one when Train
/// is pressed.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn buttons(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    mut chosen: ResMut<Chosen>,
    rows: Query<(&Interaction, &SkillRow), Changed<Interaction>>,
    train: crate::clicks::Clicks<TrainButton>,
) {
    for (interaction, row) in &rows {
        if *interaction == Interaction::Pressed && chosen.0 != Some(row.subject) {
            chosen.0 = Some(row.subject);
        }
    }
    if train.any()
        && let Some(offer) = online.world().training()
        && let Some(subject) = chosen.0
    {
        ask(
            TrainingRequest::PracticeAt {
                trainer: offer.trainer,
                subject,
            },
            online.world(),
            &outbox,
        );
    }
}

/// The height of a row of the list.
const ROW_HEIGHT: f32 = 16.0;

/// Fills the Training window's list again whenever a row changes: a skill's
/// value, its cost or the choice.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameters are value wrappers.
pub(crate) fn fill(
    mut commands: Commands,
    online: Res<OnlineState>,
    chosen: Res<Chosen>,
    messages: Res<crate::hud::messages::Messages>,
    mut lists: Query<(Entity, &mut SkillRows, Option<&Children>)>,
) {
    let input = Inputs {
        skills: online.world().skills_revision(),
        training: online.world().training_revision(),
        chosen: chosen.0,
    };
    // No list, or every existing list is current: no row allocation or sorting.
    if !messages.is_changed() && lists.iter().all(|(_, list, _)| list.checked == Some(input)) {
        return;
    }
    let wanted = rows(online.world(), chosen.0, &messages);
    for (entity, mut list, children) in &mut lists {
        if !messages.is_changed() && list.checked == Some(input) {
            continue;
        }
        list.checked = Some(input);
        if list.drawn.as_ref() == Some(&wanted) {
            continue;
        }
        if let Some(children) = children {
            for child in children {
                commands.entity(*child).despawn();
            }
        }
        for (index, row) in wanted.iter().enumerate() {
            let coin = |count: fn(Coins) -> u32| {
                row.cost
                    .map_or_else(String::new, |cost| count(cost).to_string())
            };
            let cells = [
                row.name.clone(),
                // The official client's rank for a value is not known yet.
                String::new(),
                row.value
                    .map_or_else(String::new, |value| value.to_string()),
                coin(|cost| cost.platinum),
                coin(|cost| cost.gold),
                coin(|cost| cost.silver),
                coin(|cost| cost.copper),
            ];
            let line = commands
                .spawn((
                    Button,
                    SkillRow {
                        subject: row.subject,
                        index,
                    },
                    Node {
                        height: px(ROW_HEIGHT),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(if row.chosen {
                        theme::BUTTON
                    } else {
                        Color::NONE
                    }),
                    ChildOf(entity),
                ))
                .id();
            crate::list_cells::text(&mut commands, line, cells, list.columns.iter().copied());
        }
        list.drawn = Some(wanted.clone());
    }
}

/// The player's practice points, as the Training window counts them.
pub(crate) fn practice_points(world: &ClientWorld) -> String {
    match world.training_points() {
        PracticePoints::Balance(points) => points.to_string(),
        PracticePoints::Unknown => String::new(),
    }
}

/// How the Training window binds its Train button.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn list(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Listing> {
        (id == "SkillList").then_some(crate::skinned::Listing::Training)
    }

    fn label(
        &self,
        name: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Labelled> {
        use crate::skinned::{Labelled, Shows};
        use eq_client_core::money::{Coin, CoinPlace};
        if name == "TRNW_PracticeCount" {
            return Some(Labelled::carries(Shows::PracticePoints));
        }
        name.strip_prefix("TRNW_CoinCount")
            .and_then(|index| index.parse::<usize>().ok())
            .and_then(|index| Coin::ALL.get(index))
            .map(|coin| Labelled::carries(Shows::Coins(CoinPlace::Purse, *coin)))
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        (id == "TrainButton").then(|| {
            crate::skinned::Bound::new("Trains", |drawn, site| {
                drawn.insert((
                    Button,
                    TrainButton,
                    crate::skinned::SkinButton(site.button.look.clone()),
                    crate::outbox::Needs::Capability(eq_client_core::Capability::Training),
                ));
            })
        })
    }
}

#[cfg(test)]
mod tests;
