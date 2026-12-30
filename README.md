# shelf-play

We Own The Shelf Inspired Media Center

A living-room home screen for a household's games and films. The design is in
[docs/design/Media-Center-Design.md](docs/design/Media-Center-Design.md), and its
[delivery plan](docs/design/Media-Center-Design.md#delivery-plan) sets the order of work.

All milestones of the plan are built. [What was really tried](docs/tested.md) lists the systems and devices so far.
What only a person can try, such as the real remote, drives, discs and tags, is in
[Questions](docs/questions.md).

## See it on screen

Run `tools/install-godot.sh`, which downloads the pinned Godot into `.tools/` and prints its path.
Then import the project once and start it, using that path for `godot`:

```sh
godot --headless --path godot --import
godot --path godot
godot --path godot -- --theme=xbox-series-style
godot --path godot -- --theme=column --library=empty --reduced-motion
```

Use the arrow keys, Enter for OK and Escape for Back.

[Measurements](docs/measurements.md) shows how to measure the speed of a finished build.

### With your own library

`tools/tv.sh` opens the TV app on a real library, which it keeps in `.library`. It starts out empty.
[Use Media Center](docs/using.md) says how to add games, films, discs, cartridges and tags. Where it speaks of the
library folder, that is `.library` here.

### Install it

Download [the latest release](https://github.com/baysidejr/shelf-play/releases/latest) for Windows, macOS or Linux.
[Use Media Center](docs/using.md#install-upgrade-and-go-back) says how to install it.

Each change on `main` becomes a release by itself, once it was installed and used on all three systems. The names of the
files stay the same, so `https://github.com/baysidejr/shelf-play/releases/latest/download/media-center-windows.exe`
is always the newest one. The others are `media-center-macos.dmg` and `media-center-linux.tar.gz`.

To build them yourself, run this. It makes a folder with the TV app, Theme Studio and everything they need in `dist`, and
the file to download next to it. Windows needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) for that file.
On Windows, use Git Bash. The first time it downloads 1.3 GB, and keeps 100 MB of that.

```sh
tools/package.sh
```

On Windows and Linux, `media-center-setup` in that folder installs it too. The licenses of everything inside are in the
`licenses` folder. Media Center itself has the [MIT license](LICENSE).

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
The TV app installs it from its inbox, as described in [Use Media Center](docs/using.md#themes-and-histories).

## Check your changes

Install [Rust](https://rustup.rs), then run this from the repository. On Windows, use Git Bash.

```sh
tools/check.sh
```

It downloads the pinned Godot editor into `.tools/` the first time. CI runs the same script on
Windows, macOS and Linux for each pull request. The `package` label also builds the finished programs, installs them, and
runs all checks on release builds with `tools/check.sh --release`. `main` always does.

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
| `docs/display.md` | The messages for a display on the front of the computer, for somebody who builds one |
| `crates/store-window` | The window with a store's own cart and checkout, for a controller |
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
