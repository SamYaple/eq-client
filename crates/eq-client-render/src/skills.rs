//! The skin's Skills window, following the installed generation's list,
//! rank and numeric-column rules. Installed strings supply the words;
//! unknown profile/session inputs remain unknown.
use crate::online::OnlineState;
use bevy::prelude::*;
use eq_client_assets::{
    skills::{LookAhead, Presence, RankText, SkillCaps, SkillInputs, SkillRules},
    ui::InstalledClient,
};
use eq_client_core::world::ClientWorld;

/// Optional facts supplied only when their authoritative session fields are
/// mapped. Missing facts never acquire a guessed level bound.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SkillWindowInputs {
    pub(crate) look_ahead: LookAhead,
}

/// The most of each skill the installed program counts, there only where it
/// could be read.
#[derive(Resource, Clone, Debug)]
pub(crate) struct Caps(pub(crate) SkillCaps);

/// The installed rules and optional facts shared by Skills and its picker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListFacts {
    pub(crate) client: InstalledClient,
    pub(crate) inputs: SkillWindowInputs,
}

/// Read the same actual renderer resources in every skills-list consumer.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ListInputs<'w> {
    settings: Option<Res<'w, crate::ViewerSettings>>,
    facts: Option<Res<'w, SkillWindowInputs>>,
}

impl ListInputs<'_> {
    pub(crate) fn read(&self) -> ListFacts {
        ListFacts {
            client: self
                .settings
                .as_ref()
                .map_or_else(Default::default, |settings| settings.0.installed_client),
            inputs: self.facts.as_deref().copied().unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Projection {
    revision: u64,
    client: InstalledClient,
    inputs: SkillWindowInputs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    id: u32,
    name: String,
    rank: String,
    value: Option<i32>,
}

/// The Skills window's list, which the client fills from the player's
/// skills.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct SkillsList {
    /// Each column's width, from the left.
    columns: Vec<f32>,
    /// The rows last drawn, to redraw only when one changes.
    drawn: Option<Vec<Row>>,
    /// Inputs last projected; None also covers a newly created window.
    checked: Option<Projection>,
}

impl SkillsList {
    pub(crate) fn new(columns: Vec<f32>) -> Self {
        Self {
            columns,
            drawn: None,
            checked: None,
        }
    }
}

#[cfg(test)]
use eq_client_core::skills::RESET;

/// Rows established by the known class/profile inputs. A row dependent on
/// an unknown look-ahead bound stays withheld until that fact is supplied.
fn rows(
    world: &ClientWorld,
    client: InstalledClient,
    facts: SkillWindowInputs,
    messages: &crate::hud::messages::Messages,
) -> Vec<Row> {
    let Some(player) = world.player() else {
        return Vec::new();
    };
    let rules = client.skill_rules();
    let inputs = SkillInputs {
        race: player.race,
        class: player.class,
        level: player.level,
        look_ahead: facts.look_ahead,
    };
    let mut rows = Vec::new();
    for (index, raw) in player
        .skills
        .as_deref()
        .unwrap_or_default()
        .iter()
        .take(100)
        .enumerate()
    {
        let id = u32::try_from(index).expect("skill index below 100");
        if rules.presence(id, *raw, inputs) != Presence::Shown {
            continue;
        }
        let name = rules
            .name_string(id)
            .and_then(|name| messages.argument_free(name))
            .map_or_else(
                || {
                    eq_client_core::skills::name(id)
                        .map_or_else(|| format!("Skill {id}"), str::to_owned)
                },
                str::to_owned,
            );
        if let Some(row) = row(id, name, *raw, inputs, rules, messages) {
            rows.push(row);
        }
    }
    let common_variant = if crate::generations::installed(client).language_zero_selector {
        world
            .language_zero_selector()
            .map(eq_client_core::rules::LanguageZeroSelector::alternate_name)
    } else {
        None
    };
    for (index, raw) in player
        .languages
        .as_deref()
        .unwrap_or_default()
        .iter()
        .take(32)
        .enumerate()
    {
        let language = u8::try_from(index).expect("language index below 32");
        if !SkillRules::language_present(language, *raw) {
            continue;
        }
        let name = SkillRules::language_name_string(language, common_variant)
            .and_then(|name| messages.argument_free(name));
        // The unmapped EQMac selector establishes no name for this row.
        // Withhold its presentation while retaining the received proficiency.
        let unmapped = crate::generations::installed(client).hides_unmapped_common
            && (language == 0 && name.is_none());
        if unmapped {
            continue;
        }
        let name = name.map_or_else(|| format!("Language {language}"), str::to_owned);
        let id = 100 + u32::from(language);
        if let Some(row) = row(id, name, u32::from(*raw), inputs, rules, messages) {
            rows.push(row);
        }
    }
    rows.sort_by(|left, right| left.name.cmp(&right.name).then(left.id.cmp(&right.id)));
    rows
}

fn row(
    id: u32,
    name: String,
    raw: u32,
    inputs: SkillInputs,
    rules: &SkillRules,
    messages: &crate::hud::messages::Messages,
) -> Option<Row> {
    let text = rules.row_text(id, raw, inputs)?;
    let rank = match text.rank {
        RankText::String(id) => messages.text(id, "Rank unavailable"),
        RankText::TrainableAt(level) => {
            messages.official(0x871, &[level.to_string()], &format!("Level {level}"))
        }
        RankText::Unknown => "Rank unavailable".into(),
    };
    Some(Row {
        id,
        name,
        rank,
        value: text.value,
    })
}

/// The height of a row of the list.
const ROW_HEIGHT: f32 = 16.0;

/// Fills the Skills window's list again whenever a skill or its value
/// changes.
pub(crate) fn fill(
    mut commands: Commands,
    online: Res<OnlineState>,
    facts: ListInputs,
    messages: Res<crate::hud::messages::Messages>,
    mut lists: Query<(Entity, &mut SkillsList, Option<&Children>)>,
) {
    let facts = facts.read();
    let input = Projection {
        revision: online.world().skills_revision(),
        client: facts.client,
        inputs: facts.inputs,
    };
    // No list, or every existing list is current: no row allocation or sorting.
    if !messages.is_changed() && lists.iter().all(|(_, list, _)| list.checked == Some(input)) {
        return;
    }
    let wanted = rows(online.world(), input.client, input.inputs, &messages);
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
        for row in &wanted {
            let cells = [
                row.name.clone(),
                row.rank.clone(),
                row.value
                    .map_or_else(String::new, |value| value.to_string()),
            ];
            let line = commands
                .spawn((
                    Node {
                        height: px(ROW_HEIGHT),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ChildOf(entity),
                ))
                .id();
            crate::list_cells::text(&mut commands, line, cells, list.columns.iter().copied());
        }
        list.drawn = Some(wanted.clone());
    }
}

/// Registers the Skills window's list, filled while it shows.
pub(crate) struct SkillsPlugin;

impl Plugin for SkillsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, fill.in_set(crate::Slot::Fill));
    }
}

/// How the skills window and the skill selector bind their skins: each
/// has one list.
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn title(&self, owner: crate::windows::WindowId) -> Option<&'static str> {
        (owner == crate::windows::WindowId::SkillSelect).then(|| owner.describe().title)
    }

    fn list(&self, id: &str, owner: crate::windows::WindowId) -> Option<crate::skinned::Listed> {
        use crate::windows::WindowId;
        match (owner, id) {
            (WindowId::Skills, "SkillList") => {
                Some(crate::skinned::Listed::carries(SkillsList::new))
            }
            (WindowId::SkillSelect, "SKSW_SkillSelectorList") => Some(
                crate::skinned::Listed::carries(crate::abilities::picker::PickRows::new),
            ),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
