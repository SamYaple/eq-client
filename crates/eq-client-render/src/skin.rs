//! Which UI skin the windows follow: the one the player loaded with
//! `/loadskin` this session, else the one named on the command line, else
//! the one the character last loaded here, else the one the character last
//! chose in the official client, else the default skin.
use bevy::prelude::*;
use eq_client_assets::ui::DEFAULT_SKIN;

/// The skin windows read their layouts from.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub(crate) struct UiSkin(pub String);

impl Default for UiSkin {
    fn default() -> Self {
        Self(DEFAULT_SKIN.into())
    }
}

/// What the player loaded, and the file that keeps it for the character.
#[derive(Resource, Default)]
pub(crate) struct Loaded {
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

impl Loaded {
    /// Loads this skin, and keeps it for the character.
    pub(crate) fn keep(&mut self, folder: String, now: std::time::Instant) {
        self.files
            .save_own(&FILES, Some(format!("{HEADER}\n{folder}\n")), now);
        self.saved = Some(folder.clone());
        self.session = Some(folder);
    }
}

/// The file prefix the loaded skin is kept under.
pub(crate) const FILE: &str = "skin";
/// The first line of that file.
pub(crate) const HEADER: &str = "# eq-client UI skin v1";
const FILES: crate::profile_files::FileKind =
    crate::profile_files::FileKind::new(FILE).versioned(HEADER);

/// The skin a file keeps: its first line that is not a comment.
pub(crate) fn read_saved(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .filter(|name| {
            eq_client_assets::ui::skin_file(std::path::Path::new(""), name, "EQUI.xml").is_ok()
        })
        .map(str::to_owned)
}

/// Picks the skin again when the character or world changes, reading the
/// character's settings files only then, and when the player loads one.
pub(crate) fn follow(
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
