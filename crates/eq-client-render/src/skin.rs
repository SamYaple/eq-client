//! Which UI skin the windows follow: the one the player loaded with
//! `/loadskin` this session, else the one named on the command line, else
//! the one the character last loaded here, else the one the character last
//! chose in the official client, else the default skin.
pub(crate) mod browser;

use crate::chat::commands::{Handled, Line};
use bevy::prelude::*;
use eq_client_assets::ui::DEFAULT_SKIN;
use eq_client_state::{ask, asks::Asks};

/// The skin windows read their layouts from.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub(super) struct UiSkin(pub String);

impl Default for UiSkin {
    fn default() -> Self {
        Self(DEFAULT_SKIN.into())
    }
}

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

/// What the player loaded, and the file that keeps it for the character.
#[derive(Resource, Default)]
pub(super) struct Loaded {
    files: crate::profile_files::Store,
    /// Loaded in game for the character playing: it wins over the command
    /// line until the profile changes, as when the player camps or plays
    /// another character or world. A zone change or a reconnect to the
    /// same character keeps it.
    session: Option<String>,
    /// The character's last loaded skin, from their file.
    saved: Option<String>,
    /// The skin the character chose in the official client.
    official: Option<String>,
}

impl AsMut<crate::profile_files::Store> for Loaded {
    fn as_mut(&mut self) -> &mut crate::profile_files::Store {
        &mut self.files
    }
}

/// The file prefix the loaded skin is kept under.
const FILE: &str = "skin";
/// The first line of that file.
const HEADER: &str = "# eq-client UI skin v1";
const FILES: crate::profile_files::FileKind =
    crate::profile_files::FileKind::new(FILE).versioned(HEADER);

/// The skin a file keeps: its first line that is not a comment.
fn read_saved(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .filter(|name| {
            eq_client_assets::ui::skin_file(std::path::Path::new(""), name, "EQUI.xml").is_ok()
        })
        .map(str::to_owned)
}

/// The skin folder of the installation a name loads, matched without regard
/// to letter case as the official client's file system matches it.
fn installed_skin(eq_directory: &std::path::Path, name: &str) -> Option<String> {
    eq_client_assets::ui::skin_file(eq_directory, name, "EQUI.xml").ok()?;
    browser::folders(eq_directory)
        .into_iter()
        .find(|folder| folder.eq_ignore_ascii_case(name))
}

/// Keeps [`UiSkin`] current, before the windows that draw with it.
pub(super) fn register(app: &mut App) {
    app.init_resource::<Loaded>()
        .init_resource::<browser::Selection>()
        .add_systems(
            Update,
            (browser::input, load, follow, browser::fill)
                .chain()
                .in_set(super::Stage::Scene),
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
                    loaded.session = Some(folder.clone());
                    loaded.saved = Some(folder.clone());
                    let loaded = &mut *loaded;
                    loaded.files.save_own(
                        &FILES,
                        Some(format!("{HEADER}\n{folder}\n")),
                        real.now(),
                    );
                    said
                }
            }
        }
    };
    chat.history
        .push(super::chat::system_line(super::chat::Said::own(said)));
}

/// Picks the skin again when the character or world changes, reading the
/// character's settings files only then, and when the player loads one.
fn follow(
    profile: Res<super::profile_files::Profile>,
    settings: Res<super::ViewerSettings>,
    mut loaded: ResMut<Loaded>,
    mut skin: ResMut<UiSkin>,
    real: crate::real_clock::RealClock,
) {
    let loaded = &mut *loaded;
    let found = loaded.files.follow(
        &FILES,
        (settings.0.settings_directory.as_ref(), profile.key_ref()),
        real.now(),
        false,
        || None,
    );
    if let Some(found) = found {
        loaded.session = None;
        loaded.saved = found.text().and_then(|text| read_saved(&text));
        loaded.official = profile
            .names()
            .zip(settings.0.official_settings())
            .and_then(|((character, world), official)| official.chosen_skin(character, world));
        let text = loaded
            .saved
            .as_ref()
            .map(|saved| format!("{HEADER}\n{saved}\n"))
            .unwrap_or_default();
        loaded.files.loaded_text(text);
    }
    let chosen = loaded
        .session
        .as_deref()
        .or(settings.0.ui_skin.as_deref())
        .or(loaded.saved.as_deref())
        .or(loaded.official.as_deref())
        .unwrap_or(DEFAULT_SKIN);
    if skin.0 != chosen {
        info!("UI skin: {chosen}");
        chosen.clone_into(&mut skin.0);
    }
}

#[cfg(test)]
mod tests;
