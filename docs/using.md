# Use Media Center

## Install, upgrade and go back

Get the newest version from [the releases](https://github.com/baysidejr/shelf-play/releases/latest). The programs have
no paid signature, so Windows and macOS warn about them the first time.

| System | How to install it |
|---|---|
| Windows 10 or 11 | Open `media-center-windows.exe`. If Windows says that it protected your PC, choose **More info**, then **Run anyway**. |
| macOS 11 or newer | Open `media-center-macos.dmg` and drag both apps to Applications. Open each once, then choose **Open Anyway** in **System Settings** under **Privacy & Security**. |
| Linux, such as Ubuntu 24.04 or newer | Unpack `media-center-linux.tar.gz` and run `media-center-setup` in it. The store window needs WebKitGTK 4.1. |

Then open Media Center from the start menu, or from Applications on a Mac. Theme Studio is there too, with the blue
icon. On a Mac, drag both apps to Applications, because Theme Studio needs Media Center.

To upgrade, do the same with a newer file. On Windows and Linux the version before stays on the computer, together
with a copy of the library from before the upgrade. To remove Media Center from Windows, use the list of installed apps
in the settings of Windows. On a Mac, turn off **Open when this computer starts** and move the app to the Trash.

On Windows and Linux, you can also run these from the installed folder in `versions`:

```sh
media-center-setup --back            # go back to the version before
media-center-setup --at-sign-in      # start the background service with the computer
media-center-setup --not-at-sign-in  # don't
media-center-setup --tv-at-sign-in   # open the TV app with the computer
media-center-setup --remove          # remove the programs, and keep the library
```

The background service answers the green button of a Media Center remote and the tags on your cases, also while
the TV app is closed. It opens no window by itself. On the living-room PC, turn on **Open when this computer
starts** in Settings, under **This computer**. That also starts the service. Windows has to sign in by itself for this, and an
upgrade keeps the choice.

Your library is in this folder:

| System | Library folder |
|---|---|
| Windows | `%APPDATA%\Media Center\library` |
| macOS | `~/Library/Application Support/Media Center/library` |
| Linux | `~/.local/share/Media Center/library` |

## Remote and keyboard

Arrows, OK and Back work as on any remote. On a keyboard, use the arrow keys, Enter and Escape. M opens Settings, and
P plays the selected title. A controller works too, with its left stick or its direction pad.

On Linux, hold the button in the middle of a controller to get back to Media Center from a game. On the Media Center
system, you can then return to the game or close it.

## Settings

The left side has the pages, and the right side what you can choose on each. Back goes to the pages, and once more
closes Settings.

| Page | What is there |
|---|---|
| Look | The theme, how often it changes, larger text, less motion and sounds |
| Games and films | Your accounts at GOG and Steam, installed games, folders with films, and hidden titles |
| This title | Get, write or share its timeline, read about it, hide it, or pair a tag with it |
| Game information | Where descriptions, years, genres and ratings come from, and one more source if you want it |
| Timelines | The history of a game: shared by others, written by Claude or from a file |
| Film player | The player for films and discs, and where covers come from |
| Online services | Your keys for The Movie Database, Claude, GitHub, IGDB and TheGamesDB, and whether they work |
| Store | The country for prices, and signing out |
| This computer | Opening at the start, what works here, and trying out the remote. On the Media Center system also Wi-Fi, Bluetooth, sound, updates, going back and turning the computer off |

## Store

**Store** shows games from GOG and Steam: both together, or one of them alone. Each game has a pill for each store that
sells it, with its price. The white pill has the lower price, and "yours" means that the game is in your library.

Choose a game and then **Add to GOG cart** or **Add to Steam cart**. The store opens with the game in its cart. You
sign in and pay there, on the store's own pages, with your own account. Media Center does not see what you type.
In the store's window, use the controller like this:

| Button | What it does |
|---|---|
| Direction pad | Go to the next button, link or field |
| Left stick, right stick | Move the pointer, scroll |
| A, B | Choose, go back |
| X, Y | Open the keyboard, open the cart |
| Menu | Return to Media Center |

A store remembers your sign-in and cart until you choose **Sign out** in Settings. Everybody who uses this TV could
buy with a card that you saved at the store, so don't save one there if you don't want that. Settings also has the
country for the prices. Once you are signed in, the store uses the country of your account.

If a store refuses a sign-in with Google or another company in this window, use your email address there, or the QR code
that Steam shows. On Linux, the window needs WebKitGTK: `sudo apt install libwebkit2gtk-4.1-0`.

## Timelines

A timeline tells the history of a game, event by event. Open it with **Game history** on the page of a game. Left and
Right travel along the line, and Up and Down go to another chapter. OK shows the whole event with its sources and
pictures. Media Center remembers how far you came.

### Pictures

Media Center looks for a picture for each event by itself. It takes the box of what GOG or Steam sold on that day, then
the picture of a page that the event names as its source, and then a screenshot of the game from its store. The text
below a picture says where it is from. An event for which nobody has a picture shows its date in large figures. After
a month, Media Center looks again.

The pictures are downloaded into the library folder on this computer, so they also show without the internet, and when
the page they came from is gone. They belong to other people, so they are never shared with a timeline. The sites see
that somebody opens their pages. To stop it, turn off **Look for pictures** under **Timelines** in Settings.

### Shared timelines

People share timelines at [game-timelines](https://github.com/baysidejr/game-timelines), so that nobody pays for one
twice. Media Center gets the ones for your GOG and Steam games by itself, for free and without a key. It looks when it
starts and every few hours, and also before it asks Claude for one. **Check for shared timelines**, under
**Timelines**, looks right away. It brings new timelines, and corrected versions of the ones that you got there.

A timeline that Claude wrote for you or that came from a file stays as it is. To change to the shared one, select the
game and choose **Use the shared timeline** under **This title**. The same choice shows up when only the title is
the same, such as for a copy from another store.

To share one of yours, choose **Share the timeline** there, or **Share all your timelines** under **Timelines**. This
needs a free GitHub account and a key: make a [token (classic)](https://github.com/settings/tokens) that has only
`public_repo` ticked, and enter it under **Online services**. The owner of that
repository can use a fine-grained token for it instead, with Contents set to read and write. Others get your timeline once it is accepted there.
Everybody can use it for any purpose, and your GitHub name stands next to it.

Media Center gets the list of all timelines and looks for your games in it on this computer. GitHub only sees which
timelines it then gets.

### Let Claude write one

When nobody has shared one, Claude can write it for you:

1. Get a key at [platform.claude.com](https://platform.claude.com), under API keys, and enter it in Settings, under
   **Online services**. Anthropic charges your account there for each timeline.
2. Select a game, open Settings and choose **Write the timeline** under **This title**. It takes a few minutes, and you
   can do something else meanwhile.
3. Read the draft under **Timelines**. Then keep it or throw it away. Nothing counts before you keep it.

Claude searches the web, and Media Center only accepts an event when one of its sources is a page that this search
really found. Claude can still get something wrong, so look at the sources of what surprises you.

**Write timelines for all games** does the same for every game without one. It says first how many games that are, and
about what they cost once you have had one written. You can stop it at any time. Media Center sends the name of each
game and whether you have it from GOG or Steam, and nothing else about you.

## Game information

A game's page shows its year, rating, developer and genres above its description. Media Center reads them from the public
pages of the store that the game came from, GOG or Steam. That needs no key and no AI. A game that you have in both
stores shows both ratings. Everything is kept on this computer, so it also shows without the internet, and
it is asked again after a month. **About** the game, under **This title**, shows all of it, and **Ask again** gets it right away.

The stores know their own products. DOOM 3 shows 2012 there, because that is when the edition they sell came out.

One more source can fill in what the stores don't say, and helps with games that are from neither store. It is off
until you choose it under **Game information**:

| Source | What it needs |
|---|---|
| [IGDB](https://www.igdb.com) | A client ID and a client secret, from an application in the [Twitch developer console](https://dev.twitch.tv/console/apps). |
| [TheGamesDB](https://thegamesdb.net) | A key of your own. Ask for one in [their forum](https://forums.thegamesdb.net). |

Enter the key under **Online services**. The chosen source then gets the store number or the title of each game, and nothing
else about you. When a title fits more than one game there, Media Center leaves it alone instead of guessing.

## Games and films

Sign in to GOG and to Steam in Settings, under **Games and films**. Each sign-in happens on the store's own page, so
Media Center never sees your password. Steam shows a code there that you can scan with its app on your phone. Leave
**Remember me** on, or Steam forgets you.

All games that you have in both stores then show up in the library. Under the ones that are not on this computer, it
says **Not installed**, and their Play button says **Install**. You can go on with something else meanwhile, and the
library shows how far each one is. A game that you buy shows up when you leave the store, or within three hours if you
bought it elsewhere.

- **GOG**: Media Center gets the game itself. One game comes after the other, and goes on after a restart.
- **Steam**: Steam's own program gets it. It asks you to confirm each game, and to sign in there too the first time.
  **Open Steam** in Settings does that at any time.

**Installed games** in Settings shows what is on this computer and what is on its way. You can update, repair or delete
a game there. Steam looks after its updates itself. What a game saved stays when it is deleted.

Films need no set-up either. The Media Center system has a folder **Films** for them, where saved discs go too. On a
drive, put them in a folder called **Films**, **Movies** or **Videos** and connect it. You can take such a folder off the
list, and put it back, in Settings.

The folders are in `roots.json` in the library folder. You can add others there, such as games from GOG's own
installers, and they count within ten minutes:

```json
[
  {"name": "gog", "path": "/mnt/games/GOG Games", "contents": "gog"},
  {"name": "steam", "path": "/mnt/games/SteamLibrary", "contents": "steam"},
  {"name": "films", "path": "/mnt/films", "contents": "movies"}
]
```

Media Center only reads these folders. Covers and wide pictures come from the copies that Steam and GOG Galaxy keep
on this computer, from the stores themselves for other games, and from files next to a film such as `poster.jpg` and
`fanart.jpg`.

For films without a cover, Media Center can ask [The Movie Database](https://www.themoviedb.org). Get a free key in
[your account settings there](https://www.themoviedb.org/settings/api), and enter it in Settings, under **Online services**. You can type
or paste it there, and Media Center says whether it works. You can also put keys in `keys.json` in the library folder:

```json
{"tmdb": "your key", "anthropic": "your key", "github": "your key"}
```

On the Media Center system, it takes them out of that file and deletes it the next time it reads your keys.

### Where your keys and sign-ins are

The Media Center system encrypts your keys and your sign-ins to GOG and Steam in this app. Opening them takes this
computer's security chip (TPM), a key that only the system can read, and your account. Without a chip, it takes the
other two.

- **This helps** when somebody gets the files or a copy of them. With a chip, it also helps when they get the whole drive.
- **This does not help** when somebody has the whole computer, because it signs in by itself. A harmful program or game
  that runs on it could also ask for them, as Media Center does.
- While the computer is on, your sign-ins are also in its memory, because the programs that use them need to read them.
- After a new mainboard, a cleared chip or some BIOS updates, the chip can't open them any more. Enter your keys and sign
  in again then.
- Steam's own program keeps its sign-in itself. The system keeps Wi-Fi passwords in files that only it can read, but it does
  not encrypt them.

On any other system, or if encrypting fails, they are in files that other accounts can't read. **Online services** says
which of the two it is for each key.

Both the short key and the long token work. Media Center then sends the title and year of each of those films, and
nothing else. It shows a cover only when exactly one film fits, so name the folder with the year:
`Heat (1995)`. It asks again after a month when it found nothing. Take the key away to stop.

GOG games start directly, and Steam games start through Steam. On Linux, GOG games for Windows need
[umu-launcher](https://github.com/Open-Wine-Components/umu-launcher), which the Media Center system brings along. The
first one takes a few minutes to start, because Proton is downloaded then. If a game does not
start, `windows-games/last-start.txt` next to the library folder holds what umu and Proton said. Each game saves in a Windows folder of its
own, in `windows-games` next to the library folder.

Films open in the program that this computer uses for
them. If PowerDVD or [VLC](https://www.videolan.org) is installed, Settings offers it too, also for discs and for
folders with a copy of a whole disc. VLC is free and closes by itself after a film, so Media Center comes back.
The Media Center system comes with VLC and uses it from the start.

If Windows has no player for a kind of film yet, it asks which one to use. That question can hide behind other windows.
Double-click a film once, choose a player and then **Always**.

To use another player for all of that, name it in `player.json`. Settings then offers that one as well:

```json
{"program": "C:/Program Files/VideoLAN/VLC/vlc.exe", "arguments": ["--fullscreen", "{film}"]}
```

Settings hides the selected title under **This title**, and **Games and films** brings hidden ones back.

## Cartridges

A drive with a GOG game, or with a folder that has one program in it, can become a cartridge. Connect it and open
Cartridges. From then on it offers that game whenever it is connected, and needs your approval again if the game's
program changes.

Cartridges also copies a game to a drive: choose **Copy a game to** the drive, and then one of the GOG games on this
computer. Use a drive that is formatted as exFAT if it should work on Windows and on the Media Center system. What a game
saves stays on each computer, as far as the game itself saves it outside of its folder.

## Discs

Disc plays, saves and ejects a DVD or Blu-ray. Playing needs PowerDVD, VLC, or a player in `player.json`. If that one opens a
disc in another way than a file, add `discArguments`, where `{drive}` stands for the drive and `{film}` for its folder:

```json
{"program": "C:/Program Files/VideoLAN/VLC/vlc.exe", "arguments": ["--fullscreen", "{film}"],
 "discArguments": ["--fullscreen", "dvd:///{drive}/"]}
```

Saving a disc needs [MakeMKV](https://www.makemkv.com/) and a `movies` folder in `roots.json`. If MakeMKV is not in
its usual place, name it in `backup.json`:

```json
{"program": "D:/Tools/MakeMKV/makemkvcon64.exe"}
```

MakeMKV takes the copy protection away, for the main film and for a whole disc, so that other players can open the copy.
Media Center has no part in that. Not every country allows it, even for discs that you own.

## Tags

With an NFC reader and [Zaparoo](https://zaparoo.org) on this computer, a tag on a case can start its title. Select
the title, open Settings and choose **Pair a tag**. Use tags with nothing written on them. If Zaparoo doesn't listen
on port 7497, put `{"port": 1234}` with its port in `tags.json`.

## Themes and histories

Open Settings, choose **Look**, then **Theme**. These come with Media Center: Stadia, Xbox Series style, Nintendo
Switch style, Steam Big Picture style and Column. A choice shows right away, in the place where you are. **Change the
theme by itself** takes turns between them. The names say what a theme resembles. None of them comes from the makers
of those systems.

### Sounds

Each theme has its own sounds: when it appears, when you move, at an edge, for OK, for Back and when a game starts.
**Sounds** on the same page makes them quiet or turns them off.

Your own sounds go before those of a theme. Put them in the folder `sounds` of the library, in a folder with the ID of
the theme: `stadia`, `xbox-series-style`, `switch-style`, `big-picture-style` or `column`. The names are `intro`,
`move`, `stop`, `ok`, `back` and `play`, as `.mp3`, `.ogg` or `.wav`, such as `sounds/stadia/play.mp3`. The app takes
them the next time that the theme appears.

### More themes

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
