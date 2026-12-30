#!/bin/sh
# Makes the .msi in target/package, from the programs that were built for x86_64-pc-windows-gnu.
# Needs pandoc, curl, wixl and the MinGW-w64 of the build.
set -eu
cd "$(dirname "$0")/.."
. packaging/common.sh
packaging/documents.sh windows
wixl --arch x64 --define version="$version" --define documents=target/package/documents \
    --define programs="${PROGRAMS:-target/x86_64-pc-windows-gnu/release}" \
    --output "target/package/modality-emulator-$version-x64.msi" packaging/modality-emulator.wxs
