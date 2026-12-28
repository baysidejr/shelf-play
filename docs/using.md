# Use Media Center

## Install, upgrade and go back

Unpack the whole zip file and open `media-center-setup`. Windows may warn that it doesn't know the publisher, because
the programs are not signed. Then open Media Center or Theme Studio from the start menu.

To upgrade, do the same with a newer zip file. The version before stays on the computer, together with a copy of
the library from before the upgrade. Run these from the installed folder, which setup names at the end:

```sh
media-center-setup --back            # go back to the version before
media-center-setup --at-sign-in      # start the background service with the computer
media-center-setup --not-at-sign-in  # don't
media-center-setup --remove          # remove the programs, and keep the library
```

The background service answers the green button of a Media Center remote and the tags on your cases, also while
the TV app is closed. It opens no window by itself. To see the TV app at every sign-in on Windows, press Windows+R, open
`shell:startup`, and copy the Media Center shortcut from the start menu into that folder.

Your library is in this folder:

| System | Library folder |
|---|---|
| Windows | `%APPDATA%\Media Center\library` |
| Linux | `~/.local/share/Media Center/library` |

## Remote and keyboard

Arrows, OK and Back work as on any remote. On a keyboard, use the arrow keys, Enter and Escape. M opens Settings, and
P plays the selected title. A controller works too.

## Games and films

Name the folders with your games and films in `roots.json` in the library folder. They show up within ten minutes, or
at once after a restart:

```json
[
  {"name": "gog", "path": "D:/GOG Games", "contents": "gog"},
  {"name": "steam", "path": "D:/SteamLibrary", "contents": "steam"},
  {"name": "films", "path": "E:/Movies", "contents": "movies"}
]
```

Media Center only reads these folders. Covers and wide pictures come from the copies that Steam and GOG Galaxy keep
on this computer, and from files next to a film such as `poster.jpg` and `fanart.jpg`.

GOG games start directly, and Steam games start through Steam. Films open in the program that Windows uses for them.
To choose a player, and to play folders with a copy of a whole disc, name it in `player.json`:

```json
{"program": "C:/Program Files/VideoLAN/VLC/vlc.exe", "arguments": ["--fullscreen", "{film}"]}
```

Settings hides the selected title, and brings hidden ones back.

## Cartridges

A drive with a GOG game, or with a folder that has one program in it, can become a cartridge. Connect it and open
Cartridges. From then on it offers that game whenever it is connected, and needs your approval again if the game's
program changes.

## Discs

Disc plays, saves and ejects a DVD or Blu-ray. Playing needs a player in `player.json`. If it opens a disc in another
way than a file, add `discArguments`, where `{drive}` stands for the drive and `{film}` for its folder:

```json
{"program": "C:/Program Files/VideoLAN/VLC/vlc.exe", "arguments": ["--fullscreen", "{film}"],
 "discArguments": ["--fullscreen", "dvd:///{drive}/"]}
```

Saving a disc needs [MakeMKV](https://www.makemkv.com/) and a `movies` folder in `roots.json`. If MakeMKV is not in
its usual place, name it in `backup.json`:

```json
{"program": "D:/Tools/MakeMKV/makemkvcon64.exe"}
```

## Tags

With an NFC reader and [Zaparoo](https://zaparoo.org) on this computer, a tag on a case can start its title. Select
the title, open Settings and choose **Pair a tag**. Use tags with nothing written on them. If Zaparoo doesn't listen
on port 7497, put `{"port": 1234}` with its port in `tags.json`.

## Themes and histories

Put a `.mctheme` or `.mchistory` file in the `inbox` folder of the library, and choose it in Settings. To make your
own, open Theme Studio and follow [Build the Home screen](build-home.md).

## The green button

On Windows the green button of a Media Center remote brings the TV app to the front, or opens it, as long as the
service runs. For another button, let the remote's software run this program from the installed folder:

```sh
media-core --home
```

## When something doesn't work

Settings, then **What works on this computer**, names each thing that is missing and what to do about it.

**Try the remote and the reader** shows which button or tag arrives, and starts nothing. **How it runs** counts what
the background service did since it started. Its log is in the `log` folder of the library folder. The log holds no
titles, tags or paths, so you can show it to somebody who helps you.
