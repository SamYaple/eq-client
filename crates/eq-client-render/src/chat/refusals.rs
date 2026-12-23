//! What the client refuses, said in the chat.
use super::ChatState;
use crate::outbox::Outbox;
use bevy::prelude::*;

/// Says this frame's last refusal queued for chat.
pub(crate) fn show(outbox: ResMut<Outbox>, mut chat: ResMut<ChatState>) {
    if let Some(refusal) = outbox.take_refused().pop() {
        chat.refuse(refusal.text());
    }
}
