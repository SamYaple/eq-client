//! The app's side of the login screen: the presets it offers, the sessions
//! it starts on them, and what it remembers of each. A run uses one
//! installation of the official client, so a preset whose server type
//! needs another opens the client again with that one.
use crate::{
    presets::{Endpoint, Preset, Presets},
    session::{Login, SessionOptions, SessionWorker},
};
use eq_client_assets::{
    spells::Definitions,
    ui::{Detected, InstalledClient},
};
use eq_client_render::{Availability, Connection, LoginServer, Logins, Session};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
};
use zeroize::Zeroizing;

/// The installation a run uses, and the official client it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installation {
    /// Where it is.
    pub directory: PathBuf,
    /// Which official client it holds.
    pub client: InstalledClient,
    /// Whether it is the folder the run started in, rather than one named for
    /// it. A player who starts the client in a folder plays from there, also
    /// where a preset still names the folder of an earlier start.
    pub started_in: bool,
}

/// The official client a server type's players install: the one whose
/// packets the server type speaks.
pub fn installed_client(protocol: eq_network::client::ServerProtocol) -> InstalledClient {
    crate::generations::installed_client(eq_client_core::GameDialect::from(protocol))
}

/// Whether a server type speaks Titanium's packets (P99 or stock `EQEmu`).
/// `RoF2` is refused before anything is sent, so it keeps the other branch
/// until the client knows its installation.
pub fn speaks_titanium(protocol: eq_network::client::ServerProtocol) -> bool {
    crate::generations::dialect(eq_client_core::GameDialect::from(protocol)).speaks_titanium
}

/// The official client the installation in `directory` holds, for a run at
/// the login screen: the one its own files mark ([`InstalledClient::detect`]),
/// else that of the presets naming it, the launch's own first. One neither
/// marks is taken to be Titanium's, as an offline run takes any, so a preset
/// of the other client never logs in on it until the preset names its own.
pub fn client_at(presets: &Presets, launch: usize, directory: &Path) -> InstalledClient {
    if let Detected::Clear(client) = InstalledClient::detect(directory) {
        return client;
    }
    holder(presets, launch, directory).map_or(InstalledClient::Titanium, |preset| {
        installed_client(preset.protocol)
    })
}

/// Whether a server needing `needed` may play from the installation in
/// `directory`: refused when the folder's own files clearly mark the other
/// client, since every file would be read by the wrong rules; a warning
/// when they mark both or neither, and the run reads it as `needed`'s.
///
/// # Errors
/// The refusal's line, naming the folder and both clients.
pub fn installation_check(
    directory: &Path,
    needed: InstalledClient,
) -> Result<Option<String>, String> {
    let folder = directory.display();
    let needs = crate::generations::client_name(needed);
    match InstalledClient::detect(directory) {
        Detected::Clear(found) if found != needed => Err(format!(
            "{folder} holds the {} installation, but this server needs the {needs}'s: \
             start the client from the {needs} folder",
            crate::generations::client_name(found)
        )),
        Detected::Clear(_) => Ok(None),
        Detected::Ambiguous => Ok(Some(format!(
            "{folder} has files of both the {}; reading it as the {needs}'s",
            client_names(" and the ")
        ))),
        Detected::Unclassified => Ok(Some(format!(
            "{folder} has none of the files that mark a {} installation; \
             reading it as the {needs}'s",
            client_names(" or ")
        ))),
    }
}

/// The preset that names the installation in `directory`: the launch's own,
/// else the first in the file.
fn holder<'a>(presets: &'a Presets, launch: usize, directory: &Path) -> Option<&'a Preset> {
    let names = |preset: &&Preset| preset.installation.as_deref() == Some(directory);
    presets
        .list
        .get(launch)
        .filter(names)
        .or_else(|| presets.list.iter().find(names))
}

/// The installation name of every generation detection can find, in
/// detection order, joined by `between`. A generation no file marks yet
/// (`RoF2`) is left out, since no folder is ever found to hold it.
fn client_names(between: &str) -> String {
    InstalledClient::ALL
        .into_iter()
        .filter(|client| client.detectable())
        .map(crate::generations::client_name)
        .collect::<Vec<_>>()
        .join(between)
}

/// What the launch says about its own preset: the login server today's
/// environment names, which wins over the preset's for this run alone, and
/// the world and character to go straight to.
#[derive(Clone, Debug, Default)]
pub struct Launch {
    /// The preset the run began on, by its place.
    pub preset: usize,
    /// Whether the launch named its login server, by a preset, a server type
    /// or an address, rather than beginning on what a player would find
    /// chosen.
    pub named: bool,
    /// `EQ_LOGIN_HOST` and `EQ_LOGIN_PORT`, where set.
    pub endpoint: Endpoint,
    /// `--server` or `EQ_SERVER`: the world, skipping the login server's list.
    pub server: String,
    /// `--character` or `EQ_CHARACTER`: the character, skipping the world's list.
    pub character: String,
}

impl Launch {
    /// Whether a script may log in on a preset with nobody at the login
    /// screen. Project 1999, where the login screen starts, takes one only
    /// from a launch that named its login server: a script that was told
    /// nothing never plays there by default.
    ///
    /// # Errors
    /// Says how to name the login server.
    pub fn takes_script(&self, presets: &Presets, index: usize) -> Result<(), String> {
        let named = self.named && index == self.preset;
        match presets.list.get(index) {
            Some(preset) if crate::presets::scripts_must_name(preset.protocol) && !named => {
                Err(format!(
                    "a script logs in on {} only where the launch names it, with --preset \"{}\" \
                     or EQ_PROTOCOL=p99",
                    preset.name, preset.name
                ))
            }
            _ => Ok(()),
        }
    }
}

/// The presets, and how this run logs in on them.
pub struct Launcher {
    presets: Presets,
    /// The settings folder the presets are kept in; none keeps nothing.
    directory: Option<PathBuf>,
    installation: Installation,
    options: SessionOptions,
    spell_definitions: Arc<Definitions>,
    launch: Launch,
    /// The arguments the client was started with, which it opens again
    /// with on another installation.
    arguments: Vec<OsString>,
}

impl Launcher {
    /// The launcher of a run.
    pub fn new(
        presets: Presets,
        directory: Option<PathBuf>,
        installation: Installation,
        options: SessionOptions,
        (launch, arguments): (Launch, Vec<OsString>),
    ) -> Self {
        let spell_definitions =
            Definitions::read(&installation.directory, &installation.client.spell_file())
                .unwrap_or_default()
                .into();
        Self {
            presets,
            directory,
            installation,
            options,
            spell_definitions,
            launch,
            arguments,
        }
    }

    /// Starts a fresh session on this launch's installation and base spells.
    ///
    /// # Errors
    /// Returns a session configuration error if the login cannot start.
    pub fn start(&self, login: Login) -> anyhow::Result<Session> {
        SessionWorker::start(login, &self.options, self.spell_definitions.clone())
    }

    /// The login a session on a preset makes: the launch's own login server,
    /// world and character on the launch's preset.
    ///
    /// # Errors
    /// Says why there is none: no such preset, or one that names no login
    /// server.
    pub fn login(&self, index: usize, account: &str, password: &str) -> Result<Login, String> {
        let preset = self
            .presets
            .list
            .get(index)
            .ok_or_else(|| "No such login server".to_owned())?;
        let mut preset = preset.clone();
        let launched = index == self.launch.preset;
        if launched {
            self.launch.endpoint.apply(&mut preset);
        }
        let host = preset.host.clone().ok_or_else(|| self.unnamed(&preset))?;
        let given = |value: &String| {
            if launched {
                value.clone()
            } else {
                String::new()
            }
        };
        Ok(Login {
            protocol: preset.protocol,
            host,
            port: preset.port,
            account: account.to_owned(),
            password: Zeroizing::new(password.to_owned()),
            server: given(&self.launch.server),
            character: given(&self.launch.character),
        })
    }

    /// Whether this run logs in on a preset, or opens the client again with
    /// its installation, or cannot. Each but the first names the folders
    /// involved, so one named for the wrong client shows and can be put
    /// right in the file. A preset naming no login server, where the launch
    /// names none for it either, logs in nowhere.
    fn availability(&self, index: usize, preset: &Preset) -> Availability {
        let launch_host = index == self.launch.preset && self.launch.endpoint.host.is_some();
        if preset.host.is_none() && !launch_host {
            return Availability::Unavailable(self.unnamed(preset));
        }
        let client = installed_client(preset.protocol);
        let here = &self.installation;
        let same_client = client == here.client;
        match &preset.installation {
            Some(_) if same_client && here.started_in => Availability::Here,
            Some(directory) if same_client && *directory == here.directory => Availability::Here,
            // The preset names this run's own folder, whose files mark the
            // other client: opening it again would read the same files.
            Some(directory) if *directory == here.directory => {
                match installation_check(directory, client) {
                    Err(reason) => Availability::Unavailable(reason),
                    Ok(_) => Availability::Reopens(directory.display().to_string()),
                }
            }
            Some(directory) => Availability::Reopens(directory.display().to_string()),
            None if same_client => Availability::Here,
            None => {
                let named = holder(&self.presets, self.launch.preset, &here.directory)
                    .map(|holder| format!(", as {} names it", holder.name))
                    .unwrap_or_default();
                Availability::Unavailable(format!(
                    "Needs a {} installation; this run's, {}, is read as {}'s{named}. \
                     Start the client from the {} folder to play here",
                    crate::generations::client_name(client),
                    here.directory.display(),
                    crate::generations::client_name(here.client),
                    crate::generations::client_name(client),
                ))
            }
        }
    }

    /// Why a preset naming no login server logs in nowhere, and how to name
    /// one: in the file, or by a launch.
    fn unnamed(&self, preset: &Preset) -> String {
        let launch = format!("launch with --preset \"{}\" and EQ_LOGIN_HOST", preset.name);
        match &self.directory {
            Some(directory) => format!(
                "Names no login server yet: set its host in {}, or {launch}",
                directory.join(crate::presets::FILE).display()
            ),
            None => format!("Names no login server yet: {launch}"),
        }
    }

    /// Opens the client again on a preset with its installation, and keeps
    /// the preset as the last played.
    fn reopen(&mut self, index: usize) -> Result<Connection, String> {
        let preset = &self.presets.list[index];
        let installation = preset
            .installation
            .clone()
            .ok_or_else(|| "No installation for this server".to_owned())?;
        let arguments = reopen_arguments(&self.arguments, &preset.name, &installation);
        let executable = std::env::current_exe()
            .map_err(|error| format!("Cannot find eq-client to open again: {error}"))?;
        self.presets.last = Some(preset.name.clone());
        self.presets.save(self.directory.as_deref(), index);
        let mut command = std::process::Command::new(executable);
        command.args(arguments);
        // The new run reads its login server from the preset alone.
        for variable in LAUNCH_VARIABLES {
            command.env_remove(variable);
        }
        command
            .spawn()
            .map_err(|error| format!("Cannot open eq-client again: {error}"))?;
        Ok(Connection::Reopened)
    }
}

/// The environment's login details, which a launch alone uses.
const LAUNCH_VARIABLES: [&str; 9] = [
    "EQ_PRESET",
    "EQ_PROTOCOL",
    "EQ_LOGIN_HOST",
    "EQ_LOGIN_PORT",
    "EQ_SERVER",
    "EQ_CHARACTER",
    "EQ_ACCOUNT",
    "EQ_PASSWORD",
    "EQ_CLIENT_DIR",
];

/// The options this run's arguments carry that a run on another preset
/// takes from it instead, with whether each takes a value.
const PER_PRESET: [(&str, bool); 6] = [
    ("--preset", true),
    ("--eq-dir", true),
    ("--server", true),
    ("--character", true),
    ("--online", false),
    ("--offline", false),
];

/// The arguments for opening the client again on a preset with its
/// installation: this run's, without what belongs to its own preset.
fn reopen_arguments(arguments: &[OsString], preset: &str, installation: &Path) -> Vec<OsString> {
    let mut kept = Vec::new();
    let mut skip_value = false;
    for argument in arguments {
        if std::mem::take(&mut skip_value) {
            continue;
        }
        let text = argument.to_string_lossy();
        let option = PER_PRESET.iter().find(|(name, _)| {
            text == *name
                || text
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with('='))
        });
        match option {
            Some((name, takes_value)) => skip_value = *takes_value && text == *name,
            None => kept.push(argument.clone()),
        }
    }
    kept.extend([
        "--preset".into(),
        preset.into(),
        "--eq-dir".into(),
        installation.as_os_str().to_owned(),
    ]);
    kept
}

impl Logins for Launcher {
    fn installed_spell_definitions(&self) -> Option<Arc<Definitions>> {
        Some(self.spell_definitions.clone())
    }

    fn servers(&self) -> Vec<LoginServer> {
        // The official client remembers its own last account and world at
        // its login server; a preset there that remembers neither yet starts
        // from them.
        let official = self
            .installation
            .client
            .settings(&self.installation.directory)
            .login();
        self.presets
            .list
            .iter()
            .enumerate()
            .map(|(index, preset)| {
                let availability = self.availability(index, preset);
                let seeds = availability == Availability::Here
                    && official
                        .server
                        .as_deref()
                        .is_some_and(|server| same_login_server(server, preset));
                let seed = |remembered: &Option<String>, official: &Option<String>| {
                    remembered
                        .clone()
                        .or_else(|| official.clone().filter(|_| seeds))
                };
                LoginServer {
                    name: preset.name.clone(),
                    account: seed(&preset.account, &official.account).unwrap_or_default(),
                    world: seed(&preset.world, &official.world),
                    availability,
                }
            })
            .collect()
    }

    fn first(&self) -> usize {
        self.launch.preset
    }

    fn connect(
        &mut self,
        server: usize,
        account: &str,
        password: &str,
    ) -> Result<Connection, String> {
        let preset = self
            .presets
            .list
            .get(server)
            .ok_or_else(|| "No such login server".to_owned())?;
        match self.availability(server, preset) {
            Availability::Here => (),
            Availability::Reopens(_) => return self.reopen(server),
            Availability::Unavailable(reason) => return Err(reason),
        }
        let login = self.login(server, account, password)?;
        self.start(login)
            .map(Connection::Session)
            .map_err(|error| format!("Cannot log in: {error}"))
    }

    fn played(&mut self, server: usize, account: &str, world: Option<&str>) {
        let Some(preset) = self.presets.list.get_mut(server) else {
            return;
        };
        preset.account = Some(account.to_owned());
        if let Some(world) = world {
            preset.world = Some(world.to_owned());
        }
        self.presets.last = Some(preset.name.clone());
        // The installation a preset first plays with is the one it needs.
        self.presets
            .name_installation(server, &self.installation.directory);
        self.presets.save(self.directory.as_deref(), server);
    }

    fn scripted(&self, server: usize) -> Result<(String, Zeroizing<String>), String> {
        self.launch.takes_script(&self.presets, server)?;
        let variable = |name| {
            std::env::var(name)
                .map_err(|_| "login needs EQ_ACCOUNT and EQ_PASSWORD in the environment".to_owned())
        };
        let account = variable("EQ_ACCOUNT")?;
        Ok((account, Zeroizing::new(variable("EQ_PASSWORD")?)))
    }
}

/// Whether the official client's login server, `host:port` or a bare host,
/// is the preset's; `localhost` and `127.0.0.1` are the same. A preset
/// naming no login server is at none.
fn same_login_server(official: &str, preset: &Preset) -> bool {
    let Some(preset_host) = preset.host.as_deref() else {
        return false;
    };
    let (host, port) = match official.trim().rsplit_once(':') {
        Some((host, port)) => (host.trim(), port.trim().parse::<u16>().ok()),
        None => (official.trim(), None),
    };
    let loopback = |host: &str| host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1";
    let same_host =
        host.eq_ignore_ascii_case(preset_host) || (loopback(host) && loopback(preset_host));
    same_host && port.is_none_or(|port| port == preset.port)
}

#[cfg(test)]
mod tests;
