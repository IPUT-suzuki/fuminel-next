#!/usr/bin/env bash
# 試作の Web 版を dist/font-split/ に作る。rustup の wasm32-unknown-unknown と wasm-bindgen-cli が要る。
set -euo pipefail
cd "$(dirname "$0")/../.."
target="${CARGO_TARGET_DIR:-target}"
serif=assets/fonts/noto-serif-jp
out=dist/font-split
cargo build --release --target wasm32-unknown-unknown -p font-split -j "${JOBS:-3}"
rm -rf "$out" && mkdir -p "$out/fonts"
wasm-bindgen --target web --out-dir "$out" "$target/wasm32-unknown-unknown/release/font_split.wasm"
cp spikes/font-split/www/* "$serif/NotoSerifJP-Regular.otf" crates/fonts/web/fonts.js "$out/"
cp "$serif"/split/*.otf "$out/fonts/"
# プログラムを待たずに核を読み始められるよう、ページに核の名前を書く
sed -i "s/CORE_FONT/$(head -n 1 "$serif/split/files.txt")/" "$out/main.js"
