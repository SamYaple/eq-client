//! Whose words the chat line holds. A script and the player share one line,
//! and a script never adds to the player's words or sends them.
use super::ChatState;
use crate::{keys::Typing, windows::WindowId};

/// What the chat keeps to tell a script's words from the player's.
#[derive(Default)]
pub(super) struct Words {
    /// The draft a script wrote, by the window whose it is and its revision.
    /// A draft that has changed since is the player's.
    script: Option<(Option<WindowId>, u64)>,
    /// The installed password command, whose line is never kept.
    withheld: Option<String>,
}

impl ChatState {
    /// Notes the command whose line is never kept.
    pub(super) fn withhold(&mut self, command: Option<&str>) {
        if self.words.withheld.as_deref() != command {
            self.words.withheld = command.map(str::to_owned);
        }
    }

    /// Notes that the draft's words, as they stand, are a script's.
    pub(super) fn note_scripts_words(&mut self) {
        self.words.script = Some((self.tells.draft_peer, self.draft.revision()));
    }

    /// Whether the draft's words are a script's.
    pub(super) fn scripts_words(&self) -> bool {
        self.words.script == Some((self.tells.draft_peer, self.draft.revision()))
    }

    /// Keeps a line where Shift+Up finds it.
    pub(super) fn remember(&mut self, line: &super::draft::Draft) {
        self.recall
            .remember(self.groups.owner(), line, self.words.withheld.as_deref());
    }

    /// Writes in the line for a control that was clicked, and opens it. A
    /// script's click writes nothing while the player has the line open.
    pub(crate) fn write_line<E: From<&'static str>>(
        &mut self,
        typing: &mut Typing,
        scripted: bool,
        write: impl FnOnce(&mut Self) -> Result<(), E>,
    ) -> Result<(), E> {
        if scripted && typing.player_composes() {
            return Err("A script can't write in the chat line you have open".into());
        }
        if scripted && !typing.composing {
            self.write_for_script(write)?;
        } else {
            write(self)?;
        }
        typing.composing = true;
        Ok(())
    }

    /// Writes in the closed line for a script. It starts an empty line, and
    /// words the player left go where Shift+Up finds them.
    pub(crate) fn write_for_script<E>(
        &mut self,
        write: impl FnOnce(&mut Self) -> Result<(), E>,
    ) -> Result<(), E> {
        self.sync_draft_owner();
        let players = (!self.scripts_words()).then(|| {
            let words = self.draft.clone();
            self.draft.clear();
            words
        });
        let written = write(self);
        match (players, &written) {
            (Some(words), Ok(())) => self.remember(&words),
            (Some(words), Err(_)) => {
                self.draft = words;
                return written;
            }
            (None, _) => (),
        }
        self.note_scripts_words();
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(words: &'static str) -> impl FnOnce(&mut ChatState) -> Result<(), &'static str> {
        move |chat| {
            chat.draft.insert_text(words);
            Ok(())
        }
    }

    #[test]
    fn a_script_writes_in_a_line_of_its_own() {
        let mut chat = ChatState::default();
        chat.draft.insert_text("mine");
        // A write that fails leaves the player's words where they are.
        assert_eq!(chat.write_for_script(|_| Err("no")), Err("no"));
        assert_eq!(chat.draft(), "mine");
        assert!(!chat.scripts_words());
        // One that doesn't starts an empty line, and later ones add to it.
        chat.write_for_script(says("one")).unwrap();
        chat.write_for_script(says(" two")).unwrap();
        assert_eq!(chat.draft(), "one two");
        assert_eq!(chat.recalled(), "mine");
        // What the player adds makes the line theirs.
        chat.draft.replace("one two three");
        chat.write_for_script(says("four")).unwrap();
        assert_eq!(chat.draft(), "four");
    }

    #[test]
    fn a_scripts_click_writes_nothing_in_the_line_the_player_has_open() {
        let mut chat = ChatState::default();
        let mut typing = Typing::default();
        // The player's click opens the line on what it wrote.
        chat.write_line(&mut typing, false, says("mine")).unwrap();
        assert!(typing.composing);
        assert!(chat.write_line(&mut typing, true, says("no")).is_err());
        assert_eq!(chat.draft(), "mine");
        chat.write_line(&mut typing, false, says(" too")).unwrap();
        assert_eq!(chat.draft(), "mine too");
    }
}
