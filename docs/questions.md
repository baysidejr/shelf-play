# Questions for the owner

Nothing here holds up the work. Each line says what is built meanwhile.

## To decide

| Question | What is built meanwhile |
|---|---|
| Should the TV app open by itself at sign-in on the media PC? | It doesn't. [Use Media Center](using.md#install-upgrade-and-go-back) says how to turn it on. |
| May the app look up missing film pictures at The Movie Database? | It would need a free key of your own, and it would send film titles there. For now only pictures on your own drives are used. |
| Should other people get this app? | It is packaged for your own computers. For others it would need a code signing certificate, which costs money every year, and the licenses of the Rust libraries inside. |
| Which player should films open in: PowerDVD, or another one? | Without a choice, a film opens in the program that Windows uses for it. [Use Media Center](using.md#games-and-films) says how to choose one. |
| Is it fine that a copy of a whole disc keeps its copy protection? | Yes for now. Media Center never asks MakeMKV to remove it, so not every player opens such a copy. Saving the main film as one file is left to MakeMKV, so save only discs that you may copy. |

## To try on the living-room PC

| Try this | Why a person has to |
|---|---|
| Open Settings, then **Try the remote and the reader**, and press every button once. Write down each one that does nothing or the wrong thing. | Only the real remote and receiver show which keys arrive. |
| Press the green button with the TV app closed, open and behind a full-screen game. | Windows decides which window may come in front. |
| Start one GOG game, one Steam game and one that you have in both stores. Quit each one. | The tests start sample programs, never a real game. |
| Make a cartridge of a real SSD, play from it, unplug it from the TV app and connect it to another port. | Only a real drive shows whether Windows lets go of it, and under which letter it comes back. |
| Put a DVD and a Blu-ray in the drive. Play, save and eject each one, and take one out while it is being saved. | The tests use folders in place of discs, and a stand-in for MakeMKV. |
| Pair a tag with a film, then start it with the TV app closed. Tap another case while it plays. | No reader was here. **Try the remote and the reader** shows what it sends. Please note the reader's name, and whether Zaparoo says when a tag is taken away. |
| Run `media-center-measure` and keep the `measurements.md` that it writes. | The targets are for that PC and that TV. [Measurements](measurements.md) says what is still unknown. |

## To try on any PC

| Try this | Why a person has to |
|---|---|
| Follow [Build the Home screen](build-home.md). | It tests whether the editor makes sense to somebody who did not build it. |
| Connect a real AI to Theme Studio and ask it for a theme. | Only scripted clients have designed one. |
