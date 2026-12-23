//! Opt-in JSON Lines alongside the text log. The installed log switch and
//! chat filters apply first. Never recover fields by parsing translated text.
use super::Output;
use eq_client_core::{
    chat::{ChannelName, ChatLine, Source},
    world::{ClientWorld, Notice},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

mod details;

type Switches = BTreeMap<String, bool>;

fn switches(bytes: &[u8]) -> Result<Switches, String> {
    let mut settings: Switches =
        serde_json::from_str(include_str!("eqlog.json")).expect("built-in log defaults");
    let overrides: Switches = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    for (key, value) in overrides {
        *settings
            .get_mut(&key)
            .ok_or_else(|| format!("unknown switch {key}"))? = value;
    }
    Ok(settings)
}

pub(super) struct Log {
    settings: Switches,
    output: Output,
    started: jiff::Timestamp,
    // Only until the regular log writer processes this batch. A suppressed
    // notice must not reappear under the less specific system switch.
    pending: BTreeMap<u64, Option<Value>>,
}

impl Log {
    pub(super) fn open(directory: &Path) -> Option<Self> {
        let path = directory.join("Logs").join("eqlog.json");
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                bevy::log::warn!("Cannot read Logs/eqlog.json: {error}");
                return None;
            }
        };
        let settings = switches(&bytes)
            .map_err(|error| {
                bevy::log::warn!("Ignoring Logs/eqlog.json: {error}");
            })
            .ok()?;
        settings["enabled"].then(|| Self {
            settings,
            output: Output::default(),
            started: jiff::Timestamp::now(),
            pending: BTreeMap::new(),
        })
    }

    pub(super) fn remember(
        &mut self,
        id: u64,
        notice: &Notice,
        line: &ChatLine,
        damage: &[eq_client_core::combat::Damage],
    ) {
        let category = details::category(notice).unwrap_or_else(|| channel(line));
        let fields = self.settings[category].then(|| {
            let mut fields = details::fields(notice);
            // The impact description and its single originating damage
            // record belong to this update. Never join by name or timing.
            if matches!(notice, Notice::SpellImpact { .. })
                && let [hit] = damage
            {
                fields["spell_id"] = json!(hit.spell_id);
                fields["source_id"] = hit.source_id.into();
                fields["target_id"] = hit.target_id.into();
            }
            fields["category"] = category.into();
            fields
        });
        self.pending.insert(id, fields);
    }

    pub(super) fn batch(&mut self) -> Batch<'_> {
        Batch {
            pending: std::mem::take(&mut self.pending),
            log: self,
            text: String::new(),
        }
    }
}

pub(super) struct Batch<'a> {
    pending: BTreeMap<u64, Option<Value>>,
    log: &'a mut Log,
    text: String,
}

impl Batch<'_> {
    pub(super) fn add(&mut self, context: &Context<'_>, id: u64, line: &ChatLine) {
        let mut row = match self.pending.remove(&id) {
            Some(Some(fields)) => fields,
            Some(None) => return,
            None => {
                let category = channel(line);
                if !self.log.settings[category] {
                    return;
                }
                json!({"category":category})
            }
        };
        row["type"] = "chat".into();
        row["schema"] = 1.into();
        row["timestamp"] = context.time.to_string().into();
        row["server"] = context.server.into();
        row["character"] = context.player.into();
        row["zone"] = context.world.zone().into();
        if let Some(session) = context.world.session_id() {
            row["session_id"] = format!(
                "{}-{}-{session}",
                self.log.started.as_nanosecond(),
                context.connection
            )
            .into();
        }
        row["message_id"] = id.into();
        row["source"] = match line.source {
            Source::Server => "server",
            Source::Official => "official",
            Source::Client => "client",
        }
        .into();
        row["channel_name"] = json!(line.channel);
        if let Some(heard) = line.tongue {
            row["channel"] = heard.channel.into();
            row["language"] = heard.language.into();
            row["language_skill"] = heard.skill.into();
        }
        if let Some(kind) = line.message_type {
            row["message_type"] = kind.into();
        }
        for (field, value) in [("sender", &line.sender), ("target", &line.target)] {
            if let Some(name) = value.as_deref().filter(|s| !s.is_empty()) {
                row[field] = name.into();
            }
        }
        if row.get("text").is_none() {
            row["text"] = line.message.text.as_str().into();
            if !line.message.item_links.is_empty() {
                row["item_links"] = json!(line.message.item_links);
            }
        }
        self.text.push_str(&row.to_string());
        self.text.push('\n');
    }

    pub(super) fn append(self, directory: &Path, name: &str) {
        let name = Path::new(name).with_extension("jsonl");
        self.log.output.append(directory, name, &self.text);
    }
}

pub(super) struct Context<'a> {
    pub(super) world: &'a ClientWorld,
    pub(super) connection: u64,
    pub(super) server: &'a str,
    pub(super) player: &'a str,
    pub(super) time: jiff::Timestamp,
}

fn channel(line: &ChatLine) -> &'static str {
    use ChannelName as C;
    match line.channel {
        C::Guild => "guild",
        C::Group => "group",
        C::Raid => "raid",
        C::Say => "say",
        C::Shout => "shout",
        C::Auction => "auction",
        C::Ooc => "ooc",
        C::Emote => "emote",
        C::Tell => "tell",
        C::TellEcho => "tell_echo",
        C::Broadcast => "broadcast",
        C::GmSay => "gm_say",
        C::Motd => "motd",
        C::GuildMotd | C::GuildMotdReply => "guild_motd",
        C::System => system(line.message_type),
        _ => "unknown",
    }
}

// Message types (local_settings::KIND_NAMES), never the user's chosen RGB.
fn system(kind: Option<u32>) -> &'static str {
    match kind {
        Some(264 | 271 | 284 | 289) => "casting",
        Some(288) => "other_casting",
        Some(265..=268 | 283 | 301..=306 | 340) => "combat",
        Some(279 | 280) => "nearby_combat",
        Some(277 | 278) => "deaths",
        Some(270) => "skills",
        Some(275 | 276) => "trade",
        Some(286) => "loot",
        Some(287) => "rolls",
        _ => "system",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_core::{
        chat::{ItemLink, RichText},
        combat::{Damage, DamageOutcome},
        world::ChannelLine,
    };

    #[test]
    fn settings_allow_only_explicit_boolean_overrides_and_default_to_chat() {
        let settings = switches(b"{}").unwrap();
        let enabled: Vec<_> = settings
            .iter()
            .filter(|(_, on)| **on)
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(
            enabled,
            [
                "auction",
                "channels",
                "emote",
                "group",
                "guild",
                "ooc",
                "raid",
                "say",
                "shout",
                "tell",
                "tell_echo"
            ]
        );
        assert!(!settings["enabled"]);
        let overrides = switches(br#"{"enabled":true,"loot":true,"tell":false}"#).unwrap();
        assert!(overrides["enabled"] && overrides["loot"] && overrides["tell_echo"]);
        assert!(!overrides["tell"] && !overrides["combat"]);
        for bad in [
            r#"{"enabled":true,"tell":"false"}"#,
            r#"{"enable":true}"#,
            "[]",
            "{",
        ] {
            assert!(switches(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    fn linked() -> RichText {
        let mut item = RichText::from("A Guard's Blade");
        item.item_links.push(ItemLink {
            body: "synthetic".into(),
            text: item.text.clone(),
            item_id: 42,
            start: 0,
            end: 26,
            text_start: 0,
            text_end: item.text.len(),
        });
        item
    }

    #[test]
    fn item_names_and_speakers_come_from_typed_arguments_even_without_links() {
        let notice = |id, arguments| Notice::ServerString {
            id,
            arguments,
            message_type: None,
        };
        let other = notice(466, vec!["Buyer".into(), linked()]);
        assert_eq!(details::category(&other), Some("loot"));
        let row = details::fields(&other);
        assert_eq!(row["looter"], "Buyer");
        assert_eq!(row["item_id"], 42);
        assert_eq!(row["item_name"], "A Guard's Blade");
        let own = details::fields(&notice(467, vec!["Tooth of a Wolf".into()]));
        assert_eq!(own["self_loot"], true);
        assert_eq!(own["item_name"], "Tooth of a Wolf");
        assert!(own.get("item_id").is_none());
        let short = details::fields(&notice(466, vec!["not an item".into()]));
        assert!(short.get("item_name").is_none());
        let named = Notice::Channel(ChannelLine::Message {
            channel: "General".into(),
            slot: Some(2),
            sender: "Trader".into(),
            text: linked(),
        });
        assert_eq!(details::category(&named), Some("channels"));
        let row = details::fields(&named);
        assert_eq!(row["sender"], "Trader");
        assert_eq!(row["chat_channel"], "General");
        assert_eq!(row["text"], "A Guard's Blade");
        assert_eq!(row["item_links"][0]["item_id"], 42);
    }

    #[test]
    fn typed_damage_and_casting_keep_roles_and_unknowns_distinct() {
        let attack = |own_id, own_pet| Notice::Damage {
            generation: eq_client_core::GameDialect::Titanium,
            own_id,
            own_pet,
            reflexive: None,
            source: Some("a_rat01".into()),
            target: Some("Guard".into()),
            damage: Damage {
                source_id: 9,
                target_id: 8,
                kind: 1,
                spell_id: None,
                outcome: DamageOutcome::Dodge,
                push: None,
            },
        };
        assert_eq!(details::category(&attack(7, false)), Some("nearby_combat"));
        assert_eq!(details::category(&attack(7, true)), Some("pet_combat"));
        assert_eq!(details::category(&attack(8, false)), Some("combat"));
        let row = details::fields(&attack(9, false));
        assert_eq!(row["attacker"], "a_rat01");
        assert_eq!(row["target"], "Guard");
        assert_eq!(row["outcome"], "dodge");
        assert!(row.get("amount").is_none());
        let cast = Notice::CastRefused {
            spell_id: 123,
            reason: "late".into(),
            string_id: None,
        };
        assert_eq!(details::category(&cast), Some("casting"));
        let row = details::fields(&cast);
        assert_eq!(row["event"], "cast_refused");
        assert_eq!(row["spell_id"], 123);
        let heal = Notice::ServerString {
            id: 419,
            arguments: vec!["Friend".into(), "35".into()],
            message_type: None,
        };
        assert_eq!(details::category(&heal), Some("healing"));
        assert_eq!(details::fields(&heal)["amount"], 35);
    }
}
