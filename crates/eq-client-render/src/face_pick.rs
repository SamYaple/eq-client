//! `/facepick` (audit G24, read 12-09 of key command 260 at its key down).
//!
//! The program checks, in order:
//! 1. that the player has a spawn with a model, else nothing;
//! 2. a silent gate: the account's expansion mask (the player profile's
//!    word at 13240) has the Luclin (4) or Planes of Power (8) bit, or the
//!    character is a game master, or the client runs with a non-US
//!    `/locale`; else nothing at all;
//! 3. that the player's own model is a Luclin one (eqclient.ini's
//!    `UseLuclin<Race><Gender>` keys, not a server field), else eqstr 12377
//!    on channel 0x0d;
//! 4. else it shows the face pick window.
//!
//! This client reads the account's mask from the world's expansion list
//! (`OP_ExpansionInfo`), the same mask `EQEmu` fills both from; the profile
//! word itself is not decoded. It has no `/locale`, so it is the US one. The
//! face pick window and its send (0xf8e, 7 bytes, then eqstr 12028) are not
//! built: step 4 is logged as a gap and says nothing.
//!
//! On P99, whose list gives Kunark and Velious only (0x3), a character who
//! is not a game master gets nothing at all, as there.

use crate::chat::commands::{Handled, Line};
use bevy::prelude::*;
use eq_client_core::player_models::{self, Generation, LuclinModels};
use eq_client_core::rules::Expansions;
use eq_client_state::{ask, asks::Asks};

/// eqstr 12377.
const PRE_LUCLIN: u32 = 12377;
const PRE_LUCLIN_WORDS: &str = "This command does not work for the pre-Luclin PC models.";
/// The channel its line is said on (0x0d).
const PRE_LUCLIN_COLOUR: u32 = 0xd;
/// The mask bits that open the gate: Luclin and Planes of Power.
const GATE_BITS: u32 = 0x4 | 0x8;

/// A typed `/facepick`, waiting for its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Asked;

/// What a `/facepick` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Nothing: no player, or the gate is shut.
    Nothing,
    /// The pre-Luclin line, eqstr 12377.
    PreLuclin,
    /// The face pick window, which is not built.
    Window,
}

ask!(Asked, Replaces, SessionEnds, AnyWorld);

/// `/facepick`; words after it are not read.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    line.words("facepick").map(|_| line.ask(Asked))
}

/// What `/facepick` does for a player whose account has `expansions`, who
/// is a game master or not, and whose own model is drawn as `model`.
pub(crate) fn answer(expansions: Option<Expansions>, gm: bool, model: Generation) -> Answer {
    let opened = gm || expansions.is_some_and(|Expansions(mask)| mask & GATE_BITS != 0);
    match (opened, model) {
        (false, _) => Answer::Nothing,
        (true, Generation::Classic) => Answer::PreLuclin,
        (true, Generation::Luclin) => Answer::Window,
    }
}

/// What `/facepick` does for the player in `world`, whose own Luclin keys
/// are `keys`.
fn answer_for(world: &eq_client_core::world::ClientWorld, keys: LuclinModels) -> Answer {
    let Some(player) = world.player() else {
        return Answer::Nothing;
    };
    let gm =
        player.appearance.titanium_gm.is_some_and(|flag| flag != 0) || player.listing.game_master;
    let model = player_models::generation(
        (
            player.race,
            player.gender,
            eq_client_core::SpawnKind::Player,
        ),
        keys,
        player_models::offered(world.expansions()),
    );
    answer(world.expansions(), gm, model)
}

/// Answers a typed `/facepick`.
fn answers(
    (mut chat, mut asks): (ResMut<crate::chat::ChatState>, ResMut<Asks>),
    online: Res<crate::online::OnlineState>,
    options: Option<Res<crate::options::OptionsState>>,
    messages: Option<Res<crate::hud::messages::Messages>>,
) {
    if asks.take::<Asked>().is_none() {
        return;
    }
    let world = online.world();
    let keys = crate::online::own_luclin_models(world, options.as_deref());
    match answer_for(world, keys) {
        Answer::Nothing => {}
        Answer::PreLuclin => {
            let line = messages.as_deref().map_or_else(
                || crate::chat::Said::own(PRE_LUCLIN_WORDS),
                |messages| messages.said_text(PRE_LUCLIN, PRE_LUCLIN_WORDS),
            );
            chat.history
                .push(crate::chat::system_line(line.typed(PRE_LUCLIN_COLOUR)));
        }
        Answer::Window => {
            bevy::log::info!("/facepick: the face pick window is not built (audit G24)");
        }
    }
}

/// Registers the answer.
pub(crate) fn install(app: &mut App) {
    app.add_systems(Update, answers.in_set(crate::Slot::Answers));
}

#[cfg(test)]
mod tests;
