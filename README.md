# shelf-play

We Own The Shelf Inspired Media Center

A living-room home screen for a household's games and films. The design is in
[docs/design/Media-Center-Design.md](docs/design/Media-Center-Design.md), and its
[delivery plan](docs/design/Media-Center-Design.md#delivery-plan) sets the order of work.

Milestones M1 and M2 are built, and M3 is built as far as sample data goes. A theme or a game's history can
be made in Theme Studio or by an AI client, and exported as one file. The example themes work with a remote on every screen, using a made-up library.
What is left for a person is to build Home by hand, let a real AI model design something, and measure on
the media PC how fast focus responds. Starting real games and the remote's green button are built, and wait to
be tried there.

## See it on screen

Run `tools/install-godot.sh`, which downloads the pinned Godot into `.tools/` and prints its path.
Then import the project once and start it, using that path for `godot`:

```sh
godot --headless --path godot --import
godot --path godot
godot --path godot -- --theme=column --library=empty --reduced-motion
```

Use the arrow keys, Enter for OK and Escape for Back.

To measure how fast focus responds, run this on the media PC. The target is a p95 under 50 ms.

```sh
godot --path godot --script res://tests/measure_focus.gd
```

### With your own library

`tools/tv.sh` opens the TV app on a real library, which it keeps in `.library`. It starts out empty. Name the
folders with games in `.library/roots.json`, and it reads them at every start:

```json
[
  {"name": "gog", "path": "D:/GOG Games", "contents": "gog"},
  {"name": "steam", "path": "D:/SteamLibrary", "contents": "steam"},
  {"name": "films", "path": "E:/Movies", "contents": "movies"}
]
```

It only reads these folders. Covers and wide pictures come from the copies that Steam and GOG Galaxy keep on this
computer, and from files next to a film such as `poster.jpg` and `fanart.jpg`. GOG games start directly, and Steam games start through Steam. Films open in the program
that Windows uses for them. To choose a player, and to play folders with a copy of a whole disc, name it in
`.library/player.json`:

```json
{"program": "C:/Program Files/VideoLAN/VLC/vlc.exe", "arguments": ["--fullscreen", "{film}"]}
```

A drive with a GOG game, or with a folder that has one program in it, can become a cartridge. Connect it and open
Cartridges in the TV app. From then on it offers that game whenever it is connected, and needs your approval again
if the game's program changes.

Disc in the TV app plays, saves and ejects a DVD or Blu-ray. Playing needs a player in `player.json`. If it opens a
disc in another way than a file, add `discArguments`, where `{drive}` stands for the drive and `{film}` for its folder:

```json
{"program": "C:/Program Files/VideoLAN/VLC/vlc.exe", "arguments": ["--fullscreen", "{film}"],
 "discArguments": ["--fullscreen", "dvd:///{drive}/"]}
```

Saving a disc needs [MakeMKV](https://www.makemkv.com/) and a `movies` folder in `roots.json`. If MakeMKV is not in
its usual place, name it in `.library/backup.json`:

```json
{"program": "D:/Tools/MakeMKV/makemkvcon64.exe"}
```

With an NFC reader and [Zaparoo](https://zaparoo.org) on this computer, a tag on a case can start its title, also
while the TV app is closed. Select the title, open Settings and choose Pair a tag. Use tags with nothing written on
them. If Zaparoo doesn't listen on port 7497, put `{"port": 1234}` with its port in `.library/tags.json`.

To install a theme or a history, put its file in
`.library/inbox` and choose it in Settings, which also lists what works on this computer.

This brings the TV app to the front, or opens it again after it was closed. Use the full path of the
folder, and open the TV app by hand once before.

```sh
target/release/media-core --data <folder> --home
```

On Windows the green button of a Media Center remote does the same, as long as the service runs. To have it run
from sign-in, press Win+R, open `shell:startup`, and put a shortcut to that command there. Leave out `--home` if
the TV app shouldn't open by itself.

## Design a theme

Install [Rust](https://rustup.rs), then run this from the repository. On Windows, use Git Bash.

```sh
tools/studio.sh
```

It opens Theme Studio in its own window. The same tools appear as a **Theme Studio** tab when you open
`godot/` in the Godot editor. Your themes are saved outside the repository, in Godot's data folder for
this project. To try it, follow [Build the Home screen](docs/build-home.md).

### Write a game's history

Open the **Stories** tab. Choose **New**, or **Import** to paste or open a history as JSON. Import says
what to fix, field by field, before anything comes in. `stories/steel-story.json` is a complete example.

The TV in the middle shows the event you are writing. **Compare** lists what changed between two saved
revisions. Edits that aren't valid yet are kept as a draft, also after you close Studio. **Export** packs
the history and its pictures into one `.mchistory` file.

### Let an AI design with you

Choose **Connect AI** in Theme Studio and run the command it shows for Claude Code or Codex. Then ask
your AI to create or change a theme or a history, and give it the project's name. Its edits appear in Studio as it
makes them, and Undo reverts them. It can walk through a theme with remote keys and look at pictures of
it, always with a made-up library. It can't install a theme or start a game.

It may use the pictures that you add in Theme Studio: select an Image and choose **Add a picture**. That
copies the file into the workspace's `assets` folder, which holds everything a theme may name. For an
AI that may only look, add `--grant read` to the end of the command.

### Export a theme

Choose **Export**, or ask your AI to. Studio opens every screen with each sample library first, and then
packs the theme and its pictures into one `.mctheme` file in the workspace's `packages` folder.
The TV app installs it from its inbox, as described in [With your own library](#with-your-own-library).

## Check your changes

Install [Rust](https://rustup.rs), then run this from the repository. On Windows, use Git Bash.

```sh
tools/check.sh
```

It downloads the pinned Godot editor into `.tools/` the first time. CI runs the same script on
Windows and Linux for each pull request, and also on macOS after each merge. Add the `macos` label
to a pull request to run macOS before merging.

## Change a contract

Several files are generated, so that Godot, Rust and AI clients always agree. Edit the source, then
run `cargo run -p contract-gen` and commit everything it writes.

| Edit this | To update |
|---|---|
| `catalog/theme-catalog.json` | `schemas/theme.schema.json`, `schemas/capabilities.json`, `schemas/mcp-tools.json`, the Rust types and the Godot catalog |
| `catalog/mcp-tools.template.json` | `schemas/mcp-tools.json` |
| `schemas/history.schema.json` | `schemas/mcp-tools.json` |
| `fixtures/*.fixture.json`, `stories/` or `crates/contract-gen/src/samples.rs` | `fixtures/projections/` |

The theme rules are written twice, in `crates/theme-model/src/validate.rs` and
`godot/addons/media_ui/theme_validator.gd`. A new rule needs a case in
`fixtures/conformance/theme-cases.json`, which both must pass. Focus and Back rules have their own
cases in `fixtures/conformance/navigation-cases.json`.

## Layout

| Path | Contents |
|---|---|
| `crates/domain` | Works, editions, sources, installations and game histories |
| `crates/contracts` | What screens receive, and the fixtures that stand in for a real library |
| `crates/packaging` | Reads and writes theme and history packages |
| `crates/installer` | Installs themes, and goes back to the last one that worked |
| `crates/library` | The library database: titles and copies, scans, histories, launches and events |
| `crates/local-games` | Finds installed Steam and GOG games in the folders that the owner approved |
| `crates/broker` | The one way to start a game, whatever asked for it |
| `crates/desktop` | Starts programs, hears the remote's Home button and puts the TV app in front |
| `crates/media-core` | The service behind the TV app |
| `crates/loopback` | The private connection that both services use |
| `crates/history-model` | The rules for a game history |
| `crates/theme-model` | Theme documents and their validation |
| `crates/studio-core` | The authoring service that Theme Studio and AI clients edit projects through |
| `crates/theme-mcp` | The MCP server that connects AI clients to the authoring service |
| `crates/contract-gen` | The generator |
| `crates/toolchain-check` | Proof that the pinned SQLx and MCP SDK versions work |
| `godot/addons/media_ui` | Draws a theme and moves focus. The TV app and Theme Studio share it |
| `godot/addons/theme_studio` | Theme Studio |
| `godot/preview` | Draws pictures and input traces for Theme Studio's AI clients |
| `godot/tv` | The TV app |
| `godot/tests` | Checks, the focus timer and a screenshot tool |
