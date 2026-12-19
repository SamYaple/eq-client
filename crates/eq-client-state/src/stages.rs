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
    /// The session's news reaches the world, and the world's clocks run.
    Receive,
    /// The world reaches the scene: spawns, doors and items on the ground.
    Scene,
    /// The chat takes the keyboard first, and the wheel goes to one surface.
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

/// The places in a stage where systems run in no order among themselves. A
/// feature's plugin adds its systems to these, so a new window needs no line
/// in the renderer's listing. A system that must run before or after a named
/// one keeps its place in the listing instead.
#[derive(bevy::ecs::schedule::SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    /// [`Stage::Input`]: typed commands and the session's answers become
    /// requests and open windows, after targeting and before combat.
    Answers,
    /// [`Stage::Input`]: the windows' buttons become requests, after trade
    /// and before the ability picker and the skin's own commands.
    Buttons,
    /// [`Stage::Present`]: windows open or close for what the world says,
    /// after the HUD's state and before any frame is drawn.
    Opening,
    /// [`Stage::Present`]: the windows' frames are built, after the action
    /// bar and before the skin applies its layout.
    Frames,
    /// [`Stage::Present`]: shown windows are filled, after the skin's buttons
    /// are bound and before closed windows are cleared.
    Fill,
}
