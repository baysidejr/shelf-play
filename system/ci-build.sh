#!/usr/bin/env bash
# Builds the system image on a CI runner, from dist/media-center-linux.tar.gz.
set -euxo pipefail
[[ -n "${CI:-}" ]] || { echo "This deletes programs that CI runners bring along" >&2; exit 1; }
cd "$(dirname "$0")/.."
rm -rf /usr/local/lib/android /usr/share/dotnet /opt/ghc /opt/hostedtoolcache /usr/share/swift
apt-get update --quiet
apt-get install --quiet --yes --no-install-recommends \
  qemu-system-x86 qemu-system-gui swtpm ovmf socat imagemagick ffmpeg dvdauthor genisoimage podman gcc-mingw-w64-x86-64-win32
mkdir programs
tar -xzf dist/media-center-linux.tar.gz -C programs --strip-components=1
podman build --build-arg "VERSION=$VERSION" --tag media-center-system --file system/Containerfile .
df -h /
