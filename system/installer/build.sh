#!/usr/bin/env bash
# Makes the image for a USB stick: Fedora's small installer with our name, which downloads the system itself.
# So it stays under the 2 GB that GitHub allows for a file, and always installs the newest system.
# Usage: system/installer/build.sh <result.iso> [<system image> [<lines to add to the kickstart>]]
# CMDLINE is more for the kernel of the installer. Needs Podman and root.
set -euo pipefail
cd "$(dirname "$0")/../.."
result="$(realpath -m "$1")"
image="${2:-ghcr.io/baysidejr/media-center-system:latest}"
extra="${3:-/dev/null}"
fedora=45
place="https://dl.fedoraproject.org/pub/fedora/linux/releases/$fedora/Everything/x86_64/iso"
room="$(mktemp -d /var/tmp/installer.XXXXXX)"
trap 'rm -rf "$room"' EXIT

# Kept for the next time.
kept=/var/tmp/media-center-fedora
mkdir -p "$kept"
list="$(curl -fsSL --retry 3 "$place/")"
name="$(grep -o "Fedora-Everything-netinst-x86_64-[0-9.-]*\.iso" <<<"$list" | sort -V | tail -1)"
sums="$(grep -o "Fedora-Everything-[0-9.-]*-x86_64-CHECKSUM" <<<"$list" | sort -V | tail -1)"
[[ -f "$kept/$name" ]] || curl -fsSL --retry 3 --output "$kept/$name" "$place/$name"
curl -fsSL --retry 3 --output "$kept/CHECKSUM" "$place/$sums"
(cd "$kept" && grep "^SHA256 ($name)" CHECKSUM | sha256sum --check --strict)

sed "s|@IMAGE@|$image|g" system/installer/media-center.ks >"$room/media-center.ks"
cat "$extra" >>"$room/media-center.ks"
cp -R system/installer/product "$room/product"
mkdir -p "$room/product/usr/share/anaconda/pixmaps" "$room/images"
cp tools/installers/icons/media-center.png "$room/product/usr/share/anaconda/pixmaps/sidebar-logo.png"
cat >"$room/product/.buildstamp" <<END
[Main]
Product=Media Center
Version=$fedora
BugURL=https://github.com/baysidejr/shelf-play/issues
IsFinal=True
UUID=$(date +%Y%m%d%H%M).x86_64
END

# The name of the medium has "Fedora" in it too, and the installer finds itself by that, so only these words change.
podman run --rm --privileged --env CMDLINE="${CMDLINE:-}" --volume "$room:/room" --volume "$kept:/kept:ro" \
  --volume "$(dirname "$result"):/result" "registry.fedoraproject.org/fedora:$fedora" bash -euxc '
    dnf -y -q install lorax cpio xorriso
    (cd /room/product && find . | cpio --quiet -c -o | gzip -9 >/room/images/product.img)
    rm -f "/result/'"$(basename "$result")"'"
    mkksiso --ks /room/media-center.ks --add /room/images --volid MEDIA_CENTER \
      --replace "Fedora '$fedora'" "Media Center" --replace "Fedora system" "Media Center system" ${CMDLINE:+--cmdline "$CMDLINE"} \
      "/kept/'"$name"'" "/result/'"$(basename "$result")"'"'
ls -l "$result"
(($(stat --format %s "$result") < 2000000000)) || { echo "It is too large for a release" >&2; exit 1; }
