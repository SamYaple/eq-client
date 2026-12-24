# Playing on Windows

[Documentation index](README.md)

How to install the client, start it for the first time and report a problem.

## What you need

- A 64-bit PC with Windows 10 or 11 and an up-to-date graphics driver. The driver
  matters: with a current one the client draws with Vulkan, which is much faster than
  the DirectX 12 it uses otherwise.
- A Titanium EverQuest folder with Project 1999's newest files in it. If the original
  client gets you onto Project 1999 from that folder, it is ready.

## Install and start

1. Download `eq-client-vX.Y.Z-x86_64-pc-windows-msvc.exe` from the
   [releases page](https://github.com/eq-p99-tools/eq-client/releases).
2. Put it in your EverQuest folder, the one that holds `eqgame.exe`. The original client
   keeps working from there as before.
3. Double-click it. There is nothing else to install. For a shortcut, right-click the
   file and choose to make one; the shortcut starts it in the right folder.
4. The login screen starts on Project 1999. Enter your account name and password, press
   Connect, then choose a world and a character. The client never saves your password.

If a box says that it found no EverQuest installation, it names the folder it looked in.
Move the client into your EverQuest folder and start it there.

To update, close the client and replace the file with the newer one. Nothing tells you
yet that there is a new version. Your settings stay: they are in `%APPDATA%\eq-client`,
apart from the original client's. To open that folder, paste its name into the address
bar of a File Explorer window.

## What to expect

- **Trading:** try a trade with something cheap before you hand over anything you would
  miss.
- **A zone's first visit:** the client prepares a walking map of the zone, which can take
  half a minute or more. Walking works meanwhile, but `/find` waits for it.
- **Merchants:** if U does nothing beside a merchant, right-click the merchant.
- **Destroying an item:** the question can open over the Actions window. Drag it aside.
- **Skins:** the default skin, Velious and one Rustle skin have been tried. If another
  one looks wrong, a report with a screenshot helps.

[Controls, maps and chat](controls.md) has the keys, [Settings](settings.md) the options,
and [Departures](departures.md) what differs from the original on purpose.

## Report a problem

Use [this form](https://github.com/eq-p99-tools/eq-client/issues/new?template=problem.yml).
It asks what you did, what happened and which version you play.

**Don't use `/bug`, `/feedback` or `/petition` for this client's problems.** They go to the
staff of the server you play on, who don't make this client.

If the client crashed, stopped drawing or closed by itself, it left a folder for that time
in `%APPDATA%\eq-client\crash-reports`. If it closed without a word, start it once more
first, because the next start writes that report. Then:

1. Open the newest folder there.
2. Paste the text of `report.md` into the form. It holds no names and no folder paths.
3. Keep `minidump.dmp` to yourself unless a developer asks you for it, and never post it
   anywhere: **it can hold your password.**
4. The other files can hold character names and folder paths. Look through them before
   you share them.

Reports on GitHub are public. Leave out account names, and cover other players' names in
screenshots if they matter to anyone. [Crash and hang reports](crash-reports.md) says more
about each file.
