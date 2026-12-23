//! Authored controls in the Titanium tracking window (`eqgame.exe` 0x566a0b..0x566b02).
use super::{Choices, TrackOption, ranger};
use crate::{hud::messages::Messages, online::OnlineState, options::OptionsState};
use bevy::prelude::{Entity, World};
use eq_client_core::{
    track_options::{TrackPlayers, TrackSort},
    world::ClientWorld,
};
use eq_client_state::asks::Asks;

const FILTERS: [(&str, &str, u8); 6] = [
    ("TRW_FilterRedButton", "/trackfilter R", 16),
    ("TRW_FilterYellowButton", "/trackfilter Y", 8),
    ("TRW_FilterWhiteButton", "/trackfilter W", 4),
    ("TRW_FilterBlueButton", "/trackfilter B", 2),
    ("TRW_FilterLightBlueButton", "/trackfilter L", 32),
    ("TRW_FilterGreenButton", "/trackfilter G", 1),
];

pub(crate) fn filter_command(id: &str) -> Option<&'static str> {
    FILTERS
        .iter()
        .find(|entry| entry.0 == id)
        .map(|entry| entry.1)
}

pub(crate) fn filter_bit(command: &str) -> Option<u8> {
    FILTERS
        .iter()
        .find(|entry| entry.1 == command)
        .map(|entry| entry.2)
}

pub(super) fn filter_word(word: &str) -> Option<u8> {
    FILTERS
        .iter()
        .find(|(_, command, _)| {
            command
                .strip_prefix("/trackfilter ")
                .is_some_and(|arg| arg.eq_ignore_ascii_case(word))
        })
        .map(|entry| entry.2)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Select {
    Sort,
    Players,
}

impl Select {
    pub(crate) fn available(self, world: &ClientWorld) -> bool {
        world.in_world()
            && match self {
                Self::Players => true,
                Self::Sort => ranger(world) == Some(true),
            }
    }

    fn labels(self) -> &'static [(u32, &'static str)] {
        match self {
            Self::Sort => &[
                (0x3340, "normal"),
                (0x3358, "distance"),
                (0x3359, "consider"),
                (0x335a, "rdistance"),
                (0x335b, "rconsider"),
            ],
            Self::Players => &[(0x3292, "off"), (0x3293, "on"), (0x335c, "Group")],
        }
    }

    fn label(self, index: usize, messages: Option<&Messages>) -> Option<String> {
        let &(id, fallback) = self.labels().get(index)?;
        Some(
            messages
                .and_then(|m| m.argument_free(id))
                .unwrap_or(fallback)
                .to_owned(),
        )
    }

    pub(crate) fn choices(self, messages: Option<&Messages>) -> Vec<String> {
        (0..self.labels().len())
            .filter_map(|i| self.label(i, messages))
            .collect()
    }

    pub(crate) fn selected(self, state: Choices, messages: Option<&Messages>) -> Option<String> {
        let index = match self {
            Self::Sort => TrackSort::ALL.iter().position(|s| *s == state.sort),
            Self::Players => TrackPlayers::ALL.iter().position(|p| *p == state.players),
        }?;
        self.label(index, messages)
    }

    pub(crate) fn action(self, index: usize, messages: Option<&Messages>) -> Option<TrackOption> {
        match self {
            Self::Sort => Some(TrackOption::Sort(
                (*["N", "D", "C", "RD", "RC"].get(index)?).to_owned(),
            )),
            Self::Players => Some(TrackOption::Players(self.label(index, messages)?)),
        }
    }
}

impl crate::skinned::Chooses for Select {
    fn listed(&self, _authored: &[String]) -> Vec<String> {
        Vec::new()
    }

    fn choices(&self, world: &mut World, _authored: &[String]) -> Option<Vec<String>> {
        self.available(world.get_resource::<OnlineState>()?.world())
            .then(|| Self::choices(*self, world.get_resource::<Messages>()))
    }

    fn choose(&self, world: &mut World, index: usize, _choice: &str) {
        let available = world
            .get_resource::<OnlineState>()
            .is_some_and(|online| self.available(online.world()));
        if available && let Some(option) = self.action(index, world.get_resource::<Messages>()) {
            world.resource_mut::<Asks>().ask(option);
        }
    }

    fn chosen(&self, world: &World, _drop_down: &crate::skinned::DropDown) -> Option<String> {
        self.selected(
            Choices::of(world.get_resource::<OptionsState>()),
            world.get_resource::<Messages>(),
        )
    }
}

/// Down while the list shows its colour, and greyed out for a class that
/// cannot filter.
fn filter_stands(world: &World, button: Entity) -> crate::skinned::Standing {
    let bit = world
        .get::<crate::skinned::SlashButton>(button)
        .and_then(|command| filter_bit(command.0))
        .unwrap_or_default();
    let shown = world.resource::<OptionsState>().track_filter.0;
    let online = world.resource::<OnlineState>();
    crate::skinned::Standing {
        greyed: !Select::Sort.available(online.world()),
        ..crate::skinned::Standing::on(shown & bit != 0)
    }
}

/// How the track window binds its skin's buttons: Track follows the spawn
/// chosen, the filter buttons run their commands, and Cancel closes the
/// window as any Done does and stops tracking too, as `/stoptracking`
/// does: the window's constructor (0x5663a4) binds `DoneButton` to that
/// routine (0x566312).
pub(crate) struct Skin;

impl crate::skinned::SkinWindow for Skin {
    fn drop_down(
        &self,
        id: &str,
        _owner: crate::windows::WindowId,
    ) -> Option<crate::skinned::Choice> {
        match id {
            "TRW_TrackPlayersCombobox" => Some(crate::skinned::choice(Select::Players)),
            "TRW_TrackSortCombobox" => Some(crate::skinned::choice(Select::Sort)),
            _ => None,
        }
    }
    fn list(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Listed> {
        (id == "TRW_TrackingList").then(|| crate::skinned::Listed::carries(super::TrackRows::new))
    }

    fn button(&self, id: &str, _owner: crate::windows::WindowId) -> Option<crate::skinned::Bound> {
        use crate::controls_base::Button;
        use crate::skinned::{Bound, Closes, SkinButton};
        Some(match id {
            "TRW_TrackButton" => Bound::new("Tracks", |drawn, site| {
                drawn.insert((
                    Button,
                    super::TrackButton,
                    SkinButton(site.button.look.clone()),
                    crate::outbox::Needs::Capability(eq_client_core::Capability::Tracking),
                ));
            }),
            "DoneButton" => Bound::new("StopsTracking", |drawn, site| {
                drawn.insert((
                    Button,
                    super::StopButton,
                    Closes(site.owner),
                    SkinButton(site.button.look.clone()),
                ));
            }),
            _ => filter_command(id).map_or_else(Bound::nothing, |command| {
                crate::skinned::runs(command).and(crate::skinned::Stands(filter_stands))
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracking_skin_filter_shortcuts_match_the_received_list_mask() {
        let mut mask = eq_client_core::track_options::TrackFilter::default();
        for (id, command, bit) in FILTERS {
            assert_eq!(filter_command(id), Some(command));
            assert_eq!(
                filter_word(command.strip_prefix("/trackfilter ").unwrap()),
                Some(bit)
            );
            assert!(mask.toggle(bit));
        }
        assert_eq!(mask.0, 63);
        assert_eq!(filter_word("bogus"), None);
    }

    #[test]
    fn tracking_skin_choices_agree_with_slash_actions_and_current_setting() {
        for (index, sort) in TrackSort::ALL.into_iter().enumerate() {
            let Some(TrackOption::Sort(command)) = Select::Sort.action(index, None) else {
                panic!("missing sort")
            };
            assert_eq!(TrackSort::typed(&command), Some(sort));
            assert_eq!(
                Select::Sort.selected(
                    Choices {
                        sort,
                        ..Choices::default()
                    },
                    None
                ),
                Some(Select::Sort.choices(None)[index].clone())
            );
        }
        for (index, players) in TrackPlayers::ALL.into_iter().enumerate() {
            let Some(TrackOption::Players(word)) = Select::Players.action(index, None) else {
                panic!("missing player selection")
            };
            assert!(players.own_word().eq_ignore_ascii_case(&word));
        }
        assert_eq!(Select::Players.action(3, None), None);
    }
}
