#!/bin/sh
# Makes the documents that are shipped with the programs, in target/package/documents: the guide,
# the conformance statement and the licences of what is in the programs. Used by linux.sh and
# windows.sh. Needs pandoc, curl and the libraries of Cargo.lock.
set -eu
cd "$(dirname "$0")/.."
. packaging/common.sh
out=target/package/documents
mkdir -p "$out"

page() { # file, title
    [ -s "docs/$1.md" ]
    sed 's/(\([a-z-]*\)\.md\(#[^)]*\)\{0,1\})/(\1.html\2)/g' "docs/$1.md" |
        pandoc --fail-if-warnings --from gfm --to html5 --standalone --embed-resources --resource-path docs \
            --toc --toc-depth 2 --metadata pagetitle="$2" --metadata lang=en \
            --variable maxwidth=60em --output "$out/$1.html"
}
page user-guide "DICOM Modality Emulator: user guide"
page conformance-statement "DICOM Modality Emulator: DICOM conformance statement"

# fails if a library has a licence that about.toml does not accept
about=cargo-about-0.9.3-x86_64-unknown-linux-musl
fetch "https://github.com/EmbarkStudios/cargo-about/releases/download/0.9.3/$about.tar.gz" \
    3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4
tar -xzf "target/package/downloads/$about.tar.gz" -C target/package/downloads
"target/package/downloads/$about/cargo-about" generate --locked --fail \
    --config packaging/about.toml --output-file "$out/licences.html" packaging/licences.hbs
{
    echo '<h2 id="more">Fonts, compiler and code within the libraries</h2>'
    echo '<p>The programs also contain the <a href="licences-rust.html">Rust standard library</a>.'
    if [ "${1-}" = windows ]; then
        echo 'They contain the runtime of <a href="licences-mingw-w64.txt">MinGW-w64</a>, and that of'
        echo 'GCC under the GCC Runtime Library Exception.'
    fi
    echo '</p>'
    echo '<pre>'
    sed 's/&/\&amp;/g; s/</\&lt;/g' packaging/more-licences.txt
    echo '</pre>'
} >> "$out/licences.html"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$out/licences-rust.html"
if [ "${1-}" = windows ]; then
    cp /usr/share/doc/mingw-w64-common/copyright "$out/licences-mingw-w64.txt"
fi
