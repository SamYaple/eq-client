//! Titanium's Sacrifice question (0x453062) and explicit Yes/No callback
//! (0x499a49 case 0x65). The session owns identity, expiry and the outcome.
use crate::{hud::messages::Messages, online::OnlineState, outbox::Outbox};
use eq_client_assets::ui::InstalledClient;
use eq_client_core::{
    ClientCommand,
    chat::ChatLine,
    confirmations::{ConsentCommand, ConsentId, ConsentKind},
    world::ClientWorld,
};

pub(crate) fn question(
    world: &ClientWorld,
    client: InstalledClient,
    messages: Option<&Messages>,
) -> String {
    let Some((_, rules)) = world.sacrifice().zip(client.sacrifice_offer()) else {
        return String::new();
    };
    let caster = world.sacrifice_caster().map_or_else(
        || "Someone".to_owned(),
        eq_client_core::entities::display_name,
    );
    messages
        .unwrap_or(&Messages::default())
        .format(rules.named, &[caster])
}

/// Answers the exact question. Queue acceptance says only that the choice was submitted, never that Sacrifice killed the player.
pub(crate) fn answer(
    online: &mut OnlineState,
    outbox: &Outbox,
    id: ConsentId,
    accept: bool,
    client: InstalledClient,
    messages: Option<&Messages>,
) -> Result<Option<ChatLine>, &'static str> {
    let rules = client
        .sacrifice_offer()
        .ok_or("Sacrifice confirmation is unread for this installed client")?;
    if !online.in_world()
        || id.kind != ConsentKind::Sacrifice
        || online.world().session_id() != Some(id.session_id)
        || online.world().sacrifice().map(|question| question.id) != Some(id)
    {
        return Err("The Sacrifice question is no longer current");
    }
    outbox
        .post(online.world(), |stamp| {
            ClientCommand::Consent(stamp.on(ConsentCommand::Sacrifice {
                offer_id: id,
                accept,
            }))
        })
        .map_err(crate::outbox::Refusal::text)?;
    online.dismiss_consent(id);
    Ok(messages.map(|messages| {
        crate::chat::system_line(messages.said(
            if accept {
                rules.accepted
            } else {
                rules.declined
            },
            &[],
        ))
    }))
}

#[cfg(test)]
mod tests;
