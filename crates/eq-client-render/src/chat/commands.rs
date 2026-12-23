//! Runs a line: the slash commands take it first, in their list's order, and
//! what none of them takes is chat.
//!
//! The chat knows no command. Each feature has one function a command, which
//! looks at a [`Line`] and takes it or leaves it, and the app lists them all
//! ([`crate::slash_commands`]).
use super::{ChatState, outbound};
use crate::{online::OnlineState, outbox::Outbox};
use bevy::prelude::*;
use eq_client_core::{ClientCommand, chat::ChatTab, qol::Settings};
use eq_client_state::asks::{Ask, Asks, Scripts};

/// Takes a line, or leaves it to the next command with None.
pub(crate) type Command = fn(&mut Line) -> Option<Handled>;

/// What a command answers for a line it took.
pub(crate) type Handled = Result<Ran, Unsent>;

/// How a line a command took went.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ran {
    Done,
    /// It stands for this other line, which runs in its place.
    Instead(String),
}

/// Why a line did not go: a mistake in it, or a refusal. The outbox says a
/// refusal itself, so a typed line says nothing more.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unsent {
    Mistake(String),
    Refused(crate::outbox::Refusal),
}

impl From<String> for Unsent {
    fn from(mistake: String) -> Self {
        Self::Mistake(mistake)
    }
}

impl From<crate::outbox::Refusal> for Unsent {
    fn from(refusal: crate::outbox::Refusal) -> Self {
        Self::Refused(refusal)
    }
}

/// Every slash command, in the orders they are tried.
#[derive(Resource, Clone, Copy)]
pub(crate) struct SlashCommands {
    /// Tried on a line as typed, before its command is spelled out.
    pub unspelled: &'static [Command],
    /// Tried on a line typed, whoever types it: the player, a social or a
    /// script.
    pub typed: &'static [Command],
    /// Tried on a typed line with item links in it.
    pub linked: &'static [Command],
    /// Tried on a button's or a hotbutton's line.
    pub buttons: &'static [Command],
}

/// Who gave a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum By {
    /// The keyboard, a social or a script.
    Typing,
    Button,
}

/// A line to run, and what its command may need.
pub(crate) struct Line<'a> {
    /// The line, its command spelled out.
    pub text: &'a str,
    pub by: By,
    pub chat: &'a mut ChatState,
    pub asks: &'a mut Asks,
    pub online: &'a mut OnlineState,
    pub outbox: &'a Outbox,
    pub qol: &'a Settings,
}

impl<'a> Line<'a> {
    /// The words after `/name` where the line is that command, in any case.
    pub(crate) fn words(&self, name: &str) -> Option<&'a str> {
        words_after(self.text, name)
    }

    /// Notes the ask for the system that answers it, in the script's world
    /// where a script runs the line. A script's ask for a world that is gone
    /// already is refused here, as one that waits is later
    /// ([`withdraw_stale`]).
    pub(crate) fn ask<T: Ask>(&mut self, ask: T) -> Handled {
        let world = self.online.world();
        let script = self.outbox.script_world(world);
        if T::SCRIPTS == Scripts::TheirWorld
            && let Some(reason) = script
                .as_ref()
                .and_then(|script| script.refused_by(self.online.script_world().as_ref()))
        {
            return Err(Unsent::Mistake(reason));
        }
        self.asks.ask_in(ask, script);
        Ok(Ran::Done)
    }
}

/// The words after `/name` in a line that is that command, in any case.
pub(crate) fn words_after<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let command = line.strip_prefix('/')?;
    let (typed, words) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    typed.eq_ignore_ascii_case(name).then_some(words)
}

/// Runs lines for the player, a social, a script or a button.
pub(crate) struct Runner<'a> {
    pub chat: &'a mut ChatState,
    pub asks: &'a mut Asks,
    pub commands: &'a SlashCommands,
    pub online: &'a mut OnlineState,
    pub outbox: &'a Outbox,
    pub qol: &'a Settings,
}

impl Runner<'_> {
    /// Runs one line exactly as the chat line runs a typed one, so that a
    /// social's line and a script's `slash` step meet the same rules (paces,
    /// queries, camp and departures) as the keyboard. The chat's editor and
    /// focus stay as they are.
    pub(crate) fn typed(&mut self, line: &str) -> Result<(), String> {
        self.run(line, ChatTab::All).map_err(|error| match error {
            Unsent::Mistake(reason) => reason,
            Unsent::Refused(_) => "The session refused the command.".into(),
        })
    }

    /// Runs a button's or a hotbutton's line, as typing it would; a refusal
    /// shows in the chat once, though the outbox says it too
    /// (`chat::refusals::show`). Ordinary chat never goes this way.
    pub(crate) fn button(&mut self, line: &str) {
        let answer = self
            .command(line, self.commands.unspelled, By::Button)
            .or_else(|| {
                let Some(line) = crate::commands::spelled(line) else {
                    crate::commands::say_unknown(line, self.online.world(), self.asks);
                    return None;
                };
                Some(
                    self.command(&line, self.commands.buttons, By::Button)
                        .unwrap_or_else(|| Err(format!("{line} is not a game command").into())),
                )
            });
        match answer {
            Some(Err(Unsent::Mistake(reason))) => self.chat.refuse(reason),
            Some(Err(Unsent::Refused(refusal))) => self.chat.refuse(refusal.text()),
            Some(Ok(Ran::Instead(line))) => self.button(&line),
            Some(Ok(Ran::Done)) | None => (),
        }
    }

    /// Runs a typed line; what is no command goes to the tab's channel.
    pub(super) fn run(&mut self, line: &str, tab: ChatTab) -> Result<(), Unsent> {
        if let Some(answer) = self.command(line, self.commands.unspelled, By::Typing) {
            return self.answered(answer?, tab);
        }
        // A word that resolves to nothing gets the program's line (6.634).
        let Some(line) = crate::commands::spelled(line) else {
            crate::commands::say_unknown(line, self.online.world(), self.asks);
            return Ok(());
        };
        if let Some(answer) = self.command(&line, self.commands.typed, By::Typing) {
            return self.answered(answer?, tab);
        }
        let message = outbound::outbound(tab, &line)?;
        self.outbox
            .send(self.online.world(), ClientCommand::SendChat(message))?;
        Ok(())
    }

    fn answered(&mut self, ran: Ran, tab: ChatTab) -> Result<(), Unsent> {
        match ran {
            Ran::Done => Ok(()),
            Ran::Instead(line) => self.run(&line, tab),
        }
    }

    /// Runs a typed line with item links in it, encoded for the session.
    pub(super) fn linked(&mut self, line: &str, tab: ChatTab) -> Result<(), Unsent> {
        let Some(line) = crate::commands::spelled(line) else {
            crate::commands::say_unknown(line, self.online.world(), self.asks);
            return Ok(());
        };
        let line = match self.command(&line, self.commands.linked, By::Typing) {
            Some(answer) => match answer? {
                Ran::Instead(line) => line.into(),
                Ran::Done => return Ok(()),
            },
            None => line,
        };
        let world = self.online.world();
        let message = outbound::linked(
            tab,
            &line,
            world.generation(),
            world.rules().and_then(|rules| rules.chat_link_growth.value),
        )?;
        self.outbox.send(world, ClientCommand::SendChat(message))?;
        Ok(())
    }

    /// The answer of the first of these commands that takes the line.
    fn command(&mut self, text: &str, commands: &[Command], by: By) -> Option<Handled> {
        commands.iter().find_map(|command| {
            command(&mut Line {
                text,
                by,
                chat: self.chat,
                asks: self.asks,
                online: self.online,
                outbox: self.outbox,
                qol: self.qol,
            })
        })
    }
}

/// Withdraws what scripts asked for in a world that is gone, and says so.
pub(crate) fn withdraw_stale(
    mut chat: ResMut<ChatState>,
    mut asks: ResMut<Asks>,
    online: Res<OnlineState>,
) {
    if let Some(reason) = asks.withdraw_stale(online.script_world().as_ref()) {
        chat.refuse(reason);
    }
}

/// Runs lines in tests without an app's systems.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// Runs a line as a typed one.
    pub(crate) fn typed(
        line: &str,
        (chat, asks): (&mut ChatState, &mut Asks),
        online: &mut OnlineState,
        outbox: &Outbox,
        qol: &Settings,
    ) -> Result<(), String> {
        let commands = &crate::slash_commands::all();
        Runner {
            chat,
            asks,
            commands,
            online,
            outbox,
            qol,
        }
        .typed(line)
    }

    /// Runs a line as a button's.
    pub(crate) fn button(
        line: &str,
        (chat, asks): (&mut ChatState, &mut Asks),
        online: &mut OnlineState,
        outbox: &Outbox,
        qol: &Settings,
    ) {
        let commands = &crate::slash_commands::all();
        Runner {
            chat,
            asks,
            commands,
            online,
            outbox,
            qol,
        }
        .button(line);
    }

    /// Runs a line in an app as a typed one.
    pub(crate) fn typed_in(app: &mut App, line: &str) -> Result<(), String> {
        runner_in(app, |runner| runner.typed(line))
    }

    /// Runs a line in an app as a button's.
    pub(crate) fn button_in(app: &mut App, line: &str) {
        runner_in(app, |runner| runner.button(line));
    }

    fn runner_in<T>(app: &mut App, run: impl FnOnce(&mut Runner) -> T) -> T {
        app.world_mut()
            .resource_scope(|world, mut chat: Mut<ChatState>| {
                world.resource_scope(|world, mut asks: Mut<Asks>| {
                    world.resource_scope(|world, mut online: Mut<OnlineState>| {
                        run(&mut Runner {
                            chat: &mut chat,
                            asks: &mut asks,
                            commands: &crate::slash_commands::all(),
                            online: &mut online,
                            outbox: world.resource::<Outbox>(),
                            qol: &world
                                .get_resource::<crate::options::OptionsState>()
                                .map_or_else(Settings::default, |state| state.options.qol),
                        })
                    })
                })
            })
    }

    /// Runs a button's line on a chat of its own, and gives its answer.
    pub(crate) fn game(
        line: &str,
        online: &mut OnlineState,
        outbox: &Outbox,
        qol: &Settings,
    ) -> Result<(), String> {
        let Some(text) = crate::commands::spelled(line) else {
            return Ok(());
        };
        let mut runner = Runner {
            chat: &mut ChatState::default(),
            asks: &mut Asks::default(),
            commands: &crate::slash_commands::all(),
            online,
            outbox,
            qol,
        };
        match runner.command(&text, runner.commands.buttons, By::Button) {
            None => Err(format!("{line} is not a game command")),
            Some(Err(Unsent::Mistake(mistake))) => Err(mistake),
            Some(Err(Unsent::Refused(refusal))) => Err(refusal.text().into()),
            Some(Ok(_)) => Ok(()),
        }
    }

    /// Hands a line to the typed commands with no world: what it asks for
    /// waits in `asks`. None where no command takes it.
    pub(crate) fn request(
        line: &str,
        (chat, asks): (&mut ChatState, &mut Asks),
    ) -> Option<Result<(), String>> {
        Runner {
            chat,
            asks,
            commands: &crate::slash_commands::all(),
            online: &mut OnlineState::new(false),
            outbox: &Outbox::new(None),
            qol: &Settings::default(),
        }
        .command(line, crate::slash_commands::all().typed, By::Typing)
        .map(|answer| match answer {
            Ok(_) => Ok(()),
            Err(Unsent::Mistake(mistake)) => Err(mistake),
            Err(Unsent::Refused(refusal)) => Err(refusal.text().into()),
        })
    }

    /// [`request`] on an app's chat and asks.
    pub(crate) fn request_in(app: &mut App, line: &str) -> Option<Result<(), String>> {
        app.world_mut()
            .resource_scope(|world, mut asks: Mut<Asks>| {
                request(line, (&mut world.resource_mut::<ChatState>(), &mut asks))
            })
    }

    /// What an app was asked for and still waits.
    pub(crate) fn waiting<T: Ask>(app: &App) -> Option<&T> {
        app.world().resource::<Asks>().waiting()
    }

    /// Asks an app.
    pub(crate) fn ask(app: &mut App, ask: impl Ask) {
        app.world_mut().resource_mut::<Asks>().ask(ask);
    }

    /// What a typed line asks for, if a command takes it and asks for a `T`.
    pub(crate) fn asked<T: Ask>(line: &str) -> Option<T> {
        let mut asks = Asks::default();
        request(line, (&mut ChatState::default(), &mut asks));
        asks.take()
    }
}
