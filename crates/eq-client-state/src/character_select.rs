//! The character list as the select screen keeps it: the characters, the
//! one highlighted, and what the screen says.
use crate::outbox::Outbox;
use eq_client_core::{CharacterChoice, ClientCommand};

/// A character list, and the choice in progress on it.
pub struct Selection {
    /// Which character list this is, as the world numbers them.
    pub id: u64,
    /// The connection the list came on.
    pub connection_id: u64,
    /// How this server deletes a character, where it can.
    pub deletion: Option<eq_client_core::deletion::Rules>,
    /// Whether a deletion in progress holds the list still.
    pub held: bool,
    /// Characters the server would not let in, and when it said so.
    pub unavailable: Vec<(String, std::time::Instant)>,
    /// The characters on the list.
    pub entries: Vec<CharacterChoice>,
    /// The slot highlighted.
    pub selected: Option<u8>,
    /// Whether nothing has settled the highlight since the list arrived.
    unsettled: bool,
    /// Whether Enter World was asked for.
    pub submitted: bool,
    /// The line the screen shows under the list.
    pub message: String,
    /// How this server creates a character, where it can.
    pub creation: Option<eq_client_core::creation::Rules>,
    /// Last creation answer consumed by a list, so later lists do not replay it.
    pub creation_count: Option<u64>,
}

impl Selection {
    /// A list as it arrives, with its first character highlighted, so the
    /// screen shows a character at once, until [`Self::start_on`] settles it.
    #[must_use]
    pub fn new(id: u64, entries: Vec<CharacterChoice>) -> Self {
        Self {
            id,
            connection_id: 0,
            deletion: None,
            held: false,
            unavailable: Vec::new(),
            selected: entries.first().map(|entry| entry.slot),
            unsettled: true,
            entries,
            submitted: false,
            message: String::new(),
            creation: None,
            creation_count: None,
        }
    }

    /// Identity the server list was published with.
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }

    /// The shared receiver's refreshed list, including creation outside the
    /// editor. A fresh success selects by name, never by returned row order.
    #[must_use]
    pub fn from_list(
        list: &eq_client_core::world::CharacterList,
        previous: Option<&Self>,
        answer: Option<&eq_client_core::world::Creation>,
    ) -> Self {
        let mut selection = Self::new(list.selection_id, list.characters.clone())
            .with_creation(list.creation)
            .with_deletion(list.scope(), list.deletion);
        selection.creation_count = answer.map(|answer| answer.count);
        if let Some(answer) = answer.filter(|answer| {
            answer.outcome == eq_client_core::creation::CreationOutcome::Created
                && previous.is_some_and(|previous| {
                    previous.connection_id == list.connection_id
                        && previous.id != list.selection_id
                        && !previous.entering()
                        && previous.creation_count != Some(answer.count)
                })
        }) {
            let matches = list
                .characters
                .iter()
                .filter(|entry| entry.name.eq_ignore_ascii_case(&answer.name))
                .count();
            if matches == 1 {
                selection.created(&answer.name);
            }
        }
        selection
    }

    /// This list with the server's creation rules.
    #[must_use]
    pub fn with_creation(mut self, creation: Option<eq_client_core::creation::Rules>) -> Self {
        self.creation = creation;
        self
    }

    /// This list with its connection and the server's deletion rules.
    #[must_use]
    pub fn with_deletion(
        mut self,
        scope: eq_client_core::deletion::Scope,
        rules: Option<eq_client_core::deletion::Rules>,
    ) -> Self {
        self.connection_id = scope.connection_id;
        self.deletion = rules;
        self
    }

    /// The connection and list a deletion request is scoped to.
    #[must_use]
    pub const fn scope(&self) -> eq_client_core::deletion::Scope {
        eq_client_core::deletion::Scope {
            connection_id: self.connection_id,
            selection_id: self.id,
        }
    }

    /// Highlights a slot, and keeps it over the character last played.
    pub const fn highlight(&mut self, slot: u8) {
        self.selected = Some(slot);
        self.unsettled = false;
    }

    /// Whether the list still waits for [`Self::start_on`].
    #[must_use]
    pub const fn unsettled(&self) -> bool {
        self.unsettled
    }

    /// Starts a list that just arrived on the character last played, or on
    /// its first where that one is not listed. Does nothing once a player, a
    /// script or a server's answer has highlighted one.
    pub fn start_on(&mut self, last_played: Option<&str>) {
        if self.unsettled {
            self.unsettled = false;
            if let Some(name) = last_played {
                self.choose_exact(name);
            }
        }
    }

    /// Highlights the one character with exactly this name; false if none or several.
    pub fn choose_exact(&mut self, name: &str) -> bool {
        if self.submitted || self.held {
            return false;
        }
        let mut entries = self.entries.iter().filter(|entry| entry.name == name);
        let Some(slot) = entries.next().map(|entry| entry.slot) else {
            return false;
        };
        if entries.next().is_some() {
            return false;
        }
        self.highlight(slot);
        true
    }

    /// The creation rules, while the list has a free slot and nothing holds it.
    #[must_use]
    pub fn can_create(&self) -> Option<eq_client_core::creation::Rules> {
        self.creation
            .filter(|rules| !self.submitted && !self.held && self.entries.len() < rules.slots())
    }

    /// Whether this empty slot can start a character draft under the list's policy.
    #[must_use]
    pub fn can_create_at(&self, slot: u8) -> bool {
        self.entry(slot).is_none()
            && self
                .can_create()
                .is_some_and(|rules| usize::from(slot) < rules.slots())
    }

    /// Whether every slot the list's policy offers is occupied.
    #[must_use]
    pub fn full(&self) -> bool {
        self.creation
            .is_some_and(|rules| self.entries.len() >= rules.slots())
    }

    /// Highlights a character just created and says so.
    pub fn created(&mut self, name: &str) {
        self.choose_named(name);
        self.message = format!("{name} was created. Select Enter World when ready.");
    }

    /// The slot of the character chosen, if any.
    #[must_use]
    pub const fn chosen(&self) -> Option<u8> {
        self.selected
    }

    /// The listed character in a slot, if any.
    #[must_use]
    pub fn entry(&self, slot: u8) -> Option<&CharacterChoice> {
        self.entries.iter().find(|entry| entry.slot == slot)
    }

    /// The long name of the zone the highlighted character is in; None when
    /// the server's list carries no zone for it (eq-network keeps a list's
    /// zones only where the server type's list is checked to carry them) or
    /// our zone table has no long name for its number. The number is taken
    /// to its low 16 bits first, and the short name is never shown, as the
    /// official client names a zone (from the program, 0x5fa1c0).
    #[must_use]
    pub fn chosen_zone(&self) -> Option<&'static str> {
        let zone = self.entry(self.selected?)?.zone_id? & 0xffff;
        eq_client_core::zones::long_name(eq_client_core::zones::short_name(zone)?)
            .filter(|long| !long.is_empty())
    }

    /// Whether Enter World has been asked for with this list.
    #[must_use]
    pub const fn entering(&self) -> bool {
        self.submitted
    }

    /// Highlights a listed character by exact server spelling, ignoring case.
    pub fn choose_named(&mut self, name: &str) -> bool {
        if self.held {
            return false;
        }
        let slot = self
            .entries
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
            .map(|entry| entry.slot);
        if let Some(slot) = slot.filter(|_| !self.submitted) {
            self.highlight(slot);
        }
        slot.is_some()
    }

    /// Shows what the session's news says of this list on its guidance
    /// line, where the player looks: a refused character creation, in the
    /// status line's words, until the next key or click on the list or the
    /// world's next answer (inferred, 6.278).
    pub fn hear(
        &mut self,
        notice: &eq_client_core::world::Notice,
        messages: Option<&crate::messages::Messages>,
        now: std::time::Instant,
    ) {
        if let eq_client_core::world::Notice::EntryRefused { selection_id, slot } = notice {
            self.refused_entry(*selection_id, *slot, messages, now);
        }
        if let eq_client_core::world::Notice::CreationRefused { name, outcome } = notice {
            self.message = creation_refusal(name, *outcome);
        }
    }

    /// The program shows installed strings in a timed character-select dialog.
    /// Its type is a window code, so these lines have no in-world chat colour.
    pub fn refused_entry(
        &mut self,
        selection_id: u64,
        slot: u8,
        messages: Option<&crate::messages::Messages>,
        now: std::time::Instant,
    ) {
        let Some(entry) = self.entry(slot).filter(|_| self.id == selection_id) else {
            return;
        };
        let zone = entry.zone_id.map(|id| id & 0xffff);
        self.highlight(slot);
        self.unavailable.clear();
        let mut show = |id, seconds| {
            if let Some(text) = messages.and_then(|messages| messages.argument_free(id)) {
                self.unavailable.push((
                    text.to_owned(),
                    now + std::time::Duration::from_secs(seconds),
                ));
            }
        };
        if matches!(zone, Some(188 | 189)) {
            show(5866, 6);
        }
        if zone == Some(345) {
            show(6113, 6);
        } else {
            show(1954, 4);
        }
    }

    /// Drops the refusal lines whose time is up.
    pub fn expire_refusal(&mut self, now: std::time::Instant) {
        self.unavailable.retain(|(_, until)| now < *until);
    }

    /// Asks once; a refused request leaves the choice available for another
    /// click, and the outbox says why. Before the choice it gives the
    /// session the character's saved server filters (`filters`, by name),
    /// so their first zone-in carries them; once the choice is sent it
    /// returns what was given.
    pub fn enter(
        &mut self,
        outbox: &Outbox,
        world: &eq_client_core::world::ClientWorld,
        saved: impl FnOnce(
            &str,
        ) -> (
            Option<eq_client_core::filters::ServerFilters>,
            eq_client_core::exchange::PlayerTrade,
        ),
    ) -> Option<Entered> {
        if self.submitted || self.held {
            return None;
        }
        let slot = self.selected?;
        let name = self
            .entries
            .iter()
            .find(|entry| entry.slot == slot)?
            .name
            .clone();
        let (filters, player_trade) = saved(&name);
        let given = filters.filter(|filters| {
            outbox.tell(
                world,
                ClientCommand::ChooseServerFilters {
                    selection_id: self.id,
                    filters: filters.clone(),
                },
            )
        });
        let command = ClientCommand::SelectCharacter {
            selection_id: self.id,
            slot,
            player_trade,
        };
        match outbox.send(world, command) {
            Ok(()) => {
                self.submitted = true;
                self.message = "Entering world...".into();
                Some(Entered { filters: given })
            }
            Err(refusal) => {
                self.message = refusal.text().into();
                None
            }
        }
    }
}

/// A sent character choice: the server filters given before it, if any.
#[derive(Debug, PartialEq)]
pub struct Entered {
    /// The saved server filters sent before the choice, if any.
    pub filters: Option<eq_client_core::filters::ServerFilters>,
}

#[cfg(any(test, feature = "testing"))]
impl Selection {
    /// This list with Enter World asked for.
    #[must_use]
    pub const fn asked_to_enter(mut self) -> Self {
        self.submitted = true;
        self
    }
}

/// What the select screen says of a character not created. The world
/// says only which step it refused, never why, and the official client's
/// words for each are not known, so these are this client's (inferred,
/// item 6.278).
#[must_use]
pub fn creation_refusal(name: &str, outcome: eq_client_core::creation::CreationOutcome) -> String {
    match outcome {
        eq_client_core::creation::CreationOutcome::NameRefused => {
            format!("The server refused the name {name}.")
        }
        eq_client_core::creation::CreationOutcome::CreationRefused => {
            format!("The server approved the name {name} but could not create the character.")
        }
        eq_client_core::creation::CreationOutcome::NotSent => {
            format!("{name} was not sent: this client cannot create that character on this server.")
        }
        eq_client_core::creation::CreationOutcome::Created => format!("{name} was created."),
    }
}
