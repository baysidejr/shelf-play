# shelf-play

We Own The Shelf Inspired Media Center

A living-room home screen for a household's games and films. The design is in
[docs/design/Media-Center-Design.md](docs/design/Media-Center-Design.md), and its
[delivery plan](docs/design/Media-Center-Design.md#delivery-plan) sets the order of work.

This is milestone M0: the shared data contracts and their checks. There is no screen to look at yet.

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
| `fixtures/*.fixture.json` and `stories/` | `fixtures/projections/` |

The theme rules are written twice, in `crates/theme-model/src/validate.rs` and
`godot/addons/media_ui/theme_validator.gd`. A new rule needs a case in
`fixtures/conformance/theme-cases.json`, which both must pass.

## Layout

| Path | Contents |
|---|---|
| `crates/domain` | Works, editions, sources, installations and game histories |
| `crates/contracts` | What screens receive, and the fixtures that stand in for a real library |
| `crates/theme-model` | Theme documents and their validation |
| `crates/contract-gen` | The generator |
| `crates/toolchain-check` | Proof that the pinned SQLx and MCP SDK versions work |
| `godot` | The Godot project, with the shared `media_ui` add-on |
