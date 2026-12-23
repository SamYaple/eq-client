//! `/loadskin` and the Load Skin window, which load another UI skin and keep
//! it for the character.
pub(crate) mod browser;

use crate::{
    chat::commands::{Handled, Line},
    skin::{Loaded, follow},
};
use bevy::prelude::*;
use eq_client_state::{ask, asks::Asks};

/// A `/loadskin` typed, waiting to switch the skin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LoadSkin {
    /// Load the skin of this name: a folder of the installation's
    /// `uifiles`.
    Skin(String, bool),
    /// The words could not be read: no skin named, or more than a name and
    /// the official client's `0` or `1` after it.
    Usage,
}

impl LoadSkin {
    /// The request a typed line makes, if it is a `/loadskin`. The official
    /// client takes `/loadskin <skin> [0|1]`, the number choosing whether
    /// windows keep their saved places (1) or open where the skin puts them
    /// (0). Without a number the client keeps the current layout. How the official client reads the
    /// words is not read from the program.
    pub(crate) fn typed(input: &str) -> Option<Self> {
        let mut words = input.split_whitespace();
        if !words.next()?.eq_ignore_ascii_case("/loadskin") {
            return None;
        }
        Some(match words.collect::<Vec<_>>().as_slice() {
            [name] | [name, "1"] => Self::Skin((*name).to_owned(), true),
            [name, "0"] => Self::Skin((*name).to_owned(), false),
            _ => Self::Usage,
        })
    }
}

ask!(LoadSkin, Replaces, SessionEnds, AnyWorld);

/// `/loadskin`.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    let asked = LoadSkin::typed(line.text)?;
    Some(line.ask(asked))
}

/// The skin folder of the installation a name loads, matched without regard
/// to letter case as the official client's file system matches it.
fn installed_skin(eq_directory: &std::path::Path, name: &str) -> Option<String> {
    eq_client_assets::ui::skin_file(eq_directory, name, "EQUI.xml").ok()?;
    browser::folders(eq_directory)
        .into_iter()
        .find(|folder| folder.eq_ignore_ascii_case(name))
}

/// Keeps [`crate::skin::UiSkin`] current, before the windows that draw with it.
pub(crate) fn register(app: &mut App) {
    app.init_resource::<Loaded>()
        .init_resource::<browser::Selection>()
        .add_systems(
            Update,
            (browser::input, load, follow, browser::fill)
                .chain()
                .in_set(crate::Stage::Scene),
        );
}

/// Runs a typed `/loadskin`: the skin loads at once and stays the
/// character's, here, until another is loaded. What the official client
/// says, and what it does with a skin that is not installed, is not read
/// from the program; this client says what it did in its own words, and
/// keeps the skin it had when there is no such folder. The official client
/// keeps the choice in its own `UI_<character>_<world>.ini`; this client
/// keeps it in its settings folder instead and never writes the
/// installation's files.
fn load(
    mut commands: Commands,
    chat: Option<ResMut<super::chat::ChatState>>,
    mut asks: ResMut<Asks>,
    settings: Res<super::ViewerSettings>,
    mut loaded: ResMut<Loaded>,
    real: crate::real_clock::RealClock,
) {
    let Some(mut chat) = chat else {
        return;
    };
    let Some(asked) = asks.take::<LoadSkin>() else {
        return;
    };
    let said = match asked {
        LoadSkin::Usage => "Usage: /loadskin <skin name>".to_owned(),
        LoadSkin::Skin(name, keep_layout) => {
            match settings
                .0
                .eq_directory
                .as_deref()
                .and_then(|directory| installed_skin(directory, &name))
            {
                None => format!("There is no UI skin named {name} in the uifiles folder."),
                Some(folder) => {
                    if !keep_layout {
                        commands.queue(crate::windows::reset_skin_placements);
                    }
                    let said = format!("Loading the {folder} UI skin.");
                    loaded.keep(folder, real.now());
                    said
                }
            }
        }
    };
    chat.history
        .push(super::chat::system_line(super::chat::Said::own(said)));
}

#[cfg(test)]
mod tests;
