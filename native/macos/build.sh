#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
cd "$root"
cargo build --locked --release --no-default-features --features native --bin collect-metadata-engine
app="${1:-$root/dist/native/Collect Metadata.app}"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "${CARGO_TARGET_DIR:-target}/release/collect-metadata-engine" "$app/Contents/MacOS/"
cp icons/icon.icns "$app/Contents/Resources/"
cp native/macos/Info.plist "$app/Contents/"
xcrun swiftc -O -parse-as-library -target "$(uname -m)-apple-macos13.0" native/macos/*.swift -o "$app/Contents/MacOS/CollectMetadata"
codesign --force --sign - "$app/Contents/MacOS/collect-metadata-engine"
codesign --force --sign - "$app"
