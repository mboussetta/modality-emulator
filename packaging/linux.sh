#!/bin/sh
# Makes the .deb and the AppImage in target/package, from the programs in target/release.
# Needs pandoc, curl, dpkg-deb, mksquashfs and objdump. Build the programs in Debian 13 or older, such
# as in the image of the CI: they need the glibc of the system that built them.
set -eu
cd "$(dirname "$0")/.."
. packaging/common.sh
packaging/documents.sh
programs=${PROGRAMS:-target/release}

# Weak symbols (w) may be missing. The .deb and the guide promise this version.
glibc=2.35
newest=$(objdump -T "$programs/modality-emulator" "$programs/modality-emulator-cli" |
    grep -v ' w ' | sed -n 's/.*GLIBC_\([0-9.]*\).*/\1/p' | sort -V | tail -1)
if [ "$(printf '%s\n' "$glibc" "$newest" | sort -V | tail -1)" != "$glibc" ]; then
    echo "these programs need glibc $newest: build them on an older system" >&2
    exit 1
fi

stage=$(mktemp -d)
trap 'rm -r "$stage"' EXIT
umask 022

# the same tree for both
tree=$stage/tree
install -D --target-directory "$tree/usr/bin" \
    "$programs/modality-emulator" "$programs/modality-emulator-cli"
install -D -m 644 --target-directory "$tree/usr/share/applications" \
    packaging/modality-emulator.desktop
install -D -m 644 packaging/icon.png \
    "$tree/usr/share/icons/hicolor/256x256/apps/modality-emulator.png"
install -D -m 644 packaging/icon.svg \
    "$tree/usr/share/icons/hicolor/scalable/apps/modality-emulator.svg"
doc=$tree/usr/share/doc/modality-emulator
install -D -m 644 --target-directory "$doc" target/package/documents/user-guide.html \
    target/package/documents/conformance-statement.html target/package/documents/licences.html \
    target/package/documents/licences-rust.html
cat > "$doc/copyright" <<END
DICOM Modality Emulator. The licences of the libraries in the programs are in licences.html.

$(cat LICENSE)
END

# the window finds these libraries only when it starts, so nothing else would name them
deb=$stage/deb
cp -r "$tree" "$deb"
mkdir "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<END
Package: modality-emulator
Version: $version
Architecture: amd64
Maintainer: Mounir BOUSSETTA
Installed-Size: $(du -sk "$tree" | cut -f1)
Section: science
Priority: optional
Depends: libc6 (>= $glibc), libgcc-s1, libegl1, libgl1, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: libfontconfig1, libvulkan1, mesa-vulkan-drivers
Description: emulates DICOM imaging equipment, to test a RIS or PACS
 Behaves like CT, MR, X-ray, ultrasound, ECG and other equipment on the
 network: worklist, MPPS, storage, storage commitment, query and retrieve,
 and printing. It has an application with a window, and a command-line
 program for automated tests.
 .
 This is a test tool, not a medical device.
END
dpkg-deb --root-owner-group -Zxz --build "$deb" \
    "target/package/modality-emulator_${version}_amd64.deb"

# an AppImage is its runtime, which mounts what comes after it, and a file system
runtime=runtime-x86_64
fetch "https://github.com/AppImage/type2-runtime/releases/download/20251108/$runtime" \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
cp packaging/modality-emulator.desktop "$tree"
cp packaging/icon.png "$tree/modality-emulator.png"
ln -s modality-emulator.png "$tree/.DirIcon"
cat > "$tree/AppRun" <<'END'
#!/bin/sh
# not set when somebody has extracted the AppImage
APPDIR=${APPDIR:-$(dirname "$(readlink -f "$0")")}
if [ "${1-}" = cli ]; then
    shift
    exec "$APPDIR/usr/bin/modality-emulator-cli" "$@"
fi
exec "$APPDIR/usr/bin/modality-emulator" "$@"
END
chmod 755 "$tree/AppRun"
mksquashfs "$tree" "$stage/squashfs" -root-owned -noappend -quiet -no-progress
app=target/package/modality-emulator-$version-x86_64.AppImage
cat "target/package/downloads/$runtime" "$stage/squashfs" > "$app"
chmod 755 "$app"
