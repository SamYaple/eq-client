//! Words the world's notices: what each says to the player and where it
//! shows. The server's strings come from the installed client's table.
use super::chat::Said;
use super::{
    combat::{capitalized, consideration_text, damage_text},
    hud::messages::Messages,
};
use eq_client_assets::skills::SkillRules;
use eq_client_core::chat::Source;
use eq_client_core::{
    CampStatus,
    bind_wound::{BindWoundUpdate, strings},
    entities::display_name,
    food::Shortage,
    loot::LootResponse,
    world::{GroupNotice, Link, ListingNotice, Notice, Party, RaidNotice},
};

/// One line on screen besides the chat, which notices set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Line {
    text: String,
}

impl Line {
    /// Says this until something else is said.
    pub(crate) fn set(&mut self, text: impl Into<String>) {
        self.text = text.into();
    }

    /// What the line says.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }
}

/// The client's line besides the chat: the status line, which says what
/// state the session is in. Refusals are said in the chat instead, as the
/// official client says them, since a skinned window has no line of its own
/// for them.
#[derive(bevy::prelude::Resource, Default)]
pub(crate) struct Lines {
    /// The status line: the connection, death and camping.
    pub status: Line,
    /// Movement prerequisites, shown while the session has no status to report.
    pub movement: Line,
}

impl Lines {
    /// One HUD line, with connection, death and camping taking priority over
    /// movement readiness. Keeping the lines separate lets readiness recover
    /// without erasing a newer session notice.
    pub(crate) fn hud_status(&self) -> &str {
        if self.status.text().is_empty() {
            self.movement.text()
        } else {
            self.status.text()
        }
    }
}

/// The colour the program prints Apply Poison's own lines in: its
/// refusals, its start and its cancel (read R49-1 b, R49-1f).
const POISON_LINE: u32 = 0x111;
/// The colour of the server's answer to a poison (read R49-1 d).
const POISON_ANSWER: u32 = 0x10e;

/// Where a notice shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// A system line in the chat window, where every refusal is said.
    Chat,
    /// The HUD's status line.
    Status,
}

/// Sense Heading in the official client's own words, with the point's name.
fn heading(point: u8, messages: &Messages) -> Said {
    let point = messages.format(12427 + u32::from(point), &[]);
    messages.said(12435, &[point])
}

/// What a hungry or thirsty player hears: the official client's words for
/// food or drink it could not find, and what was left for them to eat or
/// drink by hand because it has modifiers.
fn nothing_to_eat(
    food: Option<Shortage>,
    water: Option<Shortage>,
    messages: Option<&Messages>,
) -> Vec<Said> {
    let lacks = |meal: Option<Shortage>, shortage| meal == Some(shortage);
    let official = match (
        lacks(food, Shortage::Nothing),
        lacks(water, Shortage::Nothing),
    ) {
        (true, true) => Some(12491),
        (true, false) => Some(12488),
        (false, true) => Some(12490),
        (false, false) => None,
    };
    let kept = match (
        lacks(food, Shortage::OnlyModified),
        lacks(water, Shortage::OnlyModified),
    ) {
        (true, true) => Some(
            "You need food and drink, but yours have modifiers, so they are \
             only eaten and drunk when you right-click them.",
        ),
        (true, false) => Some(
            "You need food, but yours has modifiers, so it is only eaten when \
             you right-click it.",
        ),
        (false, true) => Some(
            "You need a drink, but yours has modifiers, so it is only drunk \
             when you right-click it.",
        ),
        (false, false) => None,
    };
    official
        .zip(messages)
        .map(|(id, messages)| messages.said(id, &[]))
        .into_iter()
        .chain(kept.map(Said::own))
        .collect()
}

/// A `/who all` answer's lines; without the installed strings, each still
/// says which string it is.
fn who_lines(
    list: &eq_client_core::who::WhoList,
    messages: Option<&Messages>,
) -> Vec<(Place, Said)> {
    super::who::lines(list, messages.unwrap_or(&Messages::default()))
        .into_iter()
        .map(|line| (Place::Chat, line))
        .collect()
}

/// A consent given or taken back, in the official client's words: to the
/// owner, who was consented and where; to the one consented, whose corpses
/// and where.
fn consent_line(
    consent: &eq_client_core::corpses::Consent,
    own: bool,
    messages: Option<&Messages>,
) -> Said {
    let (id, who) = match (own, consent.given) {
        (true, true) => (1427, &consent.granted),
        (true, false) => (1428, &consent.granted),
        (false, true) => (2080, &consent.owner),
        (false, false) => (2103, &consent.owner),
    };
    messages
        .unwrap_or(&Messages::default())
        .said(id, &[who.clone(), consent.zone.clone()])
}

/// The status line for the connection: dead and waiting, or how the link
/// stands.
fn connection_text(link: Link, dead: bool) -> String {
    if dead {
        "Dead - awaiting respawn".into()
    } else {
        link_text(link).into()
    }
}

pub(crate) use eq_client_state::character_select::creation_refusal;

/// Why a corpse could not be looted: this client's words, and the official
/// client's string for the server's answer where it has its own: 12073
/// for someone else looting it, 12070 for a corpse not to be looted yet,
/// 5154 for a hostile nearby and 12390 for a corpse too far away. That the
/// official client shows these strings for those answers is inferred from
/// what each says; a recording will check it.
const fn loot_refusal(response: LootResponse) -> (&'static str, Option<u32>) {
    match response {
        LootResponse::SomeoneElse => ("Someone else is looting that corpse.", Some(12073)),
        LootResponse::NotAtThisTime => ("You cannot loot that corpse at this time.", Some(12070)),
        LootResponse::Hostiles => ("You cannot loot while a hostile is nearby.", Some(5154)),
        LootResponse::TooFar => ("That corpse is out of reach.", Some(12390)),
        LootResponse::Normal | LootResponse::Other(_) => ("You cannot loot that corpse.", None),
    }
}

/// The official client's line for coins taken from a corpse, which names
/// the coins (eqstr 12072).
const LOOT_COINS: u32 = 12072;

/// The native US loot amount preserves each reported denomination, omits
/// zero counts, and joins the last part with "and". It is not the compact HUD
/// balance, nor a total to convert back into different coin counts.
fn loot_coin_amount(coins: eq_client_core::Coins) -> String {
    let mut parts: Vec<_> = [
        (coins.platinum, "platinum"),
        (coins.gold, "gold"),
        (coins.silver, "silver"),
        (coins.copper, "copper"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, coin)| format!("{count} {coin}"))
    .collect();
    let Some(last) = parts.pop() else {
        return String::new();
    };
    if parts.is_empty() {
        last
    } else {
        format!("{} and {last}", parts.join(", "))
    }
}

/// Coins taken from a corpse, in the installed client's outer line.
fn loot_coins(coins: eq_client_core::Coins, messages: Option<&Messages>) -> Said {
    let coins = loot_coin_amount(coins);
    official(
        Some(LOOT_COINS),
        std::slice::from_ref(&coins),
        &format!("You receive {coins} from the corpse."),
        messages,
    )
    .typed(0x11d)
}

/// Why a corpse could not be looted, in the official client's words where
/// it has its own and the installation has them.
fn loot_line(response: LootResponse, messages: Option<&Messages>) -> Said {
    let (reason, string_id) = loot_refusal(response);
    official(string_id, &[], reason, messages)
}

/// The official client's own words for a refusal or other notice, with
/// what they name, where the session names its string and the installation
/// has it; the session's words otherwise.
fn official(
    string_id: Option<u32>,
    arguments: &[String],
    reason: &str,
    messages: Option<&Messages>,
) -> Said {
    match (string_id, messages) {
        (Some(id), Some(messages)) => messages.said_or(id, arguments, reason),
        _ => Said::own(reason),
    }
}

/// The colour of a cast refusal's line, where a read names one: a knight's
/// special while its button's timer runs (12029, 0x420cfc) or during a cast
/// (12442, 0x4126c5).
const fn cast_refusal_colour(string_id: u32) -> Option<u32> {
    match string_id {
        12029 => Some(270),
        12442 => Some(289),
        _ => None,
    }
}

/// Titanium's merchant refusal includes the name at the time of the sale.
pub(super) fn held_sale_line(merchant: &str, messages: Option<&Messages>) -> Said {
    official(
        Some(12063),
        &[merchant.to_owned()],
        &format!("{merchant} asks you to wait."),
        messages,
    )
    .typed(273)
}

/// The `EQMac` program's line for a language already mastered, which
/// names the language (read 6.597).
const EQMAC_LANGUAGE_MASTERED: u32 = 0x327e;
/// The program's colour for its training coin and practice lines
/// (0x2f21 to 0x2f23, read 6.597).
const EQMAC_PRACTICE_COLOR: u32 = 0x111;

/// A language's installed name, the common tongue's by the world's choice.
fn installed_language_name(
    language: u8,
    common_alternate: Option<bool>,
    messages: &Messages,
) -> Option<String> {
    let selector = (language == eq_client_core::tongues::COMMON)
        .then_some(common_alternate)
        .flatten();
    SkillRules::language_name_string(language, selector)
        .and_then(|id| messages.argument_free(id))
        .map(str::to_owned)
}

/// A refused practice in the program's words where the session names its
/// line: the mastered-language line names the language, and the coin line
/// takes the program's colour. This library's words otherwise.
fn training_refusal(
    string_id: Option<u32>,
    arguments: &[String],
    reason: &str,
    common_alternate: Option<bool>,
    messages: Option<&Messages>,
) -> Said {
    let (Some(id), Some(table)) = (string_id, messages) else {
        return Said::own(reason);
    };
    if id == EQMAC_LANGUAGE_MASTERED {
        let named = arguments
            .first()
            .and_then(|language| language.parse::<u8>().ok())
            .and_then(|language| installed_language_name(language, common_alternate, table));
        return named.map_or_else(
            || Said::own(reason),
            |name| table.said_or(id, &[name], reason),
        );
    }
    let said = table.said_or(id, arguments, reason);
    if id == 0x2f21 {
        said.typed(EQMAC_PRACTICE_COLOR)
    } else {
        said
    }
}

/// The `EQMac` program's line for a language practice it resolved: 0x2f22
/// for the first point, else 0x2f23, naming the guildmaster and the
/// language, in its colour (read 6.597).
fn language_practiced(
    trainer: &str,
    language: u8,
    first: bool,
    common_alternate: Option<bool>,
    messages: Option<&Messages>,
) -> Said {
    let own = |name: &str| {
        if first {
            format!("You begin to learn {name} from {trainer}.")
        } else {
            format!("You practice {name} with {trainer}.")
        }
    };
    let named = messages.and_then(|table| {
        Some((
            table,
            installed_language_name(language, common_alternate, table)?,
        ))
    });
    let Some((table, name)) = named else {
        return Said::own(own(&format!("language {language}")));
    };
    table
        .said_or(
            if first { 0x2f22 } else { 0x2f23 },
            &[trainer.to_owned(), name.clone()],
            &own(&name),
        )
        .typed(EQMAC_PRACTICE_COLOR)
}

/// One of the program's own lines, with each argument that is a line of
/// its own put in by its words, as a bearing names its side word. Where the
/// installation lacks the line or a word it names, the client's own words
/// say it all.
fn program_line(
    string_id: u32,
    arguments: &[String],
    lines: &[usize],
    said: &str,
    messages: Option<&Messages>,
) -> Said {
    let Some(messages) = messages else {
        return Said::own(said);
    };
    let mut named = arguments.to_vec();
    for index in lines {
        let word = named
            .get(*index)
            .and_then(|id| id.parse::<u32>().ok())
            .and_then(|id| messages.formatted(id, &[]));
        match (named.get_mut(*index), word) {
            (Some(argument), Some(word)) => *argument = word,
            _ => return Said::own(said),
        }
    }
    messages.said_or(string_id, &named, said)
}

/// What a bandaging's start or end says: the official client's words where
/// the installation has them.
fn bind_wound(update: &BindWoundUpdate, messages: Option<&Messages>) -> Option<Said> {
    Some(match update {
        BindWoundUpdate::Started { target: None } => official(
            Some(strings::STARTED_ON_SELF),
            &[],
            "You start bandaging yourself.",
            messages,
        ),
        BindWoundUpdate::Started { target: Some(name) } => official(
            Some(strings::STARTED_ON_OTHER),
            std::slice::from_ref(name),
            &format!("You start bandaging {name}."),
            messages,
        ),
        BindWoundUpdate::Ended(end) => official(Some(end.string_id()), &[], end.text(), messages),
        BindWoundUpdate::RequestedSelf => {
            Said::own("Binding your wounds was requested. Stay still while waiting for the server.")
        }
        BindWoundUpdate::Bandaged => Said::own("The server reported bandaging."),
        BindWoundUpdate::Released => {
            Said::own("The server released your bandage attempt without a result.")
        }
        BindWoundUpdate::Unconfirmed {
            stock_uncertain: true,
        } => Said::own(
            "The bandage result is unconfirmed. Wait for an inventory update before using the affected bandages.",
        ),
        BindWoundUpdate::Unconfirmed {
            stock_uncertain: false,
        } => Said::own(
            "Bandage stock updated. The server did not report a bandaging result in time.",
        ),
        BindWoundUpdate::Unlocked => return None,
    })
}

/// How a line of the chat server's channels reads. Every form is this
/// client's, inferred until read R49-12 b: a message names its sender, then
/// the channel and its slot in the last list of joined channels, or the
/// channel alone before a list names it. The server's words keep their item
/// links and print as any server chat does.
fn channel_line(line: &eq_client_core::world::ChannelLine) -> Said {
    use eq_client_core::chat::RichText;
    use eq_client_core::world::ChannelLine;
    match line {
        ChannelLine::Message {
            channel,
            slot,
            sender,
            text,
        } => {
            let head = match slot {
                Some(slot) => format!("{sender} tells {channel}:{slot}, '"),
                None => format!("{sender} tells {channel}, '"),
            };
            let mut words = RichText::from(format!("{head}{}'", text.text));
            words.insert_links(text, head.len());
            Said {
                words,
                source: Source::Server,
                message_type: None,
            }
        }
        ChannelLine::Notice(text) => Said {
            words: text.clone(),
            source: Source::Server,
            message_type: None,
        },
        ChannelLine::Member {
            channel,
            name,
            joined: true,
        } => Said::own(format!("{name} has entered channel {channel}.")),
        ChannelLine::Member {
            channel,
            name,
            joined: false,
        } => Said::own(format!("{name} has left channel {channel}.")),
        ChannelLine::Lost => Said::own("The chat server link has ended."),
    }
}

/// Lines said in the chat.
fn in_chat(lines: Vec<Said>) -> Vec<(Place, Said)> {
    lines.into_iter().map(|line| (Place::Chat, line)).collect()
}

/// The Titanium program's lines for environmental damage the player took:
/// after its own report the amount line in its colour (`eqgame.exe`
/// 0x41c905, read R49-3 e), then the record's line, built with the
/// you-form text, in the record's colour (0x4a56e3, read R49-3b).
fn environmental_lines(
    messages: &Messages,
    reported: Option<u32>,
    record: Option<(u32, u32)>,
) -> Vec<Said> {
    use eq_client_core::environment::{REPORT_COLOR, REPORT_LINE, YOU_TEXT};
    let amount = reported.map(|amount| {
        messages
            .said(REPORT_LINE, &[amount.to_string()])
            .typed(REPORT_COLOR)
    });
    let record = record.map(|(line, color)| {
        messages
            .said(line, &[messages.format(YOU_TEXT, &[])])
            .typed(color)
    });
    amount.into_iter().chain(record).collect()
}

/// Whether one of this client's own lines is shown beside the generation's
/// program. Where the Titanium program says each song stop itself
/// (`SongStopped`, read R49-21), this client's unconfirmed-stop lines would
/// only add to it, so they are not shown there; the Mac-era servers send no
/// program line, so ours stays.
pub(super) fn ours_shown(notice: &Notice, generation: eq_client_core::GameDialect) -> bool {
    match notice {
        Notice::SongStopUnconfirmed { .. } => {
            crate::generations::dialect(generation).says_unconfirmed_song_stop
        }
        Notice::ConsentExpired(eq_client_core::confirmations::ConsentKind::Sacrifice) => {
            crate::generations::dialect(generation).says_sacrifice_expired
        }
        _ => true,
    }
}

/// How a notice reads, and where each part shows.
#[allow(
    clippy::too_many_lines,
    reason = "a dispatch table: one arm per kind of notice, each a call"
)]
pub(super) fn wording(notice: &Notice, messages: Option<&Messages>) -> Vec<(Place, Said)> {
    let chat = |said: Said| vec![(Place::Chat, said)];
    let status = |text: String| vec![(Place::Status, Said::own(text))];
    match notice {
        Notice::TradeRefused(reason)
        | Notice::CastRefused {
            reason,
            string_id: None,
            ..
        }
        | Notice::ConsumeRefused {
            reason,
            string_id: None,
        }
        | Notice::CoinsRefused {
            reason,
            string_id: None,
        }
        | Notice::ReadRefused(reason)
        | Notice::ApplyPoisonRefused {
            reason,
            string_id: None,
        } if reason == eq_client_core::abilities::PENDING_ASK_REASON => Vec::new(),
        Notice::Connection { link, dead } => status(connection_text(*link, *dead)),
        Notice::CreationRefused { name, outcome } => status(creation_refusal(name, *outcome)),
        Notice::ServerString { id, arguments, .. } => chat(
            messages
                .unwrap_or(&Messages::default())
                .linked(*id, arguments),
        ),
        Notice::Consideration {
            consideration,
            name,
            color,
        } => messages.map_or_else(Vec::new, |messages| {
            let name = name.as_deref().map(display_name).unwrap_or_default();
            chat(consideration_text(
                messages,
                &name,
                consideration.faction,
                *color,
            ))
        }),
        Notice::Damage {
            generation,
            damage,
            own_id,
            source,
            target,
            reflexive,
            ..
        } => messages
            .and_then(|messages| {
                damage_text(
                    messages,
                    *generation,
                    *own_id,
                    *reflexive,
                    |id| {
                        let name = if id == damage.source_id {
                            source
                        } else {
                            target
                        };
                        name.as_deref()
                            .map_or_else(|| "someone".to_owned(), display_name)
                    },
                    damage,
                )
            })
            .map_or_else(Vec::new, chat),
        Notice::OtherCastBegan(begin) => {
            let caster = display_name(&begin.caster);
            let (id, args) = match &begin.bard_text {
                Some(text) => (12207, vec![caster, text.clone()]),
                None => (12206, vec![caster]),
            };
            let line = if begin.bard_text.as_deref() == Some("") {
                Some(String::new())
            } else {
                messages.and_then(|messages| messages.formatted(id, &args))
            };
            line.map(|mut line| {
                if let Some(spell) = &begin.gm_spell {
                    use std::fmt::Write as _;
                    let _ = write!(line, " ({spell})");
                }
                Said::official(line).typed(begin.color)
            })
            .map_or_else(Vec::new, chat)
        }
        Notice::Stun(state) => {
            let id = match state {
                eq_client_core::control::StunState::Stunned => 12479,
                eq_client_core::control::StunState::Clear => 12498,
            };
            chat(messages.unwrap_or(&Messages::default()).linked(id, &[]))
        }
        Notice::OtherHazard { line, target, .. } => messages.map_or_else(Vec::new, |messages| {
            chat(messages.said(*line, &[capitalized(&display_name(target))]))
        }),
        Notice::SpellImpact { line, .. } => {
            super::combat::spell_impact_text(line, messages).map_or_else(Vec::new, chat)
        }
        Notice::EnvironmentalDamage { reported, record } => messages
            .map(|messages| environmental_lines(messages, *reported, *record))
            .map_or_else(Vec::new, in_chat),
        Notice::Heading(point) => messages
            .map(|messages| heading(*point, messages))
            .map_or_else(Vec::new, chat),
        Notice::Camp(camp) => in_chat(camp_lines(camp, messages)),
        Notice::LootCoins(coins) => chat(loot_coins(*coins, messages)),
        Notice::LootRefused(response) => chat(loot_line(*response, messages)),
        Notice::SurnameAnswer {
            accepted,
            name,
            last_name,
        } => chat(crate::surname::answer(*accepted, name, last_name, messages)),
        Notice::ItemRefused => chat("You cannot take that item.".into()),
        Notice::ShopRefused => chat("That merchant will not trade with you.".into()),
        Notice::MerchantSaleHeld(merchant) => chat(held_sale_line(merchant, messages)),
        Notice::MerchantSold {
            merchant,
            item,
            price,
            no_value,
        } => {
            // Titanium received-sale handler0x5384e2: native quote text,
            // merchant and item are the three arguments of0x551, type0x114.
            // The native sale text distinguishes no base value from a
            // positive base price whose computed coin amount rounds to zero.
            let amount = if *no_value {
                let fallback = " absolutely nothing";
                messages.map_or_else(
                    || fallback.to_owned(),
                    |table| {
                        table
                            .said_or(
                                eq_client_assets::merchants::TITANIUM.no_value,
                                &[],
                                fallback,
                            )
                            .words
                            .text
                    },
                )
            } else {
                eq_client_assets::merchants::MerchantPrices::split(*price)
                    .into_iter()
                    .zip(eq_client_assets::merchants::TITANIUM.coins)
                    .zip(["platinum", "gold", "silver", "copper"])
                    .filter(|((count, _), _)| *count > 0)
                    .map(|((count, id), coin)| {
                        let fallback = format!(" {count} {coin}");
                        messages.map_or_else(
                            || fallback.clone(),
                            |table| {
                                table
                                    .said_or(id, &[count.to_string()], &fallback)
                                    .words
                                    .text
                            },
                        )
                    })
                    .collect::<String>()
            };
            let merchant = if merchant.is_empty() {
                messages.map_or_else(
                    || "The merchant".to_owned(),
                    |table| table.said_or(0x555, &[], "The merchant").words.text,
                )
            } else {
                merchant.clone()
            };
            let fallback = format!("You receive{amount} from {merchant} for the {item}(s).");
            chat(messages.map_or_else(
                || Said::own(fallback.clone()).typed(0x114),
                |table| {
                    table
                        .said_or(0x551, &[amount, merchant, item.clone()], &fallback)
                        .typed(0x114)
                },
            ))
        }
        Notice::ProgramLine {
            string_id,
            arguments,
            lines,
            said,
        } => chat(program_line(*string_id, arguments, lines, said, messages)),
        Notice::AbilityRefused {
            reason,
            string_id,
            arguments,
        }
        | Notice::RaidRefused {
            reason,
            string_id,
            arguments,
        } => chat(official(*string_id, arguments, reason, messages)),
        // The program's refusals, its start and its cancel all print in
        // colour 0x111 (read R49-1 b, R49-1f); a refusal in the session's
        // words keeps the system line's.
        Notice::ApplyPoisonRefused { reason, string_id } => {
            let line = official(*string_id, &[], reason, messages);
            chat(if string_id.is_some() {
                line.typed(POISON_LINE)
            } else {
                line
            })
        }
        Notice::PoisonStarted { string_id } => chat(
            official(
                Some(*string_id),
                &[],
                "You sit down and begin to apply the poison.",
                messages,
            )
            .typed(POISON_LINE),
        ),
        Notice::PoisonInterrupted { string_id } => chat(
            official(
                Some(*string_id),
                &[],
                "You stopped applying the poison.",
                messages,
            )
            .typed(POISON_LINE),
        ),
        Notice::ConsumeRefused { reason, string_id }
        | Notice::ItemUseRefused { reason, string_id }
        | Notice::CorpseRefused { reason, string_id }
        | Notice::PetRefused { reason, string_id }
        | Notice::CombineRefused { reason, string_id }
        | Notice::GroupRefused { reason, string_id }
        | Notice::GuildRefused { reason, string_id }
        | Notice::CoinsRefused { reason, string_id }
        | Notice::ListingRefused { reason, string_id }
        | Notice::SocialRefused { reason, string_id } => {
            chat(official(*string_id, &[], reason, messages))
        }
        // The program's answer lines, in colour 0x10e (read R49-1 d).
        Notice::PoisonAnswered { applied } => chat(
            if *applied {
                official(Some(0x3269), &[], "You apply the poison.", messages)
            } else {
                official(
                    Some(0x326a),
                    &[],
                    "You failed to apply the poison.",
                    messages,
                )
            }
            .typed(POISON_ANSWER),
        ),
        // The official client always says where `/autosplit` left it (R8).
        Notice::AutoSplit(on) => chat(
            official(
                Some(if *on { 0x338d } else { 0x338e }),
                &[],
                if *on {
                    "You will now share looted coins with your group."
                } else {
                    "You will no longer share looted coins with your group."
                },
                messages,
            )
            .typed(273),
        ),
        Notice::CorpseAutoConsentRequested { audience, enabled } => {
            use eq_client_core::corpses::ConsentAudience;
            let scope = match audience {
                ConsentAudience::Group => "Group",
                ConsentAudience::Raid => "Raid",
                ConsentAudience::Guild => "Guild",
            };
            let value = if *enabled { "on" } else { "off" };
            chat(format!("Requested Auto Consent {scope} {value}.").into())
        }
        Notice::BindWound(update) => bind_wound(update, messages).map_or_else(Vec::new, chat),
        Notice::TradeRefused(reason)
        | Notice::PointPurchaseRefused(reason)
        | Notice::MerchantUnanswered(reason)
        | Notice::CombatRefused(reason)
        | Notice::ResurrectionRefused(reason)
        | Notice::TranslocateRefused(reason)
        | Notice::SacrificeRefused(reason)
        | Notice::PlayerInspectionRefused(reason)
        | Notice::ReadRefused(reason)
        | Notice::TaskRefused(reason)
        | Notice::AlternateAdvancementRefused { reason, .. } => chat(reason.as_str().into()),
        Notice::BandolierRefused { reason, string_id } => {
            chat(crate::bandolier::refusal(reason, *string_id, messages))
        }
        Notice::TrainingRefused {
            reason,
            string_id,
            arguments,
            common_alternate,
        } => chat(training_refusal(
            *string_id,
            arguments,
            reason,
            *common_alternate,
            messages,
        )),
        Notice::LanguagePracticed {
            trainer,
            language,
            first,
            common_alternate,
        } => chat(language_practiced(
            trainer,
            *language,
            *first,
            *common_alternate,
            messages,
        )),
        Notice::LanguageSkillUp {
            language,
            value,
            common_alternate,
        } => {
            let name = messages
                .and_then(|table| installed_language_name(*language, *common_alternate, table))
                .unwrap_or_else(|| format!("language {language}"));
            let fallback = format!("Your {name} skill rises to {value}.");
            chat(messages.map_or_else(
                || Said::own(fallback.clone()),
                |table| {
                    table
                        .said_or(0x2f3b, &[name, value.to_string()], &fallback)
                        .typed(0x10e)
                },
            ))
        }
        Notice::SkillPracticed { trainer, skill } => {
            let name = messages
                .and_then(|table| {
                    eq_client_core::skills::name_string(*skill)
                        .and_then(|id| table.argument_free(id))
                })
                .map_or_else(
                    || {
                        eq_client_core::skills::name(*skill)
                            .unwrap_or("skill")
                            .to_owned()
                    },
                    str::to_owned,
                );
            let fallback = format!("You begin to learn {name} from {trainer}.");
            chat(messages.map_or_else(
                || Said::own(fallback.clone()),
                |table| {
                    table
                        .said_or(0x2f22, &[trainer.clone(), name], &fallback)
                        .typed(EQMAC_PRACTICE_COLOR)
                },
            ))
        }
        // Local bookkeeping is diagnostic state, not a server message.
        Notice::EntryRefused { .. } => Vec::new(),
        Notice::Channel(line) => chat(channel_line(line)),
        Notice::ChannelRefused { reason } => chat(Said::own(format!("{reason}."))),
        Notice::ConsentExpired(kind) => {
            use eq_client_core::confirmations::ConsentKind;
            chat(match kind {
                ConsentKind::Resurrection => "The resurrection offer expired.".into(),
                ConsentKind::Translocate => "The translocate offer expired.".into(),
                ConsentKind::Sacrifice => messages.map_or_else(
                    || crate::chat::Said::own("Server message 9056"),
                    |messages| messages.said(9056, &[]),
                ),
                // A duel's question has no local deadline; worded all the same.
                ConsentKind::Duel => "The challenge to a duel expired.".into(),
            })
        }
        // Stock EQEmu says nothing to the player when it takes a petition
        // or a bug report, so these lines, this client's own, stand in for
        // the official client's, which are unread (6.511b). Feedback's
        // servers answer it themselves, so it gets none. Titanium's
        // `/viewpetition` and `/deletepetition` print nothing (0x470c6a,
        // 0x470ce3).
        Notice::ReportSent(report) => {
            use eq_client_core::reports::ReportKind;
            match report {
                ReportKind::Petition => chat(Said::own("Your petition was sent.")),
                ReportKind::Bug => chat(Said::own("Your bug report was sent.")),
                ReportKind::Feedback | ReportKind::PetitionQueue => Vec::new(),
            }
        }
        Notice::ReportRefused { reason, .. } | Notice::ChatRefused { reason } => {
            chat(Said::own(reason.clone()))
        }
        // eqstr 1406, where the installation has it.
        Notice::ContainerInUse => chat(official(Some(1406), &[], "That is in use.", messages)),
        Notice::SkillUp { skill, value } => chat(skill_up(*skill, *value, messages)),
        Notice::Consent { consent, own } => chat(consent_line(consent, *own, messages)),
        Notice::WhoList(list) => who_lines(list, messages),
        Notice::ManualMealSubmitted { meal, name } => {
            in_chat(manual_meal_lines(*meal, name, messages))
        }
        Notice::NothingToEat { food, water } => in_chat(nothing_to_eat(*food, *water, messages)),
        // "You are too far away to trade."
        Notice::TradeItemOffered { partner, item } => chat(
            official(
                Some(9028),
                &[partner.clone(), item.clone()],
                &format!("{partner} has offered you a {item}."),
                messages,
            )
            .typed(10),
        ),
        Notice::GiveRefused(reason) | Notice::GroundRefused(reason) => {
            chat(super::ground::refusal(reason).into())
        }
        // A click sent says nothing, as in the official client; a refused
        // one says why, in the program's words where the session names
        // them (1462 out of reach).
        Notice::Door {
            error, string_id, ..
        } => error.as_deref().map_or_else(Vec::new, |error| {
            chat(official(*string_id, &[], error, messages))
        }),
        // The player stays in the zone, so the status line no longer says
        // they are zoning.
        Notice::TransferRefused(reason) => [
            status(connection_text(Link::Connected, false)),
            chat(reason.to_string().into()),
        ]
        .concat(),
        Notice::ZoneLineRefused(reason) => chat(format!("Cannot cross zone line: {reason}").into()),
        // eqstr 12357, naming the zone, where the installation has it.
        // Inferred: that the official client says it on every arrival,
        // Enter World included, as a system line.
        Notice::Arrived(zone) => chat(official(
            Some(12357),
            std::slice::from_ref(zone),
            &format!("Arrived in {zone}."),
            messages,
        )),
        Notice::TargetRefused(reason) => chat(format!("Target rejected: {reason}").into()),
        Notice::BuffCancellation(update) => {
            use eq_client_core::buffs::cancel::Progress;
            match &update.progress {
                Progress::Refused(reason) => {
                    chat(format!("Buff cancellation refused: {reason}").into())
                }
                Progress::Unresolved => chat(
                    "Buff cancellation is unconfirmed. No matching buff fade was received.".into(),
                ),
                Progress::PartiallySubmitted => chat(
                    "The first buff cancellation packet was sent. The outcome is unknown.".into(),
                ),
                Progress::Submitted | Progress::FadeObserved | Progress::Changed => Vec::new(),
            }
        }
        Notice::BuffSlotMismatch => {
            bevy::log::warn!("The server contradicted a modelled buff slot in this zone visit");
            Vec::new()
        }
        Notice::BuffPredictionContradicted(disagreement) => {
            bevy::log::warn!(
                "Gap: the server still holds spell {} after landing {} ({:?}), which the slot finder removes",
                disagreement.removed,
                disagreement.landed,
                disagreement.rule
            );
            Vec::new()
        }
        // The program's words, or this client's where the installation
        // lacks them.
        Notice::SongStopped { string_id, .. } => {
            chat(official(Some(*string_id), &[], "Your song ends.", messages))
        }
        Notice::SongStopUnconfirmed { released_cast } => chat(
            if *released_cast {
                "Song stop unconfirmed. The previous casting hold was released."
            } else {
                "Song stop requested. Song state is unconfirmed."
            }
            .into(),
        ),
        Notice::CastRefused {
            reason,
            string_id: Some(string_id),
            ..
        } => {
            let mut said = official(Some(*string_id), &[], reason, messages);
            said.message_type = cast_refusal_colour(*string_id);
            chat(said)
        }
        Notice::CastRefused {
            spell_id,
            reason,
            string_id: None,
        } => chat(format!("Cast rejected (spell {spell_id}): {reason}").into()),
        // The official client says why in the chat; the HUD keeps it on its
        // casting label as well.
        Notice::CastInterrupted { string_id, .. } => chat(own_interruption(*string_id, messages)),
        Notice::Slain { victim, killer } => chat(slain(victim, killer, messages)),
        Notice::OtherCastInterrupted {
            string_id, caster, ..
        } => chat(other_interruption(*string_id, caster, messages)),
        Notice::Group(notice) => in_chat(group_lines(notice, messages)),
        Notice::Listing(notice) => chat(listing_line(*notice, messages)),
        Notice::GuildRank { member, rank } => {
            chat(guild_rank_line(member.as_deref(), *rank, messages))
        }
        // An anonymity or roleplay submission has no chat line of its own.
        // The regular server message path owns any response.
        Notice::ListingRequested(change) => match change {
            eq_client_core::listing::ListingChange::Away(true) => chat("AFK on requested.".into()),
            eq_client_core::listing::ListingChange::Away(false) => {
                chat("AFK off requested.".into())
            }
            _ => Vec::new(),
        },
        Notice::Roll(roll) => in_chat(roll_lines(roll, messages)),
        Notice::Raid(notice) => in_chat(raid_lines(notice, messages)),
        Notice::TaskEnded {
            title,
            outcome,
            stage,
        } => in_chat(vec![task_ended(title, *outcome, *stage, messages)]),
        Notice::Duel(notice) => in_chat(duel_line(notice, messages).into_iter().collect()),
        Notice::YellForHelp { name, bearing } => chat(yell_line(name, *bearing, messages)),
        Notice::QuestReward { coins, giver } => {
            in_chat(quest_reward_lines(*coins, giver, messages))
        }
        Notice::LevelLost { lost, level } => chat(level_lost_line(*lost, *level, messages)),
        Notice::OthersStatChanged { lowered } => chat(others_stat_line(*lowered, messages)),
        Notice::Reward(coins) => chat(Said::own(reward_line(*coins))),
    }
}

/// The program's line for a task's step or a whole task that ended, in the
/// color it prints it (the case for the server's message in 0x433887). The
/// fallbacks are this client's words.
pub(crate) fn task_ended(
    title: &str,
    outcome: eq_client_core::tasks::Outcome,
    stage: bool,
    messages: Option<&Messages>,
) -> Said {
    use eq_client_core::tasks::Outcome;
    let (id, fallback, color) = match (stage, outcome) {
        (true, _) => (0x1775, format!("A step of {title} is done."), 0xf),
        (false, Outcome::Failed) => (0x1774, format!("You failed {title}."), 0xd),
        (false, Outcome::Completed) => (0x1773, format!("You finished {title}."), 0xe),
    };
    official(Some(id), &[title.to_owned()], &fallback, messages).typed(color)
}

/// News of a duel, in the program's line for it where the installation has
/// it and with the colour the program gives it (read R49-6 a, d, e and h):
/// colour 15 for the challenge, its start and `/duel`'s own, 0x111 for
/// `/duel` with no player or at the player, and 0x10d for a duel's end.
/// The fallbacks, and the TAKP refusals and the session's own, are this
/// client's words. A turn-down with a reason the program has no line for
/// says nothing.
fn duel_line(
    notice: &eq_client_core::world::DuelNotice,
    messages: Option<&Messages>,
) -> Option<Said> {
    use eq_client_core::{socials::DuelRefusal, world::DuelNotice};
    let line = |id: u32, arguments: &[&String], fallback: String, colour: u32| {
        let arguments: Vec<String> = arguments.iter().map(|name| (*name).clone()).collect();
        official(Some(id), &arguments, &fallback, messages).typed(colour)
    };
    Some(match notice {
        DuelNotice::Challenged(name) => line(
            0x592,
            &[name],
            format!("{name} challenges you to a duel."),
            15,
        ),
        DuelNotice::Begun(name) => {
            line(0x590, &[name], format!("Your duel with {name} begins."), 15)
        }
        DuelNotice::Refused { from, reason } => Said::own(match reason {
            DuelRefusal::Declined => format!("{from} declined your challenge."),
            DuelRefusal::Dueling => format!("{from} is already dueling."),
            DuelRefusal::Considering => format!("{from} is considering another challenge."),
            DuelRefusal::Other(_) => format!("{from} turned your challenge down."),
        }),
        DuelNotice::AnswerRefused(reason) => Said::own(format!("No answer was sent: {reason}")),
        DuelNotice::Challenging(name) => line(
            0x33c6,
            &[name],
            format!("You challenge {name} to a duel."),
            15,
        ),
        DuelNotice::Accepting(name) => line(
            0x33c4,
            &[name],
            format!("You accept {name}'s challenge to a duel."),
            15,
        ),
        DuelNotice::NoPlayerTarget => line(
            0x33c0,
            &[],
            "You must first target another player to duel.".to_owned(),
            0x111,
        ),
        DuelNotice::NotYourself => line(0x33c1, &[], "You cannot duel yourself.".to_owned(), 0x111),
        DuelNotice::AlreadyDueling { at_opponent: true } => {
            line(0x33c2, &[], "You are already dueling them.".to_owned(), 15)
        }
        DuelNotice::AlreadyDueling { at_opponent: false } => {
            line(0x33c3, &[], "You are already in a duel.".to_owned(), 15)
        }
        DuelNotice::ConsideringAnother => line(
            0x33c5,
            &[],
            "You are considering another challenge.".to_owned(),
            15,
        ),
        DuelNotice::Won { own, over } => line(
            0x2f44,
            &[own, over],
            format!("{own} has defeated {over} in a duel."),
            0x10d,
        ),
        DuelNotice::Ended(name) => line(
            0x2f45,
            &[name, name],
            format!("The duel with {name} is over."),
            0x10d,
        ),
        DuelNotice::TurnedDown { by, reason } => {
            let (id, fallback) = turned_down(by, (*reason)?);
            line(id, &[by], fallback, 15)
        }
        DuelNotice::Lapsed(name) => line(
            0x581,
            &[name],
            format!("{name} left; your challenge is withdrawn."),
            15,
        ),
        DuelNotice::Forfeited { own, opponent } => line(
            0x580,
            &[own, opponent, opponent],
            format!("{opponent} fled the duel; {own} wins."),
            0x10d,
        ),
    })
}

/// The line for a challenge the other program turned down, and this
/// client's words for it: 0x567 ignored, 0x568 dueling, 0x569 considering
/// another (read R49-6d).
fn turned_down(by: &str, reason: eq_client_core::socials::DuelAutoDecline) -> (u32, String) {
    use eq_client_core::socials::DuelAutoDecline;
    match reason {
        DuelAutoDecline::Ignored => (0x567, format!("{by} turned your challenge down.")),
        DuelAutoDecline::Dueling => (0x568, format!("{by} is already dueling.")),
        DuelAutoDecline::Considering => (0x569, format!("{by} is considering another challenge.")),
    }
}

/// Another spawn's stat increase, as the Titanium program tells it: a line
/// that names no one (read R49-6f, 0x455fff), 0x3273 for an amount below
/// zero and 0x3274 otherwise, in colour 15. The fallbacks are this
/// client's words.
fn others_stat_line(lowered: bool, messages: Option<&Messages>) -> Said {
    let (id, fallback) = if lowered {
        (0x3273, "A stat was lowered.")
    } else {
        (0x3274, "A stat was raised.")
    };
    official(Some(id), &[], fallback, messages).typed(15)
}

/// A yell for help, on Titanium in the program's line for where the yeller
/// stands, in colour 0x11a (read R49-6d); elsewhere, and where the
/// installation lacks the line, in this client's words.
fn yell_line(
    name: &str,
    bearing: Option<eq_client_core::world::YellBearing>,
    messages: Option<&Messages>,
) -> Said {
    let fallback = format!("{name} yells for help!");
    match bearing {
        Some(bearing) => official(
            Some(bearing.string_id()),
            &[name.to_owned()],
            &fallback,
            messages,
        )
        .typed(0x11a),
        None => Said::own(fallback),
    }
}

/// A quest's coins as the Titanium program says them (read R49-6g): a line
/// for each coin given, copper first, 0x59e, 0x5a0, 0x5a1 and 0x5a2, each
/// with the amount and 0x59f naming the giver, in colour 0x111. The
/// fallbacks are this client's words.
fn quest_reward_lines(
    coins: eq_client_core::Coins,
    giver: &str,
    messages: Option<&Messages>,
) -> Vec<Said> {
    let from = messages
        .and_then(|messages| messages.formatted(0x59f, &[giver.to_owned()]))
        .unwrap_or_default();
    [
        (coins.copper, 0x59e, "copper"),
        (coins.silver, 0x5a0, "silver"),
        (coins.gold, 0x5a1, "gold"),
        (coins.platinum, 0x5a2, "platinum"),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, id, coin)| {
        official(
            Some(id),
            &[count.to_string(), from.clone()],
            &format!("You receive {count} {coin}."),
            messages,
        )
        .typed(0x111)
    })
    .collect()
}

/// Levels lost, as the Titanium program says it (read R49-6c): 0x1ba for
/// one, with the level now, and 0x1bb for more, with how many and the
/// level now, in colour 13.
fn level_lost_line(lost: u8, level: u8, messages: Option<&Messages>) -> Said {
    let (id, arguments, fallback) = if lost == 1 {
        (
            0x1ba,
            vec![level.to_string()],
            format!("You lost a level! You are now level {level}."),
        )
    } else {
        (
            0x1bb,
            vec![lost.to_string(), level.to_string()],
            format!("You lost {lost} levels! You are now level {level}."),
        )
    };
    official(Some(id), &arguments, &fallback, messages).typed(13)
}

/// The coins a quest or task gave, largest first, naming only those it
/// gave. This client's words (checklist 6.492, pending R49-6g).
fn reward_line(coins: eq_client_core::Coins) -> String {
    let parts: Vec<String> = [
        (coins.platinum, "platinum"),
        (coins.gold, "gold"),
        (coins.silver, "silver"),
        (coins.copper, "copper"),
    ]
    .into_iter()
    .filter(|(count, _)| *count != 0)
    .map(|(count, coin)| format!("{count} {coin}"))
    .collect();
    let listed = match parts.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    format!("You receive {listed}.")
}

/// News of the player's raid, in the installed client's strings for it:
/// 5064 for the player inviting someone; 5065 and then 5067 for an
/// invitation to the player; 5079 for agreeing to join and 5080 for
/// declining; 5061 for forming a raid; 5059 and 5083 for someone else and
/// the player joining, 5063 and 5062 for leaving, and 5070 and 5069 for
/// becoming the leader; and 5071 for the raid ending. This client's words
/// without the strings. That the official client says these lines at these
/// moments is inferred from what each says, since the server sends none of
/// them.
fn raid_lines(notice: &RaidNotice, messages: Option<&Messages>) -> Vec<Said> {
    let line = |id, name: Option<&String>, fallback: &str| {
        let arguments = name.map(std::slice::from_ref).unwrap_or_default();
        official(Some(id), arguments, fallback, messages)
    };
    match notice {
        RaidNotice::Inviting(name) => vec![line(
            5064,
            Some(name),
            &format!("You asked {name} to join your raid."),
        )],
        RaidNotice::Invited(name) => vec![
            line(
                5065,
                Some(name),
                &format!("{name} asks you to join a raid."),
            ),
            line(
                5067,
                None,
                "Type /raidaccept to join, or /raiddecline to say no.",
            ),
        ],
        RaidNotice::Accepting(name) => vec![line(
            5079,
            Some(name),
            &format!("You tell {name} you will join the raid."),
        )],
        RaidNotice::Declining(name) => vec![line(
            5080,
            Some(name),
            &format!("You turn down {name}'s raid."),
        )],
        RaidNotice::Formed => vec![line(5061, None, "Your raid is formed.")],
        RaidNotice::Joined(Party::Named(name)) => {
            vec![line(
                5059,
                Some(name),
                &format!("{name} is in the raid now."),
            )]
        }
        RaidNotice::Joined(_) => vec![line(5083, None, "You are in the raid now.")],
        RaidNotice::Left(Party::Named(name)) => {
            vec![line(
                5063,
                Some(name),
                &format!("{name} is out of the raid."),
            )]
        }
        RaidNotice::Left(_) => vec![line(5062, None, "You are out of the raid.")],
        RaidNotice::Leader(Party::Named(name)) => {
            vec![line(
                5070,
                Some(name),
                &format!("{name} leads the raid now."),
            )]
        }
        RaidNotice::Leader(_) => vec![line(5069, None, "You lead the raid now.")],
        RaidNotice::Disbanded => vec![line(5071, None, "The raid has ended.")],
        RaidNotice::Locked(true) => vec![line(
            8870,
            None,
            "Your raid is locked; invitations wait until it is unlocked.",
        )],
        RaidNotice::Locked(false) => vec![line(8871, None, "Your raid is unlocked.")],
    }
}

/// A die rolled nearby, in the installed client's strings for it: 1086
/// for who rolled it, then 1087 for its range and what it turned up; this
/// client's words without them. That the official client says these, so,
/// is inferred from what each says.
fn roll_lines(roll: &eq_client_core::socials::Roll, messages: Option<&Messages>) -> Vec<Said> {
    let range = [
        roll.low.to_string(),
        roll.high.to_string(),
        roll.result.to_string(),
    ];
    vec![
        official(
            Some(1086),
            std::slice::from_ref(&roll.name),
            &format!("{} rolls a die.", roll.name),
            messages,
        ),
        official(
            Some(1087),
            &range,
            &format!(
                "Rolling {} to {}, it came up {}.",
                range[0], range[1], range[2]
            ),
            messages,
        ),
    ]
}

/// A guild rank appearance's line (Titanium 0x452750), colour 0x111: the
/// player's own (12883 to 12885), or a guildmate's with their name (12886
/// to 12888). Ranks past Leader say nothing; the world sends none.
fn guild_rank_line(
    member: Option<&str>,
    rank: eq_client_core::listing::GuildRank,
    messages: Option<&Messages>,
) -> Said {
    use eq_client_core::listing::GuildRank;
    let (step, title) = match rank {
        GuildRank::Officer => (1, "an officer"),
        GuildRank::Leader => (2, "the leader"),
        GuildRank::Member | GuildRank::Other(_) => (0, "a member"),
    };
    let line = match member {
        None => official(
            Some(12883 + step),
            &[],
            &format!("You are now {title} of your guild."),
            messages,
        ),
        Some(name) => official(
            Some(12886 + step),
            &[name.to_owned()],
            &format!("{name} is now {title} of your guild."),
            messages,
        ),
    };
    line.typed(0x111)
}

/// The player's own listing changing, in the installed client's strings
/// for it: 13199 and 13200 for away and back, 13236 and 13237 for anonymous
/// and no longer, and 13233 and 13234 for roleplaying and no longer; this
/// client's words without them. That the official client says these, and
/// not the copies of the anonymous lines at 12034 and 12035, is inferred.
/// The roleplaying lines take message type 273's colour (sitting s9l, read).
/// Looking for a group is told in this client's words: the program's
/// strings for `/lfg` are not read (checklist 6.515, pending R49-6i).
fn listing_line(notice: ListingNotice, messages: Option<&Messages>) -> Said {
    let (id, fallback) = match notice {
        ListingNotice::Away(true) => (13199, "You are away from the keyboard now."),
        ListingNotice::Away(false) => (13200, "You are back at the keyboard."),
        ListingNotice::Anonymous(true) => (13236, "You hide from /who now."),
        ListingNotice::Anonymous(false) => (13237, "You show in /who again."),
        ListingNotice::Roleplaying(true) => (13233, "You are in character now."),
        ListingNotice::Roleplaying(false) => (13234, "You are out of character again."),
        ListingNotice::Looking(true) => return Said::own("You are now looking for a group."),
        ListingNotice::Looking(false) => {
            return Said::own("You are no longer looking for a group.");
        }
    };
    let line = official(Some(id), &[], fallback, messages);
    match notice {
        ListingNotice::Roleplaying(_) => line.typed(273),
        _ => line,
    }
}

/// A camp's lines, in the installed client's strings for them (Titanium
/// sittings 9p and 9q, read): 12293 as it starts, 12684 with the seconds
/// left at 25, 20, 15, 10 and 5, and 12290 when it is abandoned. Standing
/// ends it with 12683 and moving with 12290 (sitting 9p, read); the line
/// for ducking, a door, a pick-up or death is unread, and says 12290 as
/// before (6.309). A stun's 12683 comes with the stun in 3b-2. Sitting 9p
/// also read 12682 near the camp's countdown, but 12682 is the line for a
/// hide that moving ended (the `EQMac` program says it when a swing ends a
/// hide, TAKP batch 1 R1), and a camp doesn't say it: the project owner
/// saw it at every camp on P99 while not hiding (11-01). Where Titanium
/// says it is unread (6.324).
fn camp_lines(camp: &CampStatus, messages: Option<&Messages>) -> Vec<Said> {
    let said = |id, arguments: &[String]| messages.map(|messages| messages.said(id, arguments));
    match camp {
        CampStatus::Preparing => said(12293, &[]).into_iter().collect(),
        CampStatus::Countdown { seconds_left } => said(12684, &[seconds_left.to_string()])
            .into_iter()
            .collect(),
        CampStatus::Abandoned { by } => {
            let id = match by {
                eq_client_core::CampEnd::Standing | eq_client_core::CampEnd::Stunned => 12683,
                eq_client_core::CampEnd::Moving | eq_client_core::CampEnd::Other => 12290,
            };
            said(id, &[]).into_iter().collect()
        }
        CampStatus::LoggingOut => vec!["Logging out...".into()],
        CampStatus::Camped => Vec::new(),
        CampStatus::ClosedWithoutReply | CampStatus::ServerClosedWithoutReply => {
            vec!["The zone connection closed after logout; no logout reply was received.".into()]
        }
        CampStatus::Rejected(reason) => vec![reason.as_str().into()],
    }
}

/// News of the player's group, in the installed client's strings for it:
/// 12273 for the player inviting someone; 12280 and then 12281 for an
/// invitation to the player; 12283 for agreeing to join and 12289 for
/// declining; 12266 for the one invited declining; 12003 for forming a
/// group; 1399 and 12004 for someone else and the player joining, 12005
/// and 12001 for leaving, and 5041 and 5040 for a change of leader; and
/// 12002 for the group disbanding. This client's words without the
/// strings. That the official client says these lines at these moments is
/// inferred from what each says, since the server sends none of them.
fn group_lines(notice: &GroupNotice, messages: Option<&Messages>) -> Vec<Said> {
    let line = |id, name: Option<&String>, fallback: &str| {
        let arguments = name.map(std::slice::from_ref).unwrap_or_default();
        official(Some(id), arguments, fallback, messages)
    };
    match notice {
        GroupNotice::Inviting(name) => vec![line(
            12273,
            Some(name),
            &format!("You asked {name} to join your group."),
        )],
        GroupNotice::Invited(name) => vec![
            line(
                12280,
                Some(name),
                &format!("{name} asks you to join a group."),
            ),
            line(
                12281,
                None,
                "Press Follow in the group window to join, or Decline to say no.",
            ),
        ],
        GroupNotice::Following(name) => {
            vec![line(
                12283,
                Some(name),
                &format!("You tell {name} you will join."),
            )]
        }
        GroupNotice::Declining(name) => vec![line(
            12289,
            Some(name),
            &format!("You turn down {name}'s invitation."),
        )],
        GroupNotice::Declined(name) => vec![line(
            12266,
            Some(name),
            &format!("{name} turned down your invitation."),
        )],
        GroupNotice::Formed => vec![line(12003, None, "Your group is formed.")],
        GroupNotice::Joined(Party::Named(name)) => {
            vec![line(1399, Some(name), &format!("{name} joined the group."))]
        }
        GroupNotice::Joined(_) => vec![line(12004, None, "You are in the group now.")],
        GroupNotice::Left(Party::Named(name)) => {
            vec![line(12005, Some(name), &format!("{name} left the group."))]
        }
        GroupNotice::Left(_) => vec![line(12001, None, "You are out of the group.")],
        GroupNotice::Leader(Party::Named(name)) => {
            vec![line(
                5041,
                Some(name),
                &format!("{name} leads the group now."),
            )]
        }
        GroupNotice::Leader(_) => vec![line(5040, None, "You lead the group now.")],
        GroupNotice::Disbanded => vec![line(12002, None, "The group has disbanded.")],
    }
}

/// A death the player saw, in the installed client's string for it: 12107
/// for the player slain by someone and 12108 by no one they can name, 12113
/// for someone the player slew, 12114 for someone slain by someone else
/// and 12115 by no one the player can name; this client's words without
/// the string. That the official client words a death notice so is
/// inferred from what each string says.
fn slain(victim: &Party, killer: &Party, messages: Option<&Messages>) -> Said {
    let (id, arguments, fallback) = match (victim, killer) {
        (Party::Player, Party::Named(killer)) => (
            12107,
            vec![killer.clone()],
            format!("You died at the hands of {killer}."),
        ),
        (Party::Player, _) => (12108, Vec::new(), "You died.".to_owned()),
        (victim, Party::Player) => {
            let victim = party_name(victim);
            (12113, vec![victim.clone()], format!("You killed {victim}."))
        }
        (victim, Party::Named(killer)) => {
            let victim = party_name(victim);
            (
                12114,
                vec![victim.clone(), killer.clone()],
                format!("{victim} died at the hands of {killer}."),
            )
        }
        (victim, Party::Unseen) => {
            let victim = party_name(victim);
            (12115, vec![victim.clone()], format!("{victim} died."))
        }
    };
    official(Some(id), &arguments, &fallback, messages)
}

/// A party's name in a death line; the world never names an unseen victim,
/// so it reads as no one in particular.
fn party_name(party: &Party) -> String {
    match party {
        Party::Named(name) => name.clone(),
        _ => "someone".to_owned(),
    }
}

/// The player's own interruption: the server's string for why, or this
/// client's words without it.
fn own_interruption(string_id: u32, messages: Option<&Messages>) -> Said {
    match messages {
        Some(messages) => messages.interruption(string_id),
        None => Messages::default().interruption(string_id),
    }
}

/// Another caster's interruption: the server's string with the name it sent
/// in the string's place for it, or this client's words without the string.
/// Which chat filter and colour the official client gives it is not
/// checked.
fn other_interruption(string_id: u32, caster: &String, messages: Option<&Messages>) -> Said {
    let fallback = format!("{caster}: casting interrupted (server reason {string_id})");
    messages.map_or_else(
        || Said::own(fallback.clone()),
        |messages| messages.said_or(string_id, std::slice::from_ref(caster), &fallback),
    )
}

/// The Titanium program prints these local lines for a manual meal before
/// enqueueing its consume packet (eqgame.exe); neither is server confirmation.
fn manual_meal_lines(
    meal: eq_client_core::food::Meal,
    name: &str,
    messages: Option<&Messages>,
) -> Vec<Said> {
    use eq_client_core::food::Meal;
    // The program's article test recognizes only these ASCII first bytes.
    let vowel = name
        .as_bytes()
        .first()
        .is_some_and(|byte| b"AEIOUaeiou".contains(byte));
    let (id, first, last_id, last) = match meal {
        Meal::Food if vowel => (
            8501,
            format!("You take a bite of {name}."),
            12076,
            "Ahhh. That was tasty.",
        ),
        Meal::Food => (
            12075,
            format!("You take a bite out of a {name}."),
            12076,
            "Ahhh. That was tasty.",
        ),
        Meal::Drink => (
            if vowel { 8502 } else { 12078 },
            format!("You take a drink from an {name}."),
            12079,
            "Ahhh. That was refreshing.",
        ),
    };
    vec![
        official(Some(id), &[name.to_owned()], &first, messages).typed(273),
        official(Some(last_id), &[], last, messages).typed(273),
    ]
}

/// The line as a skill rises: the official client's (eqstr 12091), with its
/// own name for the skill where its string table has one, or this client's
/// words without the table.
fn skill_up(skill: u32, value: u32, messages: Option<&Messages>) -> Said {
    use eq_client_core::skills;
    let fallback = skills::name(skill).map_or_else(|| format!("Skill {skill}"), str::to_owned);
    let Some(messages) = messages else {
        return Said::own(format!("Your {fallback} skill rises to {value}."));
    };
    let name = skills::name_string(skill)
        .map_or_else(|| fallback.clone(), |id| messages.text(id, &fallback));
    messages.said(skills::BETTER_AT, &[name, value.to_string()])
}

/// The status line for where the connection stands; nothing while the
/// player is in the world.
const fn link_text(link: Link) -> &'static str {
    match link {
        Link::Offline | Link::Connected => "",
        Link::LoggingIn => "Logging in",
        Link::Entering => "Entering the world",
        Link::Zoning => "Zoning",
        Link::Ended => "Disconnected",
    }
}

#[cfg(test)]
mod tests;
