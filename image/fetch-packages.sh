#!/bin/sh
# Fetches into the directory given the packages that the image for PCs takes newer than the
# snapshot of mkosi.conf, each for a fault that the player would meet before the next
# snapshot, checked against their SHA-256 sums.
set -eu

directory=$1

# A newer snapshot may have them: then they leave this file, and with the last one the file.
made_for=2026/12/20
snapshot=$(sed --quiet 's/^Snapshot=//p' "$(dirname "$(realpath "$0")")/mkosi.conf")
if [ "$snapshot" != "$made_for" ]; then
    echo "the packages are newer than those of $made_for, and the snapshot is $snapshot" >&2
    exit 1
fi

cd "$directory"
# libnvme 1.17 loses each NVMe disk that has an EUI-64: udisks2 gives it no drive, and the
# installer does not offer it.
curl --fail --silent --show-error --location --proto '=https' --retry 8 --remote-name \
    https://archive.archlinux.org/packages/l/libnvme/libnvme-1.17.1-1-x86_64.pkg.tar.zst
sha256sum --check --quiet --strict <<'SUMS'
3549edd8505294bff588f07c99de634bbcde5b0c2ad92737c5532d0cbb550167  libnvme-1.17.1-1-x86_64.pkg.tar.zst
SUMS
