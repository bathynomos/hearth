#!/bin/sh
# Stands in for Proton's launch script: the environment it prepares, the
# libraries it copies there at every start, and the program it runs. Here a
# program is a shell script whose first line is `MZ=`.
set -eu
verb=$1
shift
prefix=$STEAM_COMPAT_DATA_PATH/pfx
case $verb in
waitforexitandrun)
    if [ ! -d "$prefix" ]; then
        mkdir -p "$prefix/drive_c/windows" "$prefix/drive_c/vrclient" "$prefix/drive_c/users"
        if [ -e "$BATHYNOMOS_TEST_LOG.slow" ]; then echo $$ > "$BATHYNOMOS_TEST_LOG.slow"; fi
        for file in user system; do
            printf 'WINE REGISTRY Version 2\n\n#arch=win64\n' > "$prefix/$file.reg"
        done
        head -c "${BATHYNOMOS_TEST_ENVIRONMENT:-0}" /dev/zero > "$prefix/library"
        echo prepared >> "$BATHYNOMOS_TEST_LOG"
        while [ -e "$BATHYNOMOS_TEST_LOG.slow" ]; do sleep 0.02; done
    fi
    echo library > "$prefix/drive_c/windows/library.dll"
    if [ "$1" = reg ]; then
        tail -n +2 "$3" >> "$prefix/system.reg"
        exit
    fi
    ;;
runinprefix)
    [ -d "$prefix" ]
    printf '%s%s\n' "${WAYLAND_DISPLAY:+on $WAYLAND_DISPLAY: }" "$*" >> "$BATHYNOMOS_TEST_LOG"
    if [ "$1" = reg ]; then exit; fi
    if [ "$1" = msiexec ]; then shift 2; fi
    program=$(printf %s "${1#Z:}" | tr '\\' /)
    shift
    set -- "$program" "$@"
    ;;
esac
[ ! -e "$BATHYNOMOS_TEST_LOG.broken" ]
SERVER=/tmp/.wine-$(id -u)/$(printf 'server-%s-%x' $(stat --format='%D %i' "$prefix"))
export SERVER prefix
mkdir -p "$SERVER"
rm -f "$SERVER/socket"
: > "$SERVER/socket"
echo $$ > "$SERVER/programs"
exec sh "$@"
