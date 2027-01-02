# Questions for the owner

Nothing here holds up the work. Each line says what is built meanwhile.

## Decided

On December 28 and 29, 2026, and January 1, 2027:

| Question | Answer |
|---|---|
| Should the TV app open by itself on the media PC? | Yes. It is a choice in Settings, and off until somebody makes it. |
| Which player should films open in? | VLC on the Media Center system. Elsewhere the computer's own one, and VLC is a choice in Settings. |
| May the app look up missing film covers at The Movie Database? | Yes, with a key of your own. |
| Should other people get this app? | It has the MIT license, and no paid signing certificate. A package brings the licenses of everything inside. The repository is public since December 29, and each change becomes a release. |
| May the app have a store? | Yes: GOG and Steam as equals, together or alone, with both prices. The store's own pages take the payment. |
| Should people share timelines? | Yes, in the public repository [game-timelines](https://github.com/baysidejr/game-timelines), which We Own The Shelf can use too. The app gets them by itself. |
| Where does information about games come from? | From the public pages of GOG and Steam, without AI. IGDB or TheGamesDB is an extra that is off until somebody chooses it. |
| Should a copy of a whole disc keep its copy protection? | No. MakeMKV takes it away. |
| Which systems is it for? | Linux only, since January 1, 2027: a system of our own that starts in Media Center. |

## To try on the living-room PC

| Try this | Why a person has to |
|---|---|
| Open Settings, then **Try the remote and the reader**, and press every button once. Write down each one that does nothing or the wrong thing. | Only the real remote and receiver show which keys arrive. |
| Press the green button with the TV app closed, open and behind a full-screen game. | Only a real receiver and a real game show whether it arrives. |
| Start one Steam game and one that you have in both stores. Quit each one. | DOOM 3 from GOG worked on December 28. Steam starts its games itself, so the TV app learns less about them. |
| Make a cartridge of a real SSD, play from it, unplug it from the TV app and connect it to another port. | Only a real drive shows whether the system lets go of it, and finds it again. |
| Put a DVD and a Blu-ray in the drive. Play, save and eject each one, and take one out while it is being saved. | The tests use folders in place of discs, and a stand-in for MakeMKV. |
| Turn on **Protected DVDs** and **Protected Blu-rays** in Settings, under Film player. Play a DVD and a Blu-ray from a shop, and use their menus with the controller. | No test has a disc with copy protection, or a real drive. |
| Play a film and a folder with a copy of a whole disc in VLC. | Nobody has tried a real disc yet. |
| Pair a tag with a film, then start it with the TV app closed. Tap another case while it plays. | No reader was here. **Try the remote and the reader** shows what it sends. Please note the reader's name, and whether Zaparoo says when a tag is taken away. |
| Sign in to GOG and Steam in Settings, under **Games and films**. Look whether all your games are in the library, and install one from each store. | Only you can sign in. Stand-ins for both stores play their part in the tests. |
| Open Store, choose a game that you want and add it to a cart. Sign in and buy it with the controller, once at GOG and once at Steam. | Only you can sign in and pay. The tests stop at a stand-in for the pay button. |
| Run `media-center-measure` and keep the `measurements.md` that it writes. | The targets are for that PC and that TV. [Measurements](measurements.md) says what is still unknown. |

## To try on any PC

| Try this | Why a person has to |
|---|---|
| Follow [Build the Home screen](build-home.md). | It tests whether the editor makes sense to somebody who did not build it. |
| Write the timeline of one game that you know well, and check a few of its sources. | A stand-in for Claude plays its part in the tests. Only your key shows what the real one writes and costs. |
| Share a timeline that Claude wrote for you, and look at it on GitHub. | A stand-in for GitHub plays its part in the tests, because only you have a key. |
| Choose IGDB or TheGamesDB under **Game information**, with a key of your own. | Stand-ins play their part in the tests, and neither real service was ever asked. |
| Connect a real AI to Theme Studio and ask it for a theme. | Only scripted clients have designed one. |
