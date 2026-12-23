//! What the Options windows' drop-downs choose.
use super::{filters, option_lists::Selection};
use crate::{
    online::OnlineState,
    options::OptionsState,
    skinned::{Chooses, DropDown},
    theme,
};
use bevy::prelude::*;
use eq_client_core::{
    exchange::PlayerTrade,
    filters::FilterCategory,
    options::{DisplayChoice, Level, NoSafeDrop, UiFont},
};

/// The Keyboard page's filter: the choice its drop-down shows, by name.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KeyFilter(pub(crate) Option<String>);

/// What one of the Options windows' drop-downs chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OptionChoice {
    /// Which keys the Keyboard page lists.
    KeyFilter,
    /// A setting kept as its place in the skin's list.
    OptionLevel(Level),
    ItemDropping,
    Display(DisplayChoice),
    Font,
    /// Which incoming player trade requests to take.
    PlayerTrade,
    /// How a filter shows its lines; without one, the filter selected in the
    /// page's list.
    FilterMode(Option<FilterCategory>),
}

const DROPPING: [NoSafeDrop; 3] = [NoSafeDrop::Ask, NoSafeDrop::Fast, NoSafeDrop::Never];
const TRADES: [PlayerTrade; 3] = [
    PlayerTrade::Everyone,
    PlayerTrade::PartyOnly,
    PlayerTrade::NoOne,
];

/// The skin's own three choices, or these words.
fn three(authored: &[String], words: [&str; 3]) -> Vec<String> {
    if authored.len() == 3 {
        authored.to_vec()
    } else {
        words.map(str::to_owned).into()
    }
}

impl Chooses for OptionChoice {
    fn listed(&self, authored: &[String]) -> Vec<String> {
        match self {
            Self::KeyFilter | Self::OptionLevel(_) => authored.to_vec(),
            Self::FilterMode(_) | Self::Font => Vec::new(),
            Self::ItemDropping => three(
                authored,
                ["With confirmation", "Without confirmation", "Never"],
            ),
            Self::PlayerTrade => three(authored, ["Everyone", "Party members only", "No one"]),
            Self::Display(kind) => kind
                .labels()
                .iter()
                .map(|label| (*label).to_owned())
                .collect(),
        }
    }

    fn choices(&self, world: &mut World, authored: &[String]) -> Option<Vec<String>> {
        match self {
            Self::Font => world
                .get_resource::<theme::FontChoice>()
                .map(|fonts| fonts.families.clone()),
            Self::FilterMode(category) => {
                let generation = world
                    .get_resource::<OnlineState>()
                    .map(|online| online.world().generation());
                let category = category.or_else(|| {
                    world
                        .get_resource_mut::<Selection>()
                        .map(|mut selected| selected.open_modes())
                });
                Some(
                    category
                        .zip(generation)
                        .map_or_else(Vec::new, |(category, generation)| {
                            category
                                .modes(generation)
                                .into_iter()
                                .map(|mode| self.mode_label(authored, mode).to_owned())
                                .collect()
                        }),
                )
            }
            _ => Some(self.listed(authored)),
        }
    }

    fn choose(&self, world: &mut World, index: usize, choice: &str) {
        match *self {
            Self::KeyFilter => world.resource_mut::<KeyFilter>().0 = Some(choice.to_owned()),
            Self::Font => {
                if let Some(mut fonts) = world.get_resource_mut::<theme::FontChoice>() {
                    fonts.pending = UiFont::named(if index == 0 { "" } else { choice });
                }
            }
            Self::FilterMode(category) => {
                let category = category.or_else(|| {
                    world
                        .get_resource::<Selection>()
                        .map(Selection::modes_filter)
                });
                let generation = world
                    .get_resource::<OnlineState>()
                    .map(|online| online.world().generation());
                if let Some((category, generation)) = category.zip(generation)
                    && let Some(mode) = category
                        .modes(generation)
                        .into_iter()
                        .find(|mode| filters::matches_mode(*mode, choice))
                    && let Some(mut state) = world.get_resource_mut::<OptionsState>()
                {
                    state.options.chat_filters.set(category, mode);
                }
            }
            Self::OptionLevel(level) => {
                if let Some(mut state) = world.get_resource_mut::<OptionsState>()
                    && let Ok(index) = u16::try_from(index)
                    && level.accepts(index)
                {
                    state.options.set_level(level, index);
                    if level == Level::SpellParticleDensity {
                        world.insert_resource(crate::local_settings::ParticleDensity::default());
                    }
                }
            }
            Self::ItemDropping => {
                if let Some(mut state) = world.get_resource_mut::<OptionsState>()
                    && let Some(mode) = DROPPING.get(index)
                {
                    state.options.no_safe_drop = *mode;
                }
            }
            Self::PlayerTrade => {
                if let Some(mut state) = world.get_resource_mut::<OptionsState>()
                    && let Some(policy) = TRADES.get(index)
                {
                    state.options.player_trade = *policy;
                }
            }
            Self::Display(kind) => {
                if let Some(mut state) = world.get_resource_mut::<OptionsState>() {
                    state.options.presentation.select(kind, index);
                }
            }
        }
    }

    fn chosen(&self, world: &World, drop_down: &DropDown) -> Option<String> {
        let choices = drop_down.choices();
        if *self == Self::KeyFilter {
            // Until one is made, the skin's last choice, "All".
            return world
                .resource::<KeyFilter>()
                .0
                .clone()
                .or_else(|| choices.last().cloned());
        }
        let options = &world.get_resource::<OptionsState>()?.options;
        match *self {
            Self::KeyFilter => None,
            Self::FilterMode(category) => {
                let selected = world.get_resource::<Selection>()?;
                let mode = options
                    .chat_filters
                    .get(category.unwrap_or(selected.filter));
                Some(self.mode_label(drop_down.authored(), mode).to_owned())
            }
            Self::ItemDropping => DROPPING
                .iter()
                .position(|mode| *mode == options.no_safe_drop)
                .and_then(|index| choices.get(index).cloned()),
            Self::PlayerTrade => TRADES
                .iter()
                .position(|policy| *policy == options.player_trade)
                .and_then(|index| choices.get(index).cloned()),
            Self::OptionLevel(level) => {
                let local = (level == Level::SpellParticleDensity)
                    .then(|| world.get_resource::<crate::local_settings::ParticleDensity>())
                    .flatten()
                    .and_then(|density| density.0)
                    .map(u16::from);
                choices
                    .get(usize::from(local.unwrap_or_else(|| options.level(level))))
                    .cloned()
            }
            Self::Display(kind) => choices.get(options.presentation.selected(kind)).cloned(),
            Self::Font => {
                let name = world
                    .get_resource::<theme::FontChoice>()
                    .and_then(|fonts| fonts.pending)
                    .unwrap_or(options.presentation.ui_font);
                Some(theme::font_caption(&name).to_owned())
            }
        }
    }
}

impl OptionChoice {
    /// A mode's words: the skin's own for a filter's own drop-down.
    fn mode_label(self, authored: &[String], mode: eq_client_core::filters::FilterMode) -> &str {
        filters::mode_label(
            if self == Self::FilterMode(None) {
                &[]
            } else {
                authored
            },
            mode,
        )
    }
}
