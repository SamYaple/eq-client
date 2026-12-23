//! What a line that is no command says, and where.
use eq_client_core::{OutboundChat, chat::ChatTab};

/// Validate the routed payload before the editor can relinquish its draft.
pub(super) fn linked(
    tab: ChatTab,
    input: &str,
    dialect: eq_client_core::GameDialect,
    expansion: Option<eq_client_core::chat::LinkExpansion>,
) -> Result<OutboundChat, String> {
    let outbound = outbound(tab, input)?;
    let body = match &outbound {
        OutboundChat::Tell { recipient, message } => {
            if recipient.len() >= 64 {
                return Err("The tell recipient exceeds the server's name field".into());
            }
            message
        }
        OutboundChat::Guild(body)
        | OutboundChat::Group(body)
        | OutboundChat::Shout(body)
        | OutboundChat::Auction(body)
        | OutboundChat::Ooc(body)
        | OutboundChat::Say(body)
        | OutboundChat::Raid(body) => body,
        _ => return Err("This chat channel cannot send item links".into()),
    };
    let wire_len = eq_client_core::chat::outbound_text_len(dialect, body);
    if wire_len > eq_client_core::chat::outbound_text_limit(dialect) {
        return Err("This draft exceeds the chat limit with its item links".into());
    }
    if let Some(expansion) = expansion {
        // The server policy says how its chat handler grows each link.
        let links = body.matches('\x12').count() / 2;
        if !expansion.fits(wire_len, links) {
            return Err(
                "This draft exceeds the server's chat limit after item-link expansion".into(),
            );
        }
    }
    Ok(outbound)
}

pub(super) fn outbound(tab: ChatTab, input: &str) -> Result<OutboundChat, String> {
    if input.is_empty() {
        return Err("Type a message first".into());
    }
    if let Some(command) = input.strip_prefix('/') {
        let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
        if name.contains('\x12') {
            return Err("Item links belong in the chat message".into());
        }
        let rest = rest.trim();
        if name.eq_ignore_ascii_case("tell") {
            let (recipient, message) = rest
                .split_once(' ')
                .ok_or_else(|| "Use /tell Name message".to_owned())?;
            if message.trim().is_empty() || recipient.contains('\x12') {
                return Err("Use /tell Name message".into());
            }
            return Ok(OutboundChat::Tell {
                recipient: recipient.into(),
                message: message.trim().into(),
            });
        }
        let channel: fn(String) -> OutboundChat = match name.to_ascii_lowercase().as_str() {
            "say" => OutboundChat::Say,
            "auction" => OutboundChat::Auction,
            "ooc" => OutboundChat::Ooc,
            "guildsay" => OutboundChat::Guild,
            "gsay" => OutboundChat::Group,
            "shout" => OutboundChat::Shout,
            "rsay" => OutboundChat::Raid,
            _ => return Err(format!("This client does not take /{name} that way yet.")),
        };
        if rest.is_empty() {
            return Err("Type a message after the channel command".into());
        }
        return Ok(channel(rest.into()));
    }
    match tab {
        ChatTab::Guild => Ok(OutboundChat::Guild(input.into())),
        ChatTab::Group => Ok(OutboundChat::Group(input.into())),
        ChatTab::Auction => Ok(OutboundChat::Auction(input.into())),
        ChatTab::Ooc => Ok(OutboundChat::Ooc(input.into())),
        ChatTab::Raid => Ok(OutboundChat::Raid(input.into())),
        ChatTab::Shout => Ok(OutboundChat::Shout(input.into())),
        ChatTab::Tell => Err("Use /tell Name message".into()),
        _ => Ok(OutboundChat::Say(input.into())),
    }
}
