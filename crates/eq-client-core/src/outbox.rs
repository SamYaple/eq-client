//! What an outbox does for the code that sends through it, and why a
//! command did not leave.
//!
//! The session's command queue lives with the engine. The decisions that
//! send through it are plain code, so they see it as a [`Sender`]: a send
//! happens at once and answers at once, and nothing is queued on this side.
mod gate;

pub use gate::{Ready, check};

use crate::stamp::Stamp;
use crate::world::ClientWorld;
use crate::{Capability, ClientCommand, Posture};

/// The reason a control is greyed out, and the line a refused key shows.
pub const UNAVAILABLE: &str = "Not available on this server";

/// Why a command did not leave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// There is no session to send it to: the viewer is offline.
    Offline,
    /// The session has not admitted the player to a zone yet.
    NotAdmitted,
    /// The player is between zones or the connection dropped.
    Away,
    /// The player is dead, awaiting their return home.
    Dead,
    /// HP control holds voluntary movement and posture until waking.
    Unconscious,
    /// The session does not let the player do this on this server.
    Unavailable(Capability),
    /// This provider has no complete, usable spell replay for the current zone.
    SpellData,
    /// A saved layout owns the spellbook until its current step settles.
    SpellSet,
    /// The previous local edit is still awaiting its result.
    BookPending,
    /// An edit may have reached the server and its result is unknown.
    BookUnconfirmed,
    /// The queue to the session is full.
    Busy,
    /// The session has ended.
    Ended,
    /// The locally queued drop still owns cursor custody.
    CursorDropPending,
}

impl Refusal {
    /// What the player reads.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Offline => "Not connected to a server",
            Self::NotAdmitted => "Enter the world first",
            Self::Away => "You can't do that right now",
            Self::Dead => "You can't do that while dead",
            Self::Unconscious => "You can't move while unconscious",
            Self::Unavailable(_) => UNAVAILABLE,
            Self::SpellData => "Spell data is not ready for casting",
            Self::SpellSet => "Wait for the spell set to finish",
            Self::BookPending => "Wait for the current spellbook change",
            Self::BookUnconfirmed => {
                "The server hasn't answered your last spellbook change yet. Try again shortly."
            }
            Self::Busy => "Too many requests at once; try again",
            Self::Ended => "The connection has ended",
            Self::CursorDropPending => "Wait for the cursor drop result and received inventory",
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.text())
    }
}

impl std::error::Error for Refusal {}

/// The session's command queue, as the code that sends through it sees it.
pub trait Sender {
    /// The stamp a command made now would carry, for checking a request
    /// before the player makes it; nothing is refused or shown.
    fn peek(&self, world: &ClientWorld) -> Option<Stamp>;

    /// The stamp for a command made now in the current admission. A refusal
    /// is not shown.
    ///
    /// # Errors
    /// Refuses when there is no session or admission.
    fn stamp_now(&self, world: &ClientWorld) -> Result<Stamp, Refusal>;

    /// Sends a stamped command at once. A refusal is not shown.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    fn deliver(&self, world: &ClientWorld, command: ClientCommand) -> Result<(), Refusal>;

    /// Queues a refusal for the normal chat feedback.
    fn refused(&self, refusal: Refusal);

    /// Checks current admission and capability without reserving queue capacity.
    ///
    /// # Errors
    /// Refuses a command the session could not take now.
    fn check_command(&self, world: &ClientWorld, command: &ClientCommand) -> Result<(), Refusal>;

    /// Whether the posture rules in force let the player take this posture.
    fn posture_allowed(&self, world: &ClientWorld, posture: Posture) -> bool;
}

impl dyn Sender + '_ {
    /// Sends a command the player did not ask for, such as a setting the
    /// session must know. A refusal is not shown; the caller tries again.
    pub fn tell(&self, world: &ClientWorld, command: ClientCommand) -> bool {
        self.deliver(world, command).is_ok()
    }

    /// Stamps a command made now and sends it. A refusal is shown.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub fn post(
        &self,
        world: &ClientWorld,
        command: impl FnOnce(Stamp) -> ClientCommand,
    ) -> Result<(), Refusal> {
        self.try_post(world, command)
            .inspect_err(|refusal| self.refused(*refusal))
    }

    /// Stamps and sends a command when the caller owns refusal feedback.
    ///
    /// # Errors
    /// Refuses a command the session cannot take now.
    pub fn try_post(
        &self,
        world: &ClientWorld,
        command: impl FnOnce(Stamp) -> ClientCommand,
    ) -> Result<(), Refusal> {
        let stamp = self.stamp_now(world)?;
        self.deliver(world, command(stamp))
    }
}
