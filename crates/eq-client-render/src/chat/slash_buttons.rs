//! The skin's buttons that run a slash command.
use super::commands::{Runner, SlashCommands};
use crate::skinned::SlashButton;
use bevy::prelude::*;
use eq_client_state::asks::Asks;

/// Runs a clicked slash button's command, as typing it would; a refusal
/// shows in chat.
pub(crate) fn press(
    mut online: ResMut<crate::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    (mut chat, mut asks, commands): (ResMut<super::ChatState>, ResMut<Asks>, Res<SlashCommands>),
    buttons: crate::clicks::Clicks<SlashButton>,
    options: Option<Res<crate::options::OptionsState>>,
) {
    let mut buttons = buttons.iter().peekable();
    if buttons.peek().is_none() {
        return;
    }
    let qol = options
        .as_ref()
        .map_or_else(Default::default, |options| options.options.qol);
    let mut runner = Runner {
        chat: &mut chat,
        asks: &mut asks,
        commands: &commands,
        online: &mut online,
        outbox: &outbox,
        qol: &qol,
    };
    for SlashButton(command) in buttons {
        if crate::tracking::skin::filter_bit(command).is_some()
            && !crate::tracking::skin::Select::Sort.available(runner.online.world())
        {
            continue;
        }
        runner.button(command);
    }
}
