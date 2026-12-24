//! The installed client's words for what servers refer to by number, and
//! the client's own words where the installation has none.
use crate::Said;
use bevy::prelude::Resource;
use eq_client_assets::{db_strings::DbStrings, strings::StringTable};
use std::path::Path;

/// The installed client's string tables (`eqstr_us.txt` and `dbstr_us.txt`),
/// which turn a server's message numbers into words.
#[derive(Resource, Default)]
pub struct Messages(StringTable, DbStrings);

impl Messages {
    /// The installed `client`'s table; missing or incompatible local files
    /// leave numeric server reasons available.
    pub fn load(directory: Option<&Path>, client: eq_client_assets::ui::InstalledClient) -> Self {
        Self(
            directory
                .and_then(|directory| StringTable::read(directory, client).ok())
                .unwrap_or_default(),
            directory
                .and_then(|directory| DbStrings::read(directory, client).ok())
                .unwrap_or_default(),
        )
    }

    /// A table from the text of a string file.
    #[cfg(any(test, feature = "testing"))]
    pub fn parse(text: &str) -> Self {
        Self::parse_with_database(text, "")
    }

    /// A table from the texts of a string file and a database string file.
    #[cfg(any(test, feature = "testing"))]
    pub fn parse_with_database(text: &str, database: &str) -> Self {
        Self(StringTable::parse(text), DbStrings::parse(database))
    }

    /// A string that takes no arguments, in the installed client's words;
    /// None where the installation lacks it.
    pub fn argument_free(&self, id: u32) -> Option<&str> {
        self.0.argument_free(id)
    }

    /// Why a cast was interrupted, as the chat says it. Interrupt packets
    /// supply a reason ID but no format arguments; never invent them.
    pub fn interruption(&self, id: u32) -> Said {
        self.0.argument_free(id).map_or_else(
            || Said::own(format!("Casting interrupted (server reason {id})")),
            Said::official,
        )
    }

    /// A string with these arguments in it, in the installed client's words;
    /// None where the installation lacks it.
    pub fn formatted(&self, id: u32, arguments: &[String]) -> Option<String> {
        self.0
            .format_with_database(id, arguments, &self.1)
            .map(|formatted| formatted.text)
    }

    /// A string with the server's arguments in it. Missing strings stay
    /// identifiable instead of being silently dropped.
    pub fn format(&self, id: u32, arguments: &[String]) -> String {
        self.said(id, arguments).words.text
    }

    /// A string with what it names, as the chat says it: the installed
    /// client's words, or, where the installation lacks the string, this
    /// client's words naming it.
    pub fn said(&self, id: u32, arguments: &[String]) -> Said {
        self.formatted(id, arguments).map_or_else(
            || {
                Said::own(if arguments.is_empty() {
                    format!("Server message {id}")
                } else {
                    format!("Server message {id}: {}", arguments.join(", "))
                })
            },
            Said::official,
        )
    }

    /// Formats server arguments without discarding their original item links.
    ///
    /// The list ends at the server's first empty argument, such as the plural
    /// of one point in "%1 ability point%2", so a placeholder past its end
    /// stands for an empty one.
    pub fn linked(&self, id: u32, arguments: &[eq_client_core::chat::RichText]) -> Said {
        use eq_client_core::chat::{RichText, Source};
        let mut plain: Vec<_> = arguments
            .iter()
            .map(|argument| argument.text.clone())
            .collect();
        plain.resize(plain.len().max(9), String::new());
        if let Some(formatted) = self.0.format_with_database(id, &plain, &self.1) {
            let mut words = RichText::from(formatted.text);
            for span in formatted.arguments {
                if let Some(argument) = arguments.get(span.index) {
                    words.insert_links(argument, span.range.start);
                }
            }
            Said {
                words,
                source: Source::Official,
                message_type: None,
            }
        } else {
            let mut words = RichText::from(format!("Server message {id}"));
            for (index, argument) in arguments.iter().enumerate() {
                words.text.push_str(if index == 0 { ": " } else { ", " });
                let offset = words.text.len();
                words.text.push_str(&argument.text);
                words.insert_links(argument, offset);
            }
            Said {
                words,
                source: Source::Client,
                message_type: None,
            }
        }
    }

    /// The installed client's words for a string with what it names, or
    /// the fallback, in this client's words, where the installation lacks it.
    pub fn said_or(&self, id: u32, arguments: &[String], fallback: &str) -> Said {
        self.formatted(id, arguments)
            .map_or_else(|| Said::own(fallback), Said::official)
    }

    /// An argument-free string as the chat says it, or the fallback in this
    /// client's words where the installation lacks it.
    pub fn said_text(&self, id: u32, fallback: &str) -> Said {
        self.0
            .argument_free(id)
            .map_or_else(|| Said::own(fallback), Said::official)
    }

    /// What a notice says, in the installed client's words where it has
    /// them; None for a notice that says nothing without them.
    pub fn notice(&self, notice: eq_client_core::chat::Notice) -> Option<Said> {
        use eq_client_core::chat::Notice;
        match notice {
            Notice::Own(text) => Some(Said::own(text)),
            Notice::Line { id, arguments } => Some(self.said(id, &arguments)),
            Notice::LineOr {
                id,
                arguments,
                fallback,
            } => self
                .formatted(id, &arguments)
                .map(Said::official)
                .or_else(|| fallback.map(Said::own)),
            Notice::TextOr { id, fallback } => Some(self.said_text(id, &fallback)),
        }
    }

    /// The official words for a string with what it names, or the fallback
    /// when the installation lacks the string.
    pub fn official(&self, id: u32, arguments: &[String], fallback: &str) -> String {
        self.formatted(id, arguments)
            .unwrap_or_else(|| fallback.to_owned())
    }

    /// Returns a local argument-free message, or the fallback when unavailable.
    pub fn text(&self, id: u32, fallback: &str) -> String {
        self.0
            .argument_free(id)
            .map_or_else(|| fallback.into(), str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires EQ_PROBE_INSTALL with Titanium string and database files"]
    fn installed_aa_purchase_templates_resolve_the_same_database_titles_as_rows() {
        use eq_client_assets::ui::InstalledClient;
        let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
        let database = DbStrings::read(&directory, InstalledClient::Titanium).unwrap();
        let table = StringTable::read(&directory, InstalledClient::Titanium).unwrap();
        let messages = Messages::load(Some(&directory), InstalledClient::Titanium);
        for (id, args) in [
            (410, vec!["12", "1", "point"]),
            (411, vec!["2", "2", "1", "point"]),
        ] {
            let mut raw = args.into_iter().map(str::to_owned).collect::<Vec<_>>();
            let title = database.aa_title(raw[0].parse().unwrap()).unwrap();
            let result =
                messages.linked(id, &raw.iter().cloned().map(Into::into).collect::<Vec<_>>());
            raw[0] = title.to_owned();
            assert_eq!(result, Said::official(table.format(id, &raw).unwrap()));
            assert!(result.words.text.contains(title));
        }
    }

    #[test]
    fn a_server_line_shows_nothing_for_an_empty_argument() {
        let table = Messages::parse("EQST0002\n0 1\n1 Now %1 point%2 for %3%T4%B5(1).\n");
        let line = |arguments: &[&str]| {
            let arguments: Vec<_> = arguments.iter().map(|&text| text.into()).collect();
            table.linked(1, &arguments).words.text
        };
        assert_eq!(line(&["2", "s", "Ada"]), "Now 2 points for Ada.");
        assert_eq!(line(&["1"]), "Now 1 point for .");
        assert_eq!(line(&[]), "Now  point for .");
        // This client's own lines still show an argument that they forgot.
        assert_eq!(
            table.format(1, &["1".to_owned()]),
            "Now 1 point%2 for %3%T4%B5(1)."
        );
    }

    #[test]
    fn a_notice_says_what_the_table_calls_said() {
        use eq_client_core::chat::Notice;
        let table = Messages::parse("EQST0002\n0 2\n1 %1 fell\n2 plain\n");
        let name = vec!["Ada".to_owned()];
        for id in [1, 2, 9] {
            assert_eq!(
                table.notice(Notice::Line {
                    id,
                    arguments: name.clone()
                }),
                Some(table.said(id, &name))
            );
            assert_eq!(
                table.notice(Notice::LineOr {
                    id,
                    arguments: name.clone(),
                    fallback: Some("own".into())
                }),
                Some(table.said_or(id, &name, "own"))
            );
            assert_eq!(
                table.notice(Notice::LineOr {
                    id,
                    arguments: name.clone(),
                    fallback: None
                }),
                table.formatted(id, &name).map(Said::official)
            );
            assert_eq!(
                table.notice(Notice::TextOr {
                    id,
                    fallback: "own".into()
                }),
                Some(table.said_text(id, "own"))
            );
        }
        assert_eq!(table.notice("own".into()), Some(Said::own("own")));
    }

    #[test]
    fn missing_strings_keep_numeric_reasons() {
        let table = Messages::parse("EQST0002\n0 2\n73 Synthetic failure\n74 %1 failed\n");
        assert_eq!(table.interruption(73), Said::official("Synthetic failure"));
        // A string that takes arguments is never filled in with made-up ones.
        for id in [74, 99] {
            assert_eq!(
                table.interruption(id),
                Said::own(format!("Casting interrupted (server reason {id})"))
            );
        }
        assert_eq!(
            Messages::load(None, eq_client_assets::ui::InstalledClient::Titanium).interruption(73),
            Said::own("Casting interrupted (server reason 73)")
        );
        assert_eq!(table.format(99, &[]), "Server message 99");
        assert_eq!(table.format(99, &["x".to_owned()]), "Server message 99: x");
        assert_eq!(table.format(74, &["It".to_owned()]), "It failed");
        // The chat knows the installed words from this client's.
        assert_eq!(table.said(73, &[]), Said::official("Synthetic failure"));
        assert_eq!(table.said(99, &[]), Said::own("Server message 99"));
        assert_eq!(table.said_or(99, &[], "Mine"), Said::own("Mine"));
        assert_eq!(table.said_text(74, "Mine"), Said::own("Mine"));
        assert_eq!(
            table.said_text(73, "Mine"),
            Said::official("Synthetic failure")
        );
    }
}
