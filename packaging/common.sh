# Read by the other scripts here.
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

fetch() { # URL, SHA-256: into target/package/downloads
    file="target/package/downloads/${1##*/}"
    mkdir -p target/package/downloads
    [ -f "$file" ] || curl --fail --remove-on-error --silent --show-error --location --output "$file" "$1"
    echo "$2  $file" | sha256sum --check --quiet
}
