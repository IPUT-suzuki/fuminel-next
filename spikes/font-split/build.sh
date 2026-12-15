#!/usr/bin/env bash
# 試作の Web 版を dist/font-split/ に作る。rustup の wasm32-unknown-unknown と wasm-bindgen-cli が要る。
# 先に tools/fonts で分けたフォント（out/default と out/samefamily）を作っておく。
set -euo pipefail
cd "$(dirname "$0")/../.."
target="${CARGO_TARGET_DIR:-target}"
fonts=tools/fonts/out
cargo build --release --target wasm32-unknown-unknown -p font-split -j "${JOBS:-3}"
out=dist/font-split
rm -rf "$out" && mkdir -p "$out/split" "$out/same"
wasm-bindgen --target web --out-dir "$out" "$target/wasm32-unknown-unknown/release/font_split.wasm"
cp spikes/font-split/www/index.html assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf "$out/"
cp "$fonts"/default/{core-layout.otf,part-*.otf,manifest.json} "$out/split/"
cp "$fonts"/samefamily/{core-layout.otf,part-*.otf,manifest.json} "$out/same/"
