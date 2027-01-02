#!/usr/bin/env bash
# Starts the system image in a virtual machine and looks at it: does it open Media Center, does a game get in
# front and Media Center come back, and do an update and going back work?
# Needs root, KVM and 60 GB, so it only runs on a CI runner. Usage: system/check.sh <image> <folder for pictures>
set -euo pipefail
[[ -n "${CI:-}" ]] || { echo "This needs a machine of its own" >&2; exit 1; }
image="$1"
pictures="$(realpath -m "$2")"
room="$(mktemp -d /var/tmp/system-check.XXXXXX)"
mkdir -p "$pictures"
# The same registry, as this computer and as the virtual one see it.
here=localhost:5000/media-center
there=10.0.2.2:5000/media-center
serial="$pictures/serial.log"

say() { echo "== $(date +%T) $*"; }
inside() {
  ssh -i "$room/key" -p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
    -o ConnectTimeout=5 -o ServerAliveInterval=10 -o ServerAliveCountMax=6 root@127.0.0.1 "$@"
}
fail() {
  echo "FAILED: $1" >&2
  picture "failed-$SECONDS" || true
  inside 'cat "/home/player/.local/share/Media Center/windows-games/last-start.txt"' || true
  inside 'tail -n 20 "/home/player/.local/share/Media Center/library/log/"*.log' || true
  inside 'systemctl --failed --no-pager; bootc status | grep -i "image\|version"
    journalctl -b --no-pager -p warning | grep -v "udev\|NameOwnerChanged" | tail -40
    journalctl -b --no-pager -t media-center-session | grep -v "\[I[Nn][Ff][Oo]\]\|> \|xkbcomp" | tail -80
    journalctl -b --no-pager -o cat -u media-center-proton | tail -12
    ps -u player -o pid,etimes,stat,args --sort=pid | cut -c1-200 | tail -40
    du -sh /home/player/.local/share/{umu,Steam/compatibilitytools.d} /home/player/.cache/umu 2>/dev/null; true' || tail -60 "$serial"
  exit 1
}
clean_up() {
  [[ ! -f "$room/qemu.pid" ]] || kill "$(cat "$room/qemu.pid")" || true
  podman rm --force registry >/dev/null || true
}
trap clean_up EXIT
# The screen of the virtual machine.
picture() {
  echo "screendump $room/$1.ppm" | socat - "UNIX-CONNECT:$room/monitor" >/dev/null
  sleep 1
  convert "$room/$1.ppm" -quality 80 "$pictures/$1.jpg"
}
# How much two pictures differ, from 0 to 100.
difference() {
  local result
  result="$(compare -metric RMSE "$pictures/$1.jpg" "$pictures/$2.jpg" null: 2>&1 || true)"
  sed -E 's/.*\((.*)\).*/\1/' <<<"$result" | awk '{ printf "%d", $1 * 100 }'
}
wait_for() {
  local what="$1" seconds="$2"
  shift 2
  local end=$((SECONDS + seconds))
  until "$@" >/dev/null 2>&1; do
    ((SECONDS < end)) || fail "$what did not happen within $seconds seconds"
    sleep 2
  done
  say "$what"
}
boot_id() { inside cat /proc/sys/kernel/random/boot_id; }
is_another_boot() { local now; now="$(boot_id)" && [[ "$now" != "$last_boot" ]]; }
# What the service answers the TV app. It belongs to the session of the TV, so this also shows what that may do.
api() {
  local address secret token
  read -r address secret < <(inside 'jq -r "[.address, .secret] | @tsv" \
    "/home/player/.local/share/Media Center/library/core.endpoint.json"')
  token="$(inside "curl -fsS http://$address/v1/session --json '{\"secret\": \"$secret\", \"version\": 1}'" | jq -r .token)"
  # shellcheck disable=SC2016
  inside "curl -sS -H 'Authorization: Bearer $token' -H 'Idempotency-Key: check-$RANDOM' http://$address/v1/$1 ${2:+--json '$2'}"
}
state_has() {
  local now
  now="$(api computer)"
  echo "It says: $now" >&2
  [[ "$now" == *"$1"* ]]
}
ask_computer() {
  local answer
  # It may be gone before it can answer.
  answer="$(api computer "{\"task\": \"$1\"}")" || (($? == 255)) || fail "The computer could not be asked to $1"
  [[ -z "$answer" ]] || fail "The computer refused to $1: $answer"
}
restart_with() {
  last_boot="$(boot_id)"
  ask_computer "$1"
  wait_for "The restart" 300 is_another_boot
}
shows_media_center() {
  wait_for "Media Center opened" 180 inside \
    'test -s "/home/player/.local/share/Media Center/library/core.endpoint.json" && pgrep -x media-center'
  sleep 15
}
version() { inside cat /usr/lib/media-center/system-version; }
# The rest still gets its turn if this fails, because each run takes half an hour.
failures=()
goes_on_without() {
  ("$1") || failures+=("$1")
  inside 'pkill vkcube; pkill -f game.exe; pkill vlc' || true
  sleep 3
}
# Runs something on the TV, as Media Center does when it starts a game.
on_tv() {
  inside "pid=\$(pgrep -x media-center | head -1)
    export \$(tr '\\0' '\\n' </proc/\$pid/environ | grep -E '^(DISPLAY|WAYLAND_DISPLAY|XAUTHORITY|XDG_RUNTIME_DIR|DBUS_SESSION_BUS_ADDRESS|XDG_SESSION_TYPE|XDG_CURRENT_DESKTOP)=')
    exec runuser -u player -- $1"
}

say "A place that the update comes from"
podman run --detach --name registry --publish 5000:5000 docker.io/library/registry:2 >/dev/null
podman tag "$image" "$here:latest"
podman push --quiet --tls-verify=false --compression-format zstd --compression-level 1 "$here:latest"

say "Install on an empty disk"
ssh-keygen -q -t ed25519 -N '' -f "$room/key"
truncate --size 40G "$room/disk.raw"
podman run --rm --privileged --pid=host --security-opt label=type:unconfined_t \
  --volume /dev:/dev --volume /var/lib/containers:/var/lib/containers --volume "$room:/room" "$image" \
  bootc install to-disk --via-loopback --generic-image --wipe --filesystem btrfs \
  --root-ssh-authorized-keys /room/key.pub --target-imgref "$there:latest" \
  --karg systemd.wants=sshd.service --karg console=ttyS0 --karg console=tty0 --karg plymouth.ignore-serial-consoles /room/disk.raw
podman image rm "$image" >/dev/null || true
df -h /var/tmp

say "Start"
cp /usr/share/OVMF/OVMF_VARS_4M.fd "$room/vars.fd"
qemu-system-x86_64 -enable-kvm -cpu host -smp "$(nproc)" -m 8G -machine q35 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive "if=pflash,format=raw,file=$room/vars.fd" \
  -drive "if=virtio,format=raw,cache=unsafe,discard=unmap,file=$room/disk.raw" \
  -device virtio-vga,xres=1920,yres=1080 -device qemu-xhci -device usb-kbd \
  -device intel-hda -device hda-duplex,audiodev=none -audiodev none,id=none \
  -nic user,model=virtio,hostfwd=tcp:127.0.0.1:2222-:22 \
  -display none -serial "file:$serial" -monitor "unix:$room/monitor,server,nowait" \
  -daemonize -pidfile "$room/qemu.pid"
for second in 15 15 15; do
  sleep "$second"
  picture "starting-$SECONDS"
done
wait_for "The system answers" 300 inside true
shows_media_center
picture media-center
first="$(version)"
inside 'systemctl --failed --no-pager; systemd-analyze; journalctl -b --no-pager -t media-center-session | grep -v "INFO\|> \|xkbcomp" | head -60'
[[ "$(inside 'passwd --status player')" == "player L"* ]] || fail "The account should have no password"

say "What did not start"
# Only to look at.
inside 'systemctl --failed --no-pager --plain; journalctl -b --no-pager | grep -i "avc:\|ostreed.*\(denied\|Failed\)" | tail -20
  ls -ldZ / /etc /var /var/home' || true

say "The pages for the internet, Bluetooth and sound can be read"
wifi="$(api wifi)" sound="$(api sound)" bluetooth="$(api bluetooth)"
echo "$wifi $sound $bluetooth"
[[ "$wifi" == *'"wired":true'* ]] || fail "It doesn't see the network cable"
[[ "$sound" == *'"inUse":true'* ]] || fail "It doesn't see where the sound goes"
[[ "$bluetooth" == *'"hasBluetooth":false'* ]] || fail "There should be no Bluetooth here"

say "A game gets in front, and Media Center comes back after it"
on_tv 'vkcube --c 1500 --width 1920 --height 1080' >"$pictures/game.log" 2>&1 &
game=$!
sleep 12
picture game
kill -0 "$game" || { cat "$pictures/game.log"; fail "The game didn't stay open"; }
inside pkill vkcube
wait "$game" || true
sleep 4
picture after-game
echo "Game: $(difference media-center game), after it: $(difference media-center after-game)"
(($(difference media-center game) >= 10)) || fail "The game was not in front"
(($(difference media-center after-game) <= 9)) || fail "Media Center did not come back"

# Presses buttons on the controller that the next step plugs in.
press() { inside "echo '$*' >/run/controller"; sleep 4; }

home_button() {
  say "The Home button leaves a game, and goes back to it"
  inside 'cat >/root/controller' <"$(dirname "$0")/controller.py"
  inside 'systemd-run --quiet --unit=controller python3 /root/controller'
  wait_for "The controller is there" 20 inside 'test -p /run/controller'
  # Only to look at.
  # shellcheck disable=SC2016
  inside 'getfacl --omit-header --absolute-names $(ls /dev/input/event* | tail -1)
    tr "\0" "\n" </proc/$(pgrep -x media-core | head -1)/environ | grep "DISPLAY\|DESKTOP"' || true
  on_tv 'vkcube --wsi xcb --c 100000 --width 1920 --height 1080' >"$pictures/game.log" 2>&1 &
  sleep 8
  press home
  picture home-button
  (($(difference game home-button) >= 10)) || fail "The Home button did not leave the game"
  press down ok
  picture back-in-game
  (($(difference game back-in-game) < $(difference home-button back-in-game))) || fail "It did not go back to the game"
  press home
  press down down ok
  wait_for "The game closed" 20 inside '! pgrep vkcube'
  picture after-home-button
  (($(difference media-center after-home-button) <= 9)) || fail "Media Center did not stay after closing the game"
}
goes_on_without home_button

remote() {
  say "The green button of a Media Center remote does the same"
  inside 'systemd-run --quiet --unit=remote python3 /root/controller remote'
  wait_for "The receiver is there" 20 inside 'test -p /run/remote'
  press() { inside "echo '$*' >/run/remote"; sleep 4; }
  on_tv 'vkcube --wsi xcb --c 100000 --width 1920 --height 1080' >"$pictures/game.log" 2>&1 &
  sleep 8
  press green
  picture green-button
  (($(difference game green-button) >= 10)) || fail "The green button did not leave the game"
  press down down ok
  wait_for "The remote closed the game" 20 inside '! pgrep vkcube'
}
goes_on_without remote

tag_reader() {
  say "Media Center listens to the program that reads tags"
  hears_tags() { [[ "$(api tags)" == *'"connected":true'* ]]; }
  wait_for "It answers" 60 hears_tags
  listens="$(inside 'ss -Hltn "sport = :7497"')"
  echo "$listens"
  [[ "$listens" == *127.0.0.1:7497* && "$listens" != *$'\n'* ]] || fail "Others could reach it"
}
goes_on_without tag_reader

say "The TV app comes back when it closes"
old="$(inside pgrep -x media-center)"
inside pkill -x media-center
opened_again() { [[ "$(inside pgrep -x media-center)" != "$old" ]] && inside pgrep -x media-center; }
wait_for "Another one" 30 opened_again

windows_game() {
  say "A game for Windows from GOG, started on the TV"
  has_proton() { inside 'ls /home/player/.local/share/Steam/compatibilitytools.d/GE-Proton*/proton'; }
  # A game without it would get it through umu, which GitHub sometimes refuses on a machine that many share.
  wait_for "Proton is there" 600 has_proton
  # The first time, umu downloads what Proton runs in.
  x86_64-w64-mingw32-gcc -O2 -static -mwindows -o "$room/game.exe" "$(dirname "$0")/test-game/game.c" -lgdi32
  games="/var/home/player/GOG Games"
  inside "runuser -u player -- mkdir -p '$games/Test Game/bin'"
  inside "runuser -u player -- tee '$games/Test Game/bin/game.exe' >/dev/null" <"$room/game.exe"
  inside "runuser -u player -- tee '$games/Test Game/goggame-1.info' >/dev/null" <"$(dirname "$0")/test-game/goggame-1.info"
  echo "The folder: $(api folders "{\"path\": \"$games\"}")"
  work=""
  is_in_the_library() {
    work="$(api library | jq -er '[.. | objects | select(.title? == "Test Game")][0] | .id')"
  }
  wait_for "The game is in the library" 60 is_in_the_library
  sleep 5
  picture with-windows-game
  echo "The launch: $(api launches "{\"workId\": \"$work\"}")"
  wait_for "The game for Windows runs" 900 inside "test -s '$games/Test Game/bin/started.txt'"
  sleep 8
  picture windows-game
  (($(difference with-windows-game windows-game) >= 10)) || fail "The game for Windows was not in front"
  told="$(inside "cat '$games/Test Game/bin/started.txt'" | tr -d '\r')"
  [[ "$told" == $'-conf\n..\\two words.conf' ]] || fail "The game for Windows got other arguments: $told"
  sleep 45
  picture after-windows-game
  (($(difference with-windows-game after-windows-game) <= 9)) || fail "Media Center did not come back after the game for Windows"
}
goes_on_without windows_game

cartridge() {
  say "A drive that somebody plugs in becomes a cartridge"
  truncate --size 1G "$room/stick.raw"
  mkfs.vfat -F 32 -n CARTRIDGE "$room/stick.raw" >/dev/null
  echo "drive_add 0 if=none,id=stick,format=raw,file=$room/stick.raw" | socat - "UNIX-CONNECT:$room/monitor"
  echo "device_add usb-storage,drive=stick,id=stick" | socat - "UNIX-CONNECT:$room/monitor"
  drive_is() {
    local now
    now="$(api devices | jq -c '.drives[] | select(.name == "CARTRIDGE")')"
    echo "The drive: $now" >&2
    [[ "$(jq -r .state <<<"$now")" == "$1" ]]
  }
  wait_for "The drive opened by itself" 60 drive_is empty
  echo "All drives: $(api devices)"
  local drive
  drive="$(api devices | jq -r '.drives[] | select(.name == "CARTRIDGE") | .id')"
  echo "The copy: $(api copies "{\"driveId\": \"$drive\", \"gameId\": \"1\"}")"
  wait_for "It is a cartridge" 60 drive_is ready
  sleep 3
  picture cartridge
  local note="/run/media/player/CARTRIDGE/Games/Test Game/bin/started.txt"
  # It came along with the copy.
  inside "rm '$note'"
  echo "The launch: $(api launches "$(api devices \
    | jq -c '.drives[] | select(.name == "CARTRIDGE") | .cartridge | {workId, sourceId}')")"
  wait_for "The game runs from the cartridge" 120 inside "test -s '$note'"
  sleep 45
  echo "Letting go: $(api "devices/$drive/eject" '{}')"
  is_gone() { ! api devices | grep CARTRIDGE; }
  wait_for "The drive can be unplugged" 30 is_gone
}
goes_on_without cartridge

film() {
  say "A film"
  films="/var/home/player/Films"
  # The usual kind of film: H.264 with AAC. It is all red, and half a minute long.
  ffmpeg -loglevel error -f lavfi -i color=red:size=1280x720:rate=24 -f lavfi -i sine -t 30 \
    -c:v libx264 -pix_fmt yuv420p -c:a aac "$room/film.mp4"
  convert -size 400x600 gradient:orange-navy "$room/poster.jpg"
  # Media Center made the folder and notices the film by itself, so it gets there in one piece.
  new="/var/home/player/Test Film (2001)"
  inside "runuser -u player -- mkdir -p '$new'"
  inside "runuser -u player -- tee '$new/Test Film (2001).mp4' >/dev/null" <"$room/film.mp4"
  inside "runuser -u player -- tee '$new/poster.jpg' >/dev/null" <"$room/poster.jpg"
  inside "runuser -u player -- mv '$new' '$films/'"
  work=""
  is_in_the_library() {
    work="$(api library | jq -er '[.. | objects | select(.title? == "Test Film (2001)")][0] | .id')"
  }
  wait_for "The film is in the library" 60 is_in_the_library
  echo "The film: $(api "works/$work")"
  sleep 5
  picture with-film
  echo "The launch: $(api launches "{\"workId\": \"$work\"}")"
  sleep 15
  picture film
  # The middle of the screen and what is near its edges, so that a window of VLC doesn't count.
  for place in 960+540 100+100 1800+1000; do
    color="$(convert "$pictures/film.jpg" -crop "1x1+$place" -format '%[fx:r>0.7&&g<0.3&&b<0.3]' info:)"
    [[ "$color" == 1 ]] || fail "The film does not fill the screen at $place"
  done
  sleep 25
  ! inside pgrep -x vlc || fail "VLC did not close after the film"
  picture after-film
  (($(difference with-film after-film) <= 9)) || fail "Media Center did not come back after the film"
}
goes_on_without film

# What opens protected discs comes from the internet, once the owner wants it.
protected() {
  say "Protected discs"
  echo "Now: $(api protected-discs)"
  [[ -z "$(inside 'ldconfig -p | grep dvdcss; rpm -q --quiet libdvdcss && echo libdvdcss')" ]] ||
    fail "The system brings along what it should only get"
  api protected-discs '{"kind": "dvd", "on": true}'
  api protected-discs '{"kind": "bluray", "on": true}'
  is_on() { api protected-discs | jq -e ".$1 == \"on\""; }
  wait_for "DVDs can play" 60 is_on dvd
  wait_for "Blu-rays can play" 500 is_on bluray
  tools="/home/player/.local/share/Media Center/disc-tools"
  # Every call into it starts MakeMKV, as the film player does with a protected Blu-ray.
  inside 'cat >/tmp/unlock.py' <<'END'
import ctypes, sys
library = ctypes.CDLL(sys.argv[1])
library.aacs_init.restype = ctypes.c_void_p
made = library.aacs_init()
print("MakeMKV answers" if made else "MakeMKV is silent", flush=True)
library.aacs_close(ctypes.c_void_p(made))
END
  answer="$(on_tv "env HOME=/home/player MMBD_TRACE=1 MAKEMKVCON=/usr/libexec/media-center/makemkvcon \
    timeout 60 python3 /tmp/unlock.py '$tools/bluray/lib/libmmbd.so.0' 2>&1")" || true
  echo "$answer"
  [[ "$answer" == *"MakeMKV answers"* ]] || fail "MakeMKV does not work with the film player"
  echo "Its drives: $(on_tv "env HOME=/home/player flatpak run --user --command=makemkvcon \
    com.makemkv.MakeMKV -r --cache=1 info disc:9999 2>&1" | grep -a "DRV:0\|MSG" || true)"
}
goes_on_without protected

# It has a menu and no copy protection, so this says nothing about discs from a shop.
disc() {
  say "A DVD"
  local part
  for part in "green 4 menu" "blue 30 film"; do
    read -r color length name <<<"$part"
    ffmpeg -loglevel error -f lavfi -i "color=$color:size=720x480:rate=30000/1001" -f lavfi -i sine -t "$length" \
      -target ntsc-dvd -aspect 16:9 "$room/$name.mpg"
  done
  convert -size 720x480 xc:transparent +antialias -fill none -stroke white -strokewidth 4 \
    -draw "rectangle 100,100 300,200" "PNG8:$room/button.png"
  spumux <(echo "<subpictures><stream><spu force='yes' start='0' highlight='$room/button.png'
    select='$room/button.png'><button name='play' x0='100' y0='100' x1='302' y1='202'/></spu></stream></subpictures>") \
    <"$room/menu.mpg" >"$room/with-button.mpg"
  VIDEO_FORMAT=NTSC dvdauthor -x <(echo "<dvdauthor dest='$room/disc'><vmgm/><titleset>
    <menus><video format='ntsc' aspect='16:9'/><pgc entry='root'><vob file='$room/with-button.mpg'/>
      <button name='play'>jump title 1;</button><post>jump cell 1;</post></pgc></menus>
    <titles><video format='ntsc' aspect='16:9'/><pgc><vob file='$room/film.mpg'/><post>exit;</post></pgc></titles>
    </titleset></dvdauthor>")
  genisoimage -quiet -dvd-video -V TEST_DISC -o "$room/disc.iso" "$room/disc"
  echo "change ide2-cd0 $room/disc.iso" | socat - "UNIX-CONNECT:$room/monitor"
  disc_is_there() { api devices | jq -e '.discDrives[] | select(.film != null)'; }
  wait_for "The disc opened by itself" 60 disc_is_there
  echo "The drive: $(api devices | jq -c .discDrives)"
  picture with-disc
  local drive
  drive="$(api devices | jq -r '.discDrives[] | select(.film != null) | .id')"
  echo "The launch: $(api launches "$(api "devices/$drive/film" '{}' | jq -c '{workId, sourceId}')")"
  shows() {
    picture "$1"
    [[ "$(convert "$pictures/$1.jpg" -crop 1x1+960+540 -format "%[fx:$2]" info:)" == 1 ]]
  }
  wait_for "The menu of the disc is there" 40 shows disc-menu 'g>0.3&&r<0.3&&b<0.3'
  inside 'grep -q libdvdcss /proc/$(pgrep -x vlc | head -1)/maps' || fail "VLC does not use libdvdcss"
  press ok
  wait_for "The controller started the film" 20 shows disc 'b>0.7&&r<0.3&&g<0.3'
  press menu
  wait_for "The controller brought the menu back" 20 shows disc-menu-again 'g>0.3&&r<0.3&&b<0.3'
  press ok
  sleep 45
  ! inside pgrep -x vlc || fail "VLC did not close after the DVD"
  echo "Letting go: $(api "devices/$drive/eject" '{}')"
  disc_is_gone() { ! disc_is_there; }
  wait_for "The disc is out" 30 disc_is_gone
}
goes_on_without disc

remote_access() {
  say "Another computer gets in only after the owner allows it"
  # The way in of this check is on already, through the kernel's command line, and systemctl counts that as well. So
  # this looks for what the system itself would start, and at who may get in.
  ssh_stays_on() { inside 'find /etc/systemd/system -name "sshd.s*" | grep .'; }
  inside 'systemctl is-enabled sshd.service sshd.socket' || true
  ! ssh_stays_on || fail "SSH is on by itself"
  as_owner() {
    ssh -i "$room/owner" -p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
      -o ConnectTimeout=5 -o BatchMode=yes player@127.0.0.1 "$@"
  }
  ssh-keygen -q -t ed25519 -N '' -f "$room/owner"
  ! as_owner true || fail "Somebody got in whom nobody allowed"
  [[ "$(api remote-access)" == *'"githubName":null'* ]] || fail "It says that somebody is allowed"
  echo "No such account: $(api remote-access '{"task": "allow", "githubName": "-"}')"
  # In the place of GitHub.
  inside "mkdir -p /run/keys-check && cat >/run/keys-check/octo-cat.keys" <"$room/owner.pub"
  inside "mkdir -p /run/systemd/system/media-center-remote@.service.d
    printf '[Service]\nEnvironment=MEDIA_CENTER_KEYS=file:///run/keys-check\n' \
      >/run/systemd/system/media-center-remote@.service.d/check.conf; systemctl daemon-reload"
  local answer
  answer="$(api remote-access '{"task": "allow", "githubName": "octo-cat"}')"
  [[ -z "$answer" ]] || { inside journalctl -u 'media-center-remote@*' --no-pager; fail "It was refused: $answer"; }
  [[ "$(api remote-access)" == *'"githubName":"octo-cat"'* ]] || fail "It doesn't say who is allowed"
  as_owner true || { inside journalctl -u sshd --no-pager | tail -20; fail "The owner does not get in"; }
  ssh_stays_on || fail "It would be off after a restart"
  as_owner systemctl start media-center-report || fail "The owner gets no report"
  as_owner cat /run/media-center/report.txt
  ! as_owner systemctl start media-center-remote@somebody || fail "Somebody from elsewhere can let others in"
  ! as_owner systemctl stop sddm || fail "Somebody from elsewhere can stop anything"
  # Turning it off would also shut this check out, so the check opens its own way again after it.
  inside 'systemd-run --quiet --on-active=25 systemctl start sshd.service'
  api remote-access '{"task": "stop"}' || true
  sleep 5
  ! inside true || fail "It is still open"
  wait_for "The way in of this check is back" 90 inside true
  ! as_owner true || fail "The key still works"
  ! ssh_stays_on || fail "It would be on after a restart"
}
goes_on_without remote_access

say "An update, asked for on the TV"
printf 'FROM %s\nRUN echo newer >/usr/lib/media-center/system-version\nLABEL org.opencontainers.image.version=newer\n' \
  "$here:latest" >"$room/Containerfile"
podman build --quiet --tls-verify=false --tag "$here:newer" "$room"
podman push --quiet --tls-verify=false "$here:newer" "$here:latest"
inside "printf '[[registry]]\nlocation = \"10.0.2.2:5000\"\ninsecure = true\n' >/etc/containers/registries.conf.d/check.conf"
state_has '"next":null,"before":null' || fail "It names other systems before there are any"
ask_computer update
# It may be over before anybody looks, because the update is small here.
for _ in {1..10}; do state_has '"updatePercent":null' || break; sleep 1; done
update_is_ready() { state_has '"next":"newer"'; }
wait_for "The update is ready" 400 update_is_ready
[[ "$(version)" == "$first" ]] || fail "The system changed while it ran"
restart_with restart
[[ "$(version)" == newer ]] || fail "The update is not there after a restart"
shows_media_center
picture after-update

say "Going back, asked for on the TV"
state_has "\"next\":null,\"before\":\"$first\"" || fail "It doesn't name the system before"
restart_with goBack
[[ "$(version)" == "$first" ]] || fail "It did not go back"
shows_media_center
inside systemctl start media-center-update.service
state_has '"next":null' || fail "It got the system again that the owner left"
picture after-going-back

say "The sign-in of GOG opens"
# Only to look at, because it is GOG's own page.
api accounts | jq -e '.accounts | length == 2 and all(.isSetUp and (.signedIn | not))' >/dev/null ||
  fail "It can't get games from GOG and Steam"
api accounts/gog '{}'
sleep 20
picture gog-sign-in
inside pkill store-window || true
sleep 3

say "Steam gets to its first window"
# Only to look at, because it needs Valve's servers.
api steam '{}'
sleep 100
picture steam || true

sleeps() {
  say "Sleep, asked for on the TV"
  inside 'pkill -u player steam' || true
  sleep 5
  # Nobody is there to press a button.
  inside 'rtcwake --mode no --seconds 40'
  ask_computer sleep
  sleep 60
  wait_for "It woke up" 120 inside 'journalctl -b -k | grep "PM: suspend exit"'
  state_has '"version"' || fail "Media Center does not answer after sleeping"
  sleep 5
  # Only to look at. The graphics card of the virtual machine (virtio) loses its picture here, and the kernel
  # says so. What a real one does has to be tried on a real one.
  picture after-sleep
}
goes_on_without sleeps

say "Turning off, asked for on the TV"
ask_computer turnOff
is_off() { [[ ! -e "$room/qemu.pid" ]]; }
wait_for "It is off" 120 is_off
[[ -z "${failures[*]}" ]] || { echo "FAILED: ${failures[*]}" >&2; exit 1; }
say "Everything works"
