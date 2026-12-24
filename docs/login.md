# Logging in

[Documentation index](README.md)

## Choose an installation

Use Titanium with P99 or EQEmu, and a TAKP installation with Quarm or TAKP.
The installation supplies terrain, models, UI, strings and spell data. Titanium
servers' requested integrity files are measured when requested, after login-server
selection. On every server, P99 included, a requested file whose size and
modification time match the cache is answered from it; any other requested file is
read in full. The cache cannot see an edit that keeps a file's size and restores its
modification time; such a file is answered from the cache until the server refuses
it. A refusal clears the refused files from the cache, so the next login rereads
them. To clear the cache by hand, delete `asset-checksums-v1.json` from this
client's settings directory (see [settings](settings.md)); the next check rereads
every file it asks for. Quarm does not use the Titanium integrity path. Keep the
installation patched for the server you use.

```console
cargo run -p eq-client --release --locked -- --eq-dir "/path/to/EverQuest"
```

Players don't need the option: they [start the client](playing.md) in their
EverQuest folder. The client uses the first of these:

1. the folder in `--eq-dir`, or in `EQ_CLIENT_DIR`;
2. the folder it starts in, if that holds an installation;
3. the installation saved for the starting preset.

If there is none, it says so and ends. `--online` passes over a start folder that
clearly holds the other client than its preset needs.

One process uses one installation. A run that uses the folder it started in plays
every preset of that folder's client there. Any other preset that has a saved
installation of its own relaunches the client with that directory.

## Login, world and character selection

Normal launch opens the login screen. Choose a preset, enter account and
password, and press Connect or Enter. Tab moves between fields. Choose a world
from the login server's list, then a character and Enter World. Up/Down and Enter
also navigate the lists. No preconfigured character name is required.

While the live scene plays behind the login screen, the skin's login controls stand
at the window's right, where the scene darkens gently, with no frame round them. The
client cuts the logo over them out of the installed skin's login picture as it runs;
if that picture has no logo, it takes the logo of another installed skin, or leaves it
out. The login server button sits over the logo, the navmesh batch under the controls,
and the skin's trademark lines at the window's bottom left. The world list stays in
the middle, over the scene. In a window smaller than 800 by 600 the login screen shows
whole on black, as it does without the scene.

Escape backs out of an in-progress login or a list once other applicable UI
actions have been handled. Leaving character selection returns to login, not
the world list: the original login session has ended and the password is not
retained. Login failures leave their reason visible for another attempt.

Character selection starts on the character last played with this login profile on
this world, or on the first in the list if there is none or it is gone. A character
just created comes first.

Character selection previews the chosen character's dressed model standing in
its zone, on every server type the client supports. If this login profile has a
saved in-world location for that exact world and character, and the character
list names the same zone, the preview stands there. Otherwise it uses the zone's
curated spot. This affects the preview only; entering the world always uses the
server's placement. The camera keeps its usual orbit and controls.

## Create a character

Click an empty **Create New Character** slot, or press **C** at character
selection. Creation is offered on P99, Titanium EQEmu, Quarm and TAKP when fewer
than eight slots are occupied.

1. Type a name or choose Generate name, then choose race, class and gender.
2. Choose a face and the appearance options offered for that race and gender.
   The installed model shows the result; turn it, switch to a face close-up,
   or choose Randomize appearance.
3. Distribute the stat points using +/-, or choose Suggested allocation.
4. Choose a deity and starting city, review the choices, then Create Character.
   Titanium EQEmu also offers starting in its tutorial.

Race/class choices follow the session's era policy and reported expansion mask.
Changing race or class resets the stat allocation and reconciles deity/city
choices. The form enforces base stats, the point budget and each stat's limit;
it sends the correct city index or zone ID for the protocol generation. P99
uses classic faces. Titanium EQEmu, Quarm and TAKP offer Luclin hair, beard,
eye, head-detail and tattoo choices where the race supports them. Preview models,
textures and color palettes come from the local installation.

Generate name asks P99/Titanium worlds for a suggestion. EQMac worlds do not
map that request, so Quarm and TAKP use a local generator, as their normal client
does. Its phonemes are original data, not the official client's name tables.
Generating a name does not reserve it. The server still approves the name when
you submit; it can refuse names or custom combinations. Late suggestions cannot
replace manual edits, a different draft, or a character already submitted.

Enter advances pages and submits on the final page. Tab toggles name editing;
Ctrl+A replaces the name. Cancel or Escape discards an unsent draft. A refusal
keeps the draft editable. While waiting, editing and duplicate submission are
blocked; Disconnect leaves the session. After a 60-second timeout, reconnect and
check the character list before retrying. Success returns to the refreshed list
with the new character selected; Enter World remains a separate action.

To delete a character where the server offers deletion, select it and choose
Delete Character (Delete on the keyboard). The confirmation names the exact
character; Yes submits once, and No cancels. Any new character list invalidates
an unanswered confirmation. Creation and Enter World wait while a submitted
attempt is uncertain. Back / Disconnect stays available, including in the
fallback list; reconnect to inspect the list if the outcome is unconfirmed.

The client reports a character absent only when a refreshed list omits that name.
This is a list observation, not a correlated deletion acknowledgment or proof of
permanent removal. A name still listed, a timeout, or a disconnect proves no
deletion outcome. The optional script commands use the same ordinary policies
and sender; `delete NAME confirm NAME` requires the exact listed spelling.

## Login presets

`login-servers.txt` lives in this client's settings directory. First launch seeds
Project 1999, Project Quarm, Local EQEmu and Local TAKP presets. Local emulator
presets need an explicit host; they do not guess that a loopback listener is the
right service. For example, this is fake local configuration, not credentials:

```ini
# eq-client login servers v1
last = Home server

[Home server]
type = eqemu
host = 192.168.1.20
port = 5998
installation = C:\EverQuest
```

The type is `p99`, `quarm`, `eqemu` or `takp`. `--preset "Home server"` selects
one by name. For a preset needing a different installation, name it in the file
or start the client from that installation's folder.

A new player's login screen starts on Project 1999, and after that on the preset last
played. Nothing connects until you press Connect.

A script plays on Project 1999 only if the launch names its login server, with
`--preset`, `EQ_PRESET`, `EQ_PROTOCOL` or `EQ_LOGIN_HOST`. Without one of these, its
`login()` step stops there, and `--online` with `--script` or `--script-control`
refuses to start.

The client remembers the last preset, account name, world and installation, but
never stores a password in this file. It changes only the lines for these, so you
can edit the rest while it runs. Your edits count from the next start. The client
may seed account/world choices from the installed Titanium client's `eqhost.txt`
and `eqlsPlayerData.ini`; these are read only. Presets and character settings still
contain identifying information and should stay private.

## Optional automatic login

Interactive login is the normal entry point. Launchers can skip individual
screens using these options:

| Option or environment | Effect |
| --- | --- |
| `--preset`, `EQ_PRESET` | Choose the starting login preset |
| `--online` | Skip login fields using `EQ_ACCOUNT` and `EQ_PASSWORD` |
| `EQ_PROTOCOL` | Choose `p99` (default), `quarm`, `eqemu` or `takp` when selecting a launch preset by type |
| `EQ_LOGIN_HOST`, `EQ_LOGIN_PORT` | Override the launch login endpoint |
| `--server`, `EQ_SERVER` | Choose the exact listed world name without its picker |
| `--character`, `EQ_CHARACTER` | Enter a named character without its picker |
| `--session-seconds` | End each network session after this many seconds, including admission |

World/character overrides apply to the starting preset. Omit them to retain
selection screens. For P99, choose the Blue or Green entry from the live world
list; its displayed name is the value to use for `--server`.

Account/password values are environment inputs, never command-line arguments.
Use a private launcher or secret manager; do not save them in shared scripts or
screenshots. For Quarm, select its preset (or `EQ_PROTOCOL=quarm` for an automatic
launch) and a TAKP directory. [Support](../SUPPORT.md) says where to see what
Quarm offers.

The window's close action cancels and joins the session worker. Camp provides the
game's normal logout flow where offered. Before reconnecting a character from
another client, allow the server's logout timeout if it has not released the
previous session.

## Machine information

The P99 session policy sends the installed-client-style weekly machine report
before world entry: processor, display adapter, memory and screen dimensions
as this computer has them, and Windows 11 as the system on every platform.
Memory is capped at 1,024 MB physical and 2,048 MB virtual, as in the installed
client's own report. Windows 11 goes out as version 10.0; the report has no
build number, so it reads the same as Windows 10.
Its last-send date is kept in this client's own `eqclient.ini`; installation
configuration is only read. Other server policies do not request this report in
the locked networking revision. Some non-Windows field mappings remain
provisional; native Windows and other platforms are not equivalent evidence.
