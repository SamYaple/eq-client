//! The Titanium client's AutoChannels.txt rule list (0x424a2c and 0x424642).
//! These memberships are independent of the player's /autojoin list.

use crate::{ViewerSettings, online::OnlineState, options::OptionsState, outbox::Outbox};
use bevy::prelude::*;
use eq_client_core::chat::ChatCommand;
use eq_client_core::{Capability, ClientCommand};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Eligibility {
    level: u8,
    class: Option<u32>,
    zone: Option<u16>,
}

struct Rule {
    channel: String,
    restrictions: Vec<Restriction>,
}

enum Restriction {
    Level(u8, u8),
    Class(u32),
    Zones(Vec<u16>),
}

impl Restriction {
    fn parse(text: &str) -> Option<Self> {
        let (kind, values) = text.trim().split_once('^')?;
        Some(match kind {
            "0" => {
                let (min, max) = values.split_once('^')?;
                Self::Level(min.parse().ok()?, max.parse().ok()?)
            }
            "1" => Self::Class(values.parse().ok()?),
            "2" => Self::Zones(
                values
                    .split('^')
                    .map(str::parse)
                    .collect::<Result<_, _>>()
                    .ok()?,
            ),
            _ => return None,
        })
    }

    fn allows(&self, eligibility: Eligibility) -> bool {
        match self {
            Self::Level(min, max) => (*min..=*max).contains(&eligibility.level),
            Self::Class(class) => eligibility.class == Some(*class),
            Self::Zones(zones) => eligibility.zone.is_some_and(|zone| zones.contains(&zone)),
        }
    }
}

impl Rule {
    fn parse(line: &str) -> Option<Self> {
        let (key, body) = line.trim().split_once('=')?;
        if !key.eq_ignore_ascii_case("Channel") {
            return None;
        }
        let mut fields = body.split(',');
        let channel = fields.next()?.trim();
        if channel.is_empty() || !channel.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return None;
        }
        let restrictions = fields.map(Restriction::parse).collect::<Option<_>>()?;
        Some(Self {
            channel: channel.to_owned(),
            restrictions,
        })
    }
}

#[derive(Default)]
pub(crate) struct GeneralChannels {
    /// Link logins survive zoning. A new login starts with no automatic requests.
    login: u64,
    rules: Vec<Rule>,
    settled: Option<(Eligibility, bool)>,
    /// Requests accepted by the host queue. The received list still owns membership.
    requested: Vec<String>,
}

fn contains(names: &[String], name: &str) -> bool {
    names.iter().any(|joined| joined.eq_ignore_ascii_case(name))
}

fn submit(
    outbox: &Outbox,
    world: &eq_client_core::world::ClientWorld,
    verb: &str,
    list: &[String],
) -> bool {
    !list.is_empty()
        && outbox
            .try_post(world, |stamp| {
                ClientCommand::Chat(stamp.on(ChatCommand::Channel {
                    text: format!("/{verb} {}", list.join(",")),
                }))
            })
            .is_ok()
}

/// Reconciles the automatic rule list on a chat login, zoning, a reported
/// level change or a checkbox change. Explicit joins belong to their own path.
pub(crate) fn reconcile(
    online: Res<OnlineState>,
    outbox: ResMut<Outbox>,
    settings: Res<ViewerSettings>,
    options: Res<OptionsState>,
    mut state: Local<GeneralChannels>,
) {
    let world = online.world();
    let Some(player) = world.player() else { return };
    if !world.chat_link_up() || !world.can(Capability::ChatChannels) {
        return;
    }
    let login = world.chat_links_up();
    if state.login != login {
        *state = GeneralChannels {
            login,
            rules: settings
                .0
                .official_settings()
                .and_then(|official| official.auto_channels())
                .map_or_else(Vec::new, |text| {
                    text.lines().filter_map(Rule::parse).collect()
                }),
            requested: Vec::new(),
            settled: None,
        };
    }
    let eligibility = Eligibility {
        level: player.level,
        class: player.class,
        zone: world.zone_number(),
    };
    let playing = crate::profile_files::playing(world);
    let options_for_player = options.of(playing.as_ref());
    let choice = (eligibility, options_for_player.join_general_channels);
    if state.settled == Some(choice) {
        return;
    }
    let explicit = super::saved_autojoin(world, Some(&settings), Some(&options));
    if state.apply(world, &outbox, choice, explicit.as_deref()) {
        state.settled = Some(choice);
    }
}

impl GeneralChannels {
    fn apply(
        &mut self,
        world: &eq_client_core::world::ClientWorld,
        outbox: &Outbox,
        (eligibility, enabled): (Eligibility, bool),
        explicit: Option<&str>,
    ) -> bool {
        let wanted = self
            .rules
            .iter()
            .filter(|rule| {
                enabled
                    && rule
                        .restrictions
                        .iter()
                        .all(|test| test.allows(eligibility))
            })
            .map(|rule| rule.channel.clone())
            .collect::<Vec<_>>();
        let explicit = explicit.map_or_else(Vec::new, |list| {
            list.split(',')
                .map(|entry| {
                    entry
                        .split(':')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .to_owned()
                })
                .collect()
        });
        // Once an automatic channel is in the explicit list, leave it alone.
        self.requested.retain(|name| !contains(&explicit, name));
        let leave = self
            .requested
            .iter()
            .filter(|name| !contains(&wanted, name))
            .cloned()
            .collect::<Vec<_>>();
        if !leave.is_empty() {
            if !submit(outbox, world, "leave", &leave) {
                return false;
            }
            self.requested.retain(|name| !contains(&leave, name));
        }
        let join = wanted
            .into_iter()
            .filter(|name| {
                !contains(&self.requested, name)
                    && !contains(world.chat_channels(), name)
                    && !contains(&explicit, name)
            })
            .collect::<Vec<_>>();
        if !join.is_empty() {
            if !submit(outbox, world, "join", &join) {
                return false;
            }
            self.requested.extend(join);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_client_core::stamp::{Stamp, Stamped};

    #[test]
    fn automatic_channel_requests_leave_the_explicit_autojoin_list_alone() {
        use crate::online::testing;
        let mut online = OnlineState::new(true);
        testing::admit(&mut online, 7, testing::player(7));
        let world = online.world();
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let outbox = Outbox::new(Some(tx));
        let mut channels = GeneralChannels {
            rules: ["Channel=General,0^21^70", "Channel=Warrior,0^21^70,1^1"]
                .into_iter()
                .map(|line| Rule::parse(line).unwrap())
                .collect(),
            ..GeneralChannels::default()
        };
        let eligible = Eligibility {
            level: 35,
            class: Some(1),
            zone: None,
        };
        assert!(channels.apply(world, &outbox, (eligible, true), Some("general:test")));
        assert!(
            matches!(rx.try_recv().unwrap(), ClientCommand::Chat(Stamped { stamp: Stamp { session_id: 7, .. }, command: ChatCommand::Channel { ref text, .. } }) if text == "/join Warrior")
        );
        assert!(channels.apply(world, &outbox, (eligible, true), Some("general:test")));
        assert!(matches!(
            rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));
        assert!(channels.apply(world, &outbox, (eligible, false), Some("general:test")));
        assert!(
            matches!(rx.try_recv().unwrap(), ClientCommand::Chat(Stamped { stamp: Stamp { session_id: 7, .. }, command: ChatCommand::Channel { ref text, .. } }) if text == "/leave Warrior")
        );
    }

    #[test]
    fn automatic_channels_require_every_installed_restriction() {
        let rule = Rule::parse("Channel=Warrior,0^21^70,1^1,2^2^3").unwrap();
        let matches = |level, class, zone| {
            rule.restrictions
                .iter()
                .all(|restriction| restriction.allows(Eligibility { level, class, zone }))
        };
        assert!(matches(21, Some(1), Some(2)));
        assert!(matches(70, Some(1), Some(3)));
        assert!(!matches(20, Some(1), Some(2)));
        assert!(!matches(21, Some(2), Some(2)));
        assert!(!matches(21, Some(1), None));
        assert!(!matches(21, None, Some(2)));
        assert!(Rule::parse("Channel=General,0^21").is_none());
        assert!(Rule::parse("Channel=General,9^1").is_none());
        assert!(Rule::parse("Channel=General:password").is_none());
    }
}
