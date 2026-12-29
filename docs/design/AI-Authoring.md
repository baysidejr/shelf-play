# Theme Studio · Authoring guide for AI clients

**Target contract v1**  
The server is `crates/theme-mcp`. It serves every tool in this guide.

## Give your assistant this brief

> Open the authorized Theme Studio workspace. Discover the available controls and schema. Create a new TV theme named Stadia from a blank draft. Use a three-to-one home layout, a 120 px circular Play action and a three-card shelf. Add equal GOG and Steam filters, Movies, Disc and Cartridges, an event reader and a playable game history. Use the Mixed fixture. Confirm the focus sequence from the shelf through Details into a specific event and back. Validate empty, long-title, no-story, unavailable-edition and reduced-motion variants. Preview at 1080p and 4K. Return the exact revision, diff, trace and any unverified checks. Export a local candidate after validation. Leave the installed theme unchanged.

When modifying an existing project, replace the creation instruction with “Read its current revision, preserve unrelated nodes and submit the smallest complete batch.” Never overwrite a draft based on a stale read.

## Connection and discovery

The local client starts the server as a child process. **Connect AI** in Theme Studio shows these commands with the right paths filled in. A client may edit and export. Add `--grant edit` to stop it from exporting, or `--grant read` to stop both. An export only writes to the workspace's `packages` folder.

```sh
claude mcp add --scope user theme-studio -- /opt/media-center/theme-mcp --workspace /home/designer/MediaDrafts
codex mcp add theme-studio -- /opt/media-center/theme-mcp --workspace /home/designer/MediaDrafts
```

The server's tests run full tool sessions with the official Rust SDK client, on both protocol 2026-07-28 and the older `initialize` handshake. Claude Code 2.1.358 connects to it. No session has been run from Codex yet.

Windows clients use the equivalent installed executable and owner-approved workspace. The CLI registration is local to that client. It does not connect a remote web session automatically. See [Codex MCP configuration](https://developers.openai.com/codex/mcp/), [MCP transport](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio) and [MCP tool semantics](https://modelcontextprotocol.io/specification/2026-07-28/server/tools).

1. Let the client handle protocol negotiation, metadata and JSON-RPC IDs. Discover tools and optional resources. Read `studio://guide/start` or request `studio_describe` with `{"topic":"start"}`. The server's advertised schema governs the actual session.
2. Fetch `capabilities`, `components`, `actions`, `fixtures`, `assets` and the applicable `theme-schema` or `history-schema`. Verify supported versions. Use tools-only discovery if the client has no resource picker.
3. Create a draft with a fresh ID or read a named existing project. A zero revision's document is null until the first complete `set_document`. Revision numbers are independent of the schema version. An exported package uses its revision as its version.
4. Work on one explicit project and revision at a time. A standalone example under `themes/` or `stories/` is an input document. Calling an MCP tool takes a `name` and `arguments` object. Do not paste the full catalog as arguments.
5. Use `studio_validate` before any render. Fix structural errors first, then export blockers. Test at least one normal and one empty or degraded state. Always inspect the resulting diff against the user's request.

## Included examples

| File | What it demonstrates |
|---|---|
| `themes/stadia.theme.json` | Six screens. Focusable hero, three cards, right sidebar, two media grids, details, story and reader. |
| `themes/column.theme.json` | Same six destinations with the Home composition replaced by a vertical list and artwork pane. |
| `stories/steel-story.json` | Original four-chapter history with real publication evidence. Artifacts intentionally empty. |
| `fixtures/mixed.fixture.json` | Deterministic synthetic library projection with one shared game and one film. All launches are intercepted. |
| `schemas/capabilities.json` | Proposed names for allowed controls, presets, bindings, actions, destinations and fixture modes. |
| `fixtures/mcp/stadia.mcp-calls.json` | Fifteen ordered calls including creating a project, writing the complete example, enlarging Play, validating, rendering, undoing, redoing and exporting. |
| `fixtures/mcp/story.mcp-calls.json` | Five ordered calls for importing the supplied story into a draft and exporting a candidate. |
| `fixtures/mcp/expected.json` | Expected focus path, highlight IDs, geometry and revision after the sample edit. |

The example import demonstrates a transport round trip. The blank-project acceptance test is separate. In that test the author may consult the design sheet and tool catalog, without copying the complete JSON file. The example sequence assumes a fresh workspace, sequential success and no other writer. Use returned revisions in a live session.

## Writing a change safely

A batch is atomic. Replace the complete node, including navigation. Retrieve the existing object first. Properties omitted from a replacement are removed or defaulted. Use `beforeId` to place a new or existing object in the same parent. To move across parents, write the changed document in one batch with the current base. Check that all incoming directions still resolve. A node ID may recur on another screen.

```json
{
  "name": "studio_apply",
  "arguments": {
    "projectId": "stadia",
    "baseRevision": 1,
    "operationId": "enlarge-play-01",
    "changes": [{
      "op": "put_node",
      "screenId": "home",
      "node": {
        "id": "play",
        "kind": "button",
        "rect": [656, 450, 144, 144],
        "label": "Play",
        "preset": "glow-circle",
        "action": "launch_selection",
        "nav": {"up":"nav", "down":"shelf", "right":"next"}
      }
    }]
  }
}
```

This is the `params` value of an MCP `tools/call` request before SDK metadata. The response's structured success object includes `ok`, `projectId`, `revision`, `digest`, `changedIds` and `issues`. Reuse the operation ID only for an exact retry. Reserve a fresh ID for a revised payload. The typed schemas for each input and result are in `schemas/mcp-tools.json`.

### Conflict example

```json
{
  "ok": false,
  "code": "REVISION_CONFLICT",
  "message": "The project changed after your read.",
  "retryable": false,
  "currentRevision": 2,
  "changedIds": ["home/play"],
  "issues": [{
    "severity": "error",
    "path": "/screens/0/nodes/3/rect",
    "message": "The designer moved this control.",
    "repair": "Read revision 2 and compare the two intended positions."
  }]
}
```

Read the current revision and use `studio_diff`. If only unrelated nodes changed, rebuild your change against the new head with a new operation ID. If both edits affect the same geometry, surface the conflict with a comparison. Do not silently apply the old rectangle again.

## Authoring vocabulary

The SDK generates its property inspector, AI reference and runtime parser from the same descriptor version. All coordinates and reported bounds are logical 1920 × 1080 units. Preview image dimensions are physical pixels. ID strings use lower-case ASCII letters, digits and hyphens and begin with a letter. No arbitrary data paths.

| Field | Rule or default |
|---|---|
| `rect` | Four integers x, y, width, height. Positive dimensions. Right and bottom stay on the canvas. Ordered nodes paint back to front. |
| `style` | Six-digit sRGB hex colors and integer corner / focus widths. A focus ring is at least four logical pixels. |
| `motion` | Integer lift in px and durations in ms. Curve linear, ease-out or ease-in-out. Reduced motion always jumps to the end state. |
| `label` | Plain visible text or accessible button label. Combine the resolved title with the label for Play. No HTML. |
| `accessibleName` | Buttons only. The spoken name when it should differ from `label`. |
| `preset` | `cover` crops a centered image. `title-plate` draws its own background. `glow-circle` implies the standard Play glyph and accent. `surface` is a plain area or line of one color. `wallpaper` fills the screen and darkens itself only where text can stand. `heading` and `caption` use the type scale. `hints` names the keys that do something right now. `shelf`, `poster` and `text-list` choose reusable item templates. `timeline` with `history.events` shows a whole history as one line to travel along: Left and Right go to the next event, Up and Down to another chapter. It paints the page behind itself, so it goes first on its screen, and `columns` is how many events fit beside each other. `tiles` shows square covers and names the focused one. `capsules` shows tall ones, and opens the current one of a row wide. `icons` turns navigation into round buttons. `status`, `primary` and `outline` are button treatments. `text-reader` and `gallery` present long text and media. |
| `fontSize, radius, fill, glyph, opacity` | Optional overrides. Defaults come from the preset, then global tokens. Opacity is an integer percentage for the surface behind content. It never dims the focus indicator or readable text. |
| `columns, gap` | Positive column count. Default gap 24. Grid collections recycle keys. A single-column text list navigates vertically. |
| `filterHeader` | Defaults false. True shows the All, Installed, GOG, Steam and Physical filters. Only for a collection bound to `library.games`. |
| `updateSelection` | Defaults false. True writes the collection's focused work into the selection projection. Chapter and event selection have separate keys. |
| `nav` | ID of the directional neighbor for each possible exit. A missing exit holds focus. Always include a reachable initial node. |
| `items` | Navigation entries have a label and a declared destination. The host provides device and Settings sheets. |
| `assetId` | Approved workspace asset key. Never a path or URL. Do not specify both a bound image and a fixed image. |

### Binding shapes

| Binding | Projection | Empty state |
|---|---|---|
| `selection.title`, `selection.summary` | Plain text from selected work | Safe localized label |
| `selection.facts` | Year, ratings, developer and genres in one line | Collapses. Nothing is made up |
| `selection.backdrop` | Opaque local asset handle | Neutral surface |
| `selection.story`, `selection.next` | Summary or alternate work card | Information or library shortcut |
| `device.disc`, `device.cartridge` | Device status and capability | Setup or insertion help |
| `library.games`, `library.movies`, `library.recent` | Paged work cards | Add sources. Recent fills up to three games from the stable library order when play history is short. |
| `history.highlights`, `history.events`, `history.chapters` | Ordered event or chapter projections | No history yet |
| `history.title`, `event.title`, `event.body` | Localized text and event evidence | Short no-content message |
| `event.artifacts` | Ordered captioned asset handles | Collapse empty region and route focus to Sources. |

### Action semantics

| Action | Effect |
|---|---|
| `open_home`, `open_games`, `open_movies` | Navigate to a configured primary route. Games includes provider filters. |
| `open_disc`, `open_cartridges`, `open_settings` | Open the relevant trusted host destination. |
| `open_next`, `open_details` | Push Details for the indicated eligible alternate or selected item. |
| `open_sources` | Select a provider for the current work. |
| `open_history`, `select_chapter`, `open_event` | Open the resume point, move to a chapter's first event or open the exact selected event. |
| `open_artifact`, `show_sources` | Inspect local media or view evidence labels. Opening an external citation is a separate explicit choice. |
| `launch_selection`, `play_event` | Request a brokered launch. In Studio append an intent to the trace. |
| `shuffle` | Explicitly reorder candidates with the fixture seed. It cannot change profile theme rotation. |

### Screens, focus and Back

- Actions find their screen by ID: `home`, `games`, `movies`, `details`, `history` and `event`. If the theme has no such screen, the host receives the request instead.
- Moving skips a disabled control and continues in the same direction. If nothing beyond it works, focus stays put.
- Opening a primary destination leaves one step back to the entry screen. Back restores the exact control, item, filter and page. At the entry screen, Back opens the system sheet.
- A launch request carries where to return to: the screen, control, work and event.

## Simulation and preview checklist

Use `mixed` first. From the starting Play control, sending Down, OK, Down, OK, Back, Back must visit `home/shelf`, `details/play`, `details/highlights`, `event/reader`, `details/highlights` and `home/shelf` in that order. Each press returns a stable selected key. No external launch is expected. Repeat after a theme swap. A second run enters the third highlight and starts the instrumented Play action from the freeware event.

| Fixture variant | Transformation | What to inspect |
|---|---|---|
| `empty` | No works | Reachable Add sources and Settings |
| `no-art` | Suppress artwork resolution | Legible text, no stale hero |
| `no-story` | Remove history binding | Honest empty-state card |
| `offline` | Reject all network operations | Cached routes usable |
| `changed-cartridge` | Simulate an unapproved volume | No launch, review message |
| `large-text` and `long-title` | Increase scale or use a 150-character display name | No clipped essential actions |
| `reduced-motion` | Disable decorative motion | Immediate stable focus |
| `no-edition` | Target a missing release | Explicit alternative choice |
| `missing-artifact` | Inject an unavailable image into the fake event projection | Caption remains readable |

`large-text` draws all text 1.3 times larger. No sample ever uses the network, so `offline` looks like `mixed`. `timeMs` starts once every picture has loaded.

Each simulated step lists its intents as an action and a work, such as `launch_selection steel-sky`. A simulation or preview of a screen other than the entry starts as if the viewer had just opened it. `timeMs` counts from that moment.

Simulation and validation run without graphics. For pixels, use a real Godot renderer with fixed fixture time. Wait for asset readiness and `RenderingServer.frame_post_draw`, then read the viewport. Compare focus geometry first and use reviewed reference images per renderer and font version. Never assert a screenshot passed from a semantic trace alone.

## Error handling and handoff

A failed tool call has one of the codes in `studio_describe` topic `errors`. When that is `INVALID_DOCUMENT`, each issue's message starts with its own code, such as `OUT_OF_BOUNDS:`.

| Code | Recovery |
|---|---|
| `UNKNOWN_COMPONENT` or `UNKNOWN_ACTION` | Read current catalog. Request a reusable SDK extension if nothing covers the interaction. |
| `FOCUS_UNREACHABLE` or `BAD_REFERENCE` | Fix the incoming and outgoing edges or reported IDs in the same batch. |
| `OUT_OF_BOUNDS` | Recalculate logical extents and confirm title, button and focus-ring clearance. |
| `REVISION_CONFLICT` or `KEY_REUSED` | Read the head and compare intended changes. Reuse a key only for an identical payload. |
| `PREVIEW_UNAVAILABLE` | Return semantic results and identify the missing renderer. Do not fabricate an image. |
| `FORBIDDEN` | Stop the disallowed operation. Do not invoke an alternate execution channel. |
| `UNSOURCED_EVENT` or `INVALID_DATE` | Provide real evidence and supported precision. Do not invent missing dates or citations. |
| `PACKAGE_INVALID` | Report failing checks and keep the current installation unchanged. |

Finish with the project ID, committed revision, changed nodes, fixtures exercised, remaining diagnostics, export digest if created, and any checks still unverified. A valid candidate is never evidence of deployment.

