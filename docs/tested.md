# What was really tried

As of December 29, 2026. Automated tests cover the rules. This page says on which systems and devices anything ran,
so that nobody takes a stand-in for the real thing.

## Systems

| System | What ran there |
|---|---|
| Linux (Ubuntu 24.04) in the cloud, without a graphics card | All checks, also on release builds. The finished build was installed, used, measured and removed. Pictures were drawn by the processor. |
| Windows Server 2025 in CI | All checks except those that draw pictures, also on release builds. The finished build was installed, used and removed. |
| macOS 15 in CI | All checks except those that draw pictures. The finished app was copied from its disk image, checked and opened. No person has used it on a Mac yet. |
| Your everyday Windows PC with a 4K screen | Theme Studio and the TV app opened from the repository on December 28, and listed the 9 Steam and 3 GOG games that are installed. The finished build was installed and opened there on the same day. DOOM 3 started from it, and Media Center came back afterwards. All checks passed there. Since December 29 it draws with OpenGL, because Vulkan hung in the graphics driver. Nobody has confirmed the sounds yet. |
| The living-room PC | Nothing yet. |

## Devices and other programs

| Device or program | What stood in for it |
|---|---|
| Remote and its green button | Simulated key presses. The message that Windows sends for the button was read up, and its real sender never seen. |
| Controller | Simulated button presses |
| Cartridge | A folder that the tests connect and take away |
| Disc drive and discs | Folders with the files of a DVD |
| MakeMKV | A small program that prints what the MakeMKV documentation describes |
| NFC reader and Zaparoo | A small server that sends what the Zaparoo documentation describes |
| Front-panel display and its Arduino | A stand-in that answers as [its page](display.md) describes, and is slow, busy, unplugged or stuck. On Linux the messages also went through a real serial port of the system, without a device. No Arduino was here. |
| Games, Steam and GOG Galaxy | Sample programs, and DOOM 3 from GOG. The pictures and lists of installed games were compared with the real folders on your PC. |
| Film player | A sample program. PowerDVD 24 opened a film full screen on your PC, started by hand. VLC played two there full screen and closed itself, started from Media Center. Media Center came back both times. |
| The Movie Database | A small server that answers as its documentation describes. The real one gave the right covers for two films on your PC. |
| GOG and Steam as stores | Small servers with made-up games, and a page with a cart, a list and a payment field on another site. The real lists, prices and pictures were read on December 28, and the store window put a game into a guest cart at each store, on Linux. Nothing was bought and nobody signed in. |
| GOG and Steam for information about games | Small servers. The real ones gave the years, ratings and descriptions of four games on December 29, and something about all 11 installed ones on your PC. |
| IGDB and TheGamesDB | Small servers that answer as their documentation describes. The real ones were never asked, because that needs a key. |
| An AI that designs a theme | Scripted clients |

What is left for a person is in [Questions](questions.md).

## Acceptance criteria

The [criteria](design/Media-Center-Design.md#acceptance-criteria) that need a device were tried with the stand-ins
above. Paths are below `crates`, and names ending in `.gd` are in `godot/tests`.

| Criterion | Where it is tested |
|---|---|
| AC-1 | `media-core/src/tags.rs`, `run_tv.gd` |
| AC-2, AC-3, AC-22 | `broker/tests/launches.rs`, `run_tv.gd` |
| AC-4 | `media-core/src/cartridges.rs` |
| AC-5 | `run_tv.gd` |
| AC-6 | `media-core/src/backups.rs`, `setup/tests/interrupted.rs` |
| AC-7 | `media-core/tests/service.rs`, `run_tv.gd`. Resuming a film is left to the player, and no real player was tried. |
| AC-8, AC-10 | `run_routes.gd`, `run_contrast.gd` |
| AC-9 | `run_studio.gd`, with a simulated pointer. No person has built a screen yet. |
| AC-11, AC-12 | `domain/src/rotation.rs`, `installer/tests/recovery.rs`, `media-core/tests/service.rs` |
| AC-13, AC-16 | `theme-mcp/tests/preview.rs` |
| AC-14, AC-15, AC-17 | `studio-core/tests/authoring.rs` |
| AC-18 | `run_views.gd`, for pictures that arrive late or in another order |
| AC-19, AC-20, AC-23 | `library/tests/histories.rs`, `run_stories.gd`, `run_views.gd` |
| AC-21 | `history-model/src/lib.rs` for dates, `run_routes.gd` for reading every event. Reading needs nothing from outside this computer. |
| AC-24, AC-25, AC-27 | `library/tests/shelves.rs`, `media-core/tests/service.rs`, `media-core/src/capabilities.rs` |
| AC-26 | `library/src/upgrade.rs`, `setup/tests/upgrade.rs` |
| AC-30 | `media-core/src/stores/tests.rs`, `run_tv.gd` |
| AC-31 | `store-window/tests/window.rs`, on Linux and on your PC with Windows |
| AC-32 | `media-core/src/facts/tests.rs`, `run_tv.gd` |
| AC-33 | `media-core/src/display/tests.rs`, `media-core/tests/service.rs`, `run_tv.gd` |
| AC-28, AC-29 | Not met yet. [Measurements](measurements.md) has the first numbers, from a computer that can't show whether the targets are met. |
