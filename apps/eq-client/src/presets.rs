//! The login servers the login screen offers: presets the player keeps in
//! `login-servers.txt` in the client's settings folder, each a login server
//! of one server type, with what the client remembers of playing there.
//! The file is the player's to edit, also while the client runs: the client
//! changes only the lines that remember the last account and world used and
//! the installation each needs, never a password.
use eq_client_core::atomic_file;
use eq_client_state::profile_files::check_version;
use eq_network::client::ServerProtocol;
use std::{
    fmt::Write as _,
    io,
    path::{Path, PathBuf},
};

/// The file's name in the settings folder.
pub const FILE: &str = "login-servers.txt";

/// The file's first line.
const HEADER: &str = "# eq-client login servers v1";

/// One login server the player can log in on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    /// What the login screen calls it, which no other preset shares.
    pub name: String,
    /// The server type, which decides how the session talks and which
    /// installation it needs: Titanium's for `EQEmu` and P99, the TAKP
    /// client's for TAKP and Quarm.
    pub protocol: ServerProtocol,
    /// The login server's address; none until the player or a launch names
    /// one, as for a stock emulator server's preset, which nothing guesses.
    pub host: Option<String>,
    /// The login server's port.
    pub port: u16,
    /// The installation of the official client this server type needs, once
    /// named: in the file, by a launch naming the preset with `--eq-dir`, or
    /// by the first session played here.
    pub installation: Option<PathBuf>,
    /// The account last logged in with here.
    pub account: Option<String>,
    /// The world last played on here.
    pub world: Option<String>,
}

impl Preset {
    /// A preset at the server type's usual login server, with nothing
    /// remembered; a stock emulator server's has only the usual port.
    pub fn new(name: &str, protocol: ServerProtocol) -> Self {
        let (host, port) = seed_endpoint(protocol);
        Self {
            name: name.to_owned(),
            protocol,
            host: host.map(str::to_owned),
            port,
            installation: None,
            account: None,
            world: None,
        }
    }

    /// Its section of the file; nothing for a server type this client cannot
    /// name, which is never written under another's name. No preset of one is
    /// read or seeded.
    fn text(&self) -> String {
        let Some(kind) = type_name(self.protocol) else {
            return String::new();
        };
        let mut text = format!("\n[{}]\ntype = {kind}\n", self.name);
        let _ = match &self.host {
            Some(host) => writeln!(text, "host = {host}"),
            // Left for the player to fill in.
            None => writeln!(text, "host ="),
        };
        let _ = writeln!(text, "port = {}", self.port);
        for (key, value) in self.remembered() {
            let _ = writeln!(text, "{key} = {value}");
        }
        text
    }

    /// What the client remembers of playing here, by its key in the file.
    fn remembered(&self) -> impl Iterator<Item = (&'static str, String)> {
        let installation = self.installation.as_deref();
        [
            (
                "installation",
                installation.map(|path| path.display().to_string()),
            ),
            ("account", self.account.clone()),
            ("world", self.world.clone()),
        ]
        .into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
    }
}

/// Every preset, and which was played last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presets {
    /// The preset last played on, by name.
    pub last: Option<String>,
    /// The presets, in the file's order.
    pub list: Vec<Preset>,
    /// Why the file is there and could not be read, for the log, where that
    /// is so: these presets, for this run only, are never saved over the
    /// player's own.
    pub unread: Option<String>,
}

impl Presets {
    /// One preset for each server type at its usual login server, where it
    /// has one, which a first run writes. The server type and login server
    /// the environment names (`EQ_PROTOCOL`, `EQ_LOGIN_HOST`,
    /// `EQ_LOGIN_PORT`), as today's launchers set them, go into that type's
    /// preset.
    pub fn seeded(environment: &Endpoint) -> Self {
        let mut seeds: Vec<_> = [
            ServerProtocol::Project1999,
            ServerProtocol::Quarm,
            ServerProtocol::EqEmu,
            ServerProtocol::Takp,
        ]
        .into_iter()
        .filter_map(|protocol| Some(Preset::new(seed_name(protocol)?, protocol)))
        .collect();
        let mut last = None;
        if let Some(protocol) = environment.protocol
            && let Some(preset) = seeds.iter_mut().find(|preset| preset.protocol == protocol)
        {
            environment.apply(preset);
            last = Some(preset.name.clone());
        }
        Self {
            last,
            list: seeds,
            unread: None,
        }
    }

    /// Reads the file's text. Lines it does not understand are skipped, and
    /// so is a preset without a known server type or a valid port, or with
    /// another's name.
    pub fn read(text: &str) -> Self {
        let mut presets = Self {
            last: None,
            list: Vec::new(),
            unread: None,
        };
        let mut current: Option<Section> = None;
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(name) = heading(line) {
                presets.finish(current.take());
                current = Some(Section::new(name));
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            match current.as_mut() {
                Some(section) => section.set(key, value),
                None if key == "last" && !value.is_empty() => {
                    presets.last = Some(value.to_owned());
                }
                None => (),
            }
        }
        presets.finish(current);
        presets
    }

    /// Adds a read section, if it makes a preset.
    fn finish(&mut self, section: Option<Section>) {
        let Some(preset) = section.and_then(Section::preset) else {
            return;
        };
        if self.find(&preset.name).is_none() {
            self.list.push(preset);
        }
    }

    /// The file's text.
    pub fn text(&self) -> String {
        let mut text = format!("{HEADER}\n");
        if let Some(last) = &self.last {
            let _ = writeln!(text, "last = {last}");
        }
        for preset in &self.list {
            text += &preset.text();
        }
        text
    }

    /// The presets in the settings folder: the file there, or, without one,
    /// the seeded presets, which are written there for the player to edit.
    /// Without a settings folder, or where the file there cannot be read, is
    /// not UTF-8 text or is a newer client's, the seeded presets, kept
    /// nowhere; `unread` then says why, as the log is not running yet.
    pub fn load(directory: Option<&Path>, environment: &Endpoint) -> Self {
        let Some(directory) = directory else {
            return Self::seeded(environment);
        };
        let error = match read_file(directory) {
            Ok(text) => return Self::read(&text),
            Err(error) => error,
        };
        let mut presets = Self::seeded(environment);
        if error.kind() == io::ErrorKind::NotFound {
            presets.save(Some(directory), 0);
        } else {
            presets.unread = Some(format!(
                "Cannot read the login servers' file, so nothing is saved to it: {error}"
            ));
        }
        presets
    }

    /// Saves what this run remembers of a preset, and the one last played, in
    /// the settings folder, in one step, so a crash never leaves half a file.
    /// The player may have changed the file since this run read it, so only
    /// those lines of it change. A failure is logged, and the presets live on
    /// for this run.
    pub fn save(&self, directory: Option<&Path>, index: usize) {
        let Some(directory) = directory.filter(|_| self.unread.is_none()) else {
            return;
        };
        let text = match read_file(directory) {
            Ok(text) => Ok(self.updated(&text, index)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(self.text()),
            Err(error) => Err(error),
        };
        let saved =
            text.and_then(|text| atomic_file::replace(&directory.join(FILE), text.as_bytes()));
        if let Err(error) = saved {
            tracing::warn!("Cannot save the login servers' file: {error}");
        }
    }

    /// The file's text with what this run remembers of a preset, and the one
    /// last played. Every other line stays as the player wrote it.
    fn updated(&self, text: &str, index: usize) -> String {
        let held = Self::read(text);
        let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let mut text = text.to_owned();
        for (at, preset) in self.list.iter().enumerate() {
            // A file that names no login server gets all that this run offers.
            if held.list.is_empty() || (at == index && held.find(&preset.name).is_none()) {
                text += &preset.text();
            }
        }
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        if let Some(preset) = self.list.get(index)
            && let Some(at) = lines.iter().position(|line| {
                heading(line).is_some_and(|name| name.eq_ignore_ascii_case(&preset.name))
            })
        {
            // The first installation named stays, so only the player changes it.
            let installed = held
                .find(&preset.name)
                .is_some_and(|at| held.list[at].installation.is_some());
            for (key, value) in preset.remembered() {
                if key != "installation" || !installed {
                    put(&mut lines, at + 1, key, &value);
                }
            }
        }
        if let Some(last) = &self.last {
            let header = lines.first().is_some_and(|line| line.starts_with('#'));
            put(&mut lines, usize::from(header), "last", last);
        }
        lines.push(String::new());
        lines.join(ending)
    }

    /// A preset's place, by its name in any case, so that a name differing
    /// only in case is taken too.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.list
            .iter()
            .position(|preset| preset.name.eq_ignore_ascii_case(name))
    }

    /// Names the installation a preset needs, if it names none yet: the
    /// first one named stays, so only the file changes it. Says whether it
    /// named one.
    pub fn name_installation(&mut self, index: usize, directory: &Path) -> bool {
        match self.list.get_mut(index) {
            Some(preset) if preset.installation.is_none() => {
                preset.installation = Some(directory.to_path_buf());
                true
            }
            _ => false,
        }
    }
}

/// The text of the settings folder's file.
///
/// # Errors
/// No file, or one that cannot be read, is not UTF-8 text or is a newer
/// client's.
fn read_file(directory: &Path) -> io::Result<String> {
    let text = std::fs::read_to_string(directory.join(FILE))?;
    check_version(&text, HEADER)?;
    Ok(text)
}

/// The name that begins a preset's section, where a line of the file is one.
fn heading(line: &str) -> Option<&str> {
    let name = line.trim().strip_prefix('[')?.strip_suffix(']')?;
    Some(name.trim())
}

/// Puts a setting into the section whose lines begin at `start`: over the
/// last line of its key, the one a read takes, or below the section's others.
fn put(lines: &mut Vec<String>, start: usize, key: &str, value: &str) {
    let (mut held, mut below) = (None, start);
    for (at, line) in lines.iter().enumerate().skip(start) {
        if heading(line).is_some() {
            break;
        }
        if let Some((name, _)) = line.split_once('=')
            && !name.trim_start().starts_with('#')
        {
            below = at + 1;
            if name.trim() == key {
                held = Some(at);
            }
        }
    }
    let line = format!("{key} = {value}");
    match held {
        Some(at) => lines[at] = line,
        None => lines.insert(below, line),
    }
}

/// The login server today's environment variables name, for launchers and
/// scripts written before presets: each part only where it is set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Endpoint {
    /// `EQ_PROTOCOL`.
    pub protocol: Option<ServerProtocol>,
    /// `EQ_LOGIN_HOST`.
    pub host: Option<String>,
    /// `EQ_LOGIN_PORT`.
    pub port: Option<u16>,
}

impl Endpoint {
    /// Reads the environment.
    ///
    /// # Errors
    /// Says which variable holds something that is not a server type or a
    /// port.
    pub fn from_environment() -> Result<Self, String> {
        let variable = |name| {
            std::env::var(name)
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let protocol = variable("EQ_PROTOCOL")
            .map(|value| {
                value
                    .parse::<ServerProtocol>()
                    .map_err(|error| format!("EQ_PROTOCOL={value:?}: {error}"))
            })
            .transpose()?;
        let port = variable("EQ_LOGIN_PORT")
            .map(|value| {
                value
                    .parse::<u16>()
                    .ok()
                    .filter(|port| *port != 0)
                    .ok_or_else(|| format!("EQ_LOGIN_PORT={value:?} is not a port number"))
            })
            .transpose()?;
        Ok(Self {
            protocol,
            host: variable("EQ_LOGIN_HOST"),
            port,
        })
    }

    /// Puts the login server's address, where set, into a preset.
    pub fn apply(&self, preset: &mut Preset) {
        if let Some(host) = &self.host {
            preset.host = Some(host.clone());
        }
        if let Some(port) = self.port {
            preset.port = port;
        }
    }
}

/// The login server a server type's preset starts at: P99's and Quarm's
/// own. A stock emulator server (`EQEmu`, TAKP) runs wherever its owner runs
/// it, so its preset starts with only the usual port, and no host until the
/// player or a launch names one: a guess such as this machine could log in
/// at another server's login there, such as a P99 login proxy's.
fn seed_endpoint(protocol: ServerProtocol) -> (Option<&'static str>, u16) {
    let (host, port) = protocol.default_endpoint();
    ((!protocol.is_stock()).then_some(host), port)
}

/// Whether the login screen starts on this server type for a player who has
/// chosen none.
pub const fn is_default(protocol: ServerProtocol) -> bool {
    match protocol {
        ServerProtocol::Project1999 => true,
        ServerProtocol::Quarm
        | ServerProtocol::EqEmu
        | ServerProtocol::EqEmuRof2
        | ServerProtocol::Takp => false,
    }
}

/// Whether a script logs in on this server type only where the launch names
/// its login server: Project 1999 is played only by someone who means to.
pub const fn scripts_must_name(protocol: ServerProtocol) -> bool {
    match protocol {
        ServerProtocol::Project1999 => true,
        ServerProtocol::Quarm
        | ServerProtocol::EqEmu
        | ServerProtocol::EqEmuRof2
        | ServerProtocol::Takp => false,
    }
}

/// The name a first run gives a server type's preset; none for a server type
/// this client offers no preset of.
pub const fn seed_name(protocol: ServerProtocol) -> Option<&'static str> {
    match protocol {
        ServerProtocol::Project1999 => Some("Project 1999"),
        ServerProtocol::Quarm => Some("Project Quarm"),
        ServerProtocol::EqEmu => Some("Local EQEmu"),
        ServerProtocol::Takp => Some("Local TAKP"),
        // A placeholder that cannot log in: no preset offers it.
        ServerProtocol::EqEmuRof2 => None,
    }
}

/// A server type's name in the file, which `EQ_PROTOCOL` also takes; none
/// for a server type this client cannot name.
const fn type_name(protocol: ServerProtocol) -> Option<&'static str> {
    match protocol {
        ServerProtocol::Project1999 => Some("p99"),
        ServerProtocol::Quarm => Some("quarm"),
        ServerProtocol::EqEmu => Some("eqemu"),
        ServerProtocol::Takp => Some("takp"),
        // A placeholder that cannot log in: no preset names it.
        ServerProtocol::EqEmuRof2 => None,
    }
}

/// A preset as its section of the file is read.
struct Section {
    name: String,
    protocol: Option<ServerProtocol>,
    host: Option<String>,
    port: Option<u16>,
    installation: Option<PathBuf>,
    account: Option<String>,
    world: Option<String>,
}

impl Section {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            protocol: None,
            host: None,
            port: None,
            installation: None,
            account: None,
            world: None,
        }
    }

    fn set(&mut self, key: &str, value: &str) {
        let text = (!value.is_empty()).then(|| value.to_owned());
        match key {
            "type" => self.protocol = value.parse().ok(),
            "host" => self.host = text,
            "port" => self.port = value.parse().ok().filter(|port| *port != 0),
            "installation" => self.installation = text.map(PathBuf::from),
            "account" => self.account = text,
            "world" => self.world = text,
            _ => (),
        }
    }

    /// The preset, when the section names a server type this client can
    /// name. A missing host or port is the type's usual one, where it has
    /// one.
    fn preset(self) -> Option<Preset> {
        let protocol = self
            .protocol
            .filter(|protocol| type_name(*protocol).is_some())?;
        let (host, port) = seed_endpoint(protocol);
        (!self.name.is_empty()).then_some(())?;
        Some(Preset {
            name: self.name,
            protocol,
            host: self.host.or_else(|| host.map(str::to_owned)),
            port: self.port.unwrap_or(port),
            installation: self.installation,
            account: self.account,
            world: self.world,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_keep_to_their_file_and_never_a_password() {
        let mut presets = Presets::seeded(&Endpoint::default());
        assert_eq!(presets.last, None);
        assert_eq!(
            presets
                .list
                .iter()
                .map(|preset| (preset.protocol, preset.host.as_deref(), preset.port))
                .collect::<Vec<_>>(),
            [
                (
                    ServerProtocol::Project1999,
                    Some("login.eqemulator.net"),
                    5998
                ),
                (
                    ServerProtocol::Quarm,
                    Some("loginserver.takproject.net"),
                    6000
                ),
                // A stock emulator server's login server is nowhere guessed.
                (ServerProtocol::EqEmu, None, 5998),
                (ServerProtocol::Takp, None, 6000),
            ]
        );
        presets.last = Some("Local EQEmu".into());
        let local = &mut presets.list[2];
        local.installation = Some(PathBuf::from("C:/EverQuest"));
        local.account = Some("example".into());
        local.world = Some("Example World".into());
        let text = presets.text();
        assert!(text.starts_with(HEADER));
        assert!(text.contains(
            "[Local EQEmu]\ntype = eqemu\nhost =\nport = 5998\n\
             installation = C:/EverQuest\naccount = example\nworld = Example World\n"
        ));
        assert!(!text.contains("password"));
        assert_eq!(Presets::read(&text), presets);
    }

    #[test]
    fn a_first_run_seeds_the_server_type_and_address_the_environment_names() {
        let environment = Endpoint {
            protocol: Some(ServerProtocol::Takp),
            host: Some("192.168.1.20".into()),
            port: None,
        };
        let presets = Presets::seeded(&environment);
        assert_eq!(presets.last.as_deref(), Some("Local TAKP"));
        let takp = &presets.list[presets.find("Local TAKP").unwrap()];
        assert_eq!(
            (takp.host.as_deref(), takp.port),
            (Some("192.168.1.20"), 6000)
        );
        // The other stock emulator server's preset still names none.
        assert_eq!(
            presets.list[presets.find("Local EQEmu").unwrap()].host,
            None
        );
    }

    #[test]
    fn no_preset_offers_or_names_the_rof2_placeholder() {
        let rof2 = ServerProtocol::EqEmuRof2;
        assert_eq!(seed_name(rof2), None);
        assert_eq!(type_name(rof2), None);
        // Neither a first run nor an environment naming it seeds one.
        let environment = Endpoint {
            protocol: Some(rof2),
            host: Some("127.0.0.1".into()),
            port: Some(5999),
        };
        let presets = Presets::seeded(&environment);
        assert!(presets.list.iter().all(|preset| preset.protocol != rof2));
        assert_eq!(presets.last, None);
        // `EQ_PROTOCOL` reads through the same parse, which knows no name for it.
        for name in ["eqemu-rof2", "eqemu_rof2", "eq_emu_rof2", "rof2"] {
            assert!(name.parse::<ServerProtocol>().is_err(), "{name}");
        }
        // A file naming it, by any spelling, is skipped like any unknown type.
        let presets = Presets::read(
            "[A]\ntype = eqemu-rof2\n\
             [B]\ntype = eq_emu_rof2\n\
             [C]\ntype = rof2\n\
             [Home]\ntype = eqemu\n",
        );
        let names: Vec<_> = presets
            .list
            .iter()
            .map(|preset| preset.name.as_str())
            .collect();
        assert_eq!(names, ["Home"]);
        // And one held in memory is never written.
        let mut held = Presets::read("[Home]\ntype = eqemu\n");
        held.list.push(Preset::new("Placeholder", rof2));
        assert!(!held.text().contains("Placeholder"));
    }

    #[test]
    fn a_preset_keeps_the_first_installation_it_is_named_with() {
        let mut presets = Presets::seeded(&Endpoint::default());
        assert!(presets.name_installation(3, Path::new("C:/TAKP")));
        assert!(!presets.name_installation(3, Path::new("C:/EverQuest")));
        assert!(!presets.name_installation(9, Path::new("C:/TAKP")));
        assert_eq!(
            presets.list[3].installation.as_deref(),
            Some(Path::new("C:/TAKP"))
        );
    }

    #[test]
    fn a_hand_edited_file_keeps_what_makes_sense() {
        let presets = Presets::read(
            "last = Home\n\
             [Home]\ntype = eqemu\nhost = 10.0.0.5\nshiny = yes\n\
             [Nameless type]\nhost = 10.0.0.6\n\
             [Bad port]\ntype = takp\nport = none\n\
             [HOME]\ntype = takp\n\
             [Elsewhere]\ntype = project1999\nport = 5999\naccount =\n",
        );
        assert_eq!(presets.last.as_deref(), Some("Home"));
        let names: Vec<_> = presets
            .list
            .iter()
            .map(|preset| preset.name.as_str())
            .collect();
        // A section without a type is skipped, a bad port reads as the
        // type's own, and a name already taken, in any case, is skipped.
        assert_eq!(names, ["Home", "Bad port", "Elsewhere"]);
        assert_eq!(
            (presets.list[0].host.as_deref(), presets.list[0].port),
            (Some("10.0.0.5"), 5998)
        );
        assert_eq!(presets.list[1].port, 6000);
        assert_eq!(presets.list[2].port, 5999);
        // Without a host, a stock emulator server's preset names none, and
        // P99's is P99's own.
        assert_eq!(presets.list[1].host, None);
        assert_eq!(
            presets.list[2].host.as_deref(),
            Some("login.eqemulator.net")
        );
        assert_eq!(presets.list[2].account, None);
    }

    #[test]
    fn the_settings_folder_keeps_the_seeded_presets_and_what_the_player_edits() {
        let directory =
            std::env::temp_dir().join(format!("eq-client-presets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        let mut presets = Presets::load(Some(&directory), &Endpoint::default());
        assert_eq!(presets.list.len(), 4);
        // The player names a login server while the client runs, then plays
        // on another.
        let file = directory.join(FILE);
        let edited = std::fs::read_to_string(&file)
            .unwrap()
            .replace("type = takp\nhost =", "type = takp\nhost = 10.0.0.5");
        std::fs::write(&file, edited).unwrap();
        presets.list[0].account = Some("someone".into());
        presets.save(Some(&directory), 0);
        let mut expected = presets.clone();
        expected.list[3].host = Some("10.0.0.5".into());
        let reread = Presets::load(Some(&directory), &Endpoint::default());
        std::fs::remove_dir_all(&directory).unwrap();
        assert_eq!(reread, expected);
    }

    #[test]
    fn a_save_changes_only_the_lines_that_remember_the_preset() {
        let mut presets = Presets::read(
            "last = Away\n[Home]\ntype = eqemu\n[Away]\ntype = takp\ninstallation = C:/TAKP\n",
        );
        // Since then the player has written a comment, a host, another
        // installation and a section with a mistake in it.
        let edited = "# eq-client login servers v1\n\
             last = Away\n\
             \n\
             [home]\n\
             type = eqemu\n\
             host = 10.0.0.5\n\
             account = before\n\
             \n\
             # A friend's\n\
             [Friend]\n\
             type = eqemulator\n\
             host = 10.0.0.6\n\
             \n\
             [Away]\n\
             type = takp\n\
             installation = D:/TAKP\n";
        presets.last = Some("Home".into());
        let home = &mut presets.list[0];
        home.installation = Some("C:/EverQuest".into());
        home.account = Some("someone".into());
        home.world = Some("Example World".into());
        let after_home = edited.replace("last = Away", "last = Home").replace(
            "account = before\n",
            "account = someone\ninstallation = C:/EverQuest\nworld = Example World\n",
        );
        assert_eq!(presets.updated(edited, 0), after_home);
        // Windows' line ends stay too.
        let windows = |text: &str| text.replace('\n', "\r\n");
        assert_eq!(presets.updated(&windows(edited), 0), windows(&after_home));
        // Of the other, the installation the file names stays.
        presets.last = Some("Away".into());
        presets.list[1].account = Some("someone".into());
        assert_eq!(
            presets.updated(edited, 1),
            format!("{edited}account = someone\n")
        );
    }

    #[test]
    fn a_save_adds_the_preset_the_file_lacks() {
        let presets = Presets::seeded(&Endpoint::default());
        let names = |text: &str| {
            let presets = Presets::read(&presets.updated(text, 1));
            presets
                .list
                .into_iter()
                .map(|preset| preset.name)
                .collect::<Vec<_>>()
        };
        // The others that the player took out stay out.
        assert_eq!(
            names("[Home]\ntype = eqemu"),
            ["Home", "Project Quarm"],
            "in a file without an end to its last line"
        );
        // A file that names none starts like a first run's.
        let seeds = ["Project 1999", "Project Quarm", "Local EQEmu", "Local TAKP"];
        assert_eq!(names("# Nothing here\n"), seeds);
        assert_eq!(names(""), seeds);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_replaced() {
        let directory =
            std::env::temp_dir().join(format!("eq-client-presets-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        // A folder of the file's name refuses the read on every system, and
        // an empty one would give way to a renamed file on some.
        let kept = directory.join(FILE).join("kept");
        std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
        std::fs::write(&kept, "mine").unwrap();
        let mut presets = Presets::load(Some(&directory), &Endpoint::default());
        assert_eq!(presets.list.len(), 4, "this run still offers the seeds");
        assert!(presets.unread.is_some());
        presets.name_installation(0, Path::new("C:/EverQuest"));
        presets.save(Some(&directory), 0);
        let names: Vec<_> = std::fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [FILE], "and leaves no staging file");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), "mine");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_file_in_another_encoding_or_a_newer_format_is_never_replaced() {
        let directory =
            std::env::temp_dir().join(format!("eq-client-presets-format-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let file = directory.join(FILE);
        for (theirs, reason) in [
            (
                &b"[P99]\ntype = p99\ninstallation = C:\\Spiele\\f\xfcr P99\n"[..],
                "UTF-8",
            ),
            (&b"\xff\xfe[\0P\x009\x009\0]\0"[..], "UTF-8"),
            (
                &b"# eq-client login servers v2\n[P99]\ntype = p99\n"[..],
                "a newer version of this client wrote it",
            ),
        ] {
            std::fs::write(&file, theirs).unwrap();
            let mut presets = Presets::load(Some(&directory), &Endpoint::default());
            assert_eq!(presets.list.len(), 4, "this run still offers the seeds");
            let unread = presets.unread.clone().unwrap();
            assert!(unread.contains(reason), "{unread}");
            presets.name_installation(0, Path::new("C:/EverQuest"));
            presets.save(Some(&directory), 0);
            assert_eq!(std::fs::read(&file).unwrap(), theirs);
        }
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
