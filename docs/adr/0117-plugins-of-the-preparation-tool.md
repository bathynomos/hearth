# 0117: Plugins of the preparation tool

Status: accepted (2027-01-02). The engine, the command `convert` and the settings of the window ([0118](0118-the-window-of-the-app.md)) are built. Amends [0091](0091-the-preparation-tool.md): in developer mode, the tool also prepares what programs of the player turn into games.

## Context
The preparation tool ([0091](0091-the-preparation-tool.md)) turns the player's files into packages for the console. It reads the formats that the console reads, and no other. Players have games in other forms, such as old archives, and may write the conversion themselves.

## Decision
### What a plugin is
- **A program of its own, in any language**, that takes the player's files and gives back a folder. The tool does the rest: title, cover, package, sending.
- **Behind a switch in the settings of the window, "Developer mode"**, off at first, where players read "extension", as the console has for the engines that players bring ([0020](0020-offline-first-and-player-engines.md)). BathynomOS ships, names and lists none.
- **On Windows, Linux and macOS**, where the window of the tool is planned to run.
- **It has the rights of the player's account.** The tool does not confine it, and says so when one is added.

### One folder that carries everything
A plugin is a folder with `plugin.toml` at its root, and all that it needs: its programs, their libraries, its data, for each system and processor. **Nothing is installed beside it, and nothing is downloaded**, neither when it is added nor when it runs.

To give it to the tool, the folder is made into a ZIP archive named `.bathynomos-plugin`. The tool checks it as it checks any archive of strangers, with at most 4 GiB once unpacked, then copies it whole into its own data folder, under the plugin's id. A plugin with the same id is replaced, and what the player gave to it stays. While one is being written, `bathynomos-prepare convert --plugin <folder>` uses its folder in place.

ZIP archives made on Windows do not say which files are programs, so the tool lets every file of a plugin be run.

### The manifest
```toml
format = 1                  # a larger value needs a newer tool
id = "zip-game"             # [a-z0-9-], 1 to 32 characters, no name that Windows keeps, such as nul
name = "Zip archives"       # shown to the player, 60 characters at most
version = "1.0.0"           # shown to the player, never compared
gives = "game"              # the kind of folder it makes

[takes]
files = ["zip"]             # extensions, in lower case, without the dot
several = false             # true: the player may choose several files for one game

[exec]                      # one line for each system it runs on
windows-x86_64 = ["{plugin_dir}/bin/windows-x86_64/plugin.exe"]
linux-x86_64 = ["{plugin_dir}/bin/linux-x86_64/plugin"]
linux-aarch64 = ["{plugin_dir}/bin/linux-aarch64/plugin"]
macos-x86_64 = ["{plugin_dir}/bin/macos-x86_64/plugin"]
macos-aarch64 = ["{plugin_dir}/bin/macos-aarch64/plugin"]
```

- Every key above is required but `several`, which is false when absent. `exec` needs one system at least.
- `exec` is a program and its first arguments. `{plugin_dir}` is the folder where the plugin is. The program must be inside it. On a system without a line, the plugin is shown as not made for this computer.
- An unknown key refuses the manifest, so that a mistyped one is seen.
- A file that the tool reads by itself stays the tool's. The player can choose the plugin for one file.

Two parts can be left out. **Marks** tell files of one extension apart: the plugin takes a file that holds one of them, 1 to 32 bytes at a place. **Translations** give the texts of the manifest in other languages:

```toml
[takes]
files = ["iso"]
marks = [{ at = 32769, hex = "4344303031" }]

[translations.fr]
"Keep the text files" = "Garder les fichiers texte"
```

### Options, and files the player gives
A plugin can ask for settings. The tool draws them, so a plugin has no window of its own.

```toml
[[options]]
id = "notes"                # [a-z0-9_], 1 to 32 characters
type = "switch"             # "switch", "choice", "text" or "number"
label = "Keep the text files"
default = true              # required, of the type of the option

[[options]]
id = "size"
type = "choice"
label = "Size of the pictures"
choices = ["small", "large"]
default = "small"

[[files]]
id = "left_out"
label = "List of the names to leave out"
required = false
```

- **An option always has a value**: the player's, or its default. The player can prepare games without opening the settings.
- **A file is asked for once**: before the first game when it is required, in the settings when it is not. The tool remembers where it is, and asks again if it is no longer there.
- **It stays on that computer, where it is.** The tool gives its path to the plugin that asked for it and to no other. It does not read it, copy it or write its path in a log, and forgets it when the plugin is removed. The plugin must not put it in what it gives.

### Kinds of folders
A plugin says what it gives and what it takes by the name of a kind. **Two plugins follow one another when one gives the kind that the other takes. Neither knows the other.**

- **`game`** ends the chain: the tool must find exactly one game in the folder, with the readers it uses for the player's own files. A folder that is a Windows game is that game, whatever else it holds. Without a game, the folder holds only updates or add-ons that BathynomOS joins to a game it has ([0055](0055-updates-and-add-ons-of-imported-games.md)), which the tool copies to the drive as they are.
- **Any other kind starts with `x-`** and belongs to the plugins that use it. The one that takes it describes it:

```toml
[takes]
folder = "x-example"
required = ["program/main", "data.bin"]
optional = ["program/extra*", "languages/*/text.bin", "extras/"]
```

`*` stands for any part of one name. A path that ends with `/` allows all that is below it. Either list can be empty. A file that is in neither list refuses the folder, so that a misplaced file is seen at once rather than when the game is played.

**A game in several files goes through a chain that takes one at a time.** When the next plugin says `several = true` beside `folder`, the player may choose several files for one game. The tool calls the first plugin once for each file, then gives all the folders to the next in one call. Each folder bears the name of the player's file, without its extension, since that name can say what the file is. The order means nothing.

When the first plugin says `several = true` too, it receives all the files in one call instead, and gives one folder with all of them. It must then keep them apart in that folder, and never write two files of the player to the same place.

`takes` has either `files` or `folder`. When several plugins can take the same thing, the player chooses. A plugin comes at most once in a chain. When nothing takes a kind, the tool says so before it starts.

### The call
```
<exec> <output folder> <input> [<input>...]
```

| | |
|---|---|
| Output folder | Exists and is empty |
| Inputs | The player's files; or the folders that the plugin before gave, one for each time it was called |
| Current folder | For temporary files. It holds nothing but the settings, and the tool deletes it at the end |
| `BATHYNOMOS_SETTINGS` | The path of the settings, a JSON file |
| `BATHYNOMOS_LANGUAGE` | The player's language, such as `fr`, for the messages |
| Standard input | Empty |

Paths are absolute. The settings hold a value for each option, and a path for each file that the player gave:

```json
{"options": {"notes": true, "size": "small"}, "files": {"left_out": "/home/player/names.txt"}}
```

**There is nothing else**, and no question to the player while the plugin runs.

The plugin writes on its standard output one JSON object on each line:

```json
{"progress": 0.42}
{"title": "Star Quest", "cover": "pictures/front.jpg"}
{"error": "This archive is damaged."}
```

- **Progress** goes from 0 to 1. Without any, the tool shows that work goes on without saying how much is left.
- **A title and a cover** are what the tool proposes to the player, who can change both. Either can be absent. The cover is a PNG or JPEG file of the output folder, whatever its extension. In a chain, the last plugin that gives one wins.
- **An error** is one sentence for the player, in their language, 300 characters at most: what is wrong with their file, not with the program.
- **What it writes on its standard error** goes to the tool's log, as does a line that is not one of these objects.

**Exit code 0 means that the folder is complete.** Any other is a failure. The tool shows the last error, or that the plugin stopped without saying why.

### Stopping
The player can stop at any time, and there is no time limit. **The tool ends the plugin and the programs it started, at once, and deletes the output and the current folder.** A plugin has nothing to do for it, and must write nowhere else. The tool uses a job object on Windows and a process group elsewhere. What a computer that lost power left in the folder where the window works is deleted at its next start.

### The player's files are never changed
The plugin must only read its inputs. The tool notes their sizes and dates before, compares them after, and refuses the result if one changed. This sees a mistake; it does not prevent one, nor see a plugin that hides it.

### Nothing is used before it is checked
A folder goes on, to the next plugin or into a package, only when:
1. the exit code is 0, and the inputs are as they were;
2. it holds only files and folders: no link, no special file;
3. its names can be kept everywhere: UTF-8, no two that differ only in case, none that Windows refuses;
4. it has the shape of its kind.

What the files contain is checked by whoever takes them: the tool for a `game`, the next plugin for the rest. Folders between two plugins are deleted as soon as the next one is done.

## Alternatives rejected
- **A library loaded by the tool**: one language, and a crash of the plugin would be the tool's.
- **A script that needs Python or another program on the computer**: something to install, in the right version.
- **Asking the plugin to stop** and waiting: no signal does it on all three systems, and every plugin would have to answer. Deleting two folders is always right.
- **Plugins that call the next one**: each would have to know the others.
- **A server or a two-way protocol**: nothing needs an answer.
- **A file picker that only shows the extensions a plugin expects**: the files that plugins ask for have any name.

## Consequences
- The checks of what a plugin gives are those of a folder of the player, made by the same code.
- A plugin written for one system can be added on another, where the tool says that it is not made for this computer.
- The format of the manifest and of the call is an interface that others rely on: a change that an existing plugin does not expect needs format 2.

## What would change it
- macOS refusing to start programs that Apple has not signed, once unpacked from an archive: to try when the tool runs there.
- A plugin for a system that only an engine of the player knows: its game has to be packed without the tool knowing it.
