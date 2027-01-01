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
  picture failed || true
  inside 'systemctl get-default; systemctl --failed --no-pager; bootc status | grep image:
    journalctl -b --no-pager -p warning | tail -60' 2>/dev/null || true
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
    -nic user,model=virtio,hostfwd=tcp:127.0.0.1:2222-:22 \
    -display none -serial "file:$room/serial.log" -monitor "unix:$room/monitor,server,nowait" \
    -daemonize -pidfile "$room/qemu.pid" "$@"
}
as_stick() { echo "-drive if=none,id=stick,format=raw,readonly=on,file=$1 -device usb-storage,drive=stick,bootindex=0"; }
inside() {
  ssh -i "$room/key" -p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
    -o ConnectTimeout=5 root@127.0.0.1 "$@"
}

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
ssh-keygen -q -t ed25519 -N '' -f "$room/key"
cat >"$room/answers" <<END
text
lang en_US.UTF-8
keyboard us
timezone America/New_York --utc
network --bootproto=dhcp
zerombr
clearpart --all --initlabel
autopart --type=btrfs
bootloader --append="systemd.wants=sshd.service console=ttyS0 console=tty0 plymouth.ignore-serial-consoles"
%pre
mkdir -p /etc/containers/registries.conf.d
printf '[[registry]]\nlocation = "10.0.2.2:5000"\ninsecure = true\n' >/etc/containers/registries.conf.d/check.conf
%end
%post
mkdir -p -m 700 /root/.ssh
echo "$(cat "$room/key.pub")" >/root/.ssh/authorized_keys
restorecon -R /root/.ssh || true
%end
END
CMDLINE="console=tty0 console=ttyS0" system/installer/build.sh "$room/test.iso" 10.0.2.2:5000/media-center:latest "$room/answers"
# shellcheck disable=SC2046
start $(as_stick "$room/test.iso") -no-reboot
for _ in {1..90}; do
  kill -0 "$(cat "$room/qemu.pid" 2>/dev/null)" 2>/dev/null || break
  ((SECONDS % 60 > 10)) || picture installing 2>/dev/null || true
  sleep 10
done
! kill -0 "$(cat "$room/qemu.pid" 2>/dev/null)" 2>/dev/null || fail "It did not finish within 15 minutes"
rm -f "$room/qemu.pid"

say "Start from the disk"
start
for _ in {1..90}; do
  if inside 'test -s "/home/player/.local/share/Media Center/library/core.endpoint.json"' 2>/dev/null; then
    sleep 15
    picture installed
    inside 'findmnt -no SOURCE,FSTYPE,OPTIONS /sysroot; bootc status | grep "image:"; systemctl --failed --no-pager'
    say "Everything works"
    exit 0
  fi
  sleep 3
done
fail "The installed system did not open Media Center"
