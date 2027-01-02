#!/usr/bin/env bash
# Starts the installer as from a USB stick, installs the system with it, and looks whether that one starts.
# Needs root, KVM and 60 GB, so it only runs on a CI runner.
# Usage: system/installer/check.sh <system image> <folder for pictures>
set -euo pipefail
[[ -n "${CI:-}" ]] || { echo "This needs a machine of its own" >&2; exit 1; }
cd "$(dirname "$0")/../.."
image="$1"
pictures="$(realpath -m "$2")"
room="$(mktemp -d /var/tmp/installer-check.XXXXXX)"
mkdir -p "$pictures"

say() { echo "== $(date +%T) $*"; }
stop() {
  [[ ! -f "$room/qemu.pid" ]] || kill "$(cat "$room/qemu.pid")" 2>/dev/null || true
  rm -f "$room/qemu.pid"
  sleep 2
}
trap 'stop; podman rm --force registry >/dev/null || true' EXIT
fail() {
  echo "FAILED: $1" >&2
  [[ ! -e "$room/qemu.pid" ]] || picture failed || true
  tr -d '\033' <"$room/serial.log" | tail -c 20000 || true
  exit 1
}
picture() {
  echo "screendump $room/$1.ppm" | socat - "UNIX-CONNECT:$room/monitor" >/dev/null
  sleep 1
  convert "$room/$1.ppm" -quality 80 "$pictures/$1.jpg"
}
start() {
  qemu-system-x86_64 -enable-kvm -cpu host -smp "$(nproc)" -m 8G -machine q35 \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
    -drive "if=pflash,format=raw,file=$room/vars.fd" \
    -drive "if=virtio,format=raw,cache=unsafe,discard=unmap,file=$room/disk.raw" \
    -device virtio-vga,xres=1920,yres=1080 -device qemu-xhci -device usb-kbd \
    -nic user,model=virtio \
    -display none -serial "file:$room/serial.log" -monitor "unix:$room/monitor,server,nowait" \
    -daemonize -pidfile "$room/qemu.pid" "$@"
}
as_stick() { echo "-drive if=none,id=stick,format=raw,readonly=on,file=$1 -device usb-storage,drive=stick,bootindex=0"; }

cp /usr/share/OVMF/OVMF_VARS_4M.fd "$room/vars.fd"
truncate --size 40G "$room/disk.raw"

say "What people get"
system/installer/build.sh "$PWD/dist/media-center-installer.iso"
# shellcheck disable=SC2046
start $(as_stick "$PWD/dist/media-center-installer.iso")
sleep 6
picture installer-menu
echo "sendkey ret" | socat - "UNIX-CONNECT:$room/monitor" >/dev/null
sleep 100
picture installer
changed="$(compare -metric RMSE "$pictures/installer-menu.jpg" "$pictures/installer.jpg" null: 2>&1 || true)"
echo "The installer after its menu: $changed"
! grep -a "you need to load the kernel" "$room/serial.log" || fail "The menu doesn't find the installer"
stop
[[ "$(head -c 1000000 "$room/disk.raw" | tr -d '\0' | wc -c)" == 0 ]] || fail "It wrote to the disk without asking"

say "The same, with answers to its questions and a system from here"
podman run --detach --name registry --publish 5000:5000 docker.io/library/registry:2 >/dev/null
podman tag "$image" localhost:5000/media-center:latest
podman push --quiet --tls-verify=false --compression-format zstd --compression-level 1 localhost:5000/media-center:latest
cat >"$room/answers" <<END
text
lang en_US.UTF-8
keyboard us
timezone America/New_York --utc
network --bootproto=dhcp
zerombr
clearpart --all --initlabel
autopart --type=btrfs
bootloader --append="rootflags=compress=zstd:1 systemd.wants=check.service console=ttyS0 console=tty0 plymouth.ignore-serial-consoles"
%pre
mkdir -p /etc/containers/registries.conf.d
printf '[[registry]]\nlocation = "10.0.2.2:5000"\ninsecure = true\n' >/etc/containers/registries.conf.d/check.conf
%end
END
CMDLINE="console=tty0 console=ttyS0" system/installer/build.sh "$room/test.iso" 10.0.2.2:5000/media-center:latest "$room/answers"
# shellcheck disable=SC2046
start $(as_stick "$room/test.iso") -no-reboot
for _ in {1..200}; do
  kill -0 "$(cat "$room/qemu.pid" 2>/dev/null)" 2>/dev/null || break
  ((SECONDS % 60 > 10)) || picture installing 2>/dev/null || true
  sleep 10
done
! kill -0 "$(cat "$room/qemu.pid" 2>/dev/null)" 2>/dev/null || fail "It did not finish within half an hour"
rm -f "$room/qemu.pid"

# What lies on the disk, for when the system there can't tell it any more.
look_at_disk() {
  stop
  local disk part
  disk="$(losetup --find --show --partscan --read-only "$room/disk.raw")"
  lsblk -o NAME,SIZE,FSTYPE,LABEL,PARTTYPENAME "$disk"
  mkdir -p "$room/look"
  for part in "$disk"p1 "$disk"p2; do
    mount -o ro,noload "$part" "$room/look" 2>/dev/null || mount -o ro "$part" "$room/look" || continue
    echo "-- $part"
    (cd "$room/look" && find . -not -path './ostree/*/*' -not -name '*.mod' | head -80 && ls -l loader loader/entries
      find . -name '*.conf' -path '*entries*' -print -exec cat {} \;
      find . \( -name grub.cfg -o -name bootuuid.cfg -o -name '*.CSV' \) -print -exec head -c 3000 {} \;) || true
    umount "$room/look"
  done
  losetup --detach "$disk"
}

say "A newer system waits"
printf 'FROM %s\nRUN echo newer >/usr/lib/media-center/system-version\nLABEL org.opencontainers.image.version=newer\n' \
  localhost:5000/media-center:latest >"$room/Containerfile"
podman build --quiet --tls-verify=false --tag localhost:5000/media-center:newer "$room"
podman push --quiet --tls-verify=false localhost:5000/media-center:newer localhost:5000/media-center:latest

say "Start from the disk"
# The installed system is as people get it, without a way in. So the virtual machine gives it one more unit, as
# https://systemd.io/CREDENTIALS describes, and that one says over the serial line how it is. It writes there
# late, because the login there hangs up on whoever had it before. The first start makes its changes for this
# computer, the second gets the update, and the third is the new system.
cat >"$room/inside" <<'END'
exec >/run/told 2>&1
start=$(($(cat /var/lib/check-starts 2>/dev/null || echo 0) + 1))
echo "$start" >/var/lib/check-starts
for second in $(seq 120); do
  test -s "/home/player/.local/share/Media Center/library/core.endpoint.json" && echo MEDIA CENTER IS OPEN && break
  sleep 2
done
for second in $(seq 120); do
  systemctl list-jobs --no-legend | grep -q . || break
  sleep 2
done
cat /usr/lib/media-center/system-version
if [ "$start" = 2 ]; then
  printf '[[registry]]\nlocation = "10.0.2.2:5000"\ninsecure = true\n' >/etc/containers/registries.conf.d/check.conf
  systemctl start media-center-update.service
  journalctl -b --no-pager -u media-center-update.service | tail -20
fi
systemctl get-default
findmnt -no SOURCE,FSTYPE,OPTIONS /sysroot
cat /proc/cmdline
bootc status
journalctl -b --no-pager -u bazzite-hardware-setup.service -u bootloader-update.service | tail -40
bootupctl status
tail -n 30 /var/log/anaconda/ks-script-*.log
efibootmgr -v
mokutil --sb-state
mokutil --list-new | head -5
ostree config --repo=/ostree/repo get sysroot.bootloader
ls -lR /boot/loader /boot/loader/ /boot/efi/EFI
cat /boot/loader/entries/*.conf
for file in $(find /boot/grub2 /boot/efi -name "*.cfg" -o -name grubenv); do echo "-- $file"; cat "$file"; done
journalctl -b --no-pager -u "greenboot*" | tail -60
systemctl list-units --all --no-pager | grep -iE "grub|greenboot|boot-"
systemctl --failed --no-pager
journalctl -b --no-pager -p err | grep -v "resolve group" | tail -30
journalctl -b --no-pager | grep -i avc: | tail -20
echo "THAT IS ALL $start"
sleep 5
cat /run/told >/dev/ttyS0
sleep 5
[ "$start" = 3 ] || systemctl reboot
END
printf '[Service]\nExecStart=/bin/sh -c "echo %s | base64 -d | sh"\n' "$(base64 -w0 "$room/inside")" >"$room/check.service"
printf 'io.systemd.credential.binary:systemd.extra-unit.check.service=%s' "$(base64 -w0 "$room/check.service")" >"$room/credential"
start -smbios "type=11,path=$room/credential"
for number in 1 2 3; do
  for _ in {1..160}; do
    ! grep -aq "THAT IS ALL $number" "$room/serial.log" || break
    sleep 3
  done
  picture "installed-$number"
  if ! grep -aq "THAT IS ALL $number" "$room/serial.log"; then
    picture failed
    look_at_disk || true
    fail "Start $number of the installed system did not get far enough"
  fi
  echo "-- Start $number"
  tr -d '\033\r' <"$room/serial.log" | sed -n "/^MEDIA CENTER IS OPEN/,/^THAT IS ALL/{p}" | awk -v n="$number" '/^MEDIA CENTER IS OPEN/{i++} i==n'
  [[ "$(grep -ac "MEDIA CENTER IS OPEN" "$room/serial.log")" == "$number" ]] || fail "Start $number did not open Media Center"
done
grep -aqx "newer.*" <(tr -d '\r' <"$room/serial.log") || fail "The update is not there after a restart"
! grep -aq "service.*loaded failed" "$room/serial.log" || fail "Something did not start on the installed system"
say "Everything works"
