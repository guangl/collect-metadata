#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
target_dir=${CARGO_TARGET_DIR:-gpui/target}
cargo build --target-dir "$target_dir" --locked --manifest-path gpui/Cargo.toml --target wasm32-unknown-unknown --profile web-release --lib
out=${GPUI_WEB_DIST:-gpui/target/web}
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" "$target_dir/wasm32-unknown-unknown/web-release/collect_metadata_gpui.wasm"
cp gpui/web/index.html gpui/web/window.css gpui/web/start.js "$out/"
mkdir -p "$out/licenses"
cp gpui/icons/LICENSE-LUCIDE "$out/licenses/Lucide.txt"
cp gpui/fonts/Noto-OFL.txt "$out/licenses/Noto-OFL.txt"
cp gpui/fonts/OFL.txt "$out/licenses/IBM-Plex-OFL.txt"
for asset in "$out/collect_metadata_gpui_bg.wasm" "$out/collect_metadata_gpui.js"; do
    gzip -9 -c "$asset" > "$asset.gz"
done
