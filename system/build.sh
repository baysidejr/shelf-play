#!/usr/bin/env bash
# Turns the base system into ours. The Containerfile runs this inside it.
set -xeuo pipefail

cp -R --no-preserve=ownership /from/system/files/. /
chmod 0755 /usr/libexec/media-center/*
mkdir -p /usr/lib/media-center
cp -R --no-preserve=ownership /from/programs/. /usr/lib/media-center/

# What the window of the stores is made of.
rpm -q webkit2gtk4.1 || dnf5 -y install --setopt=install_weak_deps=False webkit2gtk4.1
# Plays films. What plays discs is a package of its own.
rpm -q vlc || dnf5 -y install --setopt=install_weak_deps=False vlc vlc-plugins-extra
ls /usr/lib64/vlc/plugins/access/{libdvdnav,liblibbluray}_plugin.so
for program in media-center media-core store-window media-center-setup; do
  missing="$(ldd "/usr/lib/media-center/$program" | grep "not found" || true)"
  [[ -z "$missing" ]] || { echo "$program needs: $missing" >&2; exit 1; }
done
for program in gamescope cage jq skopeo umu-run nmcli bluetoothctl pactl udisksctl lsblk vlc \
  flatpak rpmkeys rpm2cpio cpio; do
  command -v "$program"
done

# Gets the games of a GOG account. It is a program of its own, under the GPL:
# https://github.com/Heroic-Games-Launcher/heroic-gogdl
gogdl=/usr/lib/media-center/gogdl
curl -fsSL --retry 3 --output "$gogdl" \
  https://github.com/Heroic-Games-Launcher/heroic-gogdl/releases/download/v1.4.1/gogdl_linux_x86_64
sha256sum --check --quiet <<<"685d550ee0ccc509e368da375822a44226206ffe39c5ed1bb8967014aab3dd2c  $gogdl"
chmod 0755 "$gogdl"
# It unpacks a part of itself at home, which isn't there yet.
mkdir -p /tmp/home
export HOME=/tmp/home GOGDL_CONFIG_PATH=/tmp/gogdl
"$gogdl" --auth-config-path /tmp/gogdl.json auth --help
takes="$("$gogdl" --auth-config-path /tmp/gogdl.json repair --help)"
echo "$takes"
for option in --platform --path --support --lang --with-dlcs; do
  grep -q -- "$option" <<<"$takes" || { echo "gogdl has no $option" >&2; exit 1; }
done

# Reads the tags on cases. It is a program of its own, under the GPL: https://github.com/ZaparooProject/zaparoo-core
zaparoo=2.26.0
curl -fsSL --retry 3 --output /tmp/zaparoo.tar.gz \
  "https://github.com/ZaparooProject/zaparoo-core/releases/download/v$zaparoo/zaparoo-linux_amd64-$zaparoo.tar.gz"
sha256sum --check --quiet <<<"6307cc9d9ef9e2561cb9da54c6e5cd186979f5b0c1aa96e65129681c1e3f47ae  /tmp/zaparoo.tar.gz"
mkdir /usr/lib/media-center/zaparoo
tar -xzf /tmp/zaparoo.tar.gz --no-same-owner -C /usr/lib/media-center/zaparoo

# The remote of Windows Media Center.
systemd-hwdb update --usr
rm -f /etc/udev/hwdb.bin
remote="$(systemd-hwdb query 'evdev:name:Media Center Ed. eHome Infrared Remote Transceiver (0471:0815):')"
grep -q "KEYBOARD_KEY_800f0422=enter" <<<"$remote"
modinfo -k "$(ls /usr/lib/modules)" -F filename mceusb ir_rc6_decoder rc-loopback

# Greenboot goes back to the system before when the new one does not start. Its check of the watchdog can fail on
# a healthy computer, for example while rpm-ostree does not answer, and restarts that three times.
sed -i '/^DISABLED_HEALTHCHECKS=(/s/)/ "02_watchdog.sh")/' /etc/greenboot/greenboot.conf
grep '^DISABLED_HEALTHCHECKS=.*"02_watchdog.sh")$' /etc/greenboot/greenboot.conf

# Nobody sits at a desk here, so the base system's own first questions, its choice of a session and its
# updates through Steam make way for ours.
for unit in plasma-setup.service bazzite-autologin.service uupd.timer; do
  systemctl disable "$unit" || true
done
systemctl mask plasma-setup.service bazzite-autologin.service
# This one hands the power button to Steam.
systemctl --global disable steamos-powerbuttond.service || true
rm -f /usr/lib/systemd/user/gamescope-session-plus@ogui-steam.service.wants/steamos-powerbuttond.service
systemctl enable media-center-user.service media-center-state.service media-center-update.timer media-center-proton.timer \
  media-center-tags.service

# Nobody gets in from elsewhere until the owner allows it at the TV, and then only with a key.
systemctl disable sshd.service sshd.socket || true
[[ "$(systemctl is-enabled sshd.service)" == disabled ]] || { echo "SSH would be on for everybody" >&2; exit 1; }
ssh-keygen -q -t ed25519 -N '' -f /tmp/host-key
settings="$(sshd -T -h /tmp/host-key -C user=player,host=tv,addr=192.0.2.1)"
for line in "passwordauthentication no" "kbdinteractiveauthentication no"; do
  grep -qix "$line" <<<"$settings" || { echo "SSH lacks: $line" >&2; exit 1; }
done

# The ID stays, because programs of the base system ask for it.
sed -i \
  -e 's|^NAME=.*|NAME="Media Center"|' \
  -e "s|^PRETTY_NAME=.*|PRETTY_NAME=\"Media Center $VERSION\"|" \
  -e "s|^BOOTLOADER_NAME=.*|BOOTLOADER_NAME=\"Media Center $VERSION\"|" \
  -e 's|^DEFAULT_HOSTNAME=.*|DEFAULT_HOSTNAME="media-center"|' \
  -e 's|^HOME_URL=.*|HOME_URL="https://github.com/baysidejr/shelf-play"|' \
  -e 's|^SUPPORT_URL=.*|SUPPORT_URL="https://github.com/baysidejr/shelf-play/issues"|' \
  -e 's|^BUG_REPORT_URL=.*|BUG_REPORT_URL="https://github.com/baysidejr/shelf-play/issues"|' \
  /usr/lib/os-release
# The menu of the computer itself, where somebody picks a disk to start from, shows this one.
sed -i --follow-symlinks 's/Bazzite/Media Center/' /etc/system-release
echo "$VERSION" >/usr/lib/media-center/system-version

# The picture while the computer starts. It lives in the first part of the system that is loaded.
cp /from/icons/media-center.png /usr/share/plymouth/themes/spinner/watermark.png
kernel="$(ls /usr/lib/modules)"
[[ "$kernel" != *$'\n'* ]] || { echo "There is more than one kernel" >&2; exit 1; }
# It is a link to a folder that only an installed system has.
mkdir -p "$(realpath -m /root)"
DRACUT_NO_XATTR=1 dracut --no-hostonly --kver "$kernel" --reproducible --add "ostree fido2" \
  --force "/usr/lib/modules/$kernel/initramfs.img"
chmod 0600 "/usr/lib/modules/$kernel/initramfs.img"

rm -rf /boot/{*,.[!.]*} /var/lib/dnf
