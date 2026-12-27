# What to reuse from the earlier projects

`new-media-center-project` and `windows-media-center-redux` are C++ and Qt applications. None of
their code fits the Rust and Godot design, and neither has a license file. They do hold working
knowledge of the media PC that will save time in M3 and M4. Paths below are in
`new-media-center-project`.

| Milestone | Look at | What it shows |
|---|---|---|
| M3 | `src/games.cpp` | Finding Steam games through `libraryfolders.vdf` and `appmanifest_*.acf`. Finding GOG games through `goggame-*.info` files and the `GOG.com\Games` registry keys. Heroic's library files on Linux. |
| M3 | `src/session_agent.cpp` | The green button is expected to send Win+Alt+Enter, registered as a global hotkey. This was never confirmed with the real remote. |
| M4 | `src/backup.cpp` | Running `makemkvcon64` in robot mode, reading its progress and checking the output before publishing it. |
| M4 | `src/portable.cpp`, `src/eject.cpp` | Drive arrival and removal, finding PowerDVD and safe ejection. |
| M4 | `docs/VALIDATION.md` | Which hardware behavior was tested, and which still needs the real PC. |

Zaparoo was configured there with one launcher per game system
(`tools/configure-zaparoo.py`). The new design uses tags as lookup keys instead, so that approach
does not carry over.
