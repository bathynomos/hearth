#!/usr/bin/env bash
# Puts Qt for Windows, built by the Qt Company with MSVC, in a folder that does not exist yet.
# aqtinstall 3.3.0, which the Linux jobs use, does not find the versions of Qt for Windows after
# 6.11: each compiler has a folder of its own since.
#
#     tools/qt/windows.sh <folder>
set -euo pipefail

folder=$1
version=6.12.1-0-202611180427
system=Windows-Windows_11_24H2-MSVC2022-Windows-Windows_11_24H2-X86_64
source=https://download.qt.io/online/qtsdkrepository/windows_x86/desktop/qt6_6121/qt6_6121_msvc2022_64/qt.qt6.6121.win64_msvc2022_64

mkdir "$folder"
while read -r module digest; do
    archive=$folder/$module.7z
    curl --fail --silent --show-error --location --retry 5 \
        --output "$archive" "$source/$version$module-$system.7z"
    echo "$digest  $archive" | sha256sum --check
    7z x -bd -bso0 "-o$folder" "$archive"
    rm "$archive"
done <<'MODULES'
qtbase 7e96dac9569f350c4e328be9f4a53ed18175ebfeec3e997cdd16832582ceb71e
qtdeclarative 00e0c3b59893fdb19379a50d695a795ba0264c5038c99b6f291f5b42752ebbe1
qtsvg a45551f4e5876ad1b2cd8d969967f78f5040f3c31cf9991892a3da130b8ee739
qttools 38870d9905d612d6801d2b2e0d2a1e48dc84a641f0674ee7106df3a80f820215
MODULES

# Its tools look for the rest from where they are, not where Qt was built.
printf '[Paths]\nPrefix=..\n' > "$folder/bin/qt.conf"
