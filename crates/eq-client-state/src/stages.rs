//! The sets every frame's systems run in, shared by the client's crates.
//!
//! The renderer orders the sets once (`systems::configure_stages`); a crate
//! below it puts its systems in a set and names no renderer system.
/// The order of every frame's work. A system joins the stage for what it
/// does instead of naming the systems it must follow; within a stage, the
/// renderer's listing (its `systems` module) orders the few that depend on
/// one another.
#[derive(bevy::ecs::schedule::SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// What the last frame left is shown before the session is heard: a new
    /// chat line asks for attention, and the script's pointer is drawn.
    Begin,
    /// The session's news reaches the world, and the world's clocks run.
    Receive,
    /// The settings files follow the character the news says is playing, and
    /// a script is held to what the news still allows.
    Settings,
    /// The world reaches the scene: spawns, doors and items on the ground.
    Scene,
    /// The boxes and the chat share out the keyboard (the renderer's
    /// `keys::Keyboard` orders them), and the wheel goes to one surface.
    Typing,
    /// Escape and the window stack decide what a press belongs to, and so
    /// does a hotkey on the cursor or a hold that picks one up.
    Route,
    /// Keys and clicks become requests and moves.
    Input,
    /// Windows, the HUD, the camera and the models show the world; refusals
    /// show once every input has had its say.
    Present,
}

/// The phases of a frame's raw input, in `PreUpdate`. Bevy reads the devices
/// between [`InputPhase::Devices`] and [`InputPhase::Player`], and marks what
/// the pointer is over between [`InputPhase::Player`] and
/// [`InputPhase::Claim`].
#[derive(bevy::ecs::schedule::SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputPhase {
    /// The window's events are put right before the devices are read: the
    /// buttons' hands, and a script's replayed input.
    Devices,
    /// The player's own input is told from a script's, and the camera's look
    /// takes the mouse before the windows see it.
    Player,
    /// Text links and the editors take the presses and the keys that are
    /// theirs.
    Claim,
    /// The harness starts its run, and the script adds its presses and keys.
    Script,
    /// The presses of the player and the script become clicks and acts.
    Presses,
}

/// The named places in a stage. A feature's plugin adds its systems to these,
/// so a new window needs no line in the renderer's listing. Systems of
/// different features run in no order among themselves in one slot; one that
/// must run before or after a named one keeps its place in the listing
/// instead, as the listing does for [`Slot::Movement`] and [`Slot::Camera`].
#[derive(bevy::ecs::schedule::SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    /// [`Stage::Input`]: typed commands and the session's answers become
    /// requests and open windows, after targeting and before combat.
    Answers,
    /// [`Stage::Input`]: the windows' buttons become requests, after trade
    /// and before the ability picker and the skin's own commands.
    Buttons,
    /// [`Stage::Input`]: the player's body moves, after every other input and
    /// before the spell sets' own.
    Movement,
    /// [`Stage::Present`]: what waits for no other window, after the
    /// inventory's and before the listing's next.
    Ahead,
    /// [`Stage::Present`]: a found path is answered and drawn, after the
    /// trade window and before the login screens.
    Paths,
    /// [`Stage::Present`]: the player and the camera reach where this frame
    /// is seen from. A system that needs the view runs after it.
    Camera,
    /// [`Stage::Present`]: windows open or close for what the world says,
    /// after the HUD's state and before any frame is drawn.
    Opening,
    /// [`Stage::Present`]: the windows' frames are built, after the action
    /// bar and before the skin applies its layout.
    Frames,
    /// [`Stage::Present`]: shown windows are filled, after the skin's choices
    /// are taken and before the skins' own windows.
    Fill,
}
