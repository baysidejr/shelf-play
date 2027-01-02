# Media Center PC

**Technical design specification · 0.1 · For review**

| **Author:** | **Date:** | **Status:** | **Reviewers** |
|---|---|---|---|
| Codex, from the product owner's brief | December 27, 2026 | Draft for implementation planning | Product owner, first theme author, runtime and adapter maintainers |

**The first release must prove you can build its signature interface yourself.** Starting with a blank project in Theme Studio, place the artwork, wire the remote, bind a game history and export the Stadia theme. Give an MCP client the same task. Both routes must produce ordinary, editable projects that the same player can open. A special case for Stadia in the renderer fails this test.

**The living-room test** is simpler. Put a movie case on the reader while the UI is closed. The correct film starts once. Later, select a game, browse its history, play an owned edition, and come back to the exact event you left. Those actions must survive a theme change.

[Context](#context) · [Architecture](#architecture) · [Stadia](#stadia) · [Theme Studio](#theme-studio) · [AI authoring](#ai-authoring) · [Game history](#game-history) · [Runtime](#runtime) · [API](#api-contracts) · [Data](#data-models) · [Requirements](#functional-requirements) · [Performance](#non-functional-requirements) · [Acceptance](#acceptance-criteria) · [Delivery](#delivery-plan) · [Sources](#sources)

## Context

One household wants a fast console-like home screen for games and films. GOG and Steam get equal placement. A DRM-free install, a game on a removable SSD and a movie on disc are legitimate ways to own and use the collection. A remote, controller or tagged case should be enough for everyday playback. No theme decision should require rebuilding the library.

The starting point is two existing personal projects. [StadiaUI](https://github.com/baysidejr/StadiaUI/tree/a3fcbd9a9b113e26c9b286db653c03ec51cb7866) provides the visual reference. [WeOwnTheShelf PR 1](https://github.com/baysidejr/gog-cover-project/pull/1) confirms an Atari 50–inspired historical timeline, with *Beneath a Steel Sky* as the original example. Reuse these experiences through new contracts and original implementations. Neither project needs to run for the Media Center to work.

**Product decisions carried forward** include Rust, Godot Standard with typed GDScript, SQLite, a separate background process, Windows/Linux/macOS targets, local operation, speed, a visual editor and first-class MCP authoring. The first theme is Stadia. Physical media, the green remote button, Zaparoo, local backups and a consistent family profile matter from the beginning.

**Design proposals to validate** include the exact layout, treating the editor as a Godot plug-in, a data-only theme format, an isolated local authoring process, the history selection algorithm, adapter choices and performance targets. Windows is the first hardware test platform. The core contract and automated checks target all three desktops from the first milestone. No working binary, hardware certification or benchmark results are implied by this specification.

### What success looks like

| Person | Task | Observable result |
|---|---|---|
| Family member | Tap the case of a backed-up film | No menu or mouse. One configured player opens the correct local movie. |
| Collector | Insert a registered game SSD | Show the cartridge and its game. Select Play. Removing it later keeps its history and art. |
| Player | Open a release event in a game's history | View an artifact, play the correct installed edition and return to that event. |
| Designer | Build the home screen from primitives | Every layout, action, focus link and transition can be changed visually. |
| AI collaborator | Move the Play button and test Back | Return a revision, diff, preview and focus trace. The designer can undo it once. |
| Maintainer | Disable a provider or a broken theme | Other libraries, the safety screen and mapped physical inputs keep working. |

## Architecture

### Runtime and authoring processes

```mermaid
flowchart TD
  Human["Designer"] --> Studio["Godot editor plug-in"]
  AI["Local AI client"] --> Bridge["MCP bridge over stdio"]
  Studio --> Author["Authoring service"]
  Bridge --> Author
  Author --> Drafts["Drafts, revisions and fixtures"]
  Author --> Preview["Godot preview with fake data"]
  Author --> Bundle["Validated theme package"]
  Bundle -->|Owner installs| Player["Godot TV player"]
  Player <-->|Local API and events| Core["Rust session process"]
  Core --> DB[("SQLite and asset cache")]
  Core <--> Devices["Readers, volumes and drives"]
  Core --> Apps["Game clients and players"]
```

The TV player, preview and Studio canvas share one component registry and renderer. Godot draws them with OpenGL (its Compatibility renderer), because the pages are flat and need none of the features that take Vulkan. On the owner's everyday PC, Vulkan hung in the AMD graphics driver. Preview substitutes a fixture implementation of the runtime interface. An authoring process never needs credentials to the live service. A finished theme crosses the boundary only through the installer. The bundled recovery screen is trusted product UI available even if every package fails.

| Unit | Responsibility and lifetime | Boundary |
|---|---|---|
| `media-core` | One process per signed-in user session. Starts on login, owns hardware subscriptions, commands, jobs, settings and recovery. | The only writer of the library database. Also works with the TV process closed. |
| `media-tv` | Godot 4 Standard fullscreen shell. Read projections, resolve focus, schedule assets, emit intents, display trusted system sheets. | Typed GDScript. No launch paths, SQL, hardware handles or store keys. |
| `theme-studio` | A trusted Godot main-screen plug-in in a supplied SDK project. Runs only while designing. | Uses the same authoring operations as AI. Stores view zoom and selections separately from exports. |
| `studio-core` | Rust authoring service, one instance per authorized workspace, started on demand. Serializes drafts, validates, maintains history and packages. | Own private endpoint, credential and project store. Shares validation libraries with the installer. No media controls. |
| `theme-mcp` | A small Rust stdio process spawned by a local MCP client. Translates tool requests into authoring operations. | A workspace grant is supplied by the host. No arbitrary paths, shell tool or TV privileges. |
| `theme-preview` | Renderer-enabled Godot worker or embedded editor viewport. Executes deterministic input against fixtures. | No access to the live API. Semantic validation also works when rendering is unavailable. |

### Decisions and trade-offs

| ID | Decision | Why it fits | Cost and reconsideration trigger |
|---|---|---|---|
| ADR-01 | One modular Rust backend, Tokio and Axum | Hardware events and launch lifecycle continue while UI restarts. One installer and one local owner of state. | A bad adapter can affect other work. Isolate crash-prone decoders or vendor tools in supervised processes if measured. |
| ADR-02 | SQLite via SQLx, local disk, WAL, foreign keys | One writer, indexed reads, offline use, transactional updates. | Long reads can impede checkpoints. Re-evaluate PostgreSQL only for actual multi-host writes or sustained measured contention. |
| ADR-03 | Godot Standard, typed GDScript, trusted scenes | Authoring, GPU rendering, input and animation live in the same engine. | GPU and engine versions affect visuals. Pin an editor/export-template pair. Add a Rust GDExtension only for a profiled bottleneck. |
| ADR-04 | Versioned JSON with approved components, effects and bindings | A complete theme can be diffed, validated, undone, generated and loaded without executing author code. | A missing primitive requires an SDK release. Add a general capability with two examples and conformance tests. |
| ADR-05 | Shared editing operations with explicit revisions | People and AI can work on the same design without replacing each other's edits silently. | Requires conflict UI, a journal, and real parity testing. A second mutation path is a defect. |
| ADR-06 | Independent game-history content | Curate a game's story once for every theme and owned copy. Preserve progress when the view changes. | Separating game identity from available editions requires explicit matching and correction tools. |
| ADR-07 | One launch broker for every entry point | A case tap, a cartridge and a menu action obey the same profile and edition rules. | Some launchers cannot signal when the game exits. Track certainty and provide a manual return path. |

### Dependency rules

Organize a Cargo workspace around `domain`, `contracts`, `application`, `storage-sqlite`, `adapters/*`, `media-core`, `theme-model`, `packaging`, `installer`, `studio-core` and `theme-mcp`. Keep one Godot project under `godot/`, with `tv`, `studio` and `preview` folders and a shared `addons/media_ui` package. Godot cannot share an add-on between projects without copies or symbolic links, and links are unreliable on Windows. Keep `schemas/`, `fixtures/`, `themes/`, `stories/` and `docs/` alongside them.

Domain types depend on no provider, database, web server or Godot class. Application ports include `CatalogReader`, `InstallProbe`, `Launcher`, `Player`, `DeviceMonitor`, `HistoryStore`, `JobRunner` and `AssetStore`. OS and vendor adapters implement those ports. The binary binds them. Keep provider authentication and process arguments inside the adapter. Enforce dependency direction with CI checks on Cargo metadata and Godot imports.

Use distinct identifiers for a **work** (the title), an **edition** (a release of that title), a **source** (the copy or entitlement) and an **installation** (where this copy is currently usable). A history belongs to the work. A historical edition can be suggested by an event. The launch broker alone converts a choice into a runnable installation.

### Two end-to-end paths

```mermaid
sequenceDiagram
    participant Tag as Case and reader
    participant Core as Rust core
    participant DB as Library
    participant Player as Movie player
    participant TV as TV shell
    Tag->>Core: Fresh scan on enrolled reader
    Core->>DB: Resolve mapping, policy and availability
    alt Exactly one eligible preferred source
        Core->>DB: Reserve single launch intent
        Core->>Player: Start registered movie
        Core->>DB: Store handoff outcome
    else Source missing or ambiguous
        Core->>TV: Restore shell with a specific choice
        TV->>Core: Confirm available copy or cancel
    end
```

```mermaid
sequenceDiagram
    participant Author as Designer or AI
    participant Studio as Authoring service
    participant Preview as Fixture renderer
    participant Owner as Owner
    Author->>Studio: Inspect project at revision 7
    Author->>Studio: Apply one batch based on 7
    alt Head is still 7
        Studio-->>Author: Revision 8 and diff
        Author->>Studio: Validate and simulate revision 8
        Studio->>Preview: Render exact revision with fixture
        Preview-->>Author: Preview through service
        Author->>Studio: Export revision 8
        Studio-->>Owner: Reviewable package
    else Concurrent edit
        Studio-->>Author: Conflict with current revision and changed IDs
    end
```

## Stadia

**Theme 01 · Stadia** is the first shippable theme. It takes its identity from the owner's launcher. A wide selected game occupies the left side, a bright Play circle sits over its artwork, and three library cards sit underneath. The right column answers what to play next, what story is available and what is physically inserted.

### Reference decisions

| Verified behavior in StadiaUI | Proposed television behavior |
|---|---|
| Home uses a 3-to-1 split. A random feature and three shuffled library cards load independently. | Preserve the split and three visible cards. Prefer the last valid selection, then the first available recent item. Moving across the shelf updates the feature. Offer Shuffle explicitly. |
| Centered cover artwork, a glowing 120 px red circle with a white Play glyph and a lower-left dark title plate. | Reconstruct with generic image, text and button nodes. A short title stays on one line. Long text gets two lines and an untruncated detail view. |
| Cards use an 8 px radius, category pills and a 5 px hover lift over 200 ms. | Use a focus ring and lift on remote selection. Show up to two source badges plus a count. Move categories to Details on small screens. |
| See All opens an A–Z grid. The sidebar includes Play next, Steam news and releases. | Keep See All and Play next. Give the remaining space to this title's history and physical media. Give each game provider an identical filter. |
| An intro can require a click and delay the page. | The first usable frame accepts input. Optional motion is skippable and never holds the remote or an NFC launch. |

### Reproducible Home composition

Use a 1920 × 1080 design canvas. Rectangles are `x, y, width, height` in logical pixels, measured from the top left. Draw nodes in document order. Keep 80 px outer horizontal padding, a 32 px column gap and a 16 px minimum separation between vertical controls. The 1296 px feature and 432 px sidebar fit exactly. A full-bleed background may extend outside the safe area.

| Element | Rect | Visual and binding |
|---|---|---|
| Top navigation and clock | 56, 56, 1480, 64 and 1600, 68, 240, 48 | Home, Games, Movies, Store, Disc, Cartridges and Settings. Current section has a persistent underline. The time stands at the right. |
| Feature | 80, 152, 1296, 552 | All of `selection.backdrop`, with its soft colors around it. Use neutral charcoal on miss. Never show an old title's artwork under a new title. |
| Play | 668, 474, 120, 120 | Red `#E53935`, circular, white glyph and optional glow. Center at x=728. Accessible name includes selected title. |
| Title plate | 80, 608, 1040, 96 | Black at 70% minimum, white 38 px semibold type, 12 px corner treatment. Increase contrast if needed. |
| Your Library / See All | 80, 728, 1296, 56 | Heading at left. See All is a separate 216 px target at right. |
| Shelf | 80, 800, 1296, 224 | Three 416 px cards, 24 px gaps. Bind to `library.recent`. Recycle cells by work ID. |
| Play next | 1408, 152, 432, 208 | Show an available alternative over its own artwork. Open its details. Never auto-launch on focus. |
| Game history | 1408, 384, 432, 192 | Current selection's story title, first or last-read event and progress. Open the story at its saved point. |
| Disc and cartridge | 1408, 600, 432, 200 and 1408, 824, 432, 200 | Show state and label. Open the relevant device sheet even when empty, with pairing or insertion help. |

Scale uniformly with the smaller viewport ratio. At 3840 × 2160 double the design coordinates and draw text at target resolution. Center and letterbox other aspect ratios. A user safe-area adjustment uniformly insets the scene. At large-text settings clamp decorative titles, prioritize essential labels and provide a scrollable detail reader. Preserve focus rects on a fixed TV canvas. The default surface is `#121212`, card `#2A2A2A` and focus outline white at 4 logical px with a dark outer stroke. The page takes a soft tint from the selected title's artwork (`ambient`), and the type is Google Sans Flex. Both keep NFR-8: every color under text is darkened until the text on it is readable. No information relies on color alone.

### Navigation contract

Initial focus goes to Play for an available first item. Focus is a pointer to a visible control. Selection is the last work chosen from a collection. Moving onto a button never clears the selected work. An activation captures a work ID and view revision immediately. On rapid navigation, the selected title changes on the next frame, image requests are coalesced for 75 ms, and stale completions are discarded by generation. Crossfade valid art over 160 ms. Reduced motion sets lift and crossfade durations to zero.

| Focus | Left / Right | Up / Down | OK or A |
|---|---|---|---|
| Top navigation | Move inside navigation | Up stays. Down returns to Play. | Open the chosen destination. |
| Play | Left stays. Right moves to Play next. | Up to navigation. Down to selected shelf card. | Launch selected work or show trusted availability options. |
| Shelf | Move one card. Right at the end reaches See All. | Up to Play. Down stays. | Open Details for that work. The Play key starts it directly. |
| See All | Left to shelf. Right to Disc. | Up to Play. Down to shelf. | Open the full filtered library. |
| Sidebar | Left returns to paired main control. | Move through next, story, disc and cartridge. | Open that card's destination. |
| Game grid | Move across columns with no implicit wrap. | Move by row and clamp a partial last row. | Open Details. Back restores the exact card and scroll. |
| Details | Move between Play and Sources. | Down to history highlights. Up restores last button. | A highlight opens its exact event in the full history. |
| History | Move through events inside the current sequence. | Up to chapters, Down to read. | Open the event's artifact and action view. |

List controls remember an inner key. An explicit neighbor handles a boundary only after inner movement is exhausted. A missing edge means stay. For the Games grid a built-in header within the collection exposes All, Installed, GOG, Steam and Physical. Up from its first row reaches this header, then navigation. Expose the same choices in the contextual Menu sheet. Games, Movies and device destinations are available through the host section picker whenever a theme omits a dedicated screen. Move past disabled nodes by following the requested direction with cycle detection. If no valid target remains, retain focus. Every collection with zero items renders a focusable empty-state affordance. For events with no Play target or gallery, bypass the corresponding nodes and keep Sources reachable directly from the reader. A history with no events offers **Create history** in Studio or **No history yet** on TV. An empty library focuses an Add sources action. The trusted Back action always closes a modal before popping a route. Back at Home opens a small system sheet. The global Home input restores the shell without terminating another process.

## Theme Studio

### What the designer actually does

1. **New project** opens a blank 16:9 page with a safe-area guide and no prebuilt entertainment UI. Choose the Mixed library fixture. Save as Stadia. Drag a navigation control to the top guide.
2. **Compose** the feature with an Image, Text and Button. Set the rectangles in the inspector. Select Cover, a dark plate and a glowing circle. Pick the built-in Play glyph. The designer never supplies a Steam command.
3. **Bind** Image to Selection → Backdrop, Text to Selection → Title and Button to Launch selection. Add a collection using Library → Recent and choose three visible items. Enabling Update selection binds shelf focus to the feature.
4. **Add navigation** by dragging directional handles between controls. The focus overlay shows every edge and reports isolated controls. Select the start control. Preview with the keyboard, controller or simulated remote.
5. **Create secondary screens** for Games, Movies, Details, History and Event. Bind a compact history collection to highlighted events. Its Open event action carries the stable event ID. Add a text reader, artifact gallery and Play this edition button.
6. **Refine** with the motion panel. Set the focus lift to 5 px over 200 ms, art fade to 160 ms and instant reduced motion. Scrub transitions with a fixed clock. Check both entirely missing art and very long titles.
7. **Test and export** against the fixture matrix. Fix blocking diagnostics by selecting their node links. Compare the revision with the last saved one, export a portable package and install it separately in Appearance. Reopen the source, change the button and re-export without rebuilding Godot.

The acceptance test starts with an empty project and a layout sheet. Copying the completed example, manually editing JSON, opening a script editor or adding a hidden Stadia switch invalidates that test.

### Tools and responsibilities

| Surface | Designer controls | AI equivalent |
|---|---|---|
| Project browser | New, open, duplicate from document, compare revisions | `studio_create`, `studio_read`, `studio_diff` |
| Palette and inspector | Add, move, resize, align, distribute, reorder, rename, bind, set accessibility text | `studio_describe` and `studio_apply` |
| Focus overlay | Initial focus, directional handles, inner-list tests, blocked controls | `studio_apply`, `studio_validate`, `studio_simulate` |
| Motion panel | Preset curves, lift, durations, reduced motion and preview time | `studio_apply`, `studio_preview` |
| Fixture dock | Sample profile, available stores, art failure, reader and device state | `studio_preview`, `studio_simulate` |
| Revision strip | Review changes, undo or redo the latest batch | `studio_diff`, `studio_revert` |
| Export dialog | Validate the exact revision and create a local candidate | `studio_export` |
| Story workspace | Chapters, events, citations, artifact references, import, preview and revision comparison | Same project operations using document kind `history` |

Editor chrome, selection rectangles and transient drag positions are local. A completed drag, multi-select alignment, bulk reorder or AI batch commits one transaction. Preview while dragging uses an in-memory candidate. Escape discards it. Undo operates on the shared document revision. Godot's editor undo hook delegates to the service once, with a reentrancy guard. A remotely committed edit invalidates any local redo branch. Never apply an independent second undo stack.

Theme Studio also runs in its own window with `tools/studio.sh`, using the same code as the editor plug-in. Edits save themselves as soon as the document is valid. A blank page has nothing that can take focus, so its first edits wait in the editor, and Undo steps through them there. When two writers change different properties, Studio merges them. When they change the same one, it asks the designer.

Shift adds a control to the selection. Several controls move together, line up with the last one picked, or take equal gaps. When one control is selected, the **Focus motion** slider holds its focus animation at any moment.

### The portable project

The proposed `.mctheme` archive contains `theme.json`, a generated `manifest.json` and optional files under `assets/`. A separate `.mchistory` holds `history.json` and referenced local artifacts. Drafts remain editable JSON. Temporarily incomplete work lives in an editor buffer until it passes structural validation. Runtime caches and thumbnails can be deleted and regenerated. Neither archive includes credentials, databases, executables, Godot project files or absolute paths.

**Document grammar** uses `schemaVersion`, `id`, `title`, `canvas`, `style`, `motion`, `entry` and `screens[]`. A screen has `id`, `initial` and ordered `nodes[]`. Each node has `id`, `kind`, `rect` and optional display, data, style, intent and navigation fields. Node IDs are stable and screen-local. Directions target IDs on the same screen. Focus survives reordering by ID. User-visible labels are never identifiers.

| Primitive | Data and behavior | Authorable properties |
|---|---|---|
| `image` / `text` | Noninteractive layer bound to approved view data or static text | Crop, plate, text size, corner radius, asset reference |
| `button` | One typed intent triggered by deliberate activation | Label, accessible name, circle, glow, glyph, fill, directions |
| `navigation` | Ordered destinations from an allowlist | Item labels, order, start index, directional exits |
| `collection` | Reusable virtualized row, column or grid. Receives stable item keys. | Source, columns, gap, cell preset, update selection, activate intent |
| `reader` / `gallery` | Scrollable event text or ordered local artifacts | Binding, paging, caption, focus exits. A missing artifact retains its description. |

Bindings resolve only catalog entries such as `selection.title`, `library.games`, `history.highlights` or `event.artifacts`. No expression evaluator or file paths. Bindings define shape, null behavior, dependency and refresh trigger. A source change invalidates affected nodes together at the next frame. A slot is either fixed or bound. The runtime owns shell overlays for settings, copy selection, source installation, device actions and recovery. A custom theme cannot hide a required confirmation.

**A second composition proves generality.** A small test project uses a vertical text-led list as its initial focus with a separate artwork panel, no circular Play button and no sidebar. It consumes the same catalog, bindings and actions. Its purpose is to catch renderer assumptions before a second product theme is commissioned.

### Safe package loading

1. Resolve the owner-selected file into staging. Treat all archives as untrusted data. Reject absolute paths, duplicate or case-colliding names, symlinks, traversal, reparse points, nested archives, undeclared files and invalid UTF-8. Stream with aggregate and per-entry limits before decoding.
2. For a theme, cap the manifest and document at 1 MiB each, 256 files, 64 MiB compressed, 128 MiB expanded, 16 megapixels per image, 32 screens and 128 nodes per screen. Accept PNG, JPEG and WebP after checking signatures and dimensions. Fonts, icons and shaders are trusted presets. History media has separate limits below.
3. Require exact schema major, known component and action IDs, matching capabilities and content hashes for every declared asset. A digest checks content identity. It conveys no publisher trust. Never mount untrusted PCKs or deserialize external scenes, scripts, native modules, shaders or raw Godot resources.
4. Validate geometry, resolvable bindings, focus reachability, empty-state behavior and runtime compatibility. Generate a bounded render plan. Test-load offscreen and perform a health check before persisting the selection. Keep the previous known-good package.
5. Promote by same-volume atomic rename and pointer update. If startup fails twice before the first usable frame, quarantine that revision and load recovery UI. Reinstalling a corrected revision clears quarantine after validation. Keep all library and history data.
6. Pin the runtime contract and record which SDK version exported the package. On a document migration, save the original, migrate a copy, show a diff, validate and let the owner activate it. A newer unsupported major gets an explicit error. Identical input and exporter version produce a deterministic manifest and asset ordering.

Manifest fields are `kind`, `packageId`, `packageVersion`, `schemaVersion`, `exporter`, `minRuntime`, `requiredCapabilities[]`, `document` and sorted `files[{path,bytes,sha256}]` covering the document and assets. `packageId` is the Studio project's ID and `packageVersion` is the exported revision, so a newer export always has a higher version. A capability is named by its list in `schemas/capabilities.json`, such as `actions.open_history`. Omit the manifest itself from this inventory. The archive is a ZIP file without compression, with the manifest first. Pictures are compressed already, and this way the bytes don't depend on a compression library. Exclude timestamps and absolute paths from deterministic content. The installer verifies the archive again even if Studio created it.

`crates/packaging` writes and unpacks packages. A package can only hold the manifest, its document and pictures with an ID for a name, which rules out every path that leads elsewhere. `crates/installer` keeps the installed themes. Each start counts as failed until the TV reports a usable screen, and that count is saved before the theme runs, so a crash counts too. A quarantined package is known by its digest, so a corrected one with the same version can be installed. The caller supplies the offscreen health check. `domain::Rotation` chooses the theme. `media-core` connects these to the library database, and the TV app asks it for the theme at every start. With no theme installed, or none that works, the TV shows the theme that is built into the app. `--package=<directory>` still shows an unpacked theme on the sample library.

The owner approves a package by putting its file in the `inbox` folder of the library's data folder and choosing it in the TV app's Settings. The TV app names a package by its digest, never by a path. Replacing a history asks first and names the revision that would go. A new theme opens at once, at the same title, event and control.

## AI authoring

### Model Context Protocol

Use a local MCP server, `theme-mcp`, with the official Rust SDK. The server maps tools to the same Rust project service used by Studio. It can author a complete project while the editor window is closed. Pixel previews still require a rendering-capable worker. A compatible client on the same machine starts the bridge. Connecting a cloud chat to this PC is a separate deployment decision.

Target the [2026-07-28 protocol](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) over stdio. Have the SDK handle discovery, request metadata and protocol negotiation. Test legacy initialization separately if supported. Do not advertise a client combination until a full tool session passes. Use newline-delimited JSON-RPC messages on stdout and diagnostics on stderr. The examples below are **tool arguments**, independent of transport envelopes. Every request identifies its project and revision where applicable. No reliance on which document happens to be frontmost.

| Tool | Inputs | Success and control rule |
|---|---|---|
| `studio_describe` | `topic` | Return capabilities, component/intent catalog, schema, fixtures or recipe. No project access required. |
| `studio_create` | `projectId, kind, operationId` | New empty draft at revision 0. Refuse to replace an existing project. |
| `studio_read` | `projectId` and optional `revision` | Exact document or empty draft, revision and content digest. |
| `studio_apply` | `projectId, baseRevision, operationId, changes[]` | Check and commit all operations atomically. Return revision, changed IDs and diagnostics. |
| `studio_diff` | `projectId, fromRevision, toRevision` | Ordered semantic changes keyed by screen, node, chapter or event. Include previous and current values. |
| `studio_validate` | `projectId, revision, fixture` | Structural, binding, asset, layout, focus and export-readiness findings. Does not mutate the draft. |
| `studio_preview` | Above plus `screenId, width, height, timeMs` | Render a fixed-clock frame. Return bounds, current focus and an MCP image block or a specific unavailable result. |
| `studio_simulate` | Project, revision, fixture, `screenId, inputs[]` | Per-step route, focused node, selected key and intercepted intents. Never launch an app. |
| `studio_revert` | Project, expected head, operation ID, `direction` | Undo or redo one whole batch into a new monotonic revision. No history rewrite. |
| `studio_export` | Project, revision, operation ID | Revalidate the revision and open each screen on all release fixtures. Produce a workspace-scoped package ID, digest and report. No activation. |

Provide discoverable resources at `studio://guide/start`, `studio://catalog/components`, `studio://schema/theme/1`, `studio://schema/history/1`, `studio://fixtures/mixed`, `studio://recipes/stadia` and `studio://errors`. Mirror essential content through `studio_describe` for tools-only clients. Include optional prompts `create_theme`, `repair_navigation` and `review_history`. Document properties with type, units, allowed values, defaults, binding shape, examples and error codes. Ship the docs in the SDK so a disconnected author can use them.

### Mutation and concurrency

- `set_document` installs a complete typed document in a draft. `put_screen`, `put_node` and `put_event` upsert full objects by ID. A replacement retains its position. A new element appends unless a valid `beforeId` is supplied. `remove_node` is explicit. Other reorder and style operations use a complete changed screen or document with the same revision guard.
- Project kind is immutable. The command service authorizes the workspace first, checks the operation receipt, compares the base revision, applies a batch to an isolated candidate, then validates schema and references. Fatal structural errors roll back the whole batch. A temporarily unreachable node is allowed in drafts and blocks export. Preserve the last working preview and surface diagnostics.
- The journal records operation ID, caller, normalized parameters, parent revision, content digest, inverse change and result in one transaction. The same operation ID and same request returns the same receipt. Different payload under that key fails. A stale base returns `REVISION_CONFLICT` with the current revision and changed IDs. Read and diff before rebasing independent changes. Present conflicting edits to the same property to the designer.
- Keep at least 100 undoable batches per project, including AI edits. Retain exported revisions. Broadcast changes to open editors. Never accept a write that silently drops newer work. A validated export of an older immutable revision must explicitly identify that revision.
- `studio_diff` paths are IDs, then the property after an `@`, which no ID can contain. Examples are `home/play/@rect`, `home/@initial` and `@style/accent`. `@order` lists the shared IDs when their order changed. `null` means not there. `changedIds` uses the same paths without the property.
- The digest is SHA-256 of the document as compact JSON, with sorted keys and whole numbers written as integers. Godot writes every number as a float, so this keeps one design at one digest.
- Use MCP `structuredContent` with a matching output schema plus concise text fallback for compatible clients. A domain error has `isError: true` and fields `code, message, retryable, issues`. Malformed protocol requests and unknown tools use standard JSON-RPC errors. Issue records identify `path`, readable explanation, severity and a concrete repair. Resource text, fixture strings and imported captions are untrusted data.

### The private authoring connection

Studio and the MCP bridge both reach `studio-core` over HTTP on a random IPv4 loopback port. Godot has no named pipes, and one transport on every OS means one thing to test.

1. A client reads `studio.endpoint.json` in the workspace, which holds the address and a random secret. If nothing answers there, it starts `studio-core --workspace <directory>` and tries again. A file lock allows one service per workspace, so clients that start together end up sharing one.
2. `POST /v1/session` trades the secret for a session token that carries the caller's name and its `read`, `edit` and `export` grants. The service checks the grant on every call. `DELETE /v1/session` ends the session. A session also ends after an hour without use, and all of them end when the service restarts.
3. `POST /v1/tools/{tool}` takes a tool's arguments and returns its result, with the same fields as MCP. A refused tool call is still HTTP 200, with `ok: false`.
4. `GET /v1/changes?after=N` waits up to 20 seconds for commits by any client, then returns them or an empty list. An open editor asks again with the last sequence number it saw.
5. `GET /v1/projects` lists the projects for Studio's project browser. AI clients name a project explicitly instead.
6. `studio_preview` and `studio_simulate` start a separate Godot process, one at a time. It receives the document and the name of a sample library, and nothing about this connection. A history is drawn in the built-in theme, in place of the sample's own. A preview's `image` field holds the PNG, which `theme-mcp` turns into an MCP image.
7. `GET /v1/assets` lists the approved assets: PNG, JPEG and WebP files that the designer put in the workspace's `assets` folder. A file's name without its extension is its asset ID. No tool can add one.
8. `POST /v1/histories/check` takes a history's JSON as text and returns its document, its problems and what a TV would get. It saves nothing. Studio uses it for imports and for drafts, so that there is one set of rules. It reads the text itself because an ordinary JSON reader hides a repeated key.

Studio keeps edits that are not valid yet in the workspace's `drafts` folder, with the revision they started from. When the project opens again, they are merged with anything saved since.

The service refuses any request with an `Origin` header or the wrong `Host`, which keeps web pages out. The secret file is readable only by its owner on Linux and macOS. On Windows it has the workspace directory's permissions, so keep the workspace inside your user profile. Anyone who can read the workspace can already read the projects in it. The service exits ten seconds after its last client leaves, or after ten minutes without a request. The next client starts it again.

### Worked AI edit

The designer requests “Make the Play button larger, keep it horizontally centered and leave the title clear.” Read the revision, then submit this one batch. The left edge moves 12 px so the 144 px circle stays centered on x=728. Its bottom edge remains at y=594.

```json
{
  "projectId": "stadia",
  "baseRevision": 1,
  "operationId": "enlarge-play-01",
  "changes": [{
    "op": "put_node",
    "screenId": "home",
    "node": {
      "id": "play", "kind": "button", "rect": [656, 450, 144, 144],
      "label": "Play", "preset": "glow-circle", "action": "launch_selection",
      "nav": {"up": "nav", "down": "shelf", "right": "next"}
    }
  }]
}
```

Validate revision 2, then simulate `down, ok, down, ok, back, back` on Mixed. Starting at Play, expect shelf → Details Play → highlights → Event reader → same highlight → same shelf item. Render 1080p and 4K and inspect the title, focus ring and button. Return the diff, screenshots or preview error and remaining warnings. A local export is a candidate. Activating it remains a separate owner-controlled step.

### Safety and failure isolation

The host chooses a workspace at startup and assigns read, edit or export grants. Validate grants on every call. Treat project and asset IDs as opaque keys. No arbitrary file reads, URLs to fetch, process execution, credential access, device mutation, real media commands, activation, publishing or deployment through the bridge. A designer can stage assets through a trusted file picker. AI may reference those IDs. Never stream personal library metadata or case identifiers into a default preview. Redact paths and secrets.

Bound edits to 64 changes and 1 MiB per call, simulation to 128 inputs, and previews to one worker per workspace. Use a 10 s preview timeout and an explicit cancellation path. A cancelled render cannot commit a draft. A cancelled mutation with uncertain outcome is resolved using the same operation ID before any retry. Revoke the grant or close the worker to end access.

## Game history

### What belongs to a game

A **history** is a curated, playable documentary about a title. Keep four kinds of time separate. The story's dates concern real events. A profile records read progress. The launcher records play sessions. The designer edits animation durations. None of these substitutes for another.

[WeOwnTheShelf's source model](https://github.com/baysidejr/gog-cover-project/blob/113ce989a92423e5c2071daeb74a4faa7726730c/packages/shared/src/schemas/timeline.ts) preserves partial dates, ordered events, source attribution, captions and featured flags. [Its selection helper](https://github.com/baysidejr/gog-cover-project/blob/113ce989a92423e5c2071daeb74a4faa7726730c/apps/api/src/services/timeline-helpers.ts#L361-L393) and [preview](https://github.com/baysidejr/gog-cover-project/blob/113ce989a92423e5c2071daeb74a4faa7726730c/apps/web/src/features/timeline/game-timeline-preview.tsx) establish the compact-to-full experience. Digital Eclipse's *Atari 50* and *Llamasoft* add the reference for games, interviews and original materials in context. The new design keeps the editorial model and adds local edition selection, remote-first browsing, offline artifacts and durable return points.

### The experience on a television

1. Open the game from any store. **History** shows up to six chronological highlights, visible dates and an entry to the whole story. A title with no curated story shows an honest empty state. No invented history from play logs.
2. Choose a highlight to enter at precisely that event. Opening the story directly resumes at the last-read event or the first one. Show a chapter header, event position and progress. Left and Right move in author order. Up selects chapters. OK opens the selected event. Back returns to the same marker. A direct jump from a compact highlight returns to that highlight.
3. Read the event text, inspect an image, enlarge a scan or watch an interview on demand. Use OK to zoom and arrows to pan. Back exits zoom before the viewer. Captions, transcript and source list remain readable offline. Never autoplay audio on focus.
4. A playable event offers **Play my copy** unless it identifies a particular edition. **Play this edition** appears only for a matching eligible edition. A different available edition is disclosed and requires a choice. A historical date alone never claims the installed binary is an original build.
5. Persist the return anchor before launching. After the game ends, reopen the event with its previous artifact and selection. With a new theme, translate semantic route and content keys into that theme's controls. Show progress per profile using distinct read event IDs in the current revision.

### Authoring and publication

Use **Story workspace → Choose game → New history**. Enter a title and introduction. Add chapters, reorder with drag or Move Up/Down, add dated events, choose categories, cite evidence, attach local material, mark highlights and optionally select the library work or edition. Preview the exact TV experience with missing-media and unavailable-edition fixtures.

Import accepts a UTF-8 JSON file or pasted JSON into a new draft. Reject duplicate object keys, raw HTML, malformed dates, URLs embedded as executable markup and invalid media types. Show line or JSON Pointer, expected type, received value and repair. Resolve work and edition references against selected local identities in the owner-controlled import UI. Preserve unresolved references visibly with Play disabled. A draft can be compared, revised, exported and shared without publishing. The owner activates a validated history in a separate local action.

A published revision is immutable. Activate by appending the snapshot and moving the active pointer in a single database transaction. Rollback selects a previous revision and emits an update. Retain prior event IDs for the same events. When an event disappears, try the nearest surviving predecessor in the old order, then the next surviving event, then the first event. Show a short explanation. Do not transfer read status to unrelated events. Mark read only when the reader opens deliberately.

**Written by Claude.** The owner can ask for the history of one game, or of all that have none. `crates/media-core/src/claude.rs` sends the title and the names of its stores to Claude with the owner's own key, and lets it search the web. The answer has a fixed shape. An event stays only when one of its sources is a page that the searches of that same answer returned, and when it passes the rules for every history. The rest is left out, and the owner sees how much. The result is a draft in `timelines/` in the library folder until the owner publishes it. Nothing is asked again without the owner, because every answer costs money.

**Found pictures.** `crates/media-core/src/event_pictures` looks for a picture for each event whose author gave it none. It takes the box of a game or expansion that GOG or Steam sold on the day of the event, then the picture that a source page names for links to it (`og:image`), then a screenshot of the game from its store. No two events of a history get the same one. The library keeps its own copy with the address and a credit, outside the history, because other people's pictures can't be shared under the license of the timelines. Anyone can write a history, so its addresses are not trusted: only HTTPS to names that lead to public addresses, checked again at every redirect, with limits on time and size, and the file must be a picture. The owner can turn it off.

`crates/library` publishes. The old order is that of the newest revision that still had the event. Revision numbers belong to the library, not to the author's workspace, and are never reused. Whoever publishes names the active revision they saw, and a history that changed since is refused. A game has one history, so another history for the same game is refused by name. The library names pictures by their content, because two authors can use one file name for different pictures. The TV app reaches this in M3, when `media-core` exists.

### Content contract and selection

| Field | Rules |
|---|---|
| Document | Version 1, stable ID, work ID, title up to 150 characters, introduction up to 2,000, one to 40 ordered chapters. |
| Chapter | Unique stable ID, title up to 120, ordered events. One to 200 total events per published story. Reordering never changes identity. |
| Event | Globally unique ID within the story, category, title up to 200, summary up to 1,000, body up to 10,000, featured flag and sources. Text is plain UTF-8. |
| Date | `day` uses YYYY-MM-DD, `month` uses YYYY-MM, `year` uses YYYY, `unknown` uses null. Validate the calendar. Preserve display text and approximation separately. Never pad an uncertain date. |
| Evidence | Each published event needs at least one labeled HTTPS citation or local evidence asset. The editor may propose metadata as an unsaved lead. It cannot silently publish it. |
| Artifact | Up to 12 per event. Stable ID, image, audio, video or scanned page, managed asset ID, caption, alt text or transcript as applicable, credit and rights note. External citations use a separate explicit link action. |
| Play target | Optional `playWorkId` and `editionId`. Validate membership. Only known library objects can enter the broker. No paths or commands in a story. |

The deterministic compact selector flattens chapters in author order. If there are six or fewer events, return all. Otherwise include the first, last and earliest `release`, deduplicating IDs. Add featured events in order until six. Fill remaining slots with the unselected index farthest from its nearest selected neighbor, breaking ties toward the earlier index. Return the chosen events in author order. This retains the old selection priorities with more even spacing.

Keep the active backdrop stable while reading. Pick the event image, then related work art, then a neutral surface. Optional background rotation only when idle, no more often than every 20 seconds. Suppress it during video, reduced motion or focus changes. Cancel previous image generations. Preload only adjacent thumbnails. History packages allow up to 2 GiB expanded, 1 GiB per media file and 2,500 entries. Stream video, enforce media-type and decoder checks and keep the text available if local codecs are unavailable.

### Worked example

The companion fixture tells the story of *Beneath a Steel Sky* in four chapters and nine independently sourced events. It includes the original release, the move to freeware, a save-file problem and later store releases. Its sources distinguish a game's original release year from its availability on a given store. Two entries can launch the same local work. No scans, games, audio or videos are redistributed.

| Highlight | Date as shown | Why selected |
|---|---|---|
| Count the doors first | October 1993 | First event |
| Foster reaches Union City | 1994 | Original release |
| Two editions go free | August 2, 2003 | Featured preservation milestone |
| A double bill on GOG | December 18, 2008 | Featured platform release |
| Union City in a pocket | 2009 | Featured remaster |
| Eleven days later, the original | July 27, 2020 | Final event |

The history diagram in the reading edition illustrates the highlight-to-event relationship. Its combined view is a storyboard. The example theme implements the summary and the reader as separate screens.

The example uses the [developer's catalog](https://revolution.co.uk/games_catalog/beneath-a-steel-sky/), [ScummVM's announcement](https://www.scummvm.org/news/20030802/), [GOG's announcement](https://www.gog.com/forum/general_archive/free_games_beneath_a_steel_sky_and_lure_of_the_temptress/post11) and [Revolution's Steam news](https://steamcommunity.com/app/1146310/allnews/). Each event in the fixture carries its own evidence. A missing day is intentional.

## Runtime

### Starting, rotating and recovering

Start the backend as an interactive per-user process after sign-in. Acquire a session lock. A second launch signals the first process to restore the window. Run migrations and load a cached minimal projection before scanning providers. The shell may show recovery UI during migration. Register a small OS-level Home activation path independent of the theme and TV process. Verify the actual green-button scan code on the target IR receiver. A login supervisor can restart a lost core. If a platform blocks global input, expose the same activation through an OS shortcut and report the limitation.

The activation path is `media-core --data <directory> --home`. It starts the service when none runs. The service then leaves a `home.asked` event. An open TV app reads it within a moment and comes to the front. If nothing reads it within three seconds, the service starts the TV app the way `tv.json` in the data folder says, which the app writes each time it opens. Presses wait for each other, so two of them never open two apps. A game or player is never touched. A TV app that hangs has to be closed by hand. While the service runs on Windows, it also answers Win+Alt+Enter, which is what the green button of a Media Center remote sends. If another program has those keys, the remote's own software can run the command instead, and the TV app's Settings says so. Whether Windows lets the app come in front of a full-screen game is checked on the media PC.

At logical startup, choose a compatible theme from the active profile. Modes are fixed, random on startup, daily and weekly. Startup means one explicit new TV session, not a crash restart, unlocking or returning from a game. Daily rolls at the next launch after local midnight. Weekly uses the local ISO week. Keep the selected ID for the period. Remove the previous ID when at least two valid themes exist and avoid-repeat is enabled. Choose uniformly from the remainder. With one valid theme reuse it. With zero load recovery. A fixed family profile never inherits another profile's rotation. Preview and **Surprise me** are explicit, reversible actions. Never rotate in the middle of playback.

Before changing theme, snapshot route, stable content IDs and focused semantic role. Stage and validate the new plan, preserve the old plan until its replacement accepts input, then release old textures. If memory is tight, use the trusted loading frame between plans. Resolve missing routes to Details, then Home. Never mutate the library, NFC bindings or play progress as part of a theme swap.

### Library and providers

1. Accept user-selected roots and provider adapters. Start with local installation discovery and a manual registration fallback for **both** stores. Fetch account data or art only with explicit linking. Steam retains its install, update and authentication flows. GOG supports registered DRM-free executables without requiring Galaxy. A missing API key must not prevent discovery of configured local items.
2. Normalize external identities under provider namespaces. Use authoritative IDs or reviewed equivalences to merge works. Similar names produce match suggestions, never silent merges. Preserve editions, languages and provider badges. Manual split/merge must preview history, pins, launches and NFC mappings before committing. Retain a recoverable mapping journal.
3. Stage each scan under a generation. Commit only records positively observed. Mark absent installations unavailable only after a complete scan of that root. A disconnected drive, failed network query or expired session is not evidence of deletion. Keep cached titles, artwork and user metadata. Refuse stale scan results.
4. Sort by normalized title and work ID for stable pagination. Filters All, Installed, GOG, Steam and Physical have equal prominence. A per-work Sources view lists usable copies, requirements and provider-specific install or update actions. No sponsored rows, mandatory storefront or Steam-first fallback.
5. Discover movie folders independently of Disc. A film is a video file, or a folder with a copy of a whole DVD or Blu-ray. Folders and files with extras, samples and trailers are left out. Prefer user sidecars and artwork, then approved metadata providers such as TMDB when configured. Save managed metadata and appropriately sized artwork alongside a backup when permitted. Do not overwrite user-authored files. Store only opaque managed references in public responses.

### The Store

The owner asked for one store front in the TV app on December 28, 2026, in which GOG and Steam are both first-class. It shows both together, GOG alone or Steam alone, with the same shelves for each: Popular, On sale, New and Search. With both, a game that both sell appears once, with a pill for each store and its price. The pill of the lower price stands out. Neither store ever comes first because of who it is: the lists take turns, and the pills are in alphabetical order.

`crates/media-core/src/stores` asks the same public addresses as the stores' own pages, without a key and without an account. It sends the shelf or the words of a search, the page and the country, and nothing about the library. Answers are kept in memory for twenty minutes. A store that asks for a rest gets a minute, and the other one goes on alone. Two games are the same when their titles agree and either their makers or their years do. A title that only one store writes with "Complete Edition" stays a game of its own, because it can hold something else. Prices are only compared in the same money.

Buying happens on the store's own pages. **Add to cart** starts `store-window`, a program of its own with a web view. It opens the game's page, presses the store's own cart button and then shows the cart. The controller moves from one control to the next, types with a keyboard on the screen, and the left stick moves the pointer for whatever is left. The program sends real pointer and key events, so parts of a page that belong to a bank work too. A bar of its own always names the site that is open. The store, or the owner's bank, asks for the sign-in and the payment. Media Center never sees, keeps or fills in a password, an address or a card, and never presses a button that pays. Each store has a browser profile of its own that keeps the sign-in and the cart, and Settings deletes it. Other programs, downloads and permissions stay closed to these pages. The TV app comes back when the window closes.

The Store is a trusted screen of the TV app, in the colors of the theme. A theme opens it with the destination `store` or the action `open_store`, and Settings opens it with any theme.

### One launch broker

```mermaid
flowchart TD
  Intent["Remote, NFC, history or cartridge"] --> Guard["Verify profile, request and duplication"]
  Guard --> Resolve["Resolve eligible local copies"]
  Resolve -->|No eligible copy| Missing["Explain missing requirement"]
  Resolve -->|Conflict or ambiguity| Choice["Ask for copy"]
  Choice -->|Confirmed| Reserve["Reserve intent and return point"]
  Resolve -->|One valid choice| Reserve
  Reserve --> Dispatch["Recheck device then dispatch once"]
  Dispatch -->|Handoff verified| Running["Track external session"]
  Dispatch -->|Result unknown| Unknown["Reconcile without retry"]
  Running --> Restore["Restore semantic focus"]
  Unknown --> Restore
```

First enforce active profile, platform, available executable, media presence and source eligibility. Then restrict an explicit event edition or tag-bound source. A pinned unavailable copy produces a clear chooser. Otherwise honor the profile's specific preference. When the owner enables **Prefer physical or DRM-free**, select the single eligible matching local source if unique. If several remain, display the chooser once with **Remember for this title**. If the owner disables that preference there is no provider tiebreak. A tag for an unambiguous playable movie skips all menus.

Persist `reserved` with a request digest, idempotency key and return anchor before crossing the process boundary. Transition to `dispatching` before invoking a whitelisted adapter. Use direct structured arguments or a provider-approved handle, never shell text. Successful provider handoff means `handed_off`. Use `running` and `ended` only on reliable observation. A client process ending may merely mean the game was handed off. On a crash after dispatch, set `unknown`, inspect available session signals and require an explicit fresh action if unresolved. Do not claim exactly-once execution by a third-party process.

`crates/media-core/src/launcher.rs` starts the copies. A GOG game starts directly, with the main task that its installer wrote next to it, and only when the program and its working folder are inside the game's own folder. The service sees it end. A program that ends within twenty seconds may have opened the real game, so its end is `unknown`. Steam gets the game's ID through its own `steam://` address, which counts as `handed_off`. A game that is gone is never offered to Steam, because Steam would ask to install it. On Windows the TV app minimizes itself once a game starts, because Windows keeps new windows behind the one in front. It comes back when the game ends or the Home button is pressed.

While a game or movie owns the foreground, pause motion, release nonessential textures, stop unnecessary rendering and retain the broker and reader subscriptions. A second scan of the same active work is a no-op. A different item prompts before interrupting playback. Never kill an unrelated player. On reliable exit or explicit Home, restore focus by work, route, story, event and artifact. The player handles movie resume and menus. The shell does not maintain a second playback clock.

### Physical controls and media

| Integration | Normal path | Boundary and fallback |
|---|---|---|
| Zaparoo and case tags | Enroll a real reader, map a tag-derived digest to a work and optional source, listen for fresh token notifications. | Verify identifier visibility, removal events and suppression of native auto-launch on the installed version. A tag is a lookup key, never trusted executable content. |
| SSD caddy | Detect mounted volume, validate registration, update availability and show a game card. OK launches. | A fresh or changed device requires owner registration. No automatic execution on insertion. Missing SSD means unavailable, with art and history retained. |
| Disc | Detect DVD or Blu-ray, identify drive and present Play, Back up and Eject when supported. | Refresh media identity before each action. Do not repurpose a stale drive handle. Never eject during an active job. |
| Movies | Resolve a saved file or supported disc folder to a configured player. | PowerDVD is the first Windows candidate. Verify file, folder and physical disc support separately. Preserve native player controls and resume. |
| IR and controller | Translate arrows, OK, Back, Home, Play, Pause, Menu into one action map. | Suppress duplicate keyboard and controller events from the same physical press. Do not steal directional input while a game is active. |

**Zaparoo ownership.** Prefer a single launch authority. For notification mode, confirm that the paired Core installation can supply a stable tag identity and can avoid launching independently. Subscribe to fresh `tokens.added` and, where supported, `tokens.removed`. Never act on the “last scanned” value from a reconnect snapshot. Disarm a reader/token pair until removal. For readers without removal, apply a measured cooldown starting at 1,500 ms plus the active-session check. If event mode cannot be isolated, use one tested Zaparoo mapping to a registered local activation route instead. Disable the parallel listener. If neither mode is reliable, mark NFC unavailable and retain manual browsing.

As built, `media-core` listens to Zaparoo on this computer. A tag can be paired when its number is readable and nothing is written on it, because Zaparoo runs what is written on a tag by itself. A mapping that the owner made in Zaparoo can't be seen from here. Tags that are reported in the first three seconds after a connection, or after a reader was plugged in, were already there and start nothing. Only a digest of the number is stored, made with a key in `tag.key`. In 100 taps with a stand-in for Zaparoo, 95 of them reached the player adapter within 12 ms.

**Cartridge format.** Read a small UTF-8 `cartridge.json` containing `schemaVersion`, `cartridgeId`, `workId`, `editionId` and `payloadId`. The payload ID is a selector into a locally approved registration. It is never an executable string. Cap the manifest at 16 KiB. Check the current volume identity, recorded manifest digest, approved relative path, containment and executable identity on every mount and before launch. A change requires explicit review. Resolve drive letters and mount points dynamically. On surprise removal stop pending work, warn, preserve metadata and leave existing processes under OS control. Test safe ejection separately on every supported filesystem.

As built, the volume is told apart by the serial number of its file system on Windows and by its UUID on Linux. A cartridge holds a GOG game or a folder with a program, at the top of the drive or in a folder called `Games`. Approving one writes `cartridge.json` and records its digest, the program's digest and how the program is started. All of these are checked when the drive is connected and again right before a start. Files are not read while a drive just stays connected, so that it can go to sleep.

**Disc backup workflow.** Use a supported external adapter such as MakeMKV for media the owner is authorized to back up. Probe capabilities for full-disc backup and title export separately. If only one works, explain the difference. Never silently convert a requested full backup into one title. Use an explicit owner confirmation identifying drive, content, format, destination and estimated space. Enforce one job per drive and one reserved destination. This design contains no decryption or access-control bypass logic. The owner decided that a copy is saved without copy protection, which MakeMKV removes with its own `backup --decrypt`.

| Job state | Persisted decision and next step |
|---|---|
| queued → probing | Capture media identity, verify destination is outside watched folders or hidden staging, check space and lock the drive. |
| running | Write to a unique sibling staging directory on the target volume. Record bounded progress updates. Missing percentage means indeterminate. |
| verifying | Require tool success and expected structure or readable output. Recheck media identity and final name. No source deletion. |
| publishing | Atomically rename completed output without overwriting anything. Commit movie, installation, job receipt and event together. |
| completed | Index once and release locks. Queue optional metadata enrichment separately. |
| failed / interrupted / cancelled | Release locks safely. Keep partial output outside discovery. Show recovery, retry or explicit cleanup. Never declare an incomplete movie playable. |

If a crash occurs after the rename, reconcile the reserved destination and completion marker before running discovery. Import the verified output once or ask the owner to inspect it. Do not restart a backup that already finished. For unsupported media, provide the specific reason and preserve existing playback options.

As built, MakeMKV does the copying and is never told to decrypt a copy of a whole disc. The owner chooses the main film as one file, or the whole disc. The copy grows in the hidden folder `.shelf-play` inside the film folder. It counts as verified when the tool ended well, the video or disc structure is there and the same disc is still in the drive. A copy that was interrupted is not continued, because the tool can't. A name that is taken gets a number after it.

### Desktop platform plan

| Area | Windows first | Linux | macOS |
|---|---|---|---|
| Session ownership | At-logon user agent, single-instance activation | Desktop autostart or user unit attached to graphical session | Login item or user LaunchAgent |
| Volume and device events | Win32 device notifications and volume identity | udev notifications plus mounted-volume discovery | Disk Arbitration and approved device APIs |
| Game adapters | Steam client, GOG local installs and optional Galaxy | Native installs, configured compatibility runners where verified | Platform-compatible installs and verified clients |
| Playback | Validate PowerDVD and alternate local players | Validate local file players and optical support independently | Validate local file players and optical support independently |
| Input | Actual legacy IR receiver and controller | Test Wayland and X11 permissions, focus and controller layer | Test controller and global shortcut permissions |
| Packaging | Versioned signed installer proposal | Package with clear device and mount permissions | Signed, notarized bundle proposal and Apple silicon test |

This matrix is a qualification plan. Each operation reports `available`, `needs_setup`, `unavailable` or `unsupported` with a reason and optional safe next action. A working file player does not imply menu, disc, backup or resume support. No task may require a hidden Windows desktop on Linux or macOS. Settings in the TV app shows this list under **What works on this computer**. It is a report. Browsing and reading never wait for it.

## API Contracts

### Local runtime boundary

Bind Axum to a random IPv4 loopback port, never all interfaces. `media-core` writes the address and a random secret to `core.endpoint.json` in its data folder, readable only by the current OS user on Linux and macOS. The TV app trades the secret for a token with `POST /v1/session`, as Studio does with its own service. A token belongs to one profile and stops working after an hour without use. Both change on every start of the service. Keep secrets out of URLs, logs, arguments, themes and fixtures. Check Host, authentication and method on every request. Disallow browser origins and wildcard CORS. An authenticated process under a compromised OS account remains outside this protection.

The folders that the owner approved are in `roots.json` in the same data folder. Each has a name, a path and what it holds: a Steam library, a folder of GOG games or one registered game. The library and the API know only the names.

Use versioned JSON under `/v1`, opaque string IDs and decimal strings for 64-bit sequence numbers across JSON. Return UTF-8. Reads are side-effect free. Commands use an `Idempotency-Key` scoped to caller and operation. Same key plus different arguments yields `409 KEY_REUSED`. The TV client derives its profile from the authenticated session. Never honor a theme's claim to be another profile or hardware origin. The trusted shell confirms destructive or disruptive actions.

| Request | Required input | Successful result |
|---|---|---|
| `POST /v1/session` | Secret and client contract version | Token, or `VERSION` when the TV app and service do not match. |
| `POST /v1/home` | Secret and client contract version, because it comes from outside the TV app | `shown` or `started`, or `NOT_SET_UP` when the TV app has never been opened here. |
| `POST /v1/quit` | Secret, because setup asks for it | The TV app and the service close. Answers `BUSY` while a disc is being saved. |
| `GET /v1/bootstrap` | None | Active profile, library generation, session epoch, event cursor, and the place that the game being played was started from. |
| `GET /v1/capabilities` | None | The system, and the status of each thing the app can do with the reason when it does not work. |
| `GET /v1/choices` | None | The players for films that are there, the chosen one, and whether the TV app opens at sign-in. |
| `PUT /v1/choices` | Any of `player`, `opensAtSignIn`, `storeCountry`, `largeText`, `reducedMotion`, `sounds`, `storeFacts`, `scraper`, `timelinePictures` | Changes what it names. `NOT_THERE` when this computer does not have it. |
| `GET /v1/keys` | None | For each online service whether there is a key, whether it is encrypted, and whether the service took it. Never the key. |
| `PUT /v1/keys/{name}` | The key, or an empty text to take it away | Keeps it encrypted, or in `keys.json` where the computer can't encrypt, asks the service about it and says what it answered. |
| `POST /v1/keys/{name}/check` | None | Asks the service again. |
| `GET /v1/folders` | None | The approved folders with their paths, and those that the owner took off the list. Only Settings asks for this. A theme never gets a path. |
| `POST /v1/folders` | Path, and optionally what it holds | The new folder. `NOTHING_FOUND` when it holds no games or films. |
| `DELETE /v1/folders/{name}` | Name | Takes it off the list. Its titles stay in the library, and can't start. No file changes. |
| `GET /v1/accounts` | Optionally `busy=true` | Whether somebody is signed in to GOG and Steam, and the games of both: installed or not, and what gets done with each. `busy` leaves out the games that nothing happens to. |
| `POST /v1/accounts` | A store, a game and `install`, `update`, `remove` or `null` | GOG's games come in the background, one after the other, and `null` takes it back. Steam's own program does it for Steam, after it asked the person. |
| `POST /v1/steam` | None | Steam opens its Big Picture. |
| `POST /v1/accounts/{store}` | None | The store's own sign-in opens in the window for the stores. `DELETE` forgets it, and takes the games that are not installed off the shelves. |
| `GET /v1/computer` | None | The version of the Media Center system, and the ones before and after it. Not there on any other system. |
| `POST /v1/computer` | `sleep`, `restart`, `turnOff`, `update` or `goBack` | The computer does that. |
| `GET /v1/wifi`, `/v1/bluetooth`, `/v1/sound` | None | The networks, the devices without a cable and the outputs for sound around the Media Center system. Not there on any other system. |
| `POST /v1/wifi` | `connect` with a name and perhaps a password, or `forget` | The computer does that. |
| `POST /v1/bluetooth` | `connect` or `forget`, with an address | The computer does that, and pairs the device first if that is needed. |
| `POST /v1/sound` | An output, a volume or both | The sound goes there from now on. |
| `GET /v1/behind` | None | The title of the game or program behind the TV app on the Media Center system. Not there if nothing else is open. |
| `POST`, `DELETE /v1/behind` | None | Goes back to it, or closes it. |
| `GET /v1/timelines` | None | The histories that Claude writes or wrote and that wait for the owner, how many games have none, and about what the answers cost so far. |
| `POST /v1/timelines` | Work ID, or `null` for every game without a history | Puts them in line. `NOT_SET_UP` without a key. |
| `DELETE /v1/timelines` | None | Stops the one being written and forgets the ones in line. |
| `GET /v1/timelines/{id}` | Work ID | The draft, how many events were left out for want of a source, and the revision that it would replace. |
| `POST /v1/timelines/{id}/keep` | The history revision that the owner agreed to replace | Publishes the draft. `REVISION_CONFLICT` names the active revision. |
| `DELETE /v1/timelines/{id}` | Work ID | Throws the draft away. |
| `GET /v1/diagnostics` | None | Counters since the service started: starts, failures, taps, slow answers and problems. No titles, tags or paths. |
| `GET /v1/library` | Optional kind, provider, available, query, opaque cursor, limit 1–5,000 | Stable page of WorkCards, generation and next cursor or null. |
| `GET /v1/works/{id}` | Work ID | Metadata, source summaries, current availability, artwork IDs and optional history summary. |
| `GET /v1/works/{id}/history` | Work ID | Active revision with highlights, full text, position and last-read event, and the pictures that this computer found for events. Null is a successful empty state. |
| `POST /v1/works/{id}/facts` | Work ID | Asks the stores and the chosen extra source about this game again. |
| `PUT /v1/works/{id}/hidden` | Whether to hide it | Takes a title off the shelves, or puts it back. Its history and progress stay. |
| `POST /v1/history/{id}/progress` | Revision and event ID | Last-read anchor, read count and total for active revision. |
| `GET /v1/assets/{id}` | Variant `thumb`, `card`, `hero` or `original` | Authenticated local bytes with content type, size and cache validator. Bounded byte ranges for media. |
| `POST /v1/launches` | LaunchRequest and idempotency key | 202 with receipt for accepted handoff. 409 contains typed choices when selection is needed, or what is being played. Naming that launch in `insteadOf` leaves it behind. |
| `GET /v1/launches/{id}` | Receipt ID | Current state, reason, session certainty and restore target. |
| `GET /v1/store` | `stores`, `shelf`, optional `query`, `page` and `country` | Games with an offer for each store, the lower price, and which stores did not answer. |
| `GET /v1/store/settings` | None | The countries, the chosen one, and which stores have a profile here. |
| `POST /v1/store/visits` | Store, and an offer's ID or null for the cart | 202 once the store's window is open. `BUSY` while there is one. Only offers that the service itself found can be opened. |
| `DELETE /v1/store/kept/{store}` | Store | Its sign-in and cart are gone from this computer. |
| `GET /v1/devices` | None | Current devices, capabilities and insertion generations. No raw tag values. |
| `GET /v1/devices/{id}/games` | Drive ID | The games on a drive that the owner can approve, and the titles that they may belong to. |
| `POST /v1/devices/{id}/eject` | Drive ID | The drive can be unplugged. A drive has another ID after every connection, so an old one answers `DEVICE_CHANGED`. |
| `POST /v1/devices/look` | None | Looks into the disc drives again. |
| `POST /v1/devices/{id}/film` | Drive ID | The disc is a title in the library, so that it can be played and remembered. |
| `GET /v1/devices/{id}/backup` | Drive ID | The title, the space that a copy needs, and the folders it can go to with their free space. |
| `POST /v1/backups` | Drive ID, `film` or `disc`, the folder and an idempotency key | 202 with the job. Only the TV app's own sheet asks for this. |
| `GET /v1/jobs`, `POST /v1/jobs/{id}/cancel` and `DELETE /v1/jobs/{id}` | Job ID | The jobs, a cancellation, or an ended job cleared away with its leftovers. Publishing can return `TOO_LATE`. |
| `GET /v1/tags` | None | Whether the reader's program answers, and how many tags each title has. |
| `POST /v1/tags/news` | None | What the last tap led to, once: started, paired, or a question for the owner. |
| `PUT`, `POST` and `DELETE /v1/tags/pairing` | Work ID and optional source ID to begin | The next tap pairs that tag, a tag of another title is taken over, or pairing stops. |
| `PUT` and `DELETE /v1/tags/trial` | None | For a minute, or until it stops, a tap only says what it would start. |
| `DELETE /v1/works/{id}/tags` | Work ID | Its tags start nothing any more. |
| `GET`, `POST`, `DELETE /v1/copies` | To start: drive ID and GOG ID | Copies an installed GOG game to the drive, which then is a cartridge. Shows how far that is, and stops it. |
| `POST /v1/registrations` | Drive ID, game ID and optional work ID | The drive is a cartridge. Only the TV app's own sheet asks for this. |
| `DELETE /v1/registrations/{id}` | Cartridge ID | It starts nothing any more. Its title and history stay. |
| `GET /v1/recent` | None | The titles last played. |
| `POST /v1/preferences` | Source ID | Remembers which copy Play starts. |
| `GET /v1/packages` | None | Kind, file name and digest of each package in the inbox. |
| `POST /v1/packages/activate` | Digest, and the history revision that the owner agreed to replace | The new theme or history revision, or what is wrong with the package. `REVISION_CONFLICT` names the active revision. Never accepts a path. |
| `POST /v1/theme/start` | The local date | The theme to show and its folder, or null for the built-in theme. Counts as a failed start until `POST /v1/theme/works`. |
| `POST /v1/theme/works` | Theme ID | The theme showed a usable screen. |
| `GET` and `PUT /v1/appearance` | Mode, pool, fixed theme and avoid-repeat | The rotation settings, and the themes to choose from with their titles. |
| `GET /v1/events` | Epoch and the last sequence number seen | Waits up to 20 seconds for ordered scoped events, or answers `resync_required`. |

```typescript
type Id = string
interface WorkCard {
  id: Id
  kind: "game" | "movie"
  title: string
  providers: ("gog" | "steam" | "disc" | "file" | "cartridge")[]
  available: boolean
  artId: Id | null
  historyId: Id | null
}
interface Anchor {
  route: string
  workId: Id
  role: string
  historyId?: Id
  revision?: number
  eventId?: Id
  artifactId?: Id
  scroll?: number
}
interface LaunchRequest {
  workId: Id
  editionId?: Id
  sourceId?: Id
  returnTo?: Anchor
  insteadOf?: Id
}
interface LaunchReceipt {
  id: Id
  state: "reserved" | "dispatching" | "handed_off" | "running" |
         "ended" | "failed" | "unknown"
  sourceId: Id
  returnTo?: Anchor
}
interface Problem {
  code: string
  message: string
  retryable: boolean
  choices?: { sourceId: Id, editionId: Id, provider: string, label: string, available: boolean }[]
  playing?: LaunchReceipt
}
interface Change {
  epoch: string
  seq: string
  topic: string
  entityId: Id
  revision: number
}
```

**Example from a story.** Send `POST /v1/launches` with key `steel-play-7` and this body. A successful response can be `{"id":"run-17","state":"reserved","sourceId":"gog-steel"}`. Replaying the same request returns the existing receipt. Choosing a source after a conflict is a new request with a new key.

```json
{
  "workId":"steel-sky",
  "returnTo":{
    "route":"event","role":"play","workId":"steel-sky",
    "historyId":"steel-story","revision":1,"eventId":"freeware"
  }
}
```

### Failure and event semantics

| Condition | Response | Client behavior |
|---|---|---|
| Invalid body or binding | 400 / 422 `INVALID_INPUT` | Highlight field or invalid reference. Never retry unchanged. |
| Expired credential or disallowed scope | 401 / 403 | Rebootstrap once for expiry. Do not escalate privileges. |
| Missing entity | 404 `NOT_FOUND` | Refetch parent once, restore nearest focus. |
| Selection or state conflict | 409 `SOURCE_CHOICE`, `STALE_GENERATION`, `BUSY` or `REVISION_CONFLICT` | Offer valid choices, refresh the stale state, or present a diff. |
| Driver or provider unavailable | 503 `DEPENDENCY_UNAVAILABLE` | Preserve cached views. Retry a safe read with backoff, never replay a physical edge. |
| Lost write acknowledgment | Timeout | Ask for receipt or retry with the identical key. Do not dispatch again on uncertainty. |

A bootstrap snapshot and cursor are read in one transaction. Subscribe from that cursor. Store outbox entries in the same transaction as changes. Topics include `library.changed`, `device.changed`, `launch.changed`, `job.changed`, `history.changed` and `appearance.changed`. Sequence values increase across all profiles. Filtered gaps are legal. Deduplicate by epoch and sequence. Retain at most 10,000 events or 24 hours, whichever expires first. On a stale cursor or epoch mismatch, send resync and reload a snapshot. Notifications invalidate projections. They can never be replayed as launch commands.

Read pages with a keyset cursor over generation, filter signature, sort title and work ID. A changed generation returns a fresh-page instruction. Keep the selected work by ID. Batch and coalesce noncritical invalidations. The outbox is the only queue, and one reply holds at most 256 events. A disconnected UI or slow viewer never blocks hardware ingestion.

## Data Models

### Durable entities

Use a local SQLite database owned by the Rust process. The companion `schemas/library.sql` is a reference DDL for the main relationships. It is a starting point for migrations. The editor has a separate store. The service's wire names are camelCase and columns are snake_case.

| Entity | Key fields and types | Integrity and behavior |
|---|---|---|
| `profiles` | `id TEXT`, `name TEXT` | Own selections, history progress and mappings. A convenience profile is not an OS security boundary. |
| `works` | `id TEXT`, `kind TEXT`, `title TEXT`, `sort_title TEXT` | Kind game or movie. Stable browse index on kind, sort title, ID. |
| `editions` | `id TEXT`, `work_id TEXT`, `label TEXT` | Each belongs to one work. A different edition can share its story. |
| `sources` | `id TEXT`, `edition_id TEXT`, `work_id TEXT`, `provider TEXT`, `external_id TEXT` | Unique provider plus external identity. Manual and physical IDs are issued locally. |
| `installations` | `id TEXT`, `source_id TEXT`, `root_ref TEXT`, `relative_path TEXT`, `cartridge_id TEXT?`, `available INTEGER` | Unique source, root and path. Resolve an approved root dynamically. Recheck before dispatch. |
| `preferences` | `profile_id TEXT`, `work_id TEXT`, `provider TEXT`, `source_id TEXT?` | Optional remembered copy must belong to the same work and provider. |
| `trusted_cartridges` | `id TEXT`, `device_ref TEXT`, `manifest_digest TEXT`, approval and revocation times | Revocation disables launch before the next attempt. Host stores approved payload identities separately. |
| `nfc_mappings` | `profile_id TEXT`, `tag_digest TEXT`, `work_id TEXT`, `source_id TEXT?` | One mapping per profile and tag. Derive with a device-local key. Never log raw UIDs. |
| `assets` and `work_assets` | Asset ID, unique digest, type, byte count, work and role | Store bytes by digest on disk. Artwork and thumbnails can be regenerated. Personal artifacts cannot be evicted like cache entries. |
| `histories` | `id TEXT`, `work_id TEXT UNIQUE`, `active_revision INTEGER?` | Only game works. The active pointer references a snapshot for that story. |
| `history_revisions` | History ID, work ID, integer revision, creation time, validated snapshot JSON | Immutable, includes ordered chapters, event IDs, sources, artifacts and targets. Keep revision and content separate. |
| `event_pictures` | History ID, event ID, when somebody looked, asset, address and credit | Found by this computer, so it is no part of a revision and never exported or shared. Without an asset it says that nobody had one. |
| `history_progress` | Profile, history, event, seen revision and last-seen time | One row per seen event. Derive completion by intersection with current event IDs. |
| `jobs` | ID, kind, source, key, state, percent, details, error, update time | Jobs survive TV restarts. Store destination reservations and completion markers. Validate transitions in Rust. |
| `launch_intents` | ID, profile, request key and digest, origin, selected IDs, state, semantic anchor JSON | Enforce same-work constraints. Keep one receipt per profile and key. Unknown outcomes require reconciliation. |
| `theme_settings` and `theme_pools` | Profile, mode, fixed ID, last ID, period key, avoid-repeat, allowed IDs | Preserve pool independently of which packages are mounted. Resolve compatibility at selection time. |
| `outbox` | Monotonic integer sequence, topic, profile scope, payload JSON, creation time | Only sanitized invalidations. Reject stale cursors after DB restoration. |
| Studio workspace | Project ID, kind, current revision, revision snapshots, operation receipts, grants and asset inventory | Independently backed up. Revision 0 can be empty. Immutable exports reference an exact content digest. |

Use an OS-protected configuration store for approved roots, provider credentials, reader configuration and application registrations. Keep user-level options such as prefer-local, reduce-motion and safe area in a versioned per-profile settings document. The initial DDL omits service-specific extensions such as the scan staging area, settings document storage, full-text index, package inventory, generic command receipts and Studio journal. Define their migrations in the owning milestone. JSON Schema validates shape. SQL enforces relationships. Semantic checks such as ID membership and filesystem containment still belong to the service.

### Finished builds

`tools/package.sh` puts the TV app, Theme Studio, the services, themes and samples into one folder. The TV app is Godot's release program with an exported project beside it. Godot's release program can't run single scripts, so Studio's previews go through the TV app with `--preview`.

`crates/setup` installs that folder for one user. Every version has its own folder under `versions`, and `installed.json` names the current one and the one before. An upgrade closes the running service through `POST /v1/quit`, copies the library, and then points the shortcuts to the new version. Going back restores that copy only when the newer version changed the library's structure, and lets the older version do it. The library that is replaced is kept. Nothing is signed yet, and macOS has no package.

### Storage, resilience and maintenance

- Enable foreign keys, recursive triggers and bounded busy timeout per connection. Initialize WAL on a local volume. Keep a single serialized writer and a small reader pool. Run external tools and file I/O outside write transactions. Chunk scan commits and monitor checkpoint lag.
- Put rebuildable cache in the OS cache directory. Persist the database, user settings, original artifacts, installed packages and project drafts in user data. Backups of the media itself live in a separate owner-selected root. A database backup does not include movie files.
- Before migrations, take a consistent live snapshot using the SQLite online backup API or equivalent. Validate it, record the originating app and schema versions, then apply ordered SQLx migrations. On failure preserve the original and enter read-only recovery. Do not silently reset an incompatible database.
- A restore verifies schema, foreign keys, snapshot integrity and referenced original assets before replacing the current copy. Restore into staging first. Rotate session epoch, invalidate all old cursors, re-probe local roots and re-pair hardware if device-bound secrets are unavailable.
- Bound logs by size and age. Record correlation ID, elapsed time, adapter, result and cache hit. Redact credentials, raw tag IDs, titles, full paths and media filenames from exported diagnostics. No telemetry upload by default. Timeout, queue depth, dropped frame and handoff counters are visible in a local diagnostics page.

## Functional Requirements

Each ID names a product obligation. MUST is required for the identified capability. SHOULD is a default that can change with a documented reason. MAY is optional. The delivery plan sequences these obligations across milestones.

### Library and physical media

- FR-1: The backend MUST accept mapped hardware actions when the TV shell is closed.
- FR-2: The same semantic launch request MUST reach one broker from remote, tag, cartridge and game-history entry points.
- FR-3: The Games view MUST expose GOG and Steam with equivalent entry, filter, source selection and launch controls.
- FR-4: Distinct editions and installations MUST retain independent identities and availability under a shared work.
- FR-5: A valid single-source movie tag MUST launch once without a menu when playback is idle.
- FR-6: Unregistered or changed SSD cartridges MUST remain non-executable pending owner review.
- FR-7: Disc and Movies MUST remain separate destinations and support per-operation capability checks.
- FR-8: A backup MUST enter the library only after verified publication and recover idempotently after interruption.
- FR-9: The configured external player MUST own movie resume and native controls.
- FR-10: Home activation MUST restore a missing or hidden shell on qualified remote configurations.

### Presentation and creation

- FR-11: Remote or controller input MUST reach every primary destination and provide a reversible Back route.
- FR-12: The designer MUST be able to build the complete Stadia example from a blank document using the visual tools alone.
- FR-13: The runtime MUST load both the Stadia layout and the alternate navigation experiment through the public grammar.
- FR-14: A profile MUST support fixed, startup, daily and weekly theme choices with optional repeat avoidance.
- FR-15: Invalid or repeatedly crashing packages MUST fall back without changing user data.
- FR-16: A local MCP client MUST be able to discover the grammar, author, read, validate, preview, simulate, compare, undo, redo and export the same documents as Studio.
- FR-17: A conflicting or partially invalid batch MUST preserve the previous revision intact.
- FR-18: Preview mode MUST intercept external actions and render only authorized fixture data.
- FR-19: An export MUST be deterministic for identical inputs and require a separate owner activation.
- FR-20: Focus and selected artwork MUST agree after any sequence of asynchronous completions.

### History and resilience

- FR-21: Every provider copy of a work MUST resolve to the same active game history.
- FR-22: The compact selection MUST preserve the specified first, last, release and featured priorities with exact event links.
- FR-23: A curator MUST be able to import, cite, rearrange, preview, compare and explicitly activate a validated story.
- FR-24: The reader MUST retain partial dates, evidence, accessible artifact descriptions and text when offline.
- FR-25: A playable event MUST use the edition-aware broker and restore the event when the session returns.
- FR-26: History revisions MUST preserve read progress by stable event ID and offer a deterministic fallback when an event disappears.
- FR-27: Cached library browsing MUST survive network, metadata and removable-root failures.
- FR-28: An event client MUST recover from a stale cursor without repeating hardware or launch actions.
- FR-29: A failed migration MUST leave a verified restore path.
- FR-30: Each supported operating system MUST report its actual capabilities and unavailable reasons.

### Store

- FR-31: The Store MUST show GOG and Steam together, GOG alone and Steam alone, with the same shelves, layout and controls for each.
- FR-32: A game that both stores sell MUST appear once with both prices, and an uncertain match MUST stay apart.
- FR-33: A controller alone MUST be enough to put a game into a store's cart and to get through its checkout. The payment itself MUST stay on the pages of the store or bank.

### Information about games

- FR-34: Year, description, genres, makers and ratings of a game MUST come from the public pages of its own store, without a key or AI, and stay readable offline.
- FR-35: Another source MUST be off until the owner chooses it, only fill what the stores leave open, and be skipped when a title fits more than one game.

## Non-Functional Requirements

Speed is a release criterion. These are **proposed budgets**, all unmeasured. Establish the first hardware baseline before cutting features or changing renderer. Test plugged-in release builds at 60 Hz with fixed power mode, recorded GPU and driver, SSD, 16 GiB RAM and 100,000 synthetic works. Record exact CPU, OS, display scaling, storage and library sizes in every report. Separate a Windows living-room reference machine from a Linux integrated-GPU lane and an Apple silicon lane. The renderer worker used by Studio is outside TV idle measurements.

| ID | Target | Measurement |
|---|---|---|
| NFR-1 | Core ready p95 under 500 ms. Usable TV p95 under 2,000 ms. | From process start to authenticated cached read and to first focusable rendered frame, respectively. 30 cold-process starts with existing database. Report cold OS cache and first import separately. |
| NFR-2 | Input-to-visible-focus p95 under 50 ms. | Measure 1,000 presses from input timestamp to presented change. Cross-check real remote and display latency with high-frame-rate capture. Do not wait for artwork or animation completion. |
| NFR-3 | Aim for native 4K60, 16.67 ms frame interval. At least 99% of active frames within one refresh plus 0.5 ms measurement tolerance. | Capture a 10-minute scroll, history and transition trace. Report p50, p95, p99 and frames over 33.3 ms. Record which rendering tier passed. |
| NFR-4 | Cached 50-item query p95 under 20 ms. Compatible warm theme switch p95 under 1 s. | 1,000 indexed reads including serialization during a scan. 50 alternating validated switches to first focusable frame. |
| NFR-5 | Idle backend below 50 MiB private memory, TV below 250 MiB private memory and combined CPU below 1% of one logical core. | Measure 60 s after five minutes on a static home. Report shared memory and GPU residency separately. Check minimized and external-player states. |
| NFR-6 | Tag-to-dispatch p95 below 250 ms after fresh notification. Zero duplicate starts in 100 paired scans. | Time local receipt through handoff, record player startup separately. Include scans with the shell closed. |
| NFR-7 | No unauthorized actions in the negative package, configuration, API or MCP suite. | Exercise invalid archive paths, unknown actions, ungranted workspace, stale grants, simulated launches and malformed imports. |
| NFR-8 | Every actionable control reachable using six inputs, visible focus outline, normal text contrast at least 4.5 to 1 and zero decorative motion in reduced mode. | Check directional inputs plus OK and Back on each fixture. Test 1080p, 4K, safe-area inset, long strings and increased text size. |
| NFR-9 | Zero duplicate dispatch on receipt replay and no partial publication under fault injection. | Interrupt each write or external boundary at least 20 times. Verify database integrity and inspect resulting media and receipts. |

### Resource policy

Each control asks for the picture it stands for whenever it draws, so a late picture can only land in the cache. Pictures are cropped and shrunk to the size they are drawn at.

Set an initial GPU texture budget of 128 MiB for static UI art and a 32 MiB decoded staging queue. A 3840 × 2160 RGBA8 texture alone uses about 31.6 MiB before mipmaps. Keep at most two full-resolution backgrounds during a fade. Request card-sized images for cards. Retain only visible cells and up to one adjacent viewport. Decode outside the render loop, upload within the per-frame budget and abandon stale requests. Record cold-cache misses separately.

If frame time degrades, disable blur and glow, then parallax and crossfades, then lower the backdrop resolution while keeping text and focus at output resolution. Never defer input feedback. Report degraded mode. A degraded run is not a native-quality pass. Suspend idle video and nonessential timers when covered. Benchmark Godot low-processor behavior on each target before accepting the idle targets.

## Acceptance Criteria

These are implementation tests. Their presence documents the expected behavior. [What was really tried](../tested.md) says where each one is tested, and with which devices.

### AC-1: A case starts a film with the shell closed (FR-1, FR-5, NFR-6)

Given a registered reader, idle player and a single available mapped movie  
When the same case is presented twice without removal while TV is closed  
Then the adapter receives one handoff with no choice screen and the scan timing target holds.

### AC-2: Every entry point resolves the same copy (FR-2, FR-4)

Given one work with two editions and an eligible pinned installation  
When each entry point requests that work in a separate idle session with no other restrictions  
Then all four use the same installation and separate sessions preserve their return anchors.

### AC-3: Equal stores and disclosed choices (FR-3, FR-4)

Given one game available on both providers without a preference and another with a GOG-only local executable  
When the player filters by each store, launches the dual-source title and then starts the local game offline  
Then each filter takes the same number of presses, the first offers both copies and the second needs no Galaxy session.

### AC-4: Changed cartridge is inert (FR-6, NFR-7)

Given a previously approved cartridge whose manifest or payload identity changed  
When it is inserted and Play is requested  
Then the service marks it for review, starts zero processes and retains its library metadata.

### AC-5: A missing drive does not remove Movies (FR-7, FR-30)

Given a host with one file player and no optical drive  
When the user opens Disc and Movies in turn  
Then Disc explains the unavailable action and the saved film remains playable.

### AC-6: Recover a completed rename (FR-8, NFR-9)

Given a verified staged backup with a reserved final destination  
When the service stops after rename and before committing the library entry, then starts twice  
Then the library contains one confirmed movie, no partial entry and no second backup.

### AC-7: Native resume and remote restore (FR-9, FR-10)

Given a player with its own resume state and the TV shell exited  
When the movie is launched and the green button is pressed on qualified hardware  
Then resume is delegated to that player and exactly one TV shell is restored without terminating it.

### AC-8: Remote-only routes (FR-11, NFR-8)

Given mixed, empty, long-title and missing-art fixtures on both output sizes  
When all visible focus edges and Back paths are traversed using only directions, OK and Back  
Then every primary destination is reachable, no focus escapes a modal and the visual accessibility thresholds hold.

### AC-9: Designer builds Stadia (FR-12)

Given a blank Studio project and the layout sheet without the finished JSON  
When the designer builds the six screens with the palette, bindings and focus links and reopens the export  
Then the 3-to-1 split, 120 px Play circle, three cards, sidebar and history route match the specification without source edits.

### AC-10: Renderer independence (FR-13)

Given the main project and vertical-list test project built from the public catalog  
When both packages open using one unmodified runtime build  
Then initial focus and navigation differ, the same work launches and no theme-ID branch exists in renderer or backend.

### AC-11: Family stability and rotation (FR-14)

Given one fixed family profile and a rotating profile with two valid choices  
When startup, same-day restart, midnight, ISO week transition and empty-pool cases are simulated  
Then the family theme is stable, periods reuse within their boundaries, repeat avoidance excludes the previous choice when possible and the empty pool recovers.

### AC-12: Broken package recovery (FR-15, NFR-7)

Given an invalid archive followed by a valid package that fails before usable focus twice  
When both are selected in sequence  
Then the archive is rejected, the bad revision is quarantined and a known-good or built-in screen opens with unchanged library and tags.

### AC-13: AI and designer round trip (FR-16, FR-19)

Given an authorized blank workspace and the public catalog only  
When an MCP client builds the reference document, validates, previews, simulates, exports and the designer reopens and edits it  
Then the normalized content matches the equivalent visual project and the client can read and compare the designer revision.

### AC-14: Two writers and one undo (FR-16, FR-17)

Given designer and AI both read revision 7  
When the designer saves 8, AI submits against 7, rebases an independent edit, retries its receipt, undoes and redoes  
Then the stale batch conflicts, retry adds no revision and the successive committed revisions are 8, 9, 10 and 11 with the human edit retained.

### AC-15: Atomic failed batch (FR-17)

Given a valid desktop layout  
When one batch moves Play and adds a forbidden executable binding  
Then both changes are rejected with a path-specific error and the current digest stays unchanged.

### AC-16: An AI preview is harmless (FR-18, NFR-7)

Given a fixture with a tag and an instrumented fake adapter  
When the agent simulates Play, a tag and a backup before requesting an image on a rendererless host  
Then only intercepted intents exist, there are no live calls and the worker reports PREVIEW_UNAVAILABLE with a semantic trace.

### AC-17: Repeatable export (FR-19)

Given a validated unchanged revision and a fixed exporter version  
When two exports are generated in different workspace paths  
Then manifest and ordered content digests match and neither changes the active profile.

### AC-18: Rapid selection (FR-20, NFR-2)

Given three works with intentionally reversed image completion order  
When the user navigates A to B to C and activates C before decoding finishes  
Then focus responds within budget, only C can become the final artwork and the broker receives C.

### AC-19: Shared story and exact highlight (FR-21, FR-22)

Given the nine-event example linked to both store sources  
When the user opens its preview from each store and selects the third highlight  
Then both return the documented six IDs in order and open the freeware event, never merely the first event of its chapter.

### AC-20: Local editorial review (FR-23)

Given a published story, a malformed import, a draft with an invalid leap day and a valid revision containing 16 events  
When the curator imports each, fixes errors, reorders events and previews the diff  
Then invalid inputs identify the exact field, preview does not change the live story and explicit activation atomically publishes all 16 events.

### AC-21: Offline exhibit (FR-24)

Given an unknown date, a year-only release, a local scan, an unavailable interview and a source link  
When the network is removed and the events are read with a remote  
Then the dates keep their precision, the scan opens, captions and evidence remain visible and no video or browser starts automatically.

### AC-22: Return to the right edition (FR-25)

Given a story event targeting an unavailable original and a different installed edition  
When the user explicitly accepts the alternative, changes the theme before returning and then comes back  
Then the alternative is disclosed, the chosen copy runs once and the matching event and artifact regain focus.

### AC-23: Progress survives revision (FR-26)

Given a profile has opened event C in the ordered story A B C D  
When an edit moves C and a later edit removes it while retaining B as its prior neighbor  
Then the move preserves C by ID, removal selects B with an explanation and no unrelated event is marked read.

### AC-24: Partial provider scan (FR-27)

Given a populated cache during a scan of a disconnected movie drive and unavailable store  
When both queries fail after a partial response  
Then no title or user artwork is deleted and other available local works can still start.

### AC-25: Expired event cursor (FR-28)

Given a disconnected shell whose event cursor has aged out  
When the client requests replay after reconnect  
Then one snapshot refresh restores state and zero physical commands are dispatched.

### AC-26: Recover the library (FR-29, NFR-9)

Given a verified backup and a migration fault after an early DDL change  
When the upgrade fails and the old snapshot is restored in staging  
Then integrity and foreign-key checks pass, previous stories and mappings are present and old event cursors are rejected.

### AC-27: Platform capability reporting (FR-30)

Given Windows, Linux and macOS test hosts with different players and readers  
When a capability probe runs with one provider removed on each host  
Then each unsupported action has a reason and all supported local reads continue without a Windows-specific dependency.

### AC-28: Cold start and idle (NFR-1, NFR-5)

Given a declared reference machine and the 100,000-work fixture  
When the startup and static-idle protocols run  
Then the report contains measured p95 startup, per-process private memory and CPU figures meeting the specified thresholds.

### AC-29: Frame and query budgets (NFR-3, NFR-4)

Given the active 4K release scenario with a concurrent library scan  
When the scroll, history, indexed query and switch protocols run  
Then the trace meets native frame, query and switch targets and identifies all dropped frames and any degraded interval.

### AC-30: Both stores at once (FR-31, FR-32)

Given two stores that sell one game under slightly different titles, and one game each that the other does not have  
When the viewer looks at both stores, then at each one alone  
Then the shared game appears once with two prices and the lower one marked, and each store alone shows only its own games and prices.

### AC-31: Buy from the sofa (FR-33)

Given a stand-in store with a cart, a text field, a list and a payment field on another site  
When somebody uses only the buttons of a controller  
Then the game is in the cart, every field can be filled in, the pay button can be pressed, and the TV app comes back afterwards.

### AC-32: Know what a game is (FR-34, FR-35)

Given a game from both stores and stand-ins for GOG, Steam, IGDB and TheGamesDB  
When the stores have answered, then the owner chooses an extra source and enters its key  
Then the game's page shows one year, both ratings and a description, the extra source only fills gaps, and its key is in no answer or log.

## Edge Cases

- EC-1: The NFC API redacts the stable identifier or also launches media → Disallow event mode. Qualify a mapping-only path or show setup required.
- EC-2: The tag is still on the reader after reconnect → Reconstruct presence only. Wait for an eligible fresh edge.
- EC-3: The player or store client accepts a request but the process vanishes → Record uncertain handoff, offer Home and never automatically repeat.
- EC-4: A different film is scanned during playback → Request a switch on the trusted shell. Default to keeping the current player.
- EC-5: An SSD remounts under a different path or is pulled during dispatch → Resolve a registered device again. Abort pending work on generation mismatch.
- EC-6: Drive changes, destination fills or a backup tool exits nonzero → Keep staging private, unlock safely and show a specific recoverable cause.
- EC-7: Trusted root returns a link outside its boundary → Reject the candidate and require re-registration.
- EC-8: The metadata provider times out, throttles or returns the wrong title → Keep local art and corrections. Retry with bounded backoff and require approval for an ambiguous match.
- EC-9: Artwork decode fails or a late image belongs to an older selection → Retain a neutral placeholder. Never attach the wrong cover.
- EC-10: An event has no playable local edition → Preserve the story and show the availability reason. Do not substitute a different historical edition silently.
- EC-11: An import repeats an event ID or exceeds the total event limit → Reject the draft with both conflicting locations or the first excess event.
- EC-12: A text-only story has no gallery → Skip the gallery in focus traversal and leave the reader and Back operable.
- EC-13: An AI client loses the acknowledgment or repeats a key with different data → Return the first receipt for the exact request or fail the changed request.
- EC-14: A user edits while AI runs the preview → Pin the preview to its immutable revision and display a newer-revision banner.
- EC-15: A renderer is unavailable or its GPU budget is exhausted → Report the exact tier or preview failure and continue structural validation.
- EC-16: SQLite is busy or storage becomes read-only → Bound retries. Surface degraded status and refuse unsafe writes, including unrecorded automatic launches.
- EC-17: The local event client falls behind → Its next request gets the events it missed, or `resync_required` when they are gone. Nothing waits for it.
- EC-18: A saved theme is missing, incompatible or has no focusable initial state → Try the last known-good package then the built-in recovery surface.
- EC-19: A store changes its pages, so its cart button is not found → Leave the game's page open and say which button to choose.
- EC-20: One store is slow or does not answer → Show the other one's games at once and say which store is missing.

## Delivery plan

**Build the editor proof first.** The highest-risk assumption is that an owner and a model can express a distinctive, fast interface through the same public controls. Use a fixture and a recording launch adapter before connecting accounts or buying hardware.

| Milestone | Engineering work | Demonstration and exit evidence |
|---|---|---|
| M0 · Contract baseline | Pin Rust, SQLx, Godot editor/export templates and MCP SDK after a compatibility spike. Commit a workspace, type catalog, schema checks, fixture runner and per-platform CI. | Load and validate the same sample on three OS runners. Drawing it starts in M1. Record GPU and hardware lanes separately. Confirm the empty and mixed data shapes. |
| M1 · One playable path | Build the thin authoring service, visual palette, inspector, focus overlay, fixture runtime, theme preview and MCP create/read/apply/diff/validate/preview/simulate operations. | Start blank, build the feature and three cards, enter Details, open one event and intercept Play. Repeat by MCP. Compare normalized JSON, trace and actual rendered frame. |
| M2 · Complete authoring proof | Finish all six screens, history workspace with its own preview and diff, undo/redo, install checks, packaging with an explicit package version and alternate composition. | AC-8 through AC-20 and AC-23, using fixture data. Any hand edit required to finish Stadia becomes a missing tool or primitive issue. |
| M3 · Library and session | SQLite migrations, local API, provider scans, credentials, device capabilities, broker and shell recovery. | One GOG title, one Steam title and one dual-source title. Run AC-2, AC-3, AC-7, AC-21, AC-22 and AC-24 through AC-27 on qualified hardware where applicable. Rerun AC-11 and AC-12 against the real library database. |
| M4 · Living-room integration | Physical reader and IR, trusted cartridges, Disc and Movies, player return and staged backup. | AC-1, AC-4 through AC-7 and AC-25. Include a person who did not build the UI in a case-to-film and return-to-Home trial. |
| M5 · Release qualification | Verify performance, error handling, upgrade/restore, desktop packaging, rollback, isolated calibration and supported device matrix. | Run the complete suite on release builds. Publish measured results and unsupported combinations. Confirm AC-28 and AC-29. |

### Suggested first engineering tickets

MC-00 through MC-02 complete M0. MC-03 through MC-09 complete M1. MC-10 through MC-16 complete M2. MC-17 through MC-24 complete M3. MC-25 through MC-30 complete M4. MC-31 through MC-35 complete M5. MC-36 through MC-40 build what the owner decided afterwards. Each ticket is one reviewable change.

| Ticket | Depends on | Deliverable |
|---|---|---|
| MC-00 | None | Create the Cargo workspace and a minimal Godot project. Import this kit's schemas, examples and fixtures. Pin tool versions and set up CI on Windows, Linux and macOS. |
| MC-01 | MC-00 | Define work, edition, source and display projection types plus fixed Mixed fixture. Add the editions, sources, summaries and Play next item the fixture lacks, plus an Empty fixture. Record normalized sample outputs. |
| MC-02 | MC-01 | Generate shared authoring descriptors for Godot, Rust and MCP. Add an accessible name to buttons and an optional provider filter header to collections. Reject unknown properties, IDs and actions. |
| MC-03 | MC-02 | Compile theme documents into trusted Godot controls, bind selection and implement explicit focus and Back. Record input-to-focus timings. |
| MC-04 | MC-02 | Define the private local connection that Studio and the MCP bridge use to reach the authoring service. Implement workspace journal, revision guards, replay-safe batches and draft comparison. Prove two-writer behavior. |
| MC-05 | MC-03, MC-04 | Add blank-canvas Studio tools, inspector, movement and focus handles, then build the first Home visually. |
| MC-06 | MC-04 | Expose local MCP tools, embedded catalog, example recipe and the list of approved workspace assets. Run negotiation and structured error tests on the first chosen client. |
| MC-07 | MC-03, MC-06 | Produce fixed-clock rendered previews and semantic input traces using a fake launcher. Check that previews cannot reach the live core. |
| MC-08 | MC-05, MC-07 | Recreate the same Home through MCP from an empty document. Compare content, focus and render. File reusable SDK gaps before expanding the theme. |
| MC-09 | MC-08 | Build the Details and event screens in Studio and again through MCP. Open one event, intercept Play and use Back to return to the same card. This completes the M1 demonstration. |
| MC-10 | MC-09 | Select, move, align and space several controls at once in Studio. Rename screens, copy a theme and scrub focus motion. Build all six Stadia screens by hand and through MCP. |
| MC-11 | MC-10 | Draw approved artwork in themes, histories and previews, with samples that have some. Cancel late images, so that focus and artwork always agree (AC-18). |
| MC-12 | MC-11 | Define the package manifest with an explicit version. Export a theme or history from Studio and `studio_export`, with identical bytes for identical input (AC-17). |
| MC-13 | MC-12 | Install packages through staging with every limit under "Safe package loading". Keep a known-good copy, quarantine a package that fails twice, and rotate themes per profile (AC-11, AC-12). |
| MC-14 | MC-10 | Add the story workspace to Studio: chapters, events, sources, artifacts, import, TV preview and comparing revisions (AC-20). |
| MC-15 | MC-13, MC-14 | Publish histories as immutable revisions and keep each profile's place when one changes (AC-19, AC-23). |
| MC-16 | MC-15 | Walk every route on every sample at both sizes, check contrast, run the second theme, and repeat the designer and AI round trip (AC-8 to AC-10, AC-13 to AC-16). |
| MC-17 | MC-15 | Upgrade the library database in ordered steps. Make a checked backup first, and restore through staging with a new epoch (AC-26). |
| MC-18 | MC-17 | Record what a scan finds under a generation, without losing anything when a scan is incomplete (AC-24). Browse with stable pages and the All, Installed, GOG, Steam and Physical filters. |
| MC-19 | MC-18 | Find installed Steam and GOG games from the files that their clients and installers leave behind, tested on sample folders. Add manual registration for both. Suggest titles that two stores share, and join them only when the owner agrees, with an undo. |
| MC-20 | MC-18 | Build the one launch broker: choices, preferences, receipts and return points, with a recording adapter (AC-2, AC-3, AC-22). |
| MC-21 | MC-18, MC-20 | Start `media-core` and its private local API: sign-in for the TV app, reads, commands and events (AC-25). |
| MC-22 | MC-13, MC-21 | Connect the TV app to `media-core`. Install themes, rotate them, publish histories and keep places in the real library (AC-11, AC-12, AC-21). |
| MC-23 | MC-21 | Report capabilities per system, allow one core per user, and restore a closed TV app from an activation command (AC-27, first half of AC-7). |
| MC-24 | MC-19 to MC-23 | Start GOG and Steam games, notice when they end, and answer the green button. Then on the media PC with the owner: scan the real library, start one GOG, one Steam and one dual-source game, and check the green button. Link store accounts only if the owner wants that. |

**MC-25 to MC-30** were split from M4 on December 28, 2026:

| Ticket | Depends on | Deliverable |
|---|---|---|
| MC-25 | MC-24 | Find films in folders the owner approved, and play them in a player of their choice (the Movies half of AC-5). Hide titles that are not wanted on the shelves. |
| MC-26 | MC-25 | Show the pictures that lie next to films, and the covers that Steam and GOG Galaxy keep on this computer. The library copies them, so they stay when a drive goes away. |
| MC-27 | MC-24 | Notice drives as they come and go. Register a cartridge, start its game, and hold back one that changed (AC-4, EC-5, EC-7). |
| MC-28 | MC-25 | Show what is in the disc drive, play it and eject it (the Disc half of AC-5). |
| MC-29 | MC-28 | Back up a disc through a supported tool, publish it once it is verified, and recover after an interruption (AC-6, EC-6). |
| MC-30 | MC-27 | Pair tags through Zaparoo and start one title per fresh tap, also with the TV app closed (AC-1, EC-1, EC-2, EC-4). |

**MC-31 to MC-35** were split from M5 on December 28, 2026:

| Ticket | Depends on | Deliverable |
|---|---|---|
| MC-31 | MC-30 | Build one folder with the TV app, Theme Studio and their services from release builds. It runs without this repository, on Windows and Linux. |
| MC-32 | MC-31 | Install that folder for one user, upgrade it next to the old version, and go back to the version before together with its library (AC-26). |
| MC-33 | MC-31 | Measure start, idle use, frames, queries and theme switches with 100,000 titles, with one command that the owner can run on the media PC (AC-28, AC-29). |
| MC-34 | MC-30 | Keep a small local log without names or paths, show its counters in Settings, and add a screen that shows what the remote and the reader send while nothing can start. Interrupt every write at least 20 times (NFR-9). |
| MC-35 | MC-32 to MC-34 | Run the complete suite on release builds and list which systems and devices were really tried. |

**MC-36 to MC-40** come from the owner's answers on December 28, 2026:

| Ticket | Depends on | Deliverable |
|---|---|---|
| MC-36 | MC-32 | Let Settings open the TV app at sign-in. Off after a new installation, and kept by an upgrade. |
| MC-37 | MC-25 | Offer PowerDVD and VLC in Settings where they are installed, and `player.json` where it exists. The computer's own player is the default. |
| MC-38 | MC-26 | Look up covers at The Movie Database for films without one, with the owner's own key. Apply only one exact match (EC-8), keep the key out of logs and addresses in errors, and fetch a cover again before six months are over. |
| MC-39 | MC-31 | Put the licenses of Godot, Rust and every library into the package. |
| MC-40 | MC-29 | Save a whole disc without its copy protection. MakeMKV does that step, so Media Center holds no code or keys for it (OS-4). |

**MC-41 to MC-45** come from the owner's request for a store on December 28, 2026:

| Ticket | Depends on | Deliverable |
|---|---|---|
| MC-41 | MC-26 | Ask GOG and Steam for shelves, search and prices, and recognize the same game in both (FR-32, EC-20). |
| MC-42 | MC-41 | Show the Store in the TV app with both stores, one of them, search and a page for each game (FR-31). |
| MC-43 | MC-42 | Open a store's own cart and checkout in a window that a controller can use (FR-33, EC-19). |
| MC-44 | MC-42 | Choose the country for prices, and delete a store's sign-in, in Settings. |
| MC-45 | MC-10 | Move with the left stick, and repeat a direction while it is held. |

**MC-46 onward** come from the owner's list of December 28, 2026:

| Ticket | Depends on | Deliverable |
|---|---|---|
| MC-46 | MC-37 | Give Settings a screen of its own with pages: look, folders, film player, keys for online services, store and this computer. |
| MC-47 | MC-46, MC-15 | Let Claude write the history of a selected game, or of all games when the owner asks for that, as a draft that the owner keeps or throws away. |
| MC-48 | MC-15, MC-46 | A beauty pass over every screen: typefaces that come with the app, icons, a page tinted by the artwork, cards that say what they hold, and sheets, Settings and Store in the look of the theme. |
| MC-49 | MC-48 | A theme in the style of the Xbox Series console: a full-screen picture of the selected game, round icons for the menu, one sliding row of square covers and a line that names the keys. It has no logo, typeface or artwork of the console's maker. |
| MC-50 | MC-49 | A theme in the style of the Nintendo Switch: light pages with dark text, one row of large square covers with the title above the one in focus, round icons below and a line that names the keys. Same rule about the maker's logo, typeface and artwork. |
| MC-51 | MC-50 | A theme in the style of Steam Big Picture: a row of tall covers where the current one opens wide, the title below it, a tab line, and a dark bar that names the keys. Same rule about the maker's logo, typeface and artwork. |
| MC-52 | MC-51 | Every theme that comes with the app can be chosen by name in Settings and shows right away, without leaving Settings or losing the place. |
| MC-53 | MC-52 | Sounds for every theme: when it appears, for moving, an edge, OK, Back and Play. `tools/make-sounds.py` makes them from sums of waves, so nothing is a recording. The owner can turn them down or off, and files in the library's `sounds` folder go first. |
| MC-54 | MC-53 | Box art is always whole. A cover shrinks to fit its box in every theme and in the store, its own soft colors fill the rest, and titles stand beside or below it. Only wide scenes behind a page are cropped. When Claude does not take a request for a timeline, the TV says why. |
| MC-55 | MC-54 | Information about games: year, description, genres, makers and ratings from the pages of GOG and Steam, kept for each copy, on the Details page of every theme. IGDB or TheGamesDB is an extra that the owner can choose in Settings, with a key of their own. |
| MC-56 | MC-55 | A picture for each event of a timeline, found by each computer for itself in the stores and on the pages that the event names, kept in the library with a credit, and never shared with the timeline. |

**M1 status, December 2026.** MC-00 to MC-09 are built. `godot/tests/run_studio.gd` makes Home, Details and the event screen with Studio's own pointer and fields. `crates/theme-mcp/tests/preview.rs` makes them from an empty project through MCP. Both match the Stadia example, and the MCP build also matches its focus trace and rendered frames. No missing tool or control turned up for these three screens. A person still has to build Home by hand, and NFR-2 has to be measured on the media PC.

**M2 status, December 2026.** MC-10 to MC-16 are built. `godot/tests/run_routes.gd` follows every way through both themes, on all eleven sample libraries and at both TV sizes, with the arrows, OK and Back. Play starts the same games in both themes. The themes have no modal of their own, so the "no focus escapes a modal" part of AC-8 waits for the host's sheets in M3. `godot/tests/run_contrast.gd` measures each text against the pixels behind it. The lowest it found is 4.53 to 1. Text was always light then, so a theme's light surface color was darkened until text on it was readable. Since MC-50 a theme can choose dark text, and its surfaces are made lighter instead. The round trip in AC-13 runs with a scripted AI client and a scripted designer. The installer and the history library are tested on their own, and the TV app reaches them in M3. A person still has to build the screens by hand, and a real AI model has to try the same.

**M4 status, December 2026.** MC-25 to MC-30 are built. Drives, discs, MakeMKV and Zaparoo were stand-ins in all tests, so the trials with real hardware are listed in [Questions](../questions.md).

**M5 status, December 2026.** MC-31 to MC-35 are built. The complete suite also runs on release builds, and [What was really tried](../tested.md) lists the systems and devices. A test ends the programs 20 times in the middle of each kind of write: the library, a publication, a launch, a theme, a project, an upgrade, a cartridge and a saved disc (NFR-9). `media-center-measure` runs the protocols of NFR-1 to NFR-5 on a finished build. No run on a computer with a graphics card exists yet, so AC-28 and AC-29 are open, see [Measurements](../measurements.md).

MC-36 to MC-40 are built. PowerDVD and The Movie Database were stand-ins in the tests.

MC-41 to MC-45 are built. The tests use stand-ins for both stores. What was tried with the real ones is in [What was really tried](../tested.md).

### Qualification and open decisions

| Unknown | Recommended default | Evidence that settles it |
|---|---|---|
| Minimum hardware for native 4K60 | Target the actual media PC and record the GPU tier. | Frame and memory traces under the scripted load. |
| Reader and remote behavior | Qualify the existing hardware first. | Driver versions, fresh scan traces, two removal cycles, startup behavior and 100 repeated presentations. |
| Player lifecycle | Delegate to a registered player. | Test file, full folder, disc, resume, foreground and exit individually on each OS. |
| Cross-platform game support | Advertise only verified installations or launch runners. | Record title, edition, platform, runner and actual return behavior. |
| Earlier media center repositories | Treat `shelf-play` as a fresh start. Reuse from `new-media-center-project` or `windows-media-center-redux` only what the owner names. | The owner says whether either one still matters. |
| Provider filters on Games | Make the filter header a visible collection option in the theme format, off by default. | The owner agrees before MC-02. The alternate theme's Home list also uses `library.games` and should not gain a header by accident. |
| macOS CI cost | Run Windows and Linux on every pull request and macOS on merges to main. | Measured minutes per run against the GitHub plan's included usage. |
| AI client choice | Start with local Codex or another stdio-capable client. | Complete discovery, write, conflict, preview, simulation, export and undo from a clean workspace. |
| Richer visual effects | Ship safe effect presets first. | Two theme designs need the feature and profiling proves the addition stays within budget. |

### Changes from the December 27 review

The plan above was checked against the rest of this document, the kit and the `shelf-play` repository, which held only a README, license and `.gitignore`.

- **Added MC-00.** M0 asks for a workspace, pinned versions and CI, and no ticket covered them.
- **Added MC-09.** M1 demonstrates Details and a history event, and the original tickets stopped at Home.
- **Moved theme preview and diff to M1.** M1's exit test compares rendered frames, and MC-04 and MC-07 already build both.
- **Moved AC-24 to M3.** It tests provider and drive scans, which M3 builds.
- **Rerun AC-11 and AC-12 in M3.** Theme rotation and recovery settings live in the library database, which M2 does not have.
- **Filled contract gaps in existing tickets.** These are the thin Mixed fixture, the missing accessible name and filter setting, the undefined authoring connection, the missing asset list and the missing package version.

One point is left for the theme author. Stadia is meant to offer Shuffle, but the example theme has no Shuffle control. White on `#E53935` measures about 4.2 to 1, so the runtime draws labeled buttons in a slightly darker red to meet NFR-8.

## Out of Scope

- OS-1: Porting the old Blazor site, the WeOwnTheShelf backend, cloud moderation, user accounts or old database schemas. The local product borrows the experience.
- OS-2: Arbitrary scripts, raw engine scenes or native plug-ins in shared themes. Trusted SDK development is a separate release process.
- OS-3: Network-accessible remote administration, an Internet-facing MCP endpoint and a multi-household shared database. Local operation is the first target.
- OS-4: Building a player, codec stack, optical protection bypass, payment form, DRM system, game emulator or third-party installer replacement. Integrate supported external products.
- OS-5: Bundling proprietary game content, logos, music, commercial artwork or scans from the reference projects. Use licensed or owner-supplied material.
- OS-6: Manufacturing the caddy, electrical design, a theme marketplace, cloud sync, arbitrary 3D scene authoring and simultaneous multi-TV sharing. The contract preserves room for later work.
- OS-7: Shipping a second polished theme before the editor proof. The vertical-list example is a conformance fixture.

## Sources

### Inspected project references

These links pin design evidence to the revisions inspected. The WeOwnTheShelf repository requires access. No reference code or branded artwork is included.

- **StadiaUI** at [a3fcbd9](https://github.com/baysidejr/StadiaUI/tree/a3fcbd9a9b113e26c9b286db653c03ec51cb7866) · [Home composition](https://github.com/baysidejr/StadiaUI/blob/a3fcbd9a9b113e26c9b286db653c03ec51cb7866/Components/Pages/Home.razor) · [column layout](https://github.com/baysidejr/StadiaUI/blob/a3fcbd9a9b113e26c9b286db653c03ec51cb7866/Components/Pages/Home.razor.css) · [Play circle and title plate](https://github.com/baysidejr/StadiaUI/blob/a3fcbd9a9b113e26c9b286db653c03ec51cb7866/Components/Shared/HeroSection.razor.css) · [cards](https://github.com/baysidejr/StadiaUI/blob/a3fcbd9a9b113e26c9b286db653c03ec51cb7866/Components/Shared/GameCard.razor.css) · [sidebar](https://github.com/baysidejr/StadiaUI/blob/a3fcbd9a9b113e26c9b286db653c03ec51cb7866/Components/Shared/RightSidebar.razor).
- **WeOwnTheShelf** at [113ce98](https://github.com/baysidejr/gog-cover-project/tree/113ce989a92423e5c2071daeb74a4faa7726730c) · [original merged PR](https://github.com/baysidejr/gog-cover-project/pull/1) · [editor](https://github.com/baysidejr/gog-cover-project/blob/113ce989a92423e5c2071daeb74a4faa7726730c/apps/web/src/features/timeline/timeline-editor-page.tsx) · [event view](https://github.com/baysidejr/gog-cover-project/blob/113ce989a92423e5c2071daeb74a4faa7726730c/apps/web/src/features/timeline/timeline-event-view.tsx) · [original example](https://github.com/baysidejr/gog-cover-project/blob/113ce989a92423e5c2071daeb74a4faa7726730c/packages/database/src/seed-data.ts#L376-L568).
- **Digital Eclipse** · [Atari 50](https://www.digitaleclipse.com/games/atari50) and [Llamasoft](https://www.digitaleclipse.com/games/llamasoft) document the interactive documentary approach.

### Primary engineering references

- [Godot main-screen plug-ins](https://docs.godotengine.org/en/stable/tutorials/plugins/editor/making_main_screen_plugins.html) · [controller focus](https://docs.godotengine.org/en/stable/tutorials/ui/gui_navigation.html) · [pack security](https://docs.godotengine.org/en/stable/tutorials/export/exporting_pcks.html#security-concerns) · [RenderingServer](https://docs.godotengine.org/en/stable/classes/class_renderingserver.html).
- [MCP versioning](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) · [stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio) · [tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) · [resources](https://modelcontextprotocol.io/specification/2026-07-28/server/resources) · [Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) · [Codex MCP configuration](https://developers.openai.com/codex/mcp/).
- [SQLite WAL](https://sqlite.org/wal.html) · [online backups](https://sqlite.org/backup.html) · [Zaparoo notifications](https://zaparoo.org/docs/core/api/notifications/) · [mappings](https://zaparoo.org/docs/features/mappings/) · [MakeMKV](https://www.makemkv.com/).

External references establish capabilities and inspiration. Product-specific APIs, thresholds, file formats and flow rules in this document are proposed design choices.

