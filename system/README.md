# The Media Center system

A Linux system for the living-room PC that starts in Media Center. It is an image on top of
[Bazzite](https://bazzite.gg), which brings the graphics drivers, controllers, Steam, Proton and the way to update.

| What | How |
|---|---|
| Start | SDDM signs the owner in, and [`session`](files/usr/libexec/media-center/session) opens Media Center in Gamescope. Where Gamescope can't run, such as in most virtual machines, Cage takes its place. |
| Games | Whatever window opens last is in front. Media Center is behind it, and comes back when it closes. Nothing there knows one store from another. |
| GOG | [gogdl](https://github.com/Heroic-Games-Launcher/heroic-gogdl) installs the games of an account, and umu starts them with [GE-Proton](https://github.com/GloriousEggroll/proton-ge-custom), which the computer gets by itself after its first start. GOG's own page takes the password. |
| Tags | [Zaparoo](https://github.com/ZaparooProject/zaparoo-core) reads them. Only this computer can reach it, and it comes with the system, so it does not update itself. |
| Films | VLC comes along and plays them on the whole screen. Discs open by themselves, and a controller works in their menus. Discs with copy protection play after the owner turns that on in Settings, which gets [libdvdcss](https://www.videolan.org/developers/libdvdcss.html) from RPM Fusion and [MakeMKV](https://www.makemkv.com/libmmbd) from Flathub. The image has neither, because not every country allows them. [`discs`](files/usr/libexec/media-center/discs) does this without special rights, and an update of the system leaves it alone. |
| Updates | Once a day the computer gets the newest image in the background. It uses it from its next start on. Settings shows when one is ready. |
| Going back | The image before stays on the disk. Settings offers it under **This computer**, and the computer then skips the image that was left. If the library is too new for it, the copy from before the upgrade comes back. |
| Account | `player`, without a password. Only somebody at the computer can use it, unless remote access is on. |
| Remote access | Off until the owner turns it on in Settings, under **This computer**. See below. |

`../.github/workflows/system.yml` builds the image and runs [`check.sh`](check.sh), which starts it in a virtual machine,
opens something in front of Media Center, leaves it with the Home button, starts a small game for Windows,
copies that game to a drive and plays it there, plays a film and a DVD, gets what opens protected discs, updates the system, goes back, sleeps and turns off. Only an image that got through is published, as
`ghcr.io/baysidejr/media-center-system`. That happens after each release, and once a week for what is new in Bazzite.
In a pull request, the `system` label runs the same without publishing.

## Install it

[`installer/`](installer) makes the image for a USB stick from Fedora's small installer. It asks for a language and a
disk, and downloads the newest system. The same workflow installs a virtual machine with it, and puts it at
[system-installer](https://github.com/baysidejr/shelf-play/releases/tag/system-installer), which also says how to use it.

## Work on it from another computer

Settings, **This computer**, **Remote access** asks for the name of a GitHub account. The computer gets the public SSH
keys of that account once, and from then on `player` can sign in with one of them from the home network. Nobody can
sign in with a password, or as `root`. It opens nothing on the router. Turning it off closes what is open.

```sh
ssh player@media-center.local
cat /run/media-center/system.json                # which versions there are
systemctl start media-center-update              # get the newest one, and wait for it
systemctl reboot                                 # use it. This ends a game that runs
systemctl start media-center-report && cat /run/media-center/report.txt   # what went wrong, for a bug report
```

## Build it

To build it on a Linux computer with Podman, put the folder that `tools/package.sh` makes at `programs`:

```sh
podman build --tag media-center-system --file system/Containerfile .
```

## Not there yet

- A page for the screen, and Wi-Fi of a company or school, which asks for more than a password.
- Updating GOG games by themselves, and what some old ones need besides their files.
- A signature on the image. Until then, a computer trusts what GitHub serves under that name.
