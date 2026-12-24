//! The script language: one bounded step per line, `#` starts a comment.
use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy_input::keyboard::KeyCode;
use bevy_input::keyboard::{Key, NativeKey};
use eq_client_core::inventory::InventorySlot;

/// Most steps one script may queue, counting steps appended while following.
pub const MAX_STEPS: usize = 500;
const MAX_HOLD: Duration = Duration::from_secs(10);
/// Longest wait, also the longest a scripted click waits for the pointer to leave.
pub const MAX_WAIT: Duration = Duration::from_mins(2);
const MAX_TRACE: Duration = Duration::from_secs(10);
/// Longest move with a held key, which looks out for nothing.
const MAX_MOVE: Duration = Duration::from_mins(1);
/// Longest walk: across the largest zones on foot. One that gets no nearer
/// ends long before.
const MAX_WALK: Duration = Duration::from_mins(30);
/// The longest a journey through several zones may take.
const MAX_JOURNEY: Duration = Duration::from_hours(3);

/// A continuing observation of values available to the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AbortGuard {
    /// Abort below this received percentage.
    HpBelow(u8),
    /// Abort above the starting EQ height plus this amount.
    HeightRise(f32),
    /// Abort on loss of the admitted session.
    Disconnect,
    /// Abort while a received popup is open.
    Popup,
}

/// A target-independent destination in the current zone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlaceDestination {
    /// EQ x/y/z of the destination floor, not a character's origin.
    Coordinates([f32; 3]),
    /// EQ x/y at the same navigable floor as the player.
    SameFloor([f32; 2]),
    /// The same for a spot picked on the map, which can be off by a tree's or a
    /// house's width: where nobody can stand there, the nearest place to it.
    Picked([f32; 2]),
    /// An authored source-region reference in the server's zone-point table.
    ExitReference(u32),
    /// Source regions with this embedded destination zone; arrival XYZ is ignored.
    ExitZone(u16),
}
/// A script's AA request (checklist 6.569). The session alone decides
/// whether it goes; the client checks nothing about the rank or the points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AaRequest {
    /// `train_aa(RANK_ID)`: buy the rank with this definition id; on `EQMac`
    /// the Mac AA id. Spends points, which nothing gives back.
    Train(u32),
    /// `activate_aa(RANK_ID)`: use an owned rank's ability, with no target.
    Activate(u32),
    /// `aa_split(PERCENT)`: the share of experience that goes to AAs, 0
    /// (off) to 100.
    Split(u8),
}

/// A script's request about tasks (checklist 6.560, 6.567): what the task
/// windows' buttons send, for the offer or the journal as the step runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskRequest {
    /// `accept_task(TASK_ID)`: take this task from the current offer.
    Accept(u32),
    /// `decline_tasks()`: decline the current offer.
    Decline,
    /// `remove_task(TASK_ID)`: remove this task from the journal, without
    /// the window's question.
    Remove(u32),
    /// `task_history(TASK_ID)`: ask for the steps of this finished task.
    History(u32),
}

/// Which of the task windows' lists a row is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskList {
    /// The tasks an NPC offers.
    Offered,
    /// The tasks and quests the journal holds.
    Held,
    /// The quests finished.
    Finished,
}

/// A spellbook ordering or deletion button: move the chosen spell one slot
/// earlier or later, ask to delete it, or answer that question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookEdit {
    /// Move earlier.
    Earlier,
    /// Move later.
    Later,
    /// Delete spell, which asks first.
    Delete,
    /// Confirm the deletion.
    Confirm,
    /// Cancel the deletion.
    Cancel,
}

/// One scripted action.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Types the account and password the environment holds (`EQ_ACCOUNT`,
    /// `EQ_PASSWORD`) into the login screen and connects.
    Login,
    /// Waits until the login server's list of worlds is shown.
    WaitServers,
    /// Highlights a listed world by name and plays on it.
    Server(String),
    /// Waits until the character selection list is shown.
    WaitSelect,
    /// Highlights a listed character by name and presses Enter.
    Select(String),
    /// Delete one exact listed name after repeating it explicitly. Completion is
    /// only an absence observation on a refreshed list, never a deletion ACK.
    DeleteCharacter {
        /// Exact name from the received character list.
        name: String,
        /// Explicit repeated name required before submitting the request.
        confirmation: String,
    },
    /// Creates a character from the selection screen (local test servers).
    Create(eq_client_core::creation::NewCharacter),
    /// Asks for a character the server is expected to refuse, a taken name
    /// for one: the step passes on the refusal and fails on a creation.
    CreateRefused(eq_client_core::creation::NewCharacter),
    /// Waits until the zone is admitted with a player present.
    WaitOnline,
    /// Waits until the named zone is admitted with a player present.
    WaitZone(String),
    /// Wait across one transfer to the named zone, optionally walking to a source exit.
    CrossZone {
        /// Destination short name.
        zone: String,
        /// The zone line to walk to first, if any, and the approach range.
        exit: Option<(PlaceDestination, f32)>,
        /// Time budget for walking and zoning together.
        timeout: Duration,
    },
    /// Walk through as many zones as it takes to the named one, and to a place
    /// there if one is given.
    Travel {
        /// Destination short name.
        zone: String,
        /// Where to end there, and within what range.
        place: Option<([f32; 3], f32)>,
        /// Time budget for all of it.
        timeout: Duration,
    },
    /// Arm a guard for subsequent statements and held input.
    AbortIf(AbortGuard),
    /// Mark an existing item in the named local Runbook.
    RunbookMark(u64, String),
    /// Waits for a fresh, received movement instruction within this admission.
    WaitRelocation(Duration),
    /// Waits, for a bounded duration, until the spawn targeted as the step
    /// starts is an NPC's corpse or has left the zone: a fight's end, however
    /// long it lasts.
    WaitDead(Duration),
    /// Waits until a chat line holding this text, in any case, is newer than
    /// the run's text mark, or the time runs out; either way the run goes on,
    /// and `seen_text` then says which. It reads the mark and leaves it.
    WaitText(String, Duration),
    /// Sets the run's text mark: `seen_text` looks only at chat lines that
    /// arrive after it.
    ForgetText,
    /// Runs a game slash command such as `/camp`; chat text is refused.
    Slash(String),
    /// Asks the session for one AA request, in this client's own script words
    /// (checklist 6.569): no official slash form is read yet (R49-40b).
    AlternateAdvancement(AaRequest),
    /// Asks something of the player's tasks, as the task windows do.
    Task(TaskRequest),
    /// Edit or run a social via the ordinary chat controls in a local session.
    Social(String),
    /// Sends an allowed `#` command, such as `summon`, to a local `EQEmu` server;
    /// the step stops the script on any other server.
    Gm(String),
    /// Says a line on a chat channel as a player types it, on a local `EQEmu`
    /// or TAKP server only, as `gm` steps are.
    Chat(eq_client_core::OutboundChat),
    /// Moves a window, by its saved name, as a drag moves it: its top left
    /// corner to this place on screen, in logical pixels.
    Drag(String, bevy_math::Vec2),
    /// Drag a named window's left/right and top/bottom edges (-1/1, 0
    /// unselected) by a signed displacement in the frame's logical pixels.
    Resize(String, (i8, i8), bevy_math::Vec2),
    /// Presses keys together for one frame, modifiers first.
    Press(Vec<KeyCode>),
    /// Activate a named window shortcut through the shared window toggle.
    PressWindow(&'static str),
    /// Holds keys together for a bounded duration.
    Hold(Vec<KeyCode>, Duration),
    /// Holds keys across later steps until explicitly released or the run ends.
    KeyDown(Vec<KeyCode>),
    /// Releases only the named explicit holds.
    KeyUp(Vec<KeyCode>),
    /// Turns the wheel over visible world space, upward positive, in lines.
    WorldWheel(f32),
    /// Turns the wheel over the currently loaded character-select preview.
    PreviewWheel(f32),
    /// Holds right over visible world space and distributes a bounded mouse
    /// displacement, in physical pixels, over the duration before releasing.
    WorldLook {
        /// Total relative displacement; zero holds the look still.
        delta: bevy_math::Vec2,
        /// Longest hold, excluding the final input frame before release.
        duration: Duration,
    },
    /// Pauses for a bounded duration.
    Wait(Duration),
    /// Orbits the camera to look along an EQ heading (0..512), so the
    /// camera-relative forward walks that way, at a pitch in degrees and,
    /// where given, at a distance from the player; the view then holds both
    /// within its own ranges, as it holds the mouse's.
    Camera {
        /// EQ heading the camera looks along.
        heading: f32,
        /// Adds the player's current heading, for views relative to the model.
        relative: bool,
        /// Pitch in degrees, upward positive, from straight down (-89) to
        /// straight up (89); the view holds it within its own range, so with
        /// the program's chase tilt it never looks up.
        pitch: f32,
        /// Distance from the player, or the one it has.
        radius: Option<f32>,
    },
    /// Logs the player's position and frame time every frame for a bounded duration.
    Trace(Duration),
    /// Turns the camera so the camera-relative forward walks toward the
    /// current target.
    Face,
    /// Turns the player to an EQ heading (0..512), whatever the camera does,
    /// through the ordinary keyboard turn owner and ramp. It ends once the
    /// admitted movement state has the heading.
    FaceHeading(f32),
    /// Holds a movement command for a bounded duration, as holding its key
    /// does, whatever keys the key table gives it; traced as `hold` is.
    Move(MoveCommand, Duration),
    /// Allows known damaging drops for this script run, never unknown landings.
    WithDrops(bool),
    /// Moves forward while ordinary keyboard turns guide toward the current
    /// target, until it is within a distance, for a bounded duration.
    Approach(f32, Duration),
    /// Moves backward while ordinary keyboard turns keep the current target
    /// ahead, until it is at least a distance away, for a bounded duration.
    KeepAway(f32, Duration),
    /// Chases the current target as a player's hands would: every frame it
    /// turns toward where the target is drawn now (its last reported position
    /// carried on as the generation's program carries it) and moves forward while the target
    /// is beyond the distance, standing within it. It ends only when the
    /// target dies or leaves the zone, or when the time runs out, never
    /// merely on reaching the target; auto-attack is the script's to turn on
    /// first.
    Chase(f32, Duration),
    /// Moves forward while ordinary turns guide toward the nearest world container of one tradeskill kind
    /// (its container type, such as a pottery wheel's), chosen as the step
    /// starts, until it is within a distance, for a bounded duration.
    ApproachObject {
        /// The container type the object must have.
        kind: u8,
        /// Flat distance at which the step ends.
        range: f32,
        /// Longest the step may walk.
        duration: Duration,
    },
    /// Walks a searched path around walls to within a distance of the current
    /// target, for a bounded duration.
    Walk(f32, Duration),
    /// Walks to explicit EQ feet coordinates or an authored source zone line,
    /// without changing the selected target.
    WalkPlace {
        /// EQ feet coordinates or an authored current-zone line selector.
        destination: PlaceDestination,
        /// Horizontal distance that counts as reaching the place.
        range: f32,
        /// Maximum time, including geometry and mesh waits.
        duration: Duration,
    },
    /// Walks a searched path around walls toward the nearest world container
    /// of one tradeskill kind, chosen as the step starts, until it is within a
    /// distance, for a bounded duration.
    WalkObject {
        /// The container type the object must have.
        kind: u8,
        /// Flat distance at which the step ends.
        range: f32,
        /// Longest the step may walk.
        duration: Duration,
    },
    /// Asks the current target to take the item on the cursor, as clicking
    /// it with the item does.
    Give,
    /// Opens an ordinary service on the exact selected spawn.
    Interact {
        /// Admission in which the spawn was observed.
        admission: u64,
        /// Current selected spawn ID.
        spawn: u16,
        /// Current selected spawn revision.
        revision: u64,
    },
    /// Requests an inspection for a confirmed selection.
    InspectPlayer {
        /// Current admission.
        admission: u64,
        /// Selected player spawn.
        spawn: u16,
        /// The worker-confirmed target revision from a report.
        revision: u64,
    },
    /// Fill an actual open Raid editor; the script must still click its Update button.
    RaidText {
        /// Current admission.
        admission: u64,
        /// Exact selected member for a note; None for the raid MOTD.
        member: Option<String>,
        /// Bounded native text.
        text: String,
    },
    /// Replaces the editable note on the player's open self-inspection.
    InspectNote {
        /// Admission in which the own report was received.
        admission: u64,
        /// The new message, including an empty string to clear it.
        text: String,
    },
    /// Inspects a received item link from the current admission.
    InspectLink {
        /// Admission in which the message arrived.
        admission: u64,
        /// Arrival ID of the message.
        message: u64,
        /// Zero-based link ordinal in that message.
        ordinal: usize,
    },
    /// Inserts a received item link into the editable chat draft.
    ComposeLink {
        /// Admission in which the message arrived.
        admission: u64,
        /// Arrival ID of the message.
        message: u64,
        /// Zero-based link ordinal in that message.
        ordinal: usize,
    },
    /// Inserts a link for a worn or carried item into the editable chat draft.
    ComposeOwnedLink {
        /// Current admission in which the inventory was observed.
        admission: u64,
        /// Protocol slot of the owned item.
        slot: InventorySlot,
    },
    /// Left-clicks one UI control through Bevy's ordinary interaction state.
    Click(ClickTarget),
    /// Right-clicks one UI control the same way, as a bag is opened or an
    /// item inspected.
    RightClick(ClickTarget),
    /// Clicks one UI control with modifier keys held, as a person holds
    /// Shift, Ctrl or Alt while clicking (checklist 6.586): the keys go down
    /// with the button's press and up the frame after its release, so every
    /// window reads them as it reads a person's.
    ClickWith {
        /// The modifiers held: Shift, Ctrl, Alt or a chord of them.
        keys: Vec<KeyCode>,
        /// The control clicked.
        target: ClickTarget,
        /// Whether it is the right button.
        right: bool,
    },
    /// Rests the pointer on one UI control, found as a click finds it, so
    /// its tooltip shows; it stays hovered until the next click or hover.
    Hover(ClickTarget),
    /// Holds the left button on one UI control, found as a click finds it,
    /// for a bounded duration, then lets it go there: a hold long enough
    /// picks a hotkey up onto the cursor.
    HoldClick(ClickTarget, Duration),
    /// Logs a numeric summary of player, resource, cast and buff state.
    Report(String),
    /// Plays one of the installation's sound files by its name, on the
    /// listener, as a check that sounds are heard.
    Sound(String),
    /// Saves the primary window to a PNG beside the script.
    Screenshot(PathBuf),
    /// Closes the client.
    Quit,
}

/// The movement commands a `move` step holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MoveCommand {
    /// Walk or run forward.
    Forward,
    /// Walk backward.
    Back,
    /// Forward along the camera's facing.
    CameraForward,
    /// Backward along the camera's facing.
    CameraBack,
    /// Step to the left.
    StrafeLeft,
    /// Step to the right.
    StrafeRight,
    /// Turn to the left.
    TurnLeft,
    /// Turn to the right.
    TurnRight,
}

impl MoveCommand {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "forward" => Self::Forward,
            "back" => Self::Back,
            "camera_forward" => Self::CameraForward,
            "camera_back" => Self::CameraBack,
            "strafe_left" => Self::StrafeLeft,
            "strafe_right" => Self::StrafeRight,
            "turn_left" => Self::TurnLeft,
            "turn_right" => Self::TurnRight,
            _ => return None,
        })
    }
}

/// UI controls a script may click.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClickTarget {
    /// A normal scene press/release at logical window coordinates.
    World {
        /// The admission whose world the script clicked.
        admission: u64,
        /// Horizontal logical window coordinate.
        x: u16,
        /// Vertical logical window coordinate.
        y: u16,
    },
    /// Either part of a health gauge in the Player or Group window.
    Health {
        /// The member's place from zero, or the player.
        member: Option<u8>,
        /// True for the name, false for the bar.
        name: bool,
    },
    /// An inventory slot button by server slot number.
    Slot(i32),
    /// The spellbook's scribe-cursor-scroll button.
    Scribe,
    /// The inventory's auto-store-cursor button.
    Store,
    /// Explicit cursor-item destroy selection, followed by ordinary Yes/No.
    Destroy,
    /// Explicit cursor-item drop selection, followed by ordinary Yes/No.
    Drop,
    /// A spellbook row on the open page, from zero.
    BookRow(usize),
    /// The spellbook's memorize button for a gem, from zero.
    MemorizeGem(u8),
    /// A loot, merchant or window-closing button.
    Trade(TradeClick),
    /// A bag's tint swatch by storage slot, or one of its palette colors.
    Tint(i32, Option<usize>),
    /// The give window's Give button.
    Give,
    /// A button of the skin's character list: a character's, by its slot
    /// from zero, Enter World or Quit.
    CharacterList(CharacterClick),
    /// One of the chat window's channel tabs.
    ChatTab(eq_client_core::chat::ChatTab),
    /// A coin box: the purse's, the bank's or the give window's.
    Coins(
        eq_client_core::money::CoinPlace,
        eq_client_core::money::Coin,
    ),
    /// A button of the quantity picker.
    Pick(PickButton),
    /// The selector's button for the skin's Actions window.
    ActionsWindow,
    /// A button that opens and closes a window, by the window's key, such
    /// as the inventory's Skills button (`skills`).
    Toggle(&'static str),
    /// A box on a skinned window's title bar, by the window's key: its
    /// close box (true) or its minimize box.
    TitleBox(&'static str, bool),
    /// The button in a skinned window's own body that closes it, by the
    /// window's key: its Done or Close, as a player presses it.
    Done(&'static str),
    /// Any button of a skinned window, by the window's key and what the
    /// installed skin's file calls the button (`ScreenID`), spelled exactly.
    Button(&'static str, &'static str),
    /// An arrow of a skinned window's scrollbar, by the window's key: the
    /// one that scrolls up (true) or down.
    Scroll(&'static str, bool),
    /// A tab of the open tabbed window, from zero.
    Tab(usize),
    /// An ability button of the Actions window: its page and place, from
    /// zero.
    Ability(AbilityPage, usize),
    /// The Actions window's melee attack button.
    Attack,
    /// A button by the slash command it runs: a Pet Info window button, by
    /// the `/pet` line it gives, or a group window button.
    Slash(&'static str),
    /// The group window's Follow button, which joins the group the player
    /// was invited to.
    GroupJoin,
    /// An Options window checkbox, by the option's name in a file.
    Option(eq_client_core::options::Toggle),
    /// A Filters page row's button, by its kind's stable name (6.494, K3).
    Filter(eq_client_core::filters::FilterCategory),
    /// A slider, pressed this far along it, in percent.
    Slider(SliderClick, u8),
    /// The Keyboard page's filter drop-down, which opens or closes its list.
    KeyFilter,
    /// The bug report window's category drop-down.
    BugType,
    /// The bug report or feedback window's text box, which takes the
    /// keyboard as a player's click does.
    ReportBox(ReportWindow),
    /// A choice in the open drop-down's list, from zero.
    Choice(usize),
    /// A row of the Training window's list, its Train button or its Done
    /// button.
    Training(TrainingClick),
    /// A row of the track window's list, from zero.
    TrackRow(usize),
    /// A row of the skills picker's list, from zero.
    SkillRow(usize),
    /// A task's row in one of the task windows' lists, from zero.
    TaskRow(TaskList, usize),
    /// The track window's Track button, the skin's or the client's own.
    Track,
    /// A Raid window button that acts for the member chosen, or for the
    /// raid.
    Raid(RaidClick),
    /// A row of a Raid window list: the list of members in a raid group
    /// (true) or of the rest, and the row from zero.
    RaidRow(bool, usize),
    /// A member row of the Raid window's Notes page, from zero. The page
    /// must already be visible; choosing a row never switches tabs.
    RaidNotesRow(usize),
    /// A button of the skin's effects windows: the lasting one (true) or the
    /// short one, and the button from zero.
    Buff(bool, u32),
    /// The confirmation dialog's Yes (true) or No.
    Answer(bool),
    /// A button of the server dialog a report showed.
    Dialog {
        /// Admission from the dialog report.
        admission: u64,
        /// Receipt serial from the dialog report.
        serial: u64,
        /// The displayed button to choose.
        action: eq_client_core::popups::PopupAction,
    },
    /// The confirmation dialog's Yes or No, for the exact Sacrifice question a
    /// report showed.
    Sacrifice {
        /// Admission of the observed question.
        admission: u64,
        /// Sequence of that question (including identical replacements).
        sequence: u64,
        /// Deliberate Yes or No, never inferred from omission.
        accept: bool,
    },
    /// The book window's arrow: forward (true) or back.
    Page(bool),
    /// Combine on the window of the tradeskill container in this pack slot.
    Combine(i32),
    /// The local route guide's End Find button on the map canvas.
    MapEndFind,
    /// A button of the map's toolbar.
    Map(MapButton),
    /// Set a numbered visibility switch through its ordinary click, if needed.
    MapVisibility(u8, bool),
    /// A named point on the map canvas, selected with the toolbar open.
    MapLabel(&'static str),
    /// The place on the map canvas that shows these world coordinates, x and
    /// y in whole units.
    MapSpot(i16, i16),
    /// The map's button that walks to the pinned character, or to the
    /// selected landmark when true.
    MapWalk(bool),
    /// One of the controls of the map's zone picker.
    MapTravel(MapTravel),
    /// One of the map's search, watch, inspector, landmark or presentation
    /// controls (checklist 6.589).
    MapControl(MapControl),
    /// A place on the skin's spellbook's open pages, from zero
    /// (`SBW_Spell0` to `SBW_Spell15`).
    BookPlace(u8),
    /// The skin's spellbook's arrow: forward (true) or back.
    BookPage(bool),
    /// One of the spellbook's ordering and deletion buttons, for the row
    /// chosen with `book` (checklist 6.588).
    BookEdit(BookEdit),
    /// A spawn in the world, clicked where it shows (checklist 6.587).
    Spawn {
        /// The admission it was reported in.
        admission: u64,
        /// Its spawn id.
        id: u16,
        /// Its revision, so a reused id is refused.
        revision: u64,
    },
    /// An object on the ground, clicked where it shows.
    Object {
        /// The admission it was reported in.
        admission: u64,
        /// Its drop id.
        drop_id: u32,
    },
    /// A door, double-clicked where it shows.
    Door {
        /// The admission it was reported in.
        admission: u64,
        /// Its door id.
        id: u8,
    },
    /// A spell gem of the skin's spell bar, from zero.
    SpellGem(u8),
    /// A hotbutton of the action bar, the client's own or the skin's, from
    /// zero.
    HotButton(usize),
}

/// What a button of the map's toolbar does.
#[derive(bevy_ecs::component::Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapButton {
    /// Draws the map larger.
    ZoomIn,
    /// Draws the map smaller.
    ZoomOut,
    /// Moves the view a quarter of the way up, down, left or right.
    Pan(i8, i8),
    /// Fits the geometry and every reported position, including remote helpers.
    Reset,
    /// Centers a useful local view on the player.
    Nearby,
    /// Shows or hides the labels.
    Labels,
    /// Shows or hides one of the layers, 1 to 3.
    Layer(u8),
    /// Opens the map toolbar.
    Toolbar,
    /// Makes one of the layers, 1 to 3, the one added labels go to.
    ActiveLayer(u8),
    /// Opens the label dialog to add a label at the player's feet.
    AddLabel,
    /// Opens the label dialog for the selected label.
    EditLabel,
    /// Moves the selected label to the player's feet.
    MoveLabelToMe,
    /// Deletes the selected label.
    RemoveLabel,
    /// Writes the map's layers to their files.
    SaveMap,
}

/// One of the controls that pick a zone on the map to walk to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapTravel {
    /// Opens or closes the picker.
    Toggle,
    /// The box that searches its zones: a click focuses it.
    Search,
    /// The row of the zone with this number, which it selects.
    Zone(u16),
    /// Starts the walk to the selected zone.
    Start,
}

/// One of the map's own controls, as a script names it (checklist 6.589):
/// its click runs the map's own handler, as a person's does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapControl {
    /// The name search box, or the landmark box when true: a click focuses it.
    Search(bool),
    /// Clears the name search.
    ClearSearch,
    /// Tracks the searched name.
    Track,
    /// Tracks the inspected entity's name, or stops tracking it.
    TrackSelected,
    /// Opens or closes the watch list.
    WatchList,
    /// The visibility switch of the listed map pack with this exact ID.
    Pack(&'static str),
    /// The remove control of the watch row with this name.
    RemoveWatch(&'static str),
    /// The marker of a spawn, by the ids a report gives; its click pins it.
    Marker {
        /// The admission it was reported in.
        admission: u64,
        /// Its spawn id.
        id: u16,
        /// Its revision, so a reused id is refused.
        revision: u64,
    },
    /// The inspector's Clear.
    ClearInspector,
    /// The inspector's Target button.
    Target,
    /// Opens or closes the landmarks.
    Landmarks,
    /// Saves the landmark box's entry.
    SaveLandmark,
    /// Removes the selected landmark.
    RemoveLandmark,
    /// The landmark row with this name: its click locates it.
    Locate(&'static str),
    /// Lowers the background's opacity.
    Less,
    /// Raises the background's opacity.
    More,
    /// Switches the map's style.
    Style,
    /// Locks or unlocks the map window.
    Lock,
    /// Turns the tracked outlines on or off.
    Outlines,
}

/// Which of the two report windows a click names.
#[derive(bevy_ecs::component::Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportWindow {
    /// The bug report window.
    Bug,
    /// The feedback window.
    Feedback,
}

/// The skin's character list's buttons.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CharacterClick {
    /// A character's, by its slot from zero.
    Slot(u8),
    /// Enter World.
    Enter,
    /// Quit.
    Quit,
}

/// The Training window's controls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrainingClick {
    /// A row of the list, from zero.
    Row(usize),
    /// The offered row for this language ID (not its sorted row number).
    Language(u8),
    /// The offered ordinary skill, independent of sorted row order.
    Skill(u32),
    /// Train.
    Train,
    /// Done.
    Done,
}

/// The Raid window's buttons that act for the member chosen, or for the
/// raid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RaidClick {
    /// Disband: removes the member chosen, or else leaves.
    Disband,
    /// Lock (true) or Unlock.
    Lock(bool),
    /// A group button, from 0, or No Group.
    Move(Option<u8>),
    /// Make Leader.
    MakeLeader,
    /// Add or remove the selected current raid member as an early looter.
    Looter(bool),
}

/// The Actions window's pages that hold ability buttons.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AbilityPage {
    /// The Combat page's four.
    Combat,
    /// The Abilities page's six.
    Abilities,
}

/// The sliders a script presses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SliderClick {
    /// An Options window slider, by its setting.
    Level(eq_client_core::options::Level),
    /// The quantity window's slider.
    Quantity,
}

/// The quantity picker's buttons.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PickButton {
    /// One fewer.
    Less,
    /// One more.
    More,
    /// The least.
    Min,
    /// All of them.
    Max,
    /// Take the amount shown.
    Confirm,
    /// Take nothing.
    Cancel,
    /// The skin's quantity window's number box, which takes typing once
    /// clicked.
    Amount,
}

/// Loot and merchant window buttons.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TradeClick {
    /// Take the item at a place on the corpse, from 0.
    Take(u16),
    /// Take everything.
    TakeAll,
    /// Close the loot window.
    EndLoot,
    /// Buy one unit from a merchant slot.
    Buy(u32),
    /// Sell an inventory slot.
    Sell(i32),
    /// Close the merchant window.
    EndShop,
    /// Choose a ware in the skin's merchant window, by its merchant slot.
    Choose(u32),
    /// The skin's merchant window's Buy, for the ware chosen.
    BuyChosen,
    /// The skin's merchant window's Sell, for the carried item chosen.
    SellChosen,
}

/// Accept an installed cue basename regardless of the host's path separators.
fn sound_name(name: &str) -> bool {
    !name.contains(['/', '\\', ':'])
        && name.rsplit_once('.').is_some_and(|(stem, extension)| {
            !stem.is_empty()
                && (extension.eq_ignore_ascii_case("wav") || extension.eq_ignore_ascii_case("mp3"))
        })
}

/// Parses a linear action list. Use [`super::Program`] for scripts with control flow.
///
/// # Errors
/// Returns the first line that is unknown, malformed or outside the bounds.
pub fn parse(text: &str, base: &Path) -> Result<Vec<Step>, String> {
    super::Program::parse(text, base)
        .and_then(super::Program::into_steps)
        .map_err(|error| error.to_string())
}

/// A camera step's heading (or `player` and an offset from the player's
/// heading), pitch and, where given, distance.
fn parse_camera(arguments: &[&str]) -> Result<Step, String> {
    let number = |value: &str, low: f32, high: f32| {
        value
            .parse::<f32>()
            .ok()
            .filter(|value| (low..=high).contains(value))
            .ok_or_else(|| format!("expected a number from {low} to {high}"))
    };
    let (relative, rest) = match arguments {
        ["player", rest @ ..] => (true, rest),
        rest => (false, rest),
    };
    let [heading, pitch, radius @ ..] = rest else {
        return Err("expected a heading and a pitch".into());
    };
    if radius.len() > 1 {
        return Err("expected at most a distance after the pitch".into());
    }
    Ok(Step::Camera {
        heading: number(heading, 0.0, 512.0)?,
        relative,
        pitch: number(pitch, -89.0, 89.0)?,
        radius: radius
            .first()
            .map(|radius| number(radius, 1.0, 20_000.0))
            .transpose()?,
    })
}

/// Every action command `parse_words` accepts, for the editor's highlighter and
/// the unknown-command diagnostic. A test keeps it in step with the grammar.
pub const COMMANDS: &[&str] = &[
    "login",
    "wait_servers",
    "server",
    "wait_select",
    "select",
    "delete",
    "create",
    "create_refused",
    "wait_online",
    "wait_zone",
    "cross_zone",
    "travel_to",
    "abort_if",
    "runbook_mark",
    "wait_relocation",
    "wait_dead",
    "wait_text",
    "forget_text",
    "slash",
    "boat",
    "train_aa",
    "activate_aa",
    "aa_split",
    "accept_task",
    "decline_tasks",
    "remove_task",
    "task_history",
    "social",
    "gm",
    "chat",
    "drag",
    "resize",
    "press",
    "hold",
    "key_down",
    "key_up",
    "wheel",
    "look",
    "wait",
    "camera",
    "trace",
    "face",
    "move",
    "with_drops",
    "approach",
    "keep_away",
    "chase",
    "walk",
    "walk_to",
    "walk_exit",
    "give",
    "interact",
    "popup",
    "answer_sacrifice",
    "inspect_player",
    "raid_motd",
    "raid_note",
    "inspect_note",
    "inspect_link",
    "compose_link",
    "compose_owned_link",
    "click",
    "right_click",
    "click_with",
    "right_click_with",
    "hover",
    "hold_click",
    "report",
    "sound",
    "screenshot",
    "quit",
];

/// Commands whose argument is free text: a call takes it as one string,
/// split into words for the grammar.
pub const FREE_TEXT: &[&str] = &["server", "slash", "social", "gm", "chat", "report"];

/// One action from its command and argument words: the grammar every call
/// lowers to.
#[allow(
    clippy::too_many_lines,
    reason = "one exhaustive command grammar keeps unknown-command rejection explicit"
)]
pub(crate) fn parse_words(command: &str, rest: &[&str]) -> Result<Step, String> {
    let number = bounded_number;
    let chord = |keys: &str| keys_from(keys).ok_or_else(|| String::from("unknown key"));
    // An AA definition id; 0 names none.
    let rank_id = |id: &str| {
        id.parse::<u32>()
            .ok()
            .filter(|id| *id != 0)
            .ok_or("expected an AA rank id from 1")
    };
    // A world container that combines: a station, not a bag that only holds things.
    let station = |kind: &str| {
        kind.parse::<u8>()
            .ok()
            .filter(|kind| eq_client_core::tradeskills::combines(*kind))
            .ok_or("expected a tradeskill container type")
    };
    Ok(match (command, rest) {
        ("login", []) => Step::Login,
        ("wait_servers", []) => Step::WaitServers,
        ("server", name) if !name.is_empty() => Step::Server(name.join(" ")),
        ("wait_select", []) => Step::WaitSelect,
        ("select", [name]) => Step::Select((*name).to_owned()),
        ("delete", [name, "confirm", confirmation])
            if name == confirmation
                && !name.is_empty()
                && name.len() < 64
                && name.is_ascii()
                && !name.as_bytes().contains(&0) =>
        {
            Step::DeleteCharacter {
                name: (*name).into(),
                confirmation: (*confirmation).into(),
            }
        }
        ("create", arguments) => Step::Create(parse_create(arguments)?),
        ("create_refused", arguments) => Step::CreateRefused(parse_create(arguments)?),
        ("wait_online", []) => Step::WaitOnline,
        ("cross_zone", [zone, args @ ..]) => parse_crossing(zone, args)?,
        ("travel_to", [zone, args @ ..]) => parse_travel(zone, args)?,
        ("abort_if", args) => Step::AbortIf(match args {
            ["hp_below", percent] => AbortGuard::HpBelow(
                percent
                    .parse::<u8>()
                    .ok()
                    .filter(|n| *n <= 100)
                    .ok_or("expected a percentage from 0 to 100")?,
            ),
            ["height_rise", distance] => {
                AbortGuard::HeightRise(number(distance, 0.01, 1_000_000.0)?)
            }
            ["disconnect"] => AbortGuard::Disconnect,
            ["popup"] => AbortGuard::Popup,
            _ => return Err("expected hp_below, height_rise, disconnect or popup".into()),
        }),
        ("runbook_mark", [id, item]) if crate::control::runbook::valid_item_id(item) => {
            Step::RunbookMark(
                id.parse::<u64>()
                    .ok()
                    .filter(|n| *n != 0)
                    .ok_or("expected a positive runbook ID")?,
                item.to_string(),
            )
        }
        ("wait_zone", [zone]) => Step::WaitZone(zone.to_ascii_lowercase()),
        ("wait_relocation", [duration]) => Step::WaitRelocation(millis(duration, MAX_WAIT)?),
        ("wait_dead", [duration]) => Step::WaitDead(millis(duration, MAX_WAIT)?),
        ("wait_text", [text, duration]) => {
            Step::WaitText(chat_text(text)?.to_owned(), millis(duration, MAX_WAIT)?)
        }
        ("forget_text", []) => Step::ForgetText,
        ("slash", words) => parse_slash(words)?,
        ("boat", [intent @ ("acquire" | "release")]) => Step::Slash(format!("/boat {intent}")),
        ("train_aa", [id]) => Step::AlternateAdvancement(AaRequest::Train(rank_id(id)?)),
        ("activate_aa", [id]) => Step::AlternateAdvancement(AaRequest::Activate(rank_id(id)?)),
        ("accept_task", [id]) => Step::Task(TaskRequest::Accept(task_id(id)?)),
        ("remove_task", [id]) => Step::Task(TaskRequest::Remove(task_id(id)?)),
        ("task_history", [id]) => Step::Task(TaskRequest::History(task_id(id)?)),
        ("decline_tasks", []) => Step::Task(TaskRequest::Decline),
        ("aa_split", [percent]) => Step::AlternateAdvancement(AaRequest::Split(
            percent
                .parse::<u8>()
                .ok()
                .filter(|percent| *percent <= 100)
                .ok_or("aa_split takes a percent from 0 (off) to 100")?,
        )),
        ("social", operation) if !operation.is_empty() => {
            Step::Social(format!("/social {}", operation.join(" ")))
        }
        ("gm", words) => parse_gm(words)?,
        ("chat", words) => parse_chat(words)?,
        ("resize", [window, edge, dx, dy]) => resize(window, edge, dx, dy)?,
        ("drag", [window, x, y]) => Step::Drag(
            names_window(window)
                .then(|| (*window).to_owned())
                .ok_or_else(|| format!("no window is named {window}"))?,
            bevy_math::Vec2::new(number(x, 0.0, 10_000.0)?, number(y, 0.0, 10_000.0)?),
        ),
        ("press", [key @ ("combat-abilities" | "compass")]) => Step::PressWindow(window_key(key)?),
        ("press", [keys]) => Step::Press(chord(keys)?),
        ("hold", [keys, duration]) => Step::Hold(chord(keys)?, millis(duration, MAX_HOLD)?),
        ("key_down", [keys]) => Step::KeyDown(chord(keys)?),
        ("key_up", [keys]) => Step::KeyUp(chord(keys)?),
        ("wheel", ["world", lines]) => Step::WorldWheel(number(lines, -64.0, 64.0)?),
        ("wheel", ["preview", lines]) => Step::PreviewWheel(number(lines, -64.0, 64.0)?),
        ("look", ["world", x, y, duration]) => {
            let duration = millis(duration, MAX_HOLD)?;
            if duration.is_zero() {
                return Err("world look needs a positive duration".into());
            }
            Step::WorldLook {
                delta: bevy_math::Vec2::new(
                    number(x, -4096.0, 4096.0)?,
                    number(y, -4096.0, 4096.0)?,
                ),
                duration,
            }
        }
        ("wait", [duration]) => Step::Wait(millis(duration, MAX_WAIT)?),
        ("camera", arguments) => parse_camera(arguments)?,
        ("trace", [duration]) => Step::Trace(millis(duration, MAX_TRACE)?),
        ("face", []) => Step::Face,
        ("face", [heading]) => Step::FaceHeading(number(heading, 0.0, 512.0)?),
        ("move", [command, duration]) => Step::Move(
            MoveCommand::named(command).ok_or("expected a movement command")?,
            millis(duration, MAX_MOVE)?,
        ),
        ("approach", ["object", kind, range, duration]) => Step::ApproachObject {
            kind: station(kind)?,
            range: number(range, 1.0, 200.0)?,
            duration: millis(duration, MAX_HOLD)?,
        },
        ("approach", [range, duration]) => {
            Step::Approach(number(range, 1.0, 200.0)?, millis(duration, MAX_HOLD)?)
        }
        ("keep_away", [range, duration]) => {
            Step::KeepAway(number(range, 1.0, 200.0)?, millis(duration, MAX_HOLD)?)
        }
        ("chase", [range, limit]) => {
            Step::Chase(number(range, 1.0, 200.0)?, millis(limit, MAX_WAIT)?)
        }
        ("with_drops", ["True" | "true"]) => Step::WithDrops(true),
        ("with_drops", ["False" | "false"]) => Step::WithDrops(false),
        ("walk_to", [x, y, range, duration]) => Step::WalkPlace {
            destination: PlaceDestination::SameFloor([
                number(x, -1_000_000.0, 1_000_000.0)?,
                number(y, -1_000_000.0, 1_000_000.0)?,
            ]),
            range: number(range, 1.0, 200.0)?,
            duration: millis(duration, MAX_WALK)?,
        },
        ("walk_to", [x, y, z, range, duration]) => Step::WalkPlace {
            destination: PlaceDestination::Coordinates([
                number(x, -1_000_000.0, 1_000_000.0)?,
                number(y, -1_000_000.0, 1_000_000.0)?,
                number(z, -1_000_000.0, 1_000_000.0)?,
            ]),
            range: number(range, 1.0, 200.0)?,
            duration: millis(duration, MAX_WALK)?,
        },
        ("walk_exit", [reference, range, duration]) => Step::WalkPlace {
            destination: PlaceDestination::ExitReference(
                reference
                    .parse()
                    .map_err(|_| "expected a zone-line reference number")?,
            ),
            range: number(range, 1.0, 200.0)?,
            duration: millis(duration, MAX_WALK)?,
        },
        ("walk_exit", ["zone", zone, range, duration]) => Step::WalkPlace {
            destination: PlaceDestination::ExitZone(
                zone.parse()
                    .map_err(|_| "expected an embedded destination zone ID")?,
            ),
            range: number(range, 1.0, 200.0)?,
            duration: millis(duration, MAX_WALK)?,
        },
        ("walk", ["object", kind, range, duration]) => Step::WalkObject {
            kind: station(kind)?,
            range: number(range, 1.0, 200.0)?,
            duration: millis(duration, MAX_WALK)?,
        },
        ("walk", [range, duration]) => {
            Step::Walk(number(range, 1.0, 200.0)?, millis(duration, MAX_WALK)?)
        }
        ("give", []) => Step::Give,
        ("interact", [admission, spawn, revision]) => Step::Interact {
            admission: admission.parse().map_err(|_| "expected an admission ID")?,
            spawn: spawn.parse().map_err(|_| "expected a spawn ID")?,
            revision: revision.parse().map_err(|_| "expected a spawn revision")?,
        },
        ("popup", [admission, serial, button]) => Step::Click(ClickTarget::Dialog {
            admission: admission.parse().map_err(|_| "expected an admission ID")?,
            serial: serial.parse().map_err(|_| "expected a dialog serial")?,
            action: match *button {
                "ok" | "yes" => eq_client_core::popups::PopupAction::Positive,
                "no" => eq_client_core::popups::PopupAction::Negative,
                "close" => eq_client_core::popups::PopupAction::Dismiss,
                _ => return Err("popup button must be ok, yes, no or close".into()),
            },
        }),
        ("answer_sacrifice", [admission, sequence, choice]) => {
            Step::Click(ClickTarget::Sacrifice {
                admission: admission
                    .parse::<u64>()
                    .ok()
                    .filter(|id| *id != 0)
                    .ok_or("expected a nonzero admission ID")?,
                sequence: sequence
                    .parse::<u64>()
                    .ok()
                    .filter(|id| *id != 0)
                    .ok_or("expected a nonzero question sequence")?,
                accept: match *choice {
                    "True" | "true" => true,
                    "False" | "false" => false,
                    _ => return Err("answer_sacrifice needs an explicit True or False".into()),
                },
            })
        }
        ("inspect_player", [admission, spawn, revision]) => Step::InspectPlayer {
            admission: admission.parse().map_err(|_| "expected an admission ID")?,
            spawn: spawn.parse().map_err(|_| "expected a spawn ID")?,
            revision: revision.parse().map_err(|_| "expected a target revision")?,
        },
        ("raid_motd", [admission, text]) => Step::RaidText {
            admission: admission.parse().map_err(|_| "expected an admission ID")?,
            member: None,
            text: (*text).to_owned(),
        },
        ("raid_note", [admission, member, text]) => Step::RaidText {
            admission: admission.parse().map_err(|_| "expected an admission ID")?,
            member: Some((*member).to_owned()),
            text: (*text).to_owned(),
        },
        ("inspect_note", [admission, text]) => Step::InspectNote {
            admission: admission.parse().map_err(|_| "expected an admission ID")?,
            text: (*text).to_owned(),
        },
        ("inspect_link", [admission, message, ordinal]) => Step::InspectLink {
            admission: admission.parse().map_err(|_| "expected an admission ID")?,
            message: message.parse().map_err(|_| "expected a chat arrival ID")?,
            ordinal: ordinal.parse().map_err(|_| "expected a link ordinal")?,
        },
        ("compose_link", [admission, message, ordinal]) => Step::ComposeLink {
            admission: admission.parse().map_err(|_| "expected an admission ID")?,
            message: message.parse().map_err(|_| "expected a chat arrival ID")?,
            ordinal: ordinal.parse().map_err(|_| "expected a link ordinal")?,
        },
        ("compose_owned_link", [admission, slot]) => Step::ComposeOwnedLink {
            admission: admission.parse().map_err(|_| "expected an admission ID")?,
            slot: InventorySlot(slot.parse().map_err(|_| "expected an inventory slot")?),
        },
        ("click", ["map_layer", layer, state]) => Step::Click(map_layer(layer, state)?),
        ("click", ["map_label", words @ ..]) => {
            Step::Click(ClickTarget::MapLabel(shown_name(words)?))
        }
        ("click", target) => Step::Click(parse_click(target)?),
        ("right_click", ["map_spot", x, y]) => Step::RightClick(map_spot(x, y)?),
        ("right_click", target) => Step::RightClick(right_clicked(parse_click(target)?)?),
        ("click_with", [keys, target @ ..]) => Step::ClickWith {
            keys: modifiers(keys)?,
            target: parse_click(target)?,
            right: false,
        },
        ("right_click_with", [keys, target @ ..]) => Step::ClickWith {
            keys: modifiers(keys)?,
            target: right_clicked(parse_click(target)?)?,
            right: true,
        },
        ("hover", target) => Step::Hover(window_control(parse_click(target)?)?),
        ("hold_click", [duration, target @ ..]) => Step::HoldClick(
            window_control(parse_click(target)?)?,
            millis(duration, MAX_HOLD)?,
        ),
        ("report", label) => Step::Report(label.join(" ")),
        ("sound", [name]) if sound_name(name) => Step::Sound((*name).to_owned()),
        ("screenshot", [name])
            if Path::new(name)
                .file_name()
                .is_some_and(|file| file == std::ffi::OsStr::new(name))
                && Path::new(name)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("png")) =>
        {
            Step::Screenshot(PathBuf::from(name))
        }
        ("quit", []) => Step::Quit,
        _ if COMMANDS.contains(&command) => {
            return Err(format!(
                "malformed '{command}' step; see the command reference"
            ));
        }
        _ => return Err(format!("unknown command '{command}'")),
    })
}

/// `slash <words>`: any line the player could type after a `/`, run as
/// typing it would, since a script may do whatever the player can (Adam,
/// 11-23). The typed-line handlers refuse what they would refuse from the
/// keyboard; only the chat line's own limits apply here.
/// A Filters page row by its kind's stable name; a kind with no row is none.
fn filter_row(name: &str) -> Result<eq_client_core::filters::FilterCategory, &'static str> {
    eq_client_core::filters::FilterCategory::from_key(name)
        .filter(|category| eq_client_core::chat_filters::has_row(*category))
        .ok_or("expected a filter row, by its kind's name, such as ooc")
}

fn parse_slash(words: &[&str]) -> Result<Step, String> {
    let Some(first) = words.first() else {
        return Err("slash takes a command".into());
    };
    if first.starts_with('/') {
        return Err("slash takes a command without its leading slash".into());
    }
    let line = format!("/{}", words.join(" "));
    let longest = eq_client_core::chat::MAX_TEXT;
    if line.len() > longest {
        return Err(format!(
            "a slash line is at most {longest} bytes, as the chat line is"
        ));
    }
    if line.chars().any(char::is_control) {
        return Err("a slash line takes no control characters".into());
    }
    Ok(Step::Slash(line))
}

/// Pet commands and named Group and Raid controls. Group shares its ordinary
/// actions with the Actions window, so name those buttons by window and skin
/// ID. Follow and Decline keep their separate invitation bindings.
fn slash_click(window: &str, words: &[&str]) -> Result<ClickTarget, String> {
    if window == "raid" {
        return Ok(match words {
            ["invite"] => ClickTarget::Slash("/raidinvite"),
            ["accept"] => ClickTarget::Slash("/raidaccept"),
            ["decline"] => ClickTarget::Slash("/raiddecline"),
            ["disband"] => ClickTarget::Raid(RaidClick::Disband),
            ["lock"] => ClickTarget::Raid(RaidClick::Lock(true)),
            ["unlock"] => ClickTarget::Raid(RaidClick::Lock(false)),
            ["nogroup"] => ClickTarget::Raid(RaidClick::Move(None)),
            ["makeleader"] => ClickTarget::Raid(RaidClick::MakeLeader),
            ["addlooter"] => ClickTarget::Raid(RaidClick::Looter(true)),
            ["removelooter"] => ClickTarget::Raid(RaidClick::Looter(false)),
            ["options"] => ClickTarget::Toggle("raid-options"),
            ["group", number] => ClickTarget::Raid(RaidClick::Move(Some(
                number
                    .parse::<u8>()
                    .ok()
                    .filter(|number| (1..=12).contains(number))
                    .ok_or("expected a raid group from 1 to 12")?
                    - 1,
            ))),
            _ => {
                return Err(concat!(
                    "expected invite, accept, decline, disband, lock, unlock, ",
                    "nogroup, makeleader, addlooter, removelooter, options or group and its number"
                )
                .into());
            }
        });
    }
    if window == "pet" {
        let line = format!("/pet {}", words.join(" "));
        return eq_client_core::pet::BUTTONS
            .iter()
            .map(|(_, command)| *command)
            .find(|command| *command == line)
            .map(ClickTarget::Slash)
            .ok_or_else(|| "expected a Pet Info window button, by its /pet words".into());
    }
    Ok(match words {
        ["invite"] => ClickTarget::Button("group", "InviteButton"),
        ["follow"] => ClickTarget::GroupJoin,
        ["disband"] => ClickTarget::Button("group", "DisbandButton"),
        ["decline"] => ClickTarget::Button("group", "DeclineButton"),
        _ => return Err("expected invite, follow, disband or decline".into()),
    })
}

/// A numeric click argument, with the existing target-specific parse error.
/// A task's id, which is never 0.
fn task_id(text: &str) -> Result<u32, &'static str> {
    text.parse()
        .ok()
        .filter(|id| *id != 0)
        .ok_or("expected a task id from 1")
}

fn number<T: std::str::FromStr>(text: &str, what: &str) -> Result<T, String> {
    text.parse().map_err(|_| format!("expected {what}"))
}

/// `click <target>` or `right_click <target>`: a slot, spellbook, trade or
/// bag tint button.
/// A target a right click takes: a door or a ground object is only left
/// clicked, as the scene acts on nothing else for them (checklist 6.587).
fn right_clicked(target: ClickTarget) -> Result<ClickTarget, String> {
    if matches!(
        target,
        ClickTarget::Object { .. } | ClickTarget::Door { .. }
    ) {
        Err("an object or door takes click; a right click acts only on a spawn".into())
    } else {
        Ok(target)
    }
}

/// A target that `hover` and `hold_click` take: a window's control, never
/// a thing in the scene, which a person only clicks (checklist 6.587).
fn window_control(target: ClickTarget) -> Result<ClickTarget, String> {
    if matches!(
        target,
        ClickTarget::World { .. }
            | ClickTarget::Spawn { .. }
            | ClickTarget::Object { .. }
            | ClickTarget::Door { .. }
    ) {
        Err("a spawn, object or door takes click, right_click or click_with".into())
    } else {
        Ok(target)
    }
}

/// A drop-down, or a report window's text box.
fn form_click(kind: &str, which: &str) -> Result<ClickTarget, String> {
    use ReportWindow as Report;
    Ok(match (kind, which) {
        ("dropdown", "key_filter") => ClickTarget::KeyFilter,
        ("dropdown", "bug_type") => ClickTarget::BugType,
        ("report", "bug_text") => ClickTarget::ReportBox(Report::Bug),
        ("report", "feedback_text") => ClickTarget::ReportBox(Report::Feedback),
        ("dropdown", _) => return Err("expected key_filter or bug_type".into()),
        _ => return Err("expected bug_text or feedback_text".into()),
    })
}

/// Text a chat line is searched for: not empty, and at most 120 bytes.
fn chat_text(text: &str) -> Result<&str, String> {
    if text.trim().is_empty() {
        Err("expected text to look for in chat".into())
    } else if text.len() > 120 {
        Err("chat text to look for is limited to 120 bytes".into())
    } else {
        Ok(text)
    }
}

/// An inventory slot button: `slot` by its protocol number, `pack` by a
/// carried pack slot from 1 to 8, and `bag` by that pack and a cell from 1 to
/// 10 in the bag there.
fn slot(kind: &str, numbers: &[&str]) -> Result<ClickTarget, String> {
    let place = |pack: &str, cell: Option<&str>| {
        let pack = number::<i64>(pack, "a pack number from 1 to 8")?;
        let cell = cell
            .map(|cell| number::<i64>(cell, "a bag cell number from 1 to 10"))
            .transpose()?;
        crate::language::Place::numbered(pack, cell)
            .map(crate::language::Place::slot)
            .map_err(str::to_owned)
    };
    Ok(ClickTarget::Slot(match (kind, numbers) {
        ("slot", [slot]) => number(slot, "a slot number")?,
        ("pack", [pack]) => place(pack, None)?,
        ("bag", [pack, cell]) => place(pack, Some(cell))?,
        ("slot", _) => return Err("expected a slot number".into()),
        ("pack", _) => return Err("expected a pack number from 1 to 8".into()),
        _ => return Err("expected a pack number and a bag cell number".into()),
    }))
}

fn health_click(words: &[&str]) -> Result<ClickTarget, String> {
    let member = match words {
        ["player_name" | "player_bar"] => None,
        ["group_name" | "group_bar", row] => Some(
            row.parse::<u8>()
                .ok()
                .filter(|n| (1..=5).contains(n))
                .ok_or("expected a group place from 1 to 5")?
                - 1,
        ),
        _ => return Err("only a group gauge takes a member number".into()),
    };
    Ok(ClickTarget::Health {
        member,
        name: words[0].ends_with("_name"),
    })
}

fn parse_click(words: &[&str]) -> Result<ClickTarget, String> {
    if let Some(training) = training_click(words)? {
        return Ok(ClickTarget::Training(training));
    }
    match words {
        [
            "player_name" | "player_bar" | "group_name" | "group_bar",
            ..,
        ] => health_click(words),
        _ => control_click(words),
    }
}

fn control_click(words: &[&str]) -> Result<ClickTarget, String> {
    Ok(match words {
        [kind @ ("slot" | "pack" | "bag"), numbers @ ..] => slot(kind, numbers)?,
        ["scribe"] => ClickTarget::Scribe,
        ["store"] => ClickTarget::Store,
        ["destroy"] => ClickTarget::Destroy,
        ["drop"] => ClickTarget::Drop,
        ["book", row] => ClickTarget::BookRow(number(row, "a book row number")?),
        ["loot", place] => {
            ClickTarget::Trade(TradeClick::Take(number(place, "a place on the corpse")?))
        }
        ["loot_all"] => ClickTarget::Trade(TradeClick::TakeAll),
        ["loot_done"] => ClickTarget::Trade(TradeClick::EndLoot),
        ["buy", slot] => ClickTarget::Trade(TradeClick::Buy(number(slot, "a merchant slot")?)),
        ["sell", slot] => ClickTarget::Trade(TradeClick::Sell(number(slot, "an inventory slot")?)),
        ["shop_done"] => ClickTarget::Trade(TradeClick::EndShop),
        ["merchant_row", slot] => {
            ClickTarget::Trade(TradeClick::Choose(number(slot, "a merchant slot")?))
        }
        ["buy_chosen"] => ClickTarget::Trade(TradeClick::BuyChosen),
        ["sell_chosen"] => ClickTarget::Trade(TradeClick::SellChosen),
        ["give"] => ClickTarget::Give,
        ["character", number] => character(number)?,
        ["enter_world"] => ClickTarget::CharacterList(CharacterClick::Enter),
        ["chat_tab", tab] => chat_tab(tab)?,
        ["quit_game"] => ClickTarget::CharacterList(CharacterClick::Quit),
        [
            "actions" | "window" | "close_box" | "done" | "button" | "minimize_box" | "scroll_up"
            | "scroll_down",
            ..,
        ] => window_click(words)?,
        [window @ ("pet" | "group" | "raid"), words @ ..] => slash_click(window, words)?,
        ["raid_row", list @ ("grouped" | "ungrouped"), row] => {
            ClickTarget::RaidRow(*list == "grouped", ordinal(row, "a row")?)
        }
        ["raid_row", "notes", row] => ClickTarget::RaidNotesRow(ordinal(row, "a row")?),
        [window @ ("buff" | "song"), button] => ClickTarget::Buff(
            *window == "buff",
            u32::try_from(ordinal(button, "a button")?).map_err(|_| "button out of range")?,
        ),
        ["filter", name] => ClickTarget::Filter(filter_row(name)?),
        ["option", name] => ClickTarget::Option(
            eq_client_core::options::Toggle::all()
                .find(|toggle| toggle.key() == *name)
                .ok_or("expected an option, by its name in a file")?,
        ),
        ["attack"] => ClickTarget::Attack,
        [list, row] if LISTS.contains(list) => list_row(list, ordinal(row, "a row")?),
        ["track"] => ClickTarget::Track,
        ["answer", answer @ ("yes" | "no")] => ClickTarget::Answer(*answer == "yes"),
        ["page", way @ ("next" | "back")] => ClickTarget::Page(*way == "next"),
        ["combine", slot] => ClickTarget::Combine(number(slot, "a pack slot number")?),
        ["map", "end_find"] => ClickTarget::MapEndFind,
        ["map", action] => ClickTarget::Map(map_button(action)?),
        ["map_walk", to @ ("selected" | "landmark")] => ClickTarget::MapWalk(*to == "landmark"),
        ["map_search", "zones"] | ["map_travel", ..] => ClickTarget::MapTravel(map_travel(words)?),
        [kind, ..] if kind.starts_with("map_") => ClickTarget::MapControl(map_control(words)?),
        ["slider", name, percent] => ClickTarget::Slider(
            slider(name)?,
            percent
                .parse::<u8>()
                .ok()
                .filter(|percent| *percent <= 100)
                .ok_or_else(|| String::from("expected a percentage from 0 to 100"))?,
        ),
        ["dropdown" | "report", which] => form_click(words[0], which)?,
        ["choice", choice] => ClickTarget::Choice(ordinal(choice, "a choice")?),
        ["tab", tab] => ClickTarget::Tab(ordinal(tab, "a tab")?),
        ["ability", page, place] => ClickTarget::Ability(
            match *page {
                "combat" => AbilityPage::Combat,
                "abilities" => AbilityPage::Abilities,
                _ => return Err("expected combat or abilities".into()),
            },
            ordinal(place, "an ability button")?,
        ),
        ["coins", place, coin] => ClickTarget::Coins(coin_place(place)?, coin_kind(coin)?),
        ["pick", button] => ClickTarget::Pick(pick_button(button)?),
        ["tint", slot] => ClickTarget::Tint(number(slot, "a bag slot")?, None),
        ["tint", slot, color] => ClickTarget::Tint(
            number(slot, "a bag slot")?,
            Some(number(color, "a palette color")?),
        ),
        ["memorize", gem] => ClickTarget::MemorizeGem(gem_number(gem)?),
        ["spell_gem", gem] => ClickTarget::SpellGem(gem_number(gem)?),
        ["hot_button", number] => ClickTarget::HotButton(hot_button(number)?),
        ["book_place", place] => ClickTarget::BookPlace(
            place
                .parse::<u8>()
                .ok()
                .filter(|place| usize::from(*place) < eq_client_core::BOOK_PLACES)
                .ok_or_else(|| String::from("expected a book place from 0 to 15"))?,
        ),
        ["book_page", way @ ("next" | "back")] => ClickTarget::BookPage(*way == "next"),
        ["book_edit", action] => ClickTarget::BookEdit(book_edit(action)?),
        ["world" | "spawn" | "object" | "door", ..] => world_target(words)?,
        _ => return Err("unknown or malformed step".into()),
    })
}

/// Window toggles and controls, including the aliases for the Actions window.
fn window_click(words: &[&str]) -> Result<ClickTarget, String> {
    Ok(match words {
        ["actions"] | ["window", "actions"] => ClickTarget::ActionsWindow,
        // The first hotbar's saved layout key is historically "actions".
        ["window", "hotbar"] => ClickTarget::Toggle("actions"),
        ["actions", control] => ClickTarget::Button(
            "actions-window",
            match *control {
                "main" => "ActionsMainPage",
                "abilities" => "ActionsAbilitiesPage",
                "combat" => "ActionsCombatPage",
                "socials" => "ActionsSocialsPage",
                "end_find" => "AMP_EndFindButton",
                _ => return Err("expected main, abilities, combat, socials or end_find".into()),
            },
        ),
        ["window", key] => ClickTarget::Toggle(window_key(key)?),
        ["close_box", key] => ClickTarget::TitleBox(window_key(key)?, true),
        ["done", key] => ClickTarget::Done(window_key(key)?),
        ["button", "actions", id] if id.starts_with("Social_") => {
            let name = match *id {
                "Social_Left" => "ASP_SocialPageLeftButton",
                "Social_Right" => "ASP_SocialPageRightButton",
                _ => {
                    let n = id["Social_".len()..]
                        .parse::<u8>()
                        .ok()
                        .filter(|n| (1..=12).contains(n))
                        .ok_or("expected Social_1 through Social_12")?;
                    screen_id(&format!("ASP_SocialButton{n}"))?
                }
            };
            ClickTarget::Button("actions-window", name)
        }
        ["button", key, id] => ClickTarget::Button(window_key(key)?, screen_id(id)?),
        ["minimize_box", key] => ClickTarget::TitleBox(window_key(key)?, false),
        ["scroll_up", key] => ClickTarget::Scroll(window_key(key)?, true),
        ["scroll_down", key] => ClickTarget::Scroll(window_key(key)?, false),
        _ => return Err("unknown or malformed step".into()),
    })
}

/// A thing in the world by the ids `report()` gives (checklist 6.587).
fn world_target(words: &[&str]) -> Result<ClickTarget, String> {
    let admission = |word: &str| word.parse().map_err(|_| "expected an admission ID");
    Ok(match words {
        ["world", reported, x, y] => ClickTarget::World {
            admission: admission(reported)?,
            x: x.parse().map_err(|_| "expected logical window x")?,
            y: y.parse().map_err(|_| "expected logical window y")?,
        },
        ["spawn", reported, id, revision] => ClickTarget::Spawn {
            admission: admission(reported)?,
            id: id.parse().map_err(|_| "expected a spawn ID")?,
            revision: revision.parse().map_err(|_| "expected a spawn revision")?,
        },
        ["object", reported, drop_id] => ClickTarget::Object {
            admission: admission(reported)?,
            drop_id: drop_id.parse().map_err(|_| "expected a drop ID")?,
        },
        ["door", reported, id] => ClickTarget::Door {
            admission: admission(reported)?,
            id: id.parse().map_err(|_| "expected a door ID")?,
        },
        _ => return Err("unknown or malformed step".into()),
    })
}

/// A spellbook ordering or deletion button by its word.
fn book_edit(word: &str) -> Result<BookEdit, String> {
    Ok(match word {
        "earlier" => BookEdit::Earlier,
        "later" => BookEdit::Later,
        "delete" => BookEdit::Delete,
        "confirm" => BookEdit::Confirm,
        "cancel" => BookEdit::Cancel,
        _ => return Err("book_edit takes earlier, later, delete, confirm or cancel".into()),
    })
}

/// Training row/subject selection and the ordinary Train/Done buttons.
/// Unrecognized shapes retain the general click parser's existing fallback.
fn training_click(words: &[&str]) -> Result<Option<TrainingClick>, String> {
    Ok(Some(match words {
        ["training", row] => TrainingClick::Row(ordinal(row, "a row")?),
        ["training_skill", skill] => {
            let id = skill
                .parse::<u32>()
                .ok()
                .filter(|id| *id < eq_client_core::training::SKILLS)
                .or_else(|| {
                    (0..eq_client_core::training::SKILLS).find(|id| {
                        eq_client_core::skills::name(*id)
                            .is_some_and(|name| name.eq_ignore_ascii_case(skill))
                    })
                });
            TrainingClick::Skill(
                id.ok_or("expected an ordinary skill ID (0..99) or canonical skill name")?,
            )
        }
        ["training_language", id] => {
            let id: u8 = id.parse().map_err(|_| "expected a language ID (0..25)")?;
            if id >= eq_client_core::training::LANGUAGES {
                return Err("expected a language ID (0..25)".into());
            }
            TrainingClick::Language(id)
        }
        ["train"] => TrainingClick::Train,
        ["training_done"] => TrainingClick::Done,
        _ => return Ok(None),
    }))
}

/// One of the chat window's tabs, by its label in any case.
fn chat_tab(label: &str) -> Result<ClickTarget, String> {
    eq_client_core::chat::ChatTab::ALL
        .into_iter()
        .find(|tab| tab.label().eq_ignore_ascii_case(label))
        .map(ClickTarget::ChatTab)
        .ok_or_else(|| String::from("expected a chat tab by its label"))
}

/// The lists [`list_row`] reads a row of, by their click words.
const LISTS: [&str; 5] = [
    "tracking",
    "skill_select",
    "task_offer",
    "journal",
    "journal_done",
];

/// A row of a window's list, by the list's click word, one of [`LISTS`].
fn list_row(list: &str, row: usize) -> ClickTarget {
    match list {
        "tracking" => ClickTarget::TrackRow(row),
        "skill_select" => ClickTarget::SkillRow(row),
        "task_offer" => ClickTarget::TaskRow(TaskList::Offered, row),
        "journal" => ClickTarget::TaskRow(TaskList::Held, row),
        _ => ClickTarget::TaskRow(TaskList::Finished, row),
    }
}

/// A character's button of the skin's character list, from 1 to 8.
fn character(number: &str) -> Result<ClickTarget, String> {
    number
        .parse::<u8>()
        .ok()
        .filter(|number| (1..=8).contains(number))
        .map(|number| ClickTarget::CharacterList(CharacterClick::Slot(number - 1)))
        .ok_or_else(|| String::from("expected a character from 1 to 8"))
}

/// A spell gem a script names, from 1 to 8, as a gem from zero.
fn gem_number(gem: &str) -> Result<u8, String> {
    gem.parse::<u8>()
        .ok()
        .filter(|gem| (1..=8).contains(gem))
        .map(|gem| gem - 1)
        .ok_or_else(|| String::from("expected a gem from 1 to 8"))
}

/// A hotbutton a script names, from 1 to 10 as its keys are, as a slot from
/// zero.
fn hot_button(number: &str) -> Result<usize, String> {
    number
        .parse::<usize>()
        .ok()
        .filter(|number| (1..=eq_client_core::hotbar::SLOTS).contains(number))
        .map(|number| number - 1)
        .ok_or_else(|| String::from("expected a hotbutton from 1 to 10"))
}

/// The slider a script names: an Options window setting's, or the
/// quantity window's.
fn slider(name: &str) -> Result<SliderClick, String> {
    if name == "quantity" {
        return Ok(SliderClick::Quantity);
    }
    eq_client_core::options::Level::ALL
        .into_iter()
        .find(|level| level.key() == name)
        .map(SliderClick::Level)
        .ok_or_else(|| "expected an Options slider key or quantity".into())
}

/// The quantity picker's control a script names.
fn pick_button(name: &str) -> Result<PickButton, String> {
    Ok(match name {
        "less" => PickButton::Less,
        "more" => PickButton::More,
        "min" => PickButton::Min,
        "max" => PickButton::Max,
        "confirm" => PickButton::Confirm,
        "cancel" => PickButton::Cancel,
        "amount" => PickButton::Amount,
        _ => return Err("expected less, more, min, max, confirm, cancel or amount".into()),
    })
}

/// A coin box's place: `purse`, `bank` or `give`.
fn coin_place(word: &str) -> Result<eq_client_core::money::CoinPlace, String> {
    use eq_client_core::money::CoinPlace;
    Ok(match word {
        "purse" => CoinPlace::Purse,
        "bank" => CoinPlace::Bank,
        "give" => CoinPlace::Trade,
        _ => return Err("expected purse, bank or give".into()),
    })
}

/// The place on the map that shows these world coordinates.
fn map_spot(x: &str, y: &str) -> Result<ClickTarget, String> {
    let at = |word| number(word, "map_spot X Y in whole units");
    Ok(ClickTarget::MapSpot(at(x)?, at(y)?))
}

/// A place counted from one, as a script names it, from zero.
/// The map toolbar's button a script names.
fn map_layer(layer: &str, state: &str) -> Result<ClickTarget, String> {
    let number = match layer {
        "1" => 1,
        "2" => 2,
        "3" => 3,
        _ => return Err("expected a map toolbar layer from 1 to 3".into()),
    };
    match state {
        "visible" | "hidden" => Ok(ClickTarget::MapVisibility(number, state == "visible")),
        "active" => Ok(ClickTarget::Map(MapButton::ActiveLayer(number))),
        _ => Err("expected visible, hidden or active".into()),
    }
}

fn map_button(action: &str) -> Result<MapButton, String> {
    Ok(match action {
        "toolbar" => MapButton::Toolbar,
        "zoom_in" => MapButton::ZoomIn,
        "zoom_out" => MapButton::ZoomOut,
        "reset" => MapButton::Reset,
        "labels" => MapButton::Labels,
        "up" => MapButton::Pan(0, -1),
        "down" => MapButton::Pan(0, 1),
        "left" => MapButton::Pan(-1, 0),
        "right" => MapButton::Pan(1, 0),
        "add_label" => MapButton::AddLabel,
        "edit_label" => MapButton::EditLabel,
        "move_label" => MapButton::MoveLabelToMe,
        "remove_label" => MapButton::RemoveLabel,
        "save_map" => MapButton::SaveMap,
        _ => {
            return Err(
                "expected toolbar, zoom_in, zoom_out, reset, labels, up, down, left, right, \
                 add_label, edit_label, move_label, remove_label or save_map"
                    .into(),
            );
        }
    })
}

fn ordinal(word: &str, what: &str) -> Result<usize, String> {
    word.parse::<usize>()
        .ok()
        .and_then(|place| place.checked_sub(1))
        .ok_or_else(|| format!("expected {what} counted from 1"))
}

/// A coin box's kind: `platinum`, `gold`, `silver` or `copper`.
fn coin_kind(word: &str) -> Result<eq_client_core::money::Coin, String> {
    use eq_client_core::money::Coin;
    Ok(match word {
        "platinum" => Coin::Platinum,
        "gold" => Coin::Gold,
        "silver" => Coin::Silver,
        "copper" => Coin::Copper,
        _ => return Err("expected platinum, gold, silver or copper".into()),
    })
}

/// `gm <line>`: a `#` line without its `#`, as a user types it.
fn parse_gm(words: &[&str]) -> Result<Step, String> {
    gm_command(words).map(Step::Gm)
}

/// The `gm` line whose local-test helper runs on a local test session: a
/// bare `depop` removes the reconciled NPC selection through the session's
/// fixture path. Anywhere else, and every other line, goes as a typed `#`
/// line would (approved plan 6.584).
pub fn gm_fixture(command: &str) -> bool {
    command.trim() == "depop"
}

/// Any line a user could type after `#`, with the chat line's own limits as
/// a slash line has them: no control characters, and no longer than the chat
/// line takes with its `#`. The server decides what the line does (6.584).
///
/// # Errors
/// Says what the line lacks or may not hold.
pub fn gm_command(words: &[&str]) -> Result<String, String> {
    let Some(first) = words.first() else {
        return Err("gm takes a command".into());
    };
    if first.starts_with('#') {
        return Err("gm takes a command without its leading #".into());
    }
    let text = words.join(" ");
    let longest = eq_client_core::chat::MAX_TEXT;
    if text.len() + 1 > longest {
        return Err(format!(
            "a gm line is at most {longest} bytes with its #, as the chat line is"
        ));
    }
    if text.chars().any(char::is_control) {
        return Err("a gm line takes no control characters".into());
    }
    Ok(text)
}

/// The windows a script may name, by the keys the client's window registry
/// gives them and in its order. The client holds the two lists equal.
pub const WINDOW_KEYS: [&str; 69] = [
    "status",
    "target",
    "player",
    "spells",
    "actions",
    "cast-bar",
    "breath",
    "effects",
    "short-effects",
    "chat",
    "inventory",
    "bank",
    "spellbook",
    "item",
    "loot",
    "merchant",
    "give",
    "trade",
    "quantity",
    "actions-window",
    "pet-info",
    "group",
    "raid",
    "raid-options",
    "guild",
    "bazaar",
    "friends",
    "options",
    "advanced_display",
    "load_skin",
    "training",
    "tracking",
    "skill-select",
    "skills",
    "combat-abilities",
    "alternate-advancement",
    "adventure-merchant",
    "leadership",
    "confirmation",
    "server-dialog",
    "player-inspection",
    "task-offer",
    "quest-journal",
    "note",
    "bug-report",
    "feedback",
    "social-edit",
    "book",
    "world-container",
    "map",
    "map-toolbar",
    "edit-label",
    "color-picker",
    "alarm",
    "story",
    "help",
    "tip-of-the-day",
    "player-notes",
    "music-player",
    "file-selection",
    "text-entry",
    "bandolier",
    "compass",
    "selector",
    "character-select",
    "scripts",
    "runbook",
    "action-progress",
    "target-of-target",
];

/// Whether a script may name this window: one of [`WINDOW_KEYS`], or a
/// detached chat group, `chat-group-1` up to one for each chat tab.
#[must_use]
pub fn names_window(name: &str) -> bool {
    if let Some(slot) = name.strip_prefix("chat-group-") {
        let limit = eq_client_core::chat::ChatTab::ALL.len();
        return slot
            .parse::<u8>()
            .is_ok_and(|slot| slot != 0 && usize::from(slot) <= limit);
    }
    WINDOW_KEYS.contains(&name)
}

/// A window's key, such as `skills`, as the window registry spells it.
fn window_key(key: &str) -> Result<&'static str, String> {
    WINDOW_KEYS
        .into_iter()
        .find(|name| *name == key)
        .ok_or_else(|| "expected a window, by its key such as skills".into())
}

/// A control of the map's zone picker.
fn map_travel(words: &[&str]) -> Result<MapTravel, String> {
    Ok(match words {
        ["map_search", "zones"] => MapTravel::Search,
        ["map_travel", "toggle"] => MapTravel::Toggle,
        ["map_travel", "start"] => MapTravel::Start,
        ["map_travel", "zone", zone] => MapTravel::Zone(
            eq_client_core::zones::number(&zone_name(zone)?)
                .ok_or_else(|| format!("no zone is named {zone}"))?,
        ),
        _ => return Err("expected map_travel toggle|start|zone SHORTNAME".into()),
    })
}

/// One of the map's own controls by its words (checklist 6.589).
fn map_control(words: &[&str]) -> Result<MapControl, String> {
    Ok(match words {
        ["map_search", "names"] => MapControl::Search(false),
        ["map_search", "landmark"] => MapControl::Search(true),
        ["map_watch", "clear"] => MapControl::ClearSearch,
        ["map_watch", "track"] => MapControl::Track,
        ["map_watch", "track_selected"] => MapControl::TrackSelected,
        ["map_watch", "list"] => MapControl::WatchList,
        ["map_pack", id] if !id.is_empty() && id.len() <= 255
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) =>
            MapControl::Pack(keep_map_name((*id).to_owned())),
        ["map_watch", "remove", name @ ..] => MapControl::RemoveWatch(shown_name(name)?),
        ["map_marker", admission, id, revision] => MapControl::Marker {
            admission: admission.parse().map_err(|_| "expected an admission ID")?,
            id: id.parse().map_err(|_| "expected a spawn ID")?,
            revision: revision.parse().map_err(|_| "expected a spawn revision")?,
        },
        ["map_inspector", "clear"] => MapControl::ClearInspector,
        ["map_target"] => MapControl::Target,
        ["map_landmarks", "toggle"] => MapControl::Landmarks,
        ["map_landmarks", "save"] => MapControl::SaveLandmark,
        ["map_landmarks", "remove"] => MapControl::RemoveLandmark,
        ["map_landmarks", "locate", name @ ..] => MapControl::Locate(shown_name(name)?),
        ["map_style", "less"] => MapControl::Less,
        ["map_style", "more"] => MapControl::More,
        ["map_style", "style"] => MapControl::Style,
        ["map_style", "lock"] => MapControl::Lock,
        ["map_style", "outlines"] => MapControl::Outlines,
        _ => return Err(concat!(
            "expected map_search names|landmark|zones, map_watch clear|track|track_selected|list|remove NAME, ",
            "map_pack ID, map_marker ADMISSION ID REVISION, map_inspector clear, map_target, ",
            "map_walk selected|landmark, ",
            "map_landmarks toggle|save|remove|locate NAME, or map_style less|more|style|lock|outlines"
        ).into()),
    })
}

/// A name a map row shows, as a script gives it in words joined by single
/// spaces: printable, 1 to 64 bytes. Kept for the run, once per name, as
/// [`screen_id`] keeps its names.
fn shown_name(words: &[&str]) -> Result<&'static str, String> {
    let name = words.join(" ");
    if name.is_empty() || name.len() > 64 || name.chars().any(char::is_control) {
        return Err("expected a name as the map shows it, up to 64 bytes".into());
    }
    Ok(keep_map_name(name))
}

// A pack ID can be longer than a watch name. Both identify existing controls.
fn keep_map_name(name: String) -> &'static str {
    static NAMES: std::sync::Mutex<std::collections::BTreeSet<&'static str>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    let mut names = eq_client_core::locks::lock(&NAMES);
    if let Some(kept) = names.get(name.as_str()) {
        return kept;
    }
    let kept: &'static str = Box::leak(name.into_boxed_str());
    names.insert(kept);
    kept
}

/// A skin button's `ScreenID` as a script names it: letters, digits and
/// underscores. Kept for the run, once per name; a script holds at most
/// `MAX_STEPS` steps, so few are ever kept.
fn screen_id(id: &str) -> Result<&'static str, String> {
    static NAMES: std::sync::Mutex<std::collections::BTreeSet<&'static str>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err("expected a button, by its ScreenID in the skin's file".into());
    }
    let mut names = eq_client_core::locks::lock(&NAMES);
    if let Some(name) = names.get(id) {
        return Ok(name);
    }
    let name: &'static str = Box::leak(id.into());
    names.insert(name);
    Ok(name)
}

/// `chat <say|ooc|shout|auction|group|guild|raid> <words>` or `chat tell
/// <Name> <words>`: a line as a player types it, in printable ASCII. Words
/// starting with `#` go as typing them would (6.584).
fn parse_chat(words: &[&str]) -> Result<Step, String> {
    use eq_client_core::OutboundChat;
    let usage = || {
        String::from(concat!(
            "chat takes say, ooc, shout, auction, group, guild or raid and words, ",
            "or tell, a name and words"
        ))
    };
    let text = |words: &[&str]| {
        let text = words.join(" ");
        (!text.is_empty() && text.chars().all(|c| c.is_ascii_graphic() || c == ' '))
            .then_some(text)
            .ok_or_else(usage)
    };
    let [channel, rest @ ..] = words else {
        return Err(usage());
    };
    Ok(Step::Chat(match *channel {
        "say" => OutboundChat::Say(text(rest)?),
        "ooc" => OutboundChat::Ooc(text(rest)?),
        "shout" => OutboundChat::Shout(text(rest)?),
        "auction" => OutboundChat::Auction(text(rest)?),
        "group" => OutboundChat::Group(text(rest)?),
        "guild" => OutboundChat::Guild(text(rest)?),
        "raid" => OutboundChat::Raid(text(rest)?),
        "tell" => match rest {
            [name, words @ ..] if name.chars().all(|c| c.is_ascii_alphabetic()) => {
                OutboundChat::Tell {
                    recipient: (*name).to_owned(),
                    message: text(words)?,
                }
            }
            _ => return Err(usage()),
        },
        _ => return Err(usage()),
    }))
}

/// `create <Name> <race> <class> <gender> <deity> <start zone> <stat for free points>`,
/// and `create_refused` with the same words.
fn parse_create(arguments: &[&str]) -> Result<eq_client_core::creation::NewCharacter, String> {
    let [name, race, class, gender, deity, zone, primary] = arguments else {
        return Err("create takes a name and six numbers".into());
    };
    let value = |text: &str| {
        text.parse::<u32>()
            .map_err(|_| String::from("expected a number"))
    };
    let character = eq_client_core::creation::NewCharacter::with_points_in(
        *name,
        (value(race)?, value(class)?, value(gender)?),
        (value(deity)?, value(zone)?),
        usize::try_from(value(primary)?).map_err(|_| String::from("bad stat"))?,
    )
    .map_err(|error| error.to_string())?;
    character.validate().map_err(|error| error.to_string())?;
    Ok(character)
}

/// The modifier keys a modified click holds: Shift, Ctrl and Alt only, each
/// at most once.
fn modifiers(text: &str) -> Result<Vec<KeyCode>, String> {
    let keys = keys_from(text).ok_or("unknown key")?;
    let modifier = |key: &KeyCode| {
        matches!(
            key,
            KeyCode::ShiftLeft | KeyCode::ControlLeft | KeyCode::AltLeft
        )
    };
    let mut seen = Vec::new();
    for key in keys {
        if !modifier(&key) || seen.contains(&key) {
            return Err("click_with keys must be shift, ctrl or alt, each once".into());
        }
        seen.push(key);
    }
    Ok(seen)
}

fn keys_from(text: &str) -> Option<Vec<KeyCode>> {
    text.split('+').map(key).collect()
}

const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
];
const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];
/// The keypad's digits, from 0, as Num Lock on types them.
const NUMPAD: [KeyCode; 10] = [
    KeyCode::Numpad0,
    KeyCode::Numpad1,
    KeyCode::Numpad2,
    KeyCode::Numpad3,
    KeyCode::Numpad4,
    KeyCode::Numpad5,
    KeyCode::Numpad6,
    KeyCode::Numpad7,
    KeyCode::Numpad8,
    KeyCode::Numpad9,
];
const FUNCTIONS: [KeyCode; 12] = [
    KeyCode::F1,
    KeyCode::F2,
    KeyCode::F3,
    KeyCode::F4,
    KeyCode::F5,
    KeyCode::F6,
    KeyCode::F7,
    KeyCode::F8,
    KeyCode::F9,
    KeyCode::F10,
    KeyCode::F11,
    KeyCode::F12,
];
const FUNCTION_KEYS: [Key; 12] = [
    Key::F1,
    Key::F2,
    Key::F3,
    Key::F4,
    Key::F5,
    Key::F6,
    Key::F7,
    Key::F8,
    Key::F9,
    Key::F10,
    Key::F11,
    Key::F12,
];

fn key(name: &str) -> Option<KeyCode> {
    let upper = name.to_ascii_uppercase();
    let bytes = upper.as_bytes();
    match upper.as_str() {
        "SPACE" => Some(KeyCode::Space),
        "ESCAPE" => Some(KeyCode::Escape),
        "ENTER" => Some(KeyCode::Enter),
        "BACKSPACE" => Some(KeyCode::Backspace),
        "DELETE" => Some(KeyCode::Delete),
        "TAB" => Some(KeyCode::Tab),
        "SLASH" => Some(KeyCode::Slash),
        "UP" => Some(KeyCode::ArrowUp),
        "DOWN" => Some(KeyCode::ArrowDown),
        "LEFT" => Some(KeyCode::ArrowLeft),
        "RIGHT" => Some(KeyCode::ArrowRight),
        "SHIFT" => Some(KeyCode::ShiftLeft),
        "NUMLOCK" => Some(KeyCode::NumLock),
        "INSERT" => Some(KeyCode::Insert),
        "HOME" => Some(KeyCode::Home),
        "END" => Some(KeyCode::End),
        "PAGEUP" => Some(KeyCode::PageUp),
        "PAGEDOWN" => Some(KeyCode::PageDown),
        "NUMPAD_ADD" => Some(KeyCode::NumpadAdd),
        "NUMPAD_SUBTRACT" => Some(KeyCode::NumpadSubtract),
        "NUMPAD_MULTIPLY" => Some(KeyCode::NumpadMultiply),
        "NUMPAD_DIVIDE" => Some(KeyCode::NumpadDivide),
        "NUMPAD_DECIMAL" => Some(KeyCode::NumpadDecimal),
        "NUMPAD_ENTER" => Some(KeyCode::NumpadEnter),
        "CTRL" => Some(KeyCode::ControlLeft),
        "ALT" => Some(KeyCode::AltLeft),
        _ if bytes.len() == 1 && bytes[0].is_ascii_uppercase() => {
            Some(LETTERS[usize::from(bytes[0] - b'A')])
        }
        _ if bytes.len() == 1 && bytes[0].is_ascii_digit() => {
            Some(DIGITS[usize::from(bytes[0] - b'0')])
        }
        _ => upper
            .strip_prefix('F')
            .and_then(|number| number.parse::<usize>().ok())
            .and_then(|number| FUNCTIONS.get(number.checked_sub(1)?).copied())
            .or_else(|| match upper.strip_prefix("NUMPAD")?.as_bytes() {
                [digit @ b'0'..=b'9'] => Some(NUMPAD[usize::from(digit - b'0')]),
                _ => None,
            }),
    }
}

/// What a key on a US keyboard means and types, as the window reports it
/// with the key's press: the logical key, and the text it types, which
/// Shift makes upper case and Ctrl or Alt makes none.
pub fn typed(key: KeyCode, shift: bool, chorded: bool) -> (Key, Option<String>) {
    let character = |text: String| {
        (
            Key::Character(text.as_str().into()),
            (!chorded).then_some(text),
        )
    };
    if let Some(index) = LETTERS.iter().position(|letter| *letter == key) {
        let letter = char::from(b'a' + u8::try_from(index).unwrap_or_default());
        let letter = if shift {
            letter.to_ascii_uppercase()
        } else {
            letter
        };
        return character(letter.to_string());
    }
    if let Some(index) = DIGITS.iter().position(|digit| *digit == key) {
        return character(index.to_string());
    }
    if let Some(index) = NUMPAD.iter().position(|digit| *digit == key) {
        return character(index.to_string());
    }
    if let Some(index) = FUNCTIONS.iter().position(|function| *function == key) {
        return (FUNCTION_KEYS[index].clone(), None);
    }
    match key {
        KeyCode::Slash if shift => character("?".to_owned()),
        KeyCode::Slash | KeyCode::NumpadDivide => character("/".to_owned()),
        KeyCode::Space => (Key::Space, (!chorded).then(|| " ".to_owned())),
        KeyCode::Escape => (Key::Escape, None),
        KeyCode::Enter | KeyCode::NumpadEnter => (Key::Enter, None),
        KeyCode::Backspace => (Key::Backspace, None),
        KeyCode::Delete => (Key::Delete, None),
        KeyCode::Tab => (Key::Tab, None),
        KeyCode::ArrowUp => (Key::ArrowUp, None),
        KeyCode::ArrowDown => (Key::ArrowDown, None),
        KeyCode::ArrowLeft => (Key::ArrowLeft, None),
        KeyCode::ArrowRight => (Key::ArrowRight, None),
        KeyCode::NumpadAdd => character("+".to_owned()),
        KeyCode::NumpadSubtract => character("-".to_owned()),
        KeyCode::NumpadMultiply => character("*".to_owned()),
        KeyCode::NumpadDecimal => character(".".to_owned()),
        KeyCode::NumLock => (Key::NumLock, None),
        KeyCode::Insert => (Key::Insert, None),
        KeyCode::Home => (Key::Home, None),
        KeyCode::End => (Key::End, None),
        KeyCode::PageUp => (Key::PageUp, None),
        KeyCode::PageDown => (Key::PageDown, None),
        KeyCode::ShiftLeft => (Key::Shift, None),
        KeyCode::ControlLeft => (Key::Control, None),
        KeyCode::AltLeft => (Key::Alt, None),
        _ => (Key::Unidentified(NativeKey::Unidentified), None),
    }
}

fn millis(value: &str, limit: Duration) -> Result<Duration, String> {
    value
        .parse::<u64>()
        .ok()
        .map(Duration::from_millis)
        .filter(|duration| *duration <= limit)
        .ok_or_else(|| format!("expected milliseconds up to {}", limit.as_millis()))
}

fn resize(window: &str, edge: &str, dx: &str, dy: &str) -> Result<Step, String> {
    if !names_window(window) {
        return Err(format!("no window is named {window}"));
    }
    let edges = match edge {
        "left" => (-1, 0),
        "right" => (1, 0),
        "top" => (0, -1),
        "bottom" => (0, 1),
        "top_left" => (-1, -1),
        "top_right" => (1, -1),
        "bottom_left" => (-1, 1),
        "bottom_right" => (1, 1),
        _ => return Err("expected a window edge or corner such as right or bottom_left".into()),
    };
    let delta = bevy_math::Vec2::new(
        bounded_number(dx, -10_000.0, 10_000.0)?,
        bounded_number(dy, -10_000.0, 10_000.0)?,
    );
    if delta == bevy_math::Vec2::ZERO
        || (edges.0 == 0 && delta.x != 0.0)
        || (edges.1 == 0 && delta.y != 0.0)
    {
        return Err("the drag must move only the selected edges".into());
    }
    Ok(Step::Resize(window.into(), edges, delta))
}

fn bounded_number(value: &str, low: f32, high: f32) -> Result<f32, String> {
    value
        .parse::<f32>()
        .ok()
        .filter(|value| (low..=high).contains(value))
        .ok_or_else(|| format!("expected a number from {low} to {high}"))
}

fn zone_name(zone: &str) -> Result<String, String> {
    if zone.is_empty()
        || zone.len() > 128
        || !zone.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("expected a destination zone short name".into());
    }
    Ok(zone.to_ascii_lowercase())
}

fn parse_travel(zone: &str, args: &[&str]) -> Result<Step, String> {
    let zone = zone_name(zone)?;
    let (place, time) = match args {
        [time] => (None, *time),
        [x, y, z, range, time] => {
            let at = |text: &str| bounded_number(text, -1_000_000.0, 1_000_000.0);
            let place = ([at(x)?, at(y)?, at(z)?], bounded_number(range, 1.0, 200.0)?);
            (Some(place), *time)
        }
        _ => {
            return Err(
                "expected a destination zone and timeout, optionally with x, y, z and range".into(),
            );
        }
    };
    Ok(Step::Travel {
        zone,
        place,
        timeout: millis(time, MAX_JOURNEY)?,
    })
}

fn parse_crossing(zone: &str, args: &[&str]) -> Result<Step, String> {
    let zone = zone_name(zone)?;
    let (exit, time) =
        match args {
            [time] => (None, *time),
            [reference, range, time] => {
                let reference = reference
                    .parse()
                    .map_err(|_| "expected a source zone-line reference")?;
                let exit = PlaceDestination::ExitReference(reference);
                (Some((exit, bounded_number(range, 1.0, 200.0)?)), *time)
            }
            _ => return Err(
                "expected a destination and timeout, optionally with source reference and range"
                    .into(),
            ),
        };
    let longest = if exit.is_some() { MAX_WALK } else { MAX_WAIT };
    Ok(Step::CrossZone {
        zone,
        exit,
        timeout: millis(time, longest)?,
    })
}

#[cfg(test)]
mod tests;
