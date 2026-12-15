#!/usr/bin/env bash
# 試作の Web 版を dist/ に作る。rustup の wasm32-unknown-unknown と wasm-bindgen-cli が要る。
set -euo pipefail
cd "$(dirname "$0")/../.."
target="${CARGO_TARGET_DIR:-target}"
cargo build --release --target wasm32-unknown-unknown -p tategaki-web
rm -rf dist && mkdir dist
wasm-bindgen --target web --out-dir dist "$target/wasm32-unknown-unknown/release/tategaki_web.wasm"
cp spikes/tategaki-web/www/index.html assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf dist/
