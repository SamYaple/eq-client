//! Whether a spell book action waits on another: the casting or book
//! change the server has not settled yet.
use eq_client_core::world::ClientWorld;

/// Book actions wait for outstanding casts or server assignment confirmation.
pub fn action_pending(world: &ClientWorld) -> bool {
    world.casting().cast.is_some()
        || world.casting().pending.is_some()
        || book_answer_pending(world)
}

/// A memorization waits as other book actions do, except on the song a
/// Bard is singing (\[I\], read R49-48 a): the program's answer leaves the
/// song alone (R49-21c).
pub fn memorize_pending(world: &ClientWorld) -> bool {
    world.holds_spellbook(eq_client_core::SpellbookAction::Memorize) || book_answer_pending(world)
}

/// Book-slot edits retain independent request/answer holds, not an active cast.
pub fn book_edit_pending(world: &ClientWorld) -> bool {
    world.casting().pending.is_some() || book_answer_pending(world)
}

/// Scribing retains its stricter song rule with either option setting.
pub fn scribe_pending(world: &ClientWorld) -> bool {
    world.holds_spellbook(eq_client_core::SpellbookAction::Scribe) || book_answer_pending(world)
}

/// Titanium's update-driven memorization remains active while standing or
/// casting another gem. The worker progress distinguishes it from scribing.
pub fn titanium_memorizing(world: &ClientWorld) -> bool {
    let titanium = crate::generations::dialect(world.generation()).update_driven_memorizing;
    titanium
        && world.memorization_progress().is_some()
        && matches!(
            world.book_action(),
            Some(eq_client_core::BookActionStatus::Preparing)
        )
}

/// A book change the server hasn't settled yet.
fn book_answer_pending(world: &ClientWorld) -> bool {
    world.ability_reply_pending()
        || matches!(
            world.book_action(),
            Some(
                eq_client_core::BookActionStatus::Preparing
                    | eq_client_core::BookActionStatus::Submitted
                    | eq_client_core::BookActionStatus::AwaitingReply
            )
        )
}
