# Script workbench

The script workbench lets you edit and run sequences of actions while playing your character. Log in normally, click the EQ menu at the bottom right, choose `Tools` and then `Scripts`, and write a script or load one from disk. Scripts starts closed unless you explicitly request `--script-editor`. Run uses your current character, zone, target, inventory and spell setup. You do not need login commands, a character name in the script, or a special launch mode.

The movable window has Editor, Execution and Help tabs. Edit your script, choose Run, and watch the current line in Execution. Stop returns control so you can revise and run it again. Close the workbench with its titlebar × and reopen it from the EQ menu when needed; your document and run remain available.

Scripts are small UTF-8 text files with one statement per line. They use the normal client controls and can choose which actions to run using typed variables and current client observations. Loading a file never executes it. The in-game Help and GitHub use the same Markdown files.

[Quick start and examples](examples.md)

[Language and command reference](reference.md)

[Variables, conditions and loops](language.md)

[UI target reference](targets.md)

[Run controls and troubleshooting](running.md)

[Local file control and explicit recovery](control.md)

[Vim and Neovim syntax plugin](vim.md)

The in-game Help tab keeps a clickable breadcrumb above the article as you scroll. The links inside each document remain available in both the game and GitHub.

## Files and editing

Keep scripts in the `Scripts` folder inside your EQ installation. The Editor's library lists folders and `.eqscript`, `.script`, and `.txt` files. The `.eqscript` suffix is hidden in the list; actual filenames are unchanged. Click a folder to browse it, Up to return, and a file to load it. Refresh picks up files added or renamed in an external editor. Nested folders are supported; no full path is needed. `Files` collapses or restores the library panel to give the editor more room without losing your folder or document.

New starts a blank buffer. Give it a name relative to Scripts, such as `practice/camera.eqscript`, then Save. Missing folders are created on save; an installation you cannot write to reports an error and preserves the buffer. Save writes the buffer; a different name creates a separate file. Reload reads the current document again. Unsaved edits require an explicit Discard edits confirmation before New, opening another file, or Reload. Save before exiting the client; unsaved buffers live only for the current session.

If the file changed externally, Save refuses to replace it. Save your buffer to a new path or Reload.

The editor includes syntax highlighting, line numbers, selection, multiline entry, clipboard copy/cut/paste, undo/redo, Tab indentation, cursor navigation, and scrolling. Highlighting colours commands, statement keywords, types, numbers, quoted text, client fields, `known` and `stale`, declared variables, key chords and comments. A leading word that is not a command, and a dotted name that is not a client field, show in red.

The parser checks the buffer as you type, with the same rules Run uses. Each error gets a red wavy underline under the word it is about, such as an unknown command, a malformed argument list, an unknown variable or an operator with mismatched types, and the line number turns red. Hover the underline or the line number for the explanation. Every error is also listed under the editor, including limits that apply to the whole script; click an entry to move the cursor to its line. The validation summary reports the error count and first error. Execution also shows highlighted source and follows the running line. Autocomplete is not enabled.

## Running

Run executes the current buffer without saving it. The Execution tab follows the current source line and retains the final result and recent events. During a run the source is read-only; edits made externally affect a later load and run.

Actions use the state that exists when they execute. Select a target yourself before a script that acts on that target, and have the relevant spell, item or window available. The script does not choose another character or log you in automatically.

Pause finishes the current action, then pauses with held inputs released. Step executes one statement from a pause. Resume continues; Stop immediately releases synthetic input and stops the scenario. Closing the window does not stop a run. Scripts has no minimized state.

Scripts run without the client window's focus on every server, so you can use another application meanwhile. A run ends when your own movement keys or mouse steering take the character, or when you press a key or button in the client while the script is holding one of its own. Other input in the client makes the run wait until it stops. `--script-background` only asks for a window that does not take focus as it opens. The runtime bounds and local-only command restrictions apply everywhere. See Run controls for input ownership and time limits.

## Other entry points

Offline previews and command-line scripts use the same workbench and executor. `--script-editor` opens the window at launch; `--script` can still start a file from an explicit path. These are optional tools for testing and repeatable startup, not prerequisites for in-game scripting. A file supplied with `--script` starts from its validated snapshot; Reload it before replacing it, or save a copy under Scripts with a relative name.
