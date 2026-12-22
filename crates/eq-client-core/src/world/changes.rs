//! What an update changed that a front end must redo, and the answers to the
//! front end's own requests that came with it.
use super::{CastNews, Notice};
use crate::WorldPosition;

/// Why the world was reset, which decides what it forgot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reset {
    /// A new admission replaced the old one and its zone.
    Entered,
    /// The server offered a transfer; the zone stays until the next admission.
    Zoning {
        /// Whether the transfer returns the player to their bind point.
        to_bind: bool,
    },
    /// The player died; the zone stays, with their corpse in it.
    Died,
    /// The player camped to the character list.
    Camped,
    /// The connection dropped.
    Lost {
        /// Whether the session is over and will not reconnect.
        ended: bool,
        /// Whether a transfer was under way when it dropped.
        transferring: bool,
    },
}

/// The worker's local result for the player's movement proposal.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    /// Original process-local stamp of the proposal.
    pub created: std::time::Instant,
    /// The position the worker accepts, which can stay unchanged.
    pub position: WorldPosition,
    /// Why the movement guard refused the proposal. None means locally accepted.
    pub refused: Option<String>,
}

/// The session's answer to a request the front end made itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Local deletion lifecycle with explicitly scoped list evidence; never an ACK.
    CharacterDeletion(crate::deletion::Update),
    /// An item use was submitted to the server, or refused.
    ItemUse {
        /// The admission it was made in.
        session_id: u64,
        /// The request.
        request_id: u64,
        /// Why it was refused.
        error: Option<String>,
        /// Whether the inventory presents the refusal: false when a notice
        /// already says it in the program's words.
        present_error: bool,
    },
    /// An inventory move was submitted to the server, or refused.
    InventoryMove {
        /// The admission it was made in.
        session_id: u64,
        /// The inventory revision it was made against.
        revision: u64,
        /// Why it was refused.
        error: Option<String>,
        /// Whether to present this refusal. A dependent tail retains its typed
        /// error while suppressing a second notice for an already reported root.
        present_error: bool,
    },
    /// Local disposition of the original loot action; never server completion.
    LootRequest {
        /// The admission named by the original command.
        session_id: u64,
        /// Original open/item creation time; existing close commands have none.
        created: Option<std::time::Instant>,
        /// Every original corpse/player/place/placement parameter.
        request: crate::loot::LootRequest,
        /// Transport submission or local refusal, separate from server updates.
        status: crate::loot::LootRequestStatus,
    },
    /// The server received a request and retired its corpse-view place.
    /// This says nothing about delivery; ordinary inventory events alone
    /// establish what the player holds.
    LootReceived {
        /// The requested place on the corpse, from 0.
        place: u16,
    },
    /// The session's existing result for a request for an item on the corpse.
    LootTaken {
        /// The corpse's place asked for, from 0.
        place: u16,
        /// Whether the item was handed over.
        accepted: bool,
    },
    /// The worker dropped a move before returning a movement position.
    MotionRefused {
        /// Original process-local request stamp.
        created: std::time::Instant,
        /// Why it was refused.
        reason: String,
    },
    /// A zone line could not be crossed; the move that asked is over.
    ZoneLineRefused,
    /// The worker declined the local player's underworld check.
    UnderworldRefused,
}

/// Why the world ignored an update, as the place that ignored it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ignored {
    /// Nothing is lost: the original client leaves it unsaid too, a newer
    /// word overtook it, or what it ends is over already. Not a gap.
    ByDesign,
    /// It came during a zone change.
    ZoneChange,
    /// It came while not connected.
    NotConnected,
    /// It came before the zone let the player in.
    NotAdmitted,
    /// It came while the player was dead.
    Dead,
    /// It was for an earlier zone entry, connection or list.
    Earlier,
    /// Nothing waited for it, or it does not fit what the world holds.
    Unexpected,
    /// It was about another spawn, whose state of this kind is not kept.
    AboutAnother,
    /// This client or server type has no use for it.
    Unsupported,
}

impl Ignored {
    /// Why the news was lost, in the gap file's fixed words; none when
    /// nothing is lost.
    #[must_use]
    pub const fn lost(self) -> Option<&'static str> {
        Some(match self {
            Self::ByDesign => return None,
            Self::ZoneChange => "it came during a zone change",
            Self::NotConnected => "it came while not connected",
            Self::NotAdmitted => "it came before the zone let the player in",
            Self::Dead => "it came while the player was dead",
            Self::Earlier => "it was for an earlier zone entry, connection or list",
            Self::Unexpected => "nothing waited for it",
            Self::AboutAnother => "it was about another spawn",
            Self::Unsupported => "this client or server type has no use for it",
        })
    }
}

impl Changes {
    /// Marks the update as ignored, and why.
    pub(super) const fn ignore(&mut self, why: Ignored) {
        self.ignored = Some(why);
    }

    /// Whether the update changed nothing of what it is about.
    #[must_use]
    pub const fn ignored(&self) -> bool {
        self.ignored.is_some()
    }
}

/// What an update changed that a front end must redo.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each flag names one independent thing to redo"
)]
pub struct Changes {
    /// Unattributed route geometry, valid only in the admission that delivered it.
    pub find_geometry: Option<crate::stamp::Admitted<crate::raid::find_pc::Geometry>>,
    /// Process-local swim continuity delivered after its reset/local result.
    /// Position and request stamp must match before the producer adopts it.
    pub swim: Option<(
        WorldPosition,
        Option<std::time::Instant>,
        Option<crate::movement::SwimBasis>,
    )>,
    /// The world was reset, and why.
    pub reset: Option<Reset>,
    /// A new admission began: present its zone and player.
    pub entered: bool,
    /// The server put the player here.
    pub placed: Option<WorldPosition>,
    /// This placement was a received same-zone move.
    pub same_zone_relocation: bool,
    /// Local underworld recovery placed the player here in this admission.
    pub underworld_return: Option<WorldPosition>,
    /// A local WLD pad moved the player inside this admission.
    pub local_pad: Option<crate::LocalPadCrossing>,
    /// The movement owner completed this local pad first step.
    pub local_pad_completed: Option<crate::LocalPadCompletion>,
    /// A refusal for the exact pending local pad first step.
    pub local_pad_refused: Option<(u64, String)>,
    /// The login server listed its worlds, or refused the one chosen.
    pub servers: bool,
    /// The world server offered characters to play.
    pub characters: bool,
    /// What a spell notice did to the player's casting.
    pub cast: Option<CastNews>,
    /// The inventory changed.
    pub inventory: bool,
    /// The session granted or withdrew calibrated motion.
    pub motion: bool,
    /// The session sent the player's own move, or refused it.
    pub moved: Option<Moved>,
    /// The corpse being looted, the merchant's stock, the coins, or the
    /// training at a guildmaster changed.
    pub trade: bool,
    /// Newly slain known NPCs whose death names the player as killer. These
    /// IDs identify the locally projected corpses, not permission to loot.
    pub kills: Vec<u16>,
    /// Received combat outcomes, independent of whether they produce chat.
    pub damage: Vec<crate::combat::Damage>,
    /// The generation's program turns auto attack off on this news, saying
    /// nothing: the Titanium Feign Death press (read R19 a, R19b 3).
    pub attack_ended: bool,
    /// A spell with the feign effect landed on the player, which the
    /// generation's program lies them down for (read R21); the host tells
    /// the session with `PostureCommand::FeignLanded`. Auto attack is left as
    /// it is.
    pub feign_landed: bool,
    /// What the news tells the player.
    pub notices: Vec<Notice>,
    /// The sounds the server asks the player's client to play, in the order
    /// sent.
    pub sounds: Vec<crate::effects::Cue>,
    /// Duration and intensity of a received Titanium camera shake.
    pub camera_shake: Option<(std::time::Duration, f32)>,
    /// A timed banner received from the current admission.
    pub marquee: Option<crate::Marquee>,
    /// Received flight record, independent of combat outcomes and inventory.
    pub projectile: Option<crate::effects::Projectile>,
    /// A received Titanium spell or actor particle display event.
    pub spawn_effect: Option<crate::effects::Effect>,
    /// Answers to the front end's own requests.
    pub replies: Vec<Reply>,
    /// Why the world ignored the update, where it did: set only by
    /// `Changes::ignore`, and told to the session's gap file
    /// ([`ClientWorld::left`](super::ClientWorld::left)).
    pub(super) ignored: Option<Ignored>,
    /// The kind of news the world heard but does not show yet, by its name
    /// alone, for the session's gap file ([`ClientWorld::left`](super::ClientWorld::left)).
    pub unshown: Option<&'static str>,
}
