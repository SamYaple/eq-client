//! Words the client says in the chat, tagged with whose they are.

/// Words the client says in the chat, and whose they are: the official
/// client's, read from its string table, or this client's own, which the
/// official client's log never takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// What is said.
    pub words: eq_client_core::chat::RichText,
    /// Whose words they are.
    pub source: eq_client_core::chat::Source,
    /// The message type the official client gives this line, by which the
    /// chat colours it, where a read names one for the line itself.
    pub message_type: Option<u32>,
}

impl Said {
    /// The official client's words.
    pub fn official(text: impl Into<String>) -> Self {
        Self {
            words: text.into().into(),
            source: eq_client_core::chat::Source::Official,
            message_type: None,
        }
    }

    /// This client's own words.
    pub fn own(text: impl Into<String>) -> Self {
        Self {
            words: text.into().into(),
            source: eq_client_core::chat::Source::Client,
            message_type: None,
        }
    }

    /// The same words, in the colour of message type `kind`.
    #[must_use]
    pub const fn typed(mut self, kind: u32) -> Self {
        self.message_type = Some(kind);
        self
    }
}

/// Words with nothing said of whose they are are this client's own.
impl From<String> for Said {
    fn from(text: String) -> Self {
        Self::own(text)
    }
}

impl From<&str> for Said {
    fn from(text: &str) -> Self {
        Self::own(text)
    }
}
