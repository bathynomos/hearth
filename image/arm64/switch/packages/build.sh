#!/bin/sh
# Builds the packages that the image of the Switch takes in place of Arch Linux ARM's: the
# kernel, Mesa, and the firmware (ADR 0069). Called by `cargo xtask image` with a new
# directory to work in and the one for the packages: build.sh <work> <output>
set -eu

here=$(dirname "$(realpath "$0")")
work=$(realpath "$1")
output=$(realpath "$2")

# makepkg refuses to run as root, which a container builds as.
as_builder=
if [ "$(id --user)" = 0 ]; then
    chown nobody "$output"
    as_builder='runuser --user nobody --'
fi
for package in firmware linux mesa; do
    cp --recursive "$here/$package" "$work/$package"
    [ -z "$as_builder" ] || chown --recursive nobody "$work/$package"
    cd "$work/$package"
    # shellcheck disable=SC2086 # One word per argument, or none.
    $as_builder env MAKEFLAGS="--jobs=$(nproc)" PKGDEST="$output" makepkg --nodeps --noconfirm
    cd "$work"
    rm --recursive "$package"
done
