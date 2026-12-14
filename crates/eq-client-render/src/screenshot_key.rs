//! Key 143 `SCREENCAP` (the Titanium key dispatcher 0x4619cd, read
//! g18-g16-leftovers): the press says line 12374 at once, and the next
//! frame (0x438ed8) writes the picture to `Screenshots\EQ%06d.<type>` in the
//! game's folder. The type is `ScreenshotType` in `[Defaults]` of
//! `eqclient.ini` ("bmp" when missing); the number starts at
//! `ScreenshotNumber` there and skips files already taken. The program
//! writes the next number back to the ini; this client never writes
//! `eqclient.ini`, so it finds the next free number the same way on each
//! press.
//!
//! Because the line is said a frame before the picture is taken, the
//! picture shows it, as the program's does. The press works once the
//! player is in the world; the program's able-to-act gate on the key is
//! the one this client has no state for, so it is not checked.
use crate::chat::{ChatState, Said};
use crate::keys::{Act, Keys};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use std::path::{Path, PathBuf};

/// The line the press says (eqstr 12374), in chat colour 0xf.
const TAKEN: u32 = 12374;
const TAKEN_COLOUR: u32 = 0xf;
/// This client's words for it, where the installation lacks the line.
const TAKEN_WORDS: &str = "Taking a screenshot.";
/// The type the program writes when the ini names none.
const DEFAULT_TYPE: &str = "bmp";
/// The largest number the file name's six digits hold.
const LAST_NUMBER: u32 = 999_999;

/// A screenshot pressed for, taken on the next frame.
#[derive(Resource, Default)]
pub(crate) struct Due(bool);

/// The file type to write: the ini's, where it is a plain extension this
/// client can encode, else the program's default.
fn file_type(typed: Option<&str>) -> String {
    typed
        .map(str::to_ascii_lowercase)
        .filter(|kind| {
            !kind.is_empty()
                && kind.chars().all(|c| c.is_ascii_alphanumeric())
                && image::ImageFormat::from_extension(kind)
                    .is_some_and(|format| format.writing_enabled())
        })
        .unwrap_or_else(|| DEFAULT_TYPE.to_owned())
}

/// The first `EQ%06d.<kind>` in `folder` from `start` that no file takes.
pub(crate) fn next_free(folder: &Path, kind: &str, start: u32) -> Option<PathBuf> {
    (start..=LAST_NUMBER)
        .map(|number| folder.join(format!("EQ{number:06}.{kind}")))
        .find(|path| !path.exists())
}

/// Says the line for a press, and takes the picture a frame later.
pub(crate) fn run(
    keys: Keys,
    mut due: ResMut<Due>,
    mut chat: ResMut<ChatState>,
    online: Res<crate::online::OnlineState>,
    settings: Res<crate::ViewerSettings>,
    messages: Option<Res<crate::hud::messages::Messages>>,
    mut commands: Commands,
) {
    if std::mem::take(&mut due.0) {
        take(&settings.0, &mut commands);
    }
    if !keys.pressed(Act::Screenshot) || online.world().player().is_none() {
        return;
    }
    let line = messages.as_deref().map_or_else(
        || Said::own(TAKEN_WORDS),
        |messages| messages.said_text(TAKEN, TAKEN_WORDS),
    );
    chat.history
        .push(crate::chat::system_line(line.typed(TAKEN_COLOUR)));
    due.0 = true;
}

/// Writes the window's picture to the next free file.
fn take(config: &crate::ViewerConfig, commands: &mut Commands) {
    let Some(directory) = config.eq_directory.as_deref() else {
        warn!("No game folder to put the screenshot in");
        return;
    };
    let official = config
        .official_settings()
        .map(|settings| settings.options())
        .unwrap_or_default();
    let folder = directory.join("Screenshots");
    if let Err(error) = std::fs::create_dir_all(&folder) {
        warn!(%error, "Could not make the Screenshots folder");
        return;
    }
    let kind = file_type(official.screenshot_type.as_deref());
    let Some(path) = next_free(&folder, &kind, official.screenshot_number.unwrap_or(0)) else {
        warn!("Every screenshot number is taken");
        return;
    };
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path));
}

/// Registers the screenshot key.
pub(crate) struct ScreenshotKeyPlugin;

impl Plugin for ScreenshotKeyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Due>()
            .add_systems(Update, run.in_set(crate::Slot::Answers));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_type_is_the_ini_s_where_it_can_be_written_and_bmp_otherwise() {
        assert_eq!(file_type(None), "bmp");
        assert_eq!(file_type(Some("PNG")), "png");
        assert_eq!(file_type(Some("jpg")), "jpg");
        assert_eq!(file_type(Some("..\\x")), "bmp");
        assert_eq!(file_type(Some("nope")), "bmp");
        assert_eq!(file_type(Some("")), "bmp");
    }

    #[test]
    fn the_number_skips_files_already_taken() {
        let folder = std::env::temp_dir().join(format!("eq-shots-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for taken in ["EQ000003.bmp", "EQ000004.bmp", "EQ000005.png"] {
            std::fs::write(folder.join(taken), b"").unwrap();
        }
        assert_eq!(
            next_free(&folder, "bmp", 3),
            Some(folder.join("EQ000005.bmp"))
        );
        assert_eq!(
            next_free(&folder, "bmp", 0),
            Some(folder.join("EQ000000.bmp"))
        );
        assert_eq!(next_free(&folder, "bmp", LAST_NUMBER + 1), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
