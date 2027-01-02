#!/bin/sh
# Builds what the first partition of the card holds for hekate, into <output>/card, and the
# notices of it in <output>/notices. The profile of the image takes both from there. Called by
# `cargo xtask image` with a new directory to work in, and with XTASK, the program to call for
# the notices: build.sh <work> <output>
#
# hekate starts bl31.bin, Trusted Firmware-A, then bl33.bin, U-Boot, which is that of the other
# ARM machines with the board of the Switch. Its patches are the port of
# https://github.com/mojyack/u-boot (branch t210-develop, 48d7b5b0e979), made for the first
# model, then what the other models and a start by UEFI need.
set -eu

here=$(dirname "$(realpath "$0")")
work=$(realpath "$1")
output=$(realpath "$2")

fetch() { # <address> <sha256> <file>
    curl --fail --silent --show-error --location --retry 3 --output "$3" "$1"
    echo "$2  $3" | sha256sum --check --quiet
}

"$here/../../fetch-u-boot.sh" "$work/u-boot"
cd "$work/u-boot"
git apply "$here"/patches/*.patch
make nintendo-switch_defconfig bathynomos-common.config
make --jobs "$(nproc)" u-boot-dtb.bin

cp --recursive "$here/card" "$output/card"
start=$output/card/switchroot/bathynomos
mkdir --parents "$start"
cp u-boot-dtb.bin "$start/bl33.bin"
# Trusted Firmware-A as switchroot builds it (BSD-3-Clause), from Armada, which starts
# consoles with it. Nobody has started one with a build of our own yet.
armada=8c71a6a5cefb5712406d1298152187daef892104
fetch "https://raw.githubusercontent.com/ETCHDEV/armada/$armada/devices/nintendo-switch/bl31.bin" \
    27685b5bfc5f465b561c3bef63a919eb3168823ea417f9ecdabe46174fc8e797 "$start/bl31.bin"

"$XTASK" licenses u-boot --source "$work/u-boot" --trees tegra210-nintendo \
    --machines switch --destdir "$output/notices"
# Of its sources, https://github.com/CTCaer/switch-l4t-atf (branch switch-v5-atf2.6).
notices=$output/notices/usr/share/licenses/trusted-firmware-a
mkdir --parents "$notices"
fetch https://raw.githubusercontent.com/CTCaer/switch-l4t-atf/ed2ef6bed942d06634ff2d065738542ea506c138/docs/license.rst \
    130d0c6e5159fa454b1e969fd281fa1d388819aefb203f65dd282544b5ab7ba9 "$notices/NOTICES-switch"
