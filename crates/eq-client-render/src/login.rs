//! The login front end: the login screen, the login server's list of
//! worlds, and the sessions they start, before the world's character list.
//! The app offers the login servers and starts sessions through [`Logins`];
//! the viewer shows the screens and hands each session's news to the world,
//! and never sees the network's own types.
//!
//! The screens are the installation's own where it has them
//! ([`official`]), and else the client's own windows, whose look and words
//! are ours.
use crate::chat::commands::{Handled, Line};
use crate::controls_base::{Button, Interaction};
use eq_client_state::{
    ask,
    asks::{Asks, Moment},
};
mod form;
mod official;
pub(super) mod silence;
mod worlds;

pub(super) use form::form;
pub(super) use official::{
    LoginLook, free_share, login_screen, read as read_look, up, worlds_screen,
};
pub(super) use worlds::{LoginStrings, follow_highlight, worlds};

use super::{
    online::OnlinePresentation, online::OnlineState, online::Updates, outbox::Outbox, theme,
};
use crate::keys::Holder;
use bevy::prelude::*;
use eq_client_assets::spells::Definitions;
use eq_client_core::{ClientCommand, WorldUpdate};
use std::sync::{
    Arc,
    mpsc::{Receiver, SyncSender},
};
use zeroize::{Zeroize, Zeroizing};

/// The app's side of the login front end: the login servers it offers, and
/// how it logs in on one.
pub trait Logins: Send + Sync {
    /// Immutable installed spells shared by the renderer and sessions from
    /// this launch. With no supplied table the renderer reads its installation.
    fn installed_spell_definitions(&self) -> Option<Arc<Definitions>> {
        None
    }

    /// The login servers the login screen offers, in order.
    fn servers(&self) -> Vec<LoginServer>;

    /// Which of them the login screen offers first.
    fn first(&self) -> usize;

    /// Logs in on a login server, by its place, with the account and
    /// password the player typed.
    ///
    /// # Errors
    /// Says why no session could start, in the player's words.
    fn connect(
        &mut self,
        server: usize,
        account: &str,
        password: &str,
    ) -> Result<Connection, String>;

    /// A session on this login server reached a world's character list with
    /// this account, on the world the player chose from the list where they
    /// chose one: what the login screen offers first next time.
    fn played(&mut self, server: usize, account: &str, world: Option<&str>);

    /// The account and password a script's `login` step types on a login
    /// server, by its place, which only the environment holds.
    ///
    /// # Errors
    /// Says why a script cannot log in there.
    fn scripted(&self, server: usize) -> Result<(String, Zeroizing<String>), String>;
}

/// A login server as the login screen offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginServer {
    /// What the player calls it.
    pub name: String,
    /// The account last logged in with here, for the account box.
    pub account: String,
    /// The world last played on here, which the list highlights first.
    pub world: Option<String>,
    /// Whether this run can log in here.
    pub availability: Availability,
}

/// Whether a run can log in on a login server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    /// The session runs in this client.
    Here,
    /// The server type needs another installation of the official client,
    /// in the folder named, as the player reads it, so Connect opens the
    /// client again with it.
    Reopens(String),
    /// No session can start from here, and why, in the player's words.
    Unavailable(String),
}

/// What logging in started.
pub enum Connection {
    /// A session, in this client.
    Session(Session),
    /// The client opened again with the server type's installation; this one
    /// closes.
    Reopened,
}

/// A session running on its own thread: its news, the queue for the
/// player's requests, and the thread.
pub struct Session {
    /// Stable, non-secret login profile identity for private location history.
    /// None keeps selection previews on their curated spots.
    pub location_scope: Option<String>,
    /// The immutable spell-provider binding allocated with this producer.
    pub spell_provider: eq_client_core::spell_tables::Binding,
    /// What the session tells the client.
    pub updates: Receiver<WorldUpdate>,
    /// What the player asks the session to send.
    pub commands: SyncSender<ClientCommand>,
    /// The thread the session runs on.
    pub worker: Box<dyn Worker>,
}

/// The thread a session runs on. Dropping it stops the session and waits
/// for the thread.
pub trait Worker: Send + Sync {
    /// Asks the session to end; it ends shortly after.
    fn stop(&self);

    /// Whether the session has ended.
    fn finished(&self) -> bool;

    /// Why the session ended, in the player's words, once it has; None when
    /// it was asked to, or ended without a reason.
    fn reason(&self) -> Option<String>;

    /// Whether the session closed its updates itself as it ended, whether
    /// or not its last word fit in the queue; false for one that vanished,
    /// such as on a panic.
    fn closed(&self) -> bool;

    /// The latest exact receive clock of this live worker, outside its ordered
    /// update queue. Implementors with no producer clock remain unknown. Read
    /// from the current worker and validate its admission before presenting age.
    fn transport_freshness(&self) -> Option<eq_client_core::TransportFreshness> {
        None
    }

    /// Tells the session that requests may wait in its queue, so that it
    /// takes them now and not when its next packet or its own timeout
    /// comes. The window calls this once every frame, after the frame's
    /// requests are queued; it must return at once. A session that looks at its queue often enough by
    /// itself does nothing.
    fn wake(&self) {}
}

/// The screen the player is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Screen {
    /// The login screen, with no session or one logging in.
    Login,
    /// The login server's list of worlds.
    Servers,
    /// The world's character list.
    Characters,
    /// A zone, or the offline viewer.
    World,
}

/// A login screen box the player types in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Field {
    /// Neither box.
    #[default]
    None,
    /// The account's name.
    Account,
    /// The password.
    Password,
}

/// The login front end's state: what the login screen offers and holds,
/// and the session it started.
#[derive(Resource, Default)]
pub(crate) struct FrontEnd {
    /// The app's side; none offline.
    logins: Option<Box<dyn Logins>>,
    /// The login servers offered, as the app last said.
    pub(crate) servers: Vec<LoginServer>,
    /// The login server chosen, by its place.
    pub(crate) chosen: usize,
    /// The account's name as typed.
    pub(crate) account: String,
    /// The password as typed, wiped once handed to a session.
    pub(crate) password: Zeroizing<String>,
    /// The box the player types in.
    pub(crate) field: Field,
    /// What the login screen says: why the last session ended, or why one
    /// could not start.
    pub(crate) status: String,
    pub(crate) checking_files: Option<(usize, usize, u64)>,
    /// The world highlighted on the login server's list, by its place.
    pub(crate) highlighted: Option<usize>,
    /// What a script asked of the screen showing, which it does as a press
    /// of its button would.
    pub(crate) request: Option<Request>,
    /// The Enter that submitted a slash command belongs to chat.
    skip_form_input: bool,
    /// The session running, if any.
    session: Option<Running>,
    /// Sessions asked to stop, kept until their threads end so that none is
    /// waited for while drawing.
    closing: Vec<Box<dyn Worker>>,
    /// The session ended while the player was in the world, by the server
    /// or the connection: [`depart`] clears the world and shows the login
    /// screen, as the player's own disconnect does.
    lost_in_world: bool,
}

/// A session the front end started, or the launch began.
struct Running {
    location_scope: Option<String>,
    worker: Box<dyn Worker>,
    /// The login server and the account the player logged in with; none for
    /// the session the launch began.
    login: Option<(usize, String)>,
    /// The list the player last chose from, by its identity, and the world
    /// they chose there, by name.
    chose: Option<(u64, String)>,
    /// The list whose highlight is set, by its identity.
    listed: Option<u64>,
    /// The session reached the world's character list; it never shows the
    /// login screens again.
    past_login: bool,
    /// The player asked Quick Connect: the list's first look plays on the
    /// world last played on, where it takes players.
    quick: bool,
}

impl Running {
    /// A session at its start: no world list has come yet.
    fn begun(
        location_scope: Option<String>,
        worker: Box<dyn Worker>,
        login: Option<(usize, String)>,
    ) -> Self {
        Self {
            location_scope,
            worker,
            login,
            chose: None,
            listed: None,
            past_login: false,
            quick: false,
        }
    }
}

impl FrontEnd {
    /// The connected profile, independent of edits to the login form.
    pub(crate) fn location_scope(&self) -> Option<&str> {
        self.session.as_ref()?.location_scope.as_deref()
    }

    /// The front end of a run with a login screen.
    pub(crate) fn new(logins: Box<dyn Logins>) -> Self {
        let mut front = Self {
            chosen: logins.first(),
            logins: Some(logins),
            ..Self::default()
        };
        front.refresh();
        front
    }

    /// The front end of a run with a login screen, with the session the
    /// launch began, if any, already running, and that session's channels
    /// for the world.
    pub(crate) fn launched(
        logins: Box<dyn Logins>,
        session: Option<Session>,
    ) -> (
        Self,
        Option<Receiver<WorldUpdate>>,
        Option<SyncSender<ClientCommand>>,
    ) {
        let mut front = Self::new(logins);
        let Some(session) = session else {
            return (front, None, None);
        };
        front.session = Some(Running::begun(session.location_scope, session.worker, None));
        (front, Some(session.updates), Some(session.commands))
    }

    /// Takes the login servers from the app again, and fills the account
    /// box with the chosen one's account.
    fn refresh(&mut self) {
        let Some(logins) = &self.logins else {
            return;
        };
        self.servers = logins.servers();
        if self.chosen >= self.servers.len() {
            self.chosen = 0;
        }
        self.choose(self.chosen);
    }

    /// Chooses a login server: its account fills the account box, and the
    /// password box waits when there is one.
    pub(crate) fn choose(&mut self, index: usize) {
        let Some(server) = self.servers.get(index) else {
            return;
        };
        self.chosen = index;
        server.account.clone_into(&mut self.account);
        self.password.zeroize();
        self.field = if self.account.is_empty() {
            Field::Account
        } else {
            Field::Password
        };
    }

    /// The login server chosen.
    pub(crate) fn chosen(&self) -> Option<&LoginServer> {
        self.servers.get(self.chosen)
    }

    /// The world last played on the chosen login server, which Quick
    /// Connect and Play Last Server play on.
    pub(crate) fn remembered_world(&self) -> Option<&str> {
        self.chosen().and_then(|server| server.world.as_deref())
    }

    /// Whether the run has a login screen.
    pub(crate) const fn has_login(&self) -> bool {
        self.logins.is_some()
    }

    /// Whether the running session closed its updates itself (see
    /// [`Worker::closed`]); false with none running.
    pub(crate) fn session_closed(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|running| running.worker.closed())
    }

    /// Whether a session runs.
    pub(crate) const fn running(&self) -> bool {
        self.session.is_some()
    }

    /// The screen the player is at. A character list shows whenever one is
    /// up, and once a session has reached one it stays there between
    /// characters; before that, the login server's list shows while it is
    /// up, and the login screen the rest of the time.
    pub(crate) fn screen(&self, online: &OnlineState) -> Screen {
        let world = online.world();
        if online.shows_world() {
            return Screen::World;
        }
        if online.selection.is_some() {
            return Screen::Characters;
        }
        let Some(running) = &self.session else {
            return Screen::Login;
        };
        if running.past_login {
            Screen::Characters
        } else if world.servers().is_some() {
            Screen::Servers
        } else {
            Screen::Login
        }
    }

    /// Whether the screen has settled, for a screenshot: the login screen
    /// with nothing logging in, a list up, or the player in the world.
    pub(crate) fn settled(&self, online: &OnlineState) -> bool {
        match self.screen(online) {
            Screen::Login => self.session.is_none(),
            Screen::Servers => true,
            Screen::Characters => online.selection.is_some(),
            Screen::World => {
                !online.enabled || (online.world().connected() && online.world().player().is_some())
            }
        }
    }

    /// Logs in on the chosen login server with what the login screen holds.
    /// The password is wiped whatever happens; a refusal stays on the
    /// screen.
    pub(crate) fn connect(&mut self, online: &mut OnlineState, link: &mut Link) -> Connected {
        let password = std::mem::take(&mut self.password);
        if self.session.is_some() {
            return Connected::No;
        }
        let Some(logins) = self.logins.as_mut() else {
            return Connected::No;
        };
        // Opening the client again needs no account; the new one asks.
        let reopens = self
            .servers
            .get(self.chosen)
            .is_some_and(|server| matches!(server.availability, Availability::Reopens(_)));
        if self.account.trim().is_empty() && !reopens {
            "Type your account name first".clone_into(&mut self.status);
            self.field = Field::Account;
            return Connected::No;
        }
        match logins.connect(self.chosen, self.account.trim(), &password) {
            Ok(Connection::Session(session)) => {
                let login = Some((self.chosen, self.account.trim().to_owned()));
                self.begin(session, login, online, link);
                Connected::Session
            }
            Ok(Connection::Reopened) => Connected::Reopened,
            Err(reason) => {
                self.status = reason;
                Connected::No
            }
        }
    }

    /// Logs in as [`Self::connect`] does, then plays on the world last
    /// played on this login server as soon as the list shows it taking
    /// players, as the official login screen's Quick Connect does; where it
    /// does not, the list stays up.
    pub(crate) fn quick_connect(&mut self, online: &mut OnlineState, link: &mut Link) -> Connected {
        let connected = self.connect(online, link);
        if connected == Connected::Session
            && let Some(running) = self.session.as_mut()
        {
            running.quick = true;
        }
        connected
    }

    /// Fills the login screen with the account and password a script types.
    ///
    /// # Errors
    /// Says why a script cannot log in here.
    pub(crate) fn type_scripted(&mut self) -> Result<(), String> {
        let logins = self
            .logins
            .as_ref()
            .ok_or("login needs the login screen; this run is offline")?;
        let (account, password) = logins.scripted(self.chosen)?;
        self.account = account;
        self.password = password;
        Ok(())
    }

    /// Hands a session's news and requests to the world, which starts over.
    pub(crate) fn begin(
        &mut self,
        session: Session,
        login: Option<(usize, String)>,
        online: &mut OnlineState,
        link: &mut Link,
    ) {
        online.restart();
        link.bind_spells(session.spell_provider);
        link.attach(Some(session.updates), Some(session.commands));
        self.session = Some(Running::begun(
            session.location_scope,
            session.worker,
            login,
        ));
        self.highlighted = None;
        self.status.clear();
        self.checking_files = None;
    }

    /// Ends the session: it stops, the world hears nothing more from it,
    /// and the login screen says why it ended, if it knows.
    pub(crate) fn end(&mut self, reason: Option<String>, link: &mut Link) {
        if let Some(running) = self.session.take() {
            self.status = reason
                .or_else(|| running.worker.reason())
                .unwrap_or_default();
            running.worker.stop();
            self.closing.push(running.worker);
        }
        self.checking_files = None;
        link.attach(None, None);
        link.bind_spells(eq_client_core::spell_tables::Binding::new(
            eq_client_core::spell_tables::Policy::Installed,
        ));
        self.highlighted = None;
        self.request = None;
        // The account typed stays for another try, as the official login
        // screen keeps it; the password goes.
        let typed = std::mem::take(&mut self.account);
        self.password.zeroize();
        self.refresh();
        if !typed.trim().is_empty() {
            self.account = typed;
            self.field = Field::Password;
        }
    }

    /// Goes back to the login screen from past the list, as character
    /// select's Quit does: the session ends as [`Self::end`] ends it, with no
    /// reason to show, and the world starts over. A session asked to stop
    /// sends no news of its end, so the world would otherwise keep its
    /// character list.
    pub(crate) fn back_to_login(&mut self, online: &mut OnlineState, link: &mut Link) {
        self.end(None, link);
        online.restart();
    }

    /// The player chose a world from the login server's list.
    pub(crate) fn chose_world(&mut self, selection_id: u64, name: &str) {
        if let Some(running) = self.session.as_mut() {
            running.chose = Some((selection_id, name.to_owned()));
        }
    }
}

/// What a script asks of the login screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    /// Connect, as the login screen's Connect does.
    Connect,
    /// Play on the highlighted world, as the list's Play does.
    Play,
}

/// What connecting did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Connected {
    /// Nothing: the login screen says why, if anything needs saying.
    No,
    /// A session started.
    Session,
    /// The client opened again; this one closes.
    Reopened,
}

/// The way between a session and the world: its news coming in and the
/// player's requests going out.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Link<'w> {
    updates: Res<'w, Updates>,
    outbox: ResMut<'w, Outbox>,
    spells: ResMut<'w, crate::spellbook::SpellNames>,
}

impl Link<'_> {
    /// Sends the player's request to the session, or says why not.
    ///
    /// # Errors
    /// Refuses a request the session cannot take now.
    fn send(
        &self,
        world: &eq_client_core::world::ClientWorld,
        command: ClientCommand,
    ) -> Result<(), crate::outbox::Refusal> {
        self.outbox.send(world, command)
    }

    /// Connects the world to a session's channels, or to none.
    fn attach(
        &mut self,
        updates: Option<Receiver<WorldUpdate>>,
        commands: Option<SyncSender<ClientCommand>>,
    ) {
        *eq_client_core::locks::lock(&self.updates.0) = updates;
        self.outbox.connect(commands);
    }

    fn bind_spells(&mut self, binding: eq_client_core::spell_tables::Binding) {
        self.spells.bind(binding);
        self.outbox.set_spell_ready(self.spells.ready());
    }
}

/// Wakes the running session once the frame has asked all it will. A session in a zone
/// otherwise looks at its queue only when a packet comes or 50 ms pass, so
/// what the frame asked for would leave late, and with it the position the
/// session sends on its own timers. With no frames, as for a window that is
/// not drawn, the session keeps its own pace.
pub(super) fn wake(front: Res<FrontEnd>) {
    if let Some(running) = &front.session {
        running.worker.wake();
    }
}

/// Follows the running session: once it reaches a world's character list,
/// the app remembers the account and world; once it ends, the login screen
/// shows again with the reason. Stopped sessions are let go once their
/// threads end.
pub(super) fn watch(mut front: ResMut<FrontEnd>, online: Res<OnlineState>, mut link: Link) {
    front.checking_files = front.running().then_some(online.checking_files).flatten();
    front.closing.retain(|worker| !worker.finished());
    let world = online.world();
    let front = &mut *front;
    let Some(running) = front.session.as_mut() else {
        return;
    };
    if let Some(list) = world.servers()
        && running.listed != Some(list.selection_id)
    {
        running.listed = Some(list.selection_id);
        let last = front
            .servers
            .get(front.chosen)
            .and_then(|server| server.world.as_deref());
        front.highlighted = worlds::first(&list.servers, last);
        // Quick Connect plays at once on the world last played on, which
        // the list highlights first where it takes players.
        if std::mem::take(&mut running.quick)
            && let (Some(index), Some(last)) = (front.highlighted, last)
            && list.servers[index].name.eq_ignore_ascii_case(last)
        {
            front.request = Some(Request::Play);
        }
    }
    if !running.past_login && (world.characters().is_some() || world.session_id().is_some()) {
        running.past_login = true;
        if let (Some(logins), Some((server, account))) = (front.logins.as_mut(), &running.login) {
            let world = running.chose.as_ref().map(|(_, name)| name.as_str());
            logins.played(*server, account, world);
        }
    }
    if !world.ended() {
        return;
    }
    let reason = running.worker.reason().unwrap_or_else(|| {
        if running.past_login {
            "The connection to the server ended".to_owned()
        } else {
            "The login server ended the session".to_owned()
        }
    });
    // Before, a session lost in the world left the window on a still world
    // with a "Disconnected" badge (review doc issue 3). Where the original
    // goes after a lost connection is unread; the login screen with the
    // reason is this client's choice. A run with no login screen keeps the
    // badge.
    front.lost_in_world = world.session_id().is_some() && front.has_login();
    front.end(Some(reason), &mut link);
}

/// Character select's Quit, or Escape there, goes back to the login screen,
/// the account kept, in a run that has one, as the owner chose; Quit in a
/// run without one, such as an offline preview, leaves the game. Going back
/// to the list of worlds instead would take logging in again, as the login
/// server's session ended when the world was chosen and the password is
/// never kept.
pub(super) fn quit(
    mut front: ResMut<FrontEnd>,
    mut online: ResMut<OnlineState>,
    mut link: Link,
    keys: crate::keys::Keys,
    editor: Option<Res<crate::character_create::Editor>>,
    buttons: crate::clicks::Clicks<super::character_select::Action>,
    (escape, mut exit): (Res<super::escape::Escape>, MessageWriter<AppExit>),
) {
    let pressed = buttons
        .iter()
        .any(|action| matches!(action, super::character_select::Action::Quit))
        || *escape == super::escape::Escape::Back;
    if !pressed
        || !(keys.has_keyboard() || editor.is_some_and(|editor| editor.active()))
        || front.screen(&online) != Screen::Characters
    {
        return;
    }
    if front.has_login() {
        front.back_to_login(&mut online, &mut link);
    } else {
        exit.write(AppExit::Success);
    }
}

/// Where an explicit disconnect takes the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Departure {
    Login,
    Desktop,
}

ask!(Departure, Replaces, Taken, AnyWorld);

/// These local commands never go through chat, the game queue, or camp.
pub(crate) fn typed_departure(input: &str) -> Option<Result<Departure, String>> {
    let command = input.strip_prefix('/')?;
    let (name, words) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    let (destination, command) = match name.to_ascii_lowercase().as_str() {
        "ex" | "exi" | "exit" => (Departure::Desktop, "/exit"),
        "q" | "qu" | "qui" | "quit" => (Departure::Login, "/quit"),
        _ => return None,
    };
    Some(if words.trim().is_empty() {
        Ok(destination)
    } else {
        Err(format!("Use {command} without arguments"))
    })
}

/// `/quit` and `/exit`, which also stop the social that runs.
pub(crate) fn command_line(line: &mut Line) -> Option<Handled> {
    Some(match typed_departure(line.text)? {
        Ok(departure) => {
            line.asks.ask(crate::socials::Stop);
            line.ask(departure)
        }
        Err(usage) => Err(usage.into()),
    })
}

/// Handles chat's disconnect before the rest of the frame's gameplay input.
/// Closing a transport may send a disconnect notice; no camp or logout
/// request is queued and the front end doesn't wait for a server reply.
pub(super) fn depart(
    mut commands: Commands,
    (mut chat, mut asks): (ResMut<super::chat::ChatState>, ResMut<Asks>),
    (mut front, mut online, mut link): (ResMut<FrontEnd>, ResMut<OnlineState>, Link),
    (mut panels, mut scene): (super::online::Panels, super::zone::Scene),
    mut typing: ResMut<super::keys::Typing>,
    mut exit: MessageWriter<AppExit>,
    real: crate::real_clock::RealClock,
) {
    let lost = std::mem::take(&mut front.lost_in_world);
    let Some(destination) = asks
        .take::<Departure>()
        .or(lost.then_some(Departure::Login))
    else {
        return;
    };
    chat.forget_admission();
    asks.forget(Moment::SessionEnded);
    // A lost session's reason was kept by [`watch`]; ending again keeps it.
    front.end(None, &mut link);
    online.disconnect(&mut panels, &mut scene, &mut commands, real.now());

    let has_login = front.has_login();
    front.skip_form_input = has_login;
    typing.set(Holder::Login, has_login);
    typing.composing = false;
    typing.set(Holder::Quantity, false);
    typing.set(Holder::MapSearch, false);
    typing.set(Holder::CharacterCreate, false);
    if destination == Departure::Desktop || !has_login {
        info!("Exit requested: disconnecting immediately");
        exit.write(AppExit::Success);
    } else if lost {
        info!("Session ended in the world: back to login");
    } else {
        info!("Quit requested: disconnecting to login");
    }
}

/// Gives the login screens the keyboard while one is up, so that what the
/// player types there, such as an account's name, does nothing else.
pub(super) fn claim(
    front: Res<FrontEnd>,
    online: Res<OnlineState>,
    mut typing: ResMut<crate::keys::Typing>,
) {
    let up = front.has_login() && matches!(front.screen(&online), Screen::Login | Screen::Servers);
    if typing.has(Holder::Login) != up {
        typing.set(Holder::Login, up);
    }
}

/// Optional controls shared by the login window and both skin layouts.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Tools<'w> {
    prebuild: Option<Res<'w, crate::navmesh_prebuild::NavmeshPrebuild>>,
    cache: Option<Res<'w, crate::texture_cache::Preference>>,
}

/// The room for the checkbox, name and disk usage on one line.
const CACHE_HEIGHT: f32 = 20.0;

impl Tools<'_> {
    fn appearance(&self) -> String {
        let build = self.prebuild.as_ref().map(|batch| batch.appearance());
        let cache = self
            .cache
            .as_ref()
            .map(|cache| (cache.enabled(), cache.detail()));
        format!("{build:?}:{cache:?}")
    }

    /// The box and both labels share a single release target.
    fn cache_row(&self, parent: &mut ChildSpawnerCommands, place: Node) {
        let Some(cache) = &self.cache else {
            return;
        };
        parent.spawn((
            Button,
            crate::texture_cache::Toggle,
            crate::tooltip::Tooltip(
                "Keep zone textures on disk for faster loading. Turning this off clears the cache.".to_owned(),
            ),
            Node {
                height: px(CACHE_HEIGHT),
                align_items: AlignItems::Center,
                column_gap: px(6),
                flex_shrink: 0.0,
                ..place
            },
        )).with_children(|row| {
            let mut square = row.spawn((
                Node {
                    width: px(14),
                    height: px(14),
                    border: UiRect::all(px(1)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(theme::WELL),
                BorderColor::all(theme::EDGE_LIGHT),
            ));
            if cache.enabled() {
                square.with_child(theme::text("X", theme::Size::Body, theme::FOCUS));
            }
            let line = TextLayout::new(Justify::Left, LineBreak::NoWrap);
            row.spawn((theme::text("Cache zone textures", theme::Size::Label, theme::INK_BRIGHT), line));
            row.spawn((theme::text(cache.detail(), theme::Size::Body, theme::INK), line));
        });
    }
}

/// How a button of the login screens lights.
#[derive(Component, Clone, Copy)]
pub(crate) struct Lit {
    /// Whether pressing it does anything.
    pub(crate) usable: bool,
    /// Whether it is the one chosen.
    pub(crate) on: bool,
}

/// Lights the login screens' buttons as the pointer moves over them.
pub(super) fn light(
    mut buttons: Query<(&Lit, &Interaction, &mut BackgroundColor), Changed<Interaction>>,
) {
    for (lit, interaction, mut color) in &mut buttons {
        color.0 = theme::button(lit.usable, lit.on, *interaction);
    }
}

/// A row or button of the login screens, lit as it stands.
pub(crate) fn lit_button<'a>(
    parent: &'a mut ChildSpawnerCommands,
    marker: impl Bundle,
    text: &str,
    lit: Lit,
) -> EntityCommands<'a> {
    let mut button = theme::button_with(parent, marker, text, theme::Size::Large);
    button.insert((
        Node {
            padding: UiRect::all(px(8)),
            ..default()
        },
        BackgroundColor(theme::button(lit.usable, lit.on, Interaction::None)),
        lit,
    ));
    button
}

/// A screen-filling cover with a centred panel, under the skin's windows.
pub(crate) fn cover<'a>(commands: &'a mut Commands, root: impl Bundle) -> EntityCommands<'a> {
    commands.spawn((
        root,
        Button,
        GlobalZIndex(super::windows::Layer::Screen.base() - 1),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(theme::COVER),
    ))
}

/// What the client's own login windows stand on.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Backdrop<'w> {
    look: Option<Res<'w, official::LoginLook>>,
    scene: Option<Res<'w, crate::login_scene::LoginScene>>,
}

impl Backdrop<'_> {
    /// Whether the skin's own screens show instead of the windows.
    fn official(&self) -> bool {
        self.look.as_ref().is_some_and(|look| look.official())
    }

    /// Whether the live scene stands behind them.
    fn scene(&self) -> bool {
        self.scene.as_ref().is_some_and(|scene| scene.shown())
    }
}

/// A [`cover`] for a login window, which over the live scene is clear, with
/// its panel at the window's right, as the skin's login form stands there.
fn cover_or_scene<'a>(
    commands: &'a mut Commands,
    root: impl Bundle,
    scene: bool,
) -> EntityCommands<'a> {
    let mut cover = cover(commands, root);
    if scene {
        cover.insert(BackgroundColor(Color::NONE));
        cover.entry::<Node>().and_modify(|mut node| {
            node.justify_content = JustifyContent::FlexEnd;
            node.padding.right = percent(5);
        });
    }
    cover
}

/// The panel on a cover, holding a screen's controls.
pub(crate) fn panel() -> impl Bundle {
    (
        Node {
            width: px(460),
            max_width: percent(95),
            padding: UiRect::all(px(24)),
            flex_direction: FlexDirection::Column,
            row_gap: px(10),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(theme::TITLE_BAR),
    )
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    /// A worker whose session ends when told.
    #[derive(Clone, Default)]
    pub(crate) struct Thread {
        pub(crate) stopped: Arc<AtomicBool>,
        pub(crate) reason: Arc<Mutex<Option<String>>>,
        pub(crate) closed: Arc<AtomicBool>,
        pub(crate) wakes: Arc<AtomicUsize>,
    }

    impl Worker for Thread {
        fn stop(&self) {
            self.stopped.store(true, Ordering::SeqCst);
        }

        fn finished(&self) -> bool {
            self.stopped.load(Ordering::SeqCst)
        }

        fn reason(&self) -> Option<String> {
            self.reason.lock().unwrap().clone()
        }

        fn closed(&self) -> bool {
            self.closed.load(Ordering::SeqCst)
        }

        fn wake(&self) {
            self.wakes.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// A front end whose session has reached a character list once and
    /// waits for the next, as after a camp.
    pub(crate) fn past_login() -> FrontEnd {
        FrontEnd {
            session: Some(Running {
                location_scope: None,
                worker: Box::new(Thread::default()),
                login: None,
                chose: None,
                listed: None,
                past_login: true,
                quick: false,
            }),
            ..FrontEnd::default()
        }
    }

    /// A connected synthetic profile, without storing any credentials.
    pub(crate) fn scoped(scope: &str) -> FrontEnd {
        let mut front = past_login();
        front.session.as_mut().unwrap().location_scope = Some(scope.to_owned());
        front
    }

    /// What a test's app heard from the front end.
    #[derive(Default)]
    pub(crate) struct Heard {
        /// Each connect: the server, the account and the password.
        pub(crate) connects: Vec<(usize, String, String)>,
        /// Each played: the server, the account and the world.
        pub(crate) played: Vec<(usize, String, Option<String>)>,
        /// The sessions started, with their channels' other ends.
        pub(crate) sessions: Vec<(
            std::sync::mpsc::SyncSender<WorldUpdate>,
            std::sync::mpsc::Receiver<ClientCommand>,
            Thread,
        )>,
    }

    /// An app with these login servers, which starts a session on each
    /// connect and says so in `heard`.
    pub(crate) struct Fake {
        pub(crate) servers: Vec<LoginServer>,
        pub(crate) heard: Arc<Mutex<Heard>>,
    }

    impl Logins for Fake {
        fn servers(&self) -> Vec<LoginServer> {
            self.servers.clone()
        }

        fn first(&self) -> usize {
            0
        }

        fn connect(
            &mut self,
            server: usize,
            account: &str,
            password: &str,
        ) -> Result<Connection, String> {
            let mut heard = self.heard.lock().unwrap();
            heard
                .connects
                .push((server, account.to_owned(), password.to_owned()));
            match &self.servers[server].availability {
                Availability::Here => (),
                Availability::Reopens(_) => return Ok(Connection::Reopened),
                Availability::Unavailable(reason) => return Err(reason.clone()),
            }
            let (updates, receive) = std::sync::mpsc::sync_channel(64);
            let (commands, queue) = std::sync::mpsc::sync_channel(8);
            let thread = Thread::default();
            heard.sessions.push((updates, queue, thread.clone()));
            Ok(Connection::Session(Session {
                location_scope: None,
                spell_provider: eq_client_core::spell_tables::Binding::new(
                    eq_client_core::spell_tables::Policy::Installed,
                ),
                updates: receive,
                commands,
                worker: Box::new(thread),
            }))
        }

        fn played(&mut self, server: usize, account: &str, world: Option<&str>) {
            self.heard.lock().unwrap().played.push((
                server,
                account.to_owned(),
                world.map(str::to_owned),
            ));
        }

        fn scripted(&self, _: usize) -> Result<(String, Zeroizing<String>), String> {
            Ok(("scripted".into(), Zeroizing::new("secret".into())))
        }
    }

    /// Gives a hand-built test app of the login screens what their presses
    /// and Escape go through: the click rule and the Escape decision, which
    /// runs before the systems the test adds.
    pub(crate) fn front_end_input(app: &mut App) {
        crate::clicks::testing::install(app);
        app.init_resource::<crate::inventory::InventoryState>()
            .init_resource::<crate::spellbook::SpellNames>()
            .init_resource::<crate::windows::Stack>()
            .init_resource::<crate::windows::menu::Menu>()
            .init_resource::<crate::escape::Escape>()
            .init_resource::<crate::escape::TargetClear>()
            .add_systems(
                PreUpdate,
                crate::escape_route::route.after(crate::clicks::track),
            );
    }

    /// A login server offered here, with this account remembered.
    pub(crate) fn server(name: &str, account: &str) -> LoginServer {
        LoginServer {
            name: name.into(),
            account: account.into(),
            world: None,
            availability: Availability::Here,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Fake, Heard, Thread, server};
    use super::*;
    use std::sync::{Arc, Mutex, atomic::Ordering};

    /// An app at a world's character list, with character select's Quit.
    fn app(
        front: FrontEnd,
        updates: Option<Receiver<WorldUpdate>>,
        commands: Option<SyncSender<ClientCommand>>,
    ) -> App {
        let mut online = OnlineState::new(true);
        online.selection = Some(crate::character_select::Selection::new(7, Vec::new()));
        let mut app = App::new();
        crate::keys::testing::install(&mut app);
        app.insert_resource(front)
            .insert_resource(online)
            .insert_resource(crate::online::Updates(Mutex::new(updates)))
            .insert_resource(Outbox::new(commands))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<AppExit>()
            .add_systems(Update, quit);
        testing::front_end_input(&mut app);
        app.world_mut().spawn((
            Window {
                focused: true,
                ..default()
            },
            bevy::window::PrimaryWindow,
        ));
        app.world_mut()
            .spawn((Interaction::None, crate::character_select::Action::Quit));
        app
    }

    /// Clicks character select's Quit.
    fn click_quit(app: &mut App) {
        let quit = app
            .world_mut()
            .query_filtered::<Entity, With<crate::character_select::Action>>()
            .single(app.world())
            .unwrap();
        crate::clicks::testing::click(app, quit);
    }

    #[test]
    fn quit_at_character_select_goes_back_to_the_login_screen_keeping_the_account() {
        let fake = Fake {
            servers: vec![server("Example", "remembered")],
            heard: Arc::new(Mutex::new(Heard::default())),
        };
        let thread = Thread::default();
        let (_news, updates) = std::sync::mpsc::sync_channel(1);
        let (commands, _queue) = std::sync::mpsc::sync_channel(1);
        let (mut front, updates, commands) = FrontEnd::launched(
            Box::new(fake),
            Some(Session {
                location_scope: None,
                spell_provider: eq_client_core::spell_tables::Binding::new(
                    eq_client_core::spell_tables::Policy::Installed,
                ),
                updates,
                commands,
                worker: Box::new(thread.clone()),
            }),
        );
        front.account = "typed".into();
        front.password = Zeroizing::new("secret".into());
        let mut app = app(front, updates, commands);
        click_quit(&mut app);
        // The session stops and the world hears nothing more from it.
        assert!(thread.stopped.load(Ordering::SeqCst));
        assert!(
            app.world()
                .resource::<crate::online::Updates>()
                .0
                .lock()
                .unwrap()
                .is_none()
        );
        // The login screen shows with no reason, the account kept and the
        // password gone, and the character list is no more.
        let front = app.world().resource::<FrontEnd>();
        let online = app.world().resource::<OnlineState>();
        assert!(!front.running());
        assert_eq!(front.screen(online), Screen::Login);
        assert_eq!(front.status, "");
        assert_eq!(front.account, "typed");
        assert_eq!(front.password.as_str(), "");
        assert!(online.selection.is_none());
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
    }

    /// A run at a world's character list that came from the login screen,
    /// with the account typed, and the session's thread.
    fn launched_at_character_select() -> (App, Thread) {
        let fake = Fake {
            servers: vec![server("Example", "remembered")],
            heard: Arc::new(Mutex::new(Heard::default())),
        };
        let thread = Thread::default();
        let (_news, updates) = std::sync::mpsc::sync_channel(1);
        let (commands, _queue) = std::sync::mpsc::sync_channel(1);
        let (mut front, updates, commands) = FrontEnd::launched(
            Box::new(fake),
            Some(Session {
                location_scope: None,
                spell_provider: eq_client_core::spell_tables::Binding::new(
                    eq_client_core::spell_tables::Policy::Installed,
                ),
                updates,
                commands,
                worker: Box::new(thread.clone()),
            }),
        );
        front.account = "typed".into();
        (app(front, updates, commands), thread)
    }

    /// Presses Escape for one frame.
    fn escape(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    #[test]
    fn the_running_session_is_woken_once_a_frame_and_never_once_it_is_stopped() {
        let (mut app, thread) = launched_at_character_select();
        app.add_systems(PostUpdate, wake);
        app.update();
        app.update();
        assert_eq!(thread.wakes.load(Ordering::SeqCst), 2);
        // Escape stops the session within its frame, before the frame's end.
        escape(&mut app);
        assert!(thread.stopped.load(Ordering::SeqCst));
        app.update();
        assert_eq!(thread.wakes.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn escape_at_character_select_goes_back_to_the_login_screen_as_quit_does() {
        let (mut app, thread) = launched_at_character_select();
        escape(&mut app);
        assert!(thread.stopped.load(Ordering::SeqCst));
        let front = app.world().resource::<FrontEnd>();
        let online = app.world().resource::<OnlineState>();
        assert_eq!(front.screen(online), Screen::Login);
        assert_eq!(front.account, "typed");
        // The press that went back does nothing more on the login screen.
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
        // There, with nothing logging in, the next Escape quits (6.601) where
        // the login screen's keys run.
        assert_eq!(
            *app.world().resource::<crate::escape::Escape>(),
            crate::escape::Escape::Back
        );
        escape(&mut app);
        assert_eq!(
            *app.world().resource::<crate::escape::Escape>(),
            crate::escape::Escape::Quit
        );
    }

    #[test]
    fn escape_at_character_select_closes_a_window_first_and_waits_once_enter_world_is_asked() {
        let (mut app, thread) = launched_at_character_select();
        let window = app
            .world_mut()
            .spawn((
                crate::windows::WindowId::Options,
                Node::default(),
                crate::windows::Frame::default(),
            ))
            .id();
        app.world_mut()
            .resource_mut::<crate::windows::Stack>()
            .raise(crate::windows::WindowId::Options);
        escape(&mut app);
        assert_eq!(
            *app.world().resource::<crate::escape::Escape>(),
            crate::escape::Escape::Close(crate::windows::WindowId::Options)
        );
        assert!(!thread.stopped.load(Ordering::SeqCst));
        app.world_mut().despawn(window);
        // Once Enter World is asked, Escape stays on the loading screen.
        let mut online = app.world_mut().resource_mut::<OnlineState>();
        let asked = online.selection.take().unwrap().asked_to_enter();
        online.selection = Some(asked);
        escape(&mut app);
        assert!(!thread.stopped.load(Ordering::SeqCst));
        let front = app.world().resource::<FrontEnd>();
        assert_eq!(
            front.screen(app.world().resource::<OnlineState>()),
            Screen::Characters
        );
    }

    #[test]
    fn escape_at_character_select_without_a_login_screen_does_nothing() {
        let mut app = app(FrontEnd::default(), None, None);
        escape(&mut app);
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
        assert!(app.world().resource::<OnlineState>().selection.is_some());
    }

    #[test]
    fn quit_at_character_select_without_a_login_screen_leaves_the_game() {
        let mut app = app(FrontEnd::default(), None, None);
        click_quit(&mut app);
        assert_ne!(app.world().resource::<Messages<AppExit>>().len(), 0);
        assert!(app.world().resource::<OnlineState>().selection.is_some());
    }
    #[test]
    fn a_worker_without_a_receive_clock_stays_unknown() {
        let worker: Box<dyn Worker> = Box::new(Thread::default());
        assert!(worker.transport_freshness().is_none());
        worker.stop();
        assert!(worker.transport_freshness().is_none());
    }
}
