//! Local slash-help listings. Being listed never authorizes a command.
use crate::{
    chat::{ChatState, Said, system_line},
    hud::messages::Messages,
    online::OnlineState,
};
use bevy::prelude::*;
use eq_client_core::{GameDialect, world::ClientWorld};

const COLOUR: u32 = 0x111;

fn reads_help(generation: GameDialect) -> bool {
    match generation {
        GameDialect::Titanium => true,
        GameDialect::EqMac | GameDialect::Rof2 => false,
    }
}

/// The five categories accepted by Titanium's help handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Category {
    Normal,
    Emote,
    Guild,
    Voice,
    Chat,
}

const CATEGORIES: [(Category, u32, &str); 5] = [
    (Category::Normal, 13120, "normal"),
    (Category::Emote, 13121, "emote"),
    (Category::Guild, 13122, "guild"),
    (Category::Voice, 13123, "voice"),
    (Category::Chat, 13124, "chat"),
];

/// Queue the local response after normal command spelling, never a send.
pub(crate) fn request(input: &str, chat: &mut ChatState, world: &ClientWorld) -> bool {
    if !reads_help(world.generation()) {
        return false;
    }
    let Some(command) = input.strip_prefix('/') else {
        return false;
    };
    let (command_name, tail) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    if !command_name.eq_ignore_ascii_case("help") {
        return false;
    }
    // The dispatcher skips separators before the tail, not trailing words.
    chat.help_asked.push(tail.trim_start().to_owned());
    true
}

fn category(tail: &str, messages: Option<&Messages>) -> Option<Category> {
    CATEGORIES.iter().find_map(|(category, id, fallback)| {
        let name = messages
            .and_then(|messages| messages.argument_free(*id))
            .unwrap_or(fallback);
        tail.eq_ignore_ascii_case(name).then_some(*category)
    })
}

fn label(messages: Option<&Messages>, id: u32, fallback: &str) -> Said {
    messages.map_or_else(
        || Said::own(fallback),
        |messages| messages.said_text(id, fallback),
    )
}

fn lines(tail: &str, messages: Option<&Messages>) -> Vec<Said> {
    let Some(category) = category(tail, messages) else {
        // These fallbacks are this client's guidance, not copied help prose.
        return [
            (13125, "Use /help normal, emote, guild, voice, or chat."),
            (13126, "normal: command names"),
            (13127, "emote: emote names"),
            (13128, "guild: guild command names"),
            (13129, "voice: voice command names"),
            (13130, "chat: channel command names"),
        ]
        .into_iter()
        .map(|(id, fallback)| label(messages, id, fallback).typed(COLOUR))
        .collect();
    };
    let mut lines = vec![
        label(messages, 13131, "Commands").typed(COLOUR),
        Said::official("-".repeat(80)).typed(COLOUR),
    ];
    // Use each registry row, including shared handlers and unsupported names.
    // Neither role nor dispatch capability filters a native help listing.
    lines.extend(super::NAMES.iter().filter_map(|(word, _, entry)| {
        let (listed, id) = (*entry)?;
        if listed != category {
            return None;
        }
        let mut said = id
            .and_then(|id| messages.and_then(|messages| messages.argument_free(id)))
            .map_or_else(
                || {
                    let slash = if matches!(*word, ":" | "'") { "" } else { "/" };
                    Said::own(format!("{slash}{word}"))
                },
                Said::official,
            );
        said.words.text.insert_str(0, "  ");
        Some(said.typed(COLOUR))
    }));
    lines
}

/// Resolve installed labels and append responses to the real chat history.
#[allow(clippy::needless_pass_by_value)] // Bevy system parameter wrappers.
pub(crate) fn answer(
    mut chat: ResMut<ChatState>,
    online: Res<OnlineState>,
    messages: Option<Res<Messages>>,
) {
    let requests = std::mem::take(&mut chat.help_asked);
    if !reads_help(online.world().generation()) {
        return;
    }
    for request in requests {
        for line in lines(&request, messages.as_deref()) {
            chat.history.push(system_line(line));
        }
    }
}

#[cfg(test)]
mod tests;
