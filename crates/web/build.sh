#!/usr/bin/env bash
# Web 版を dist/ に作る。
# rustup の wasm32-unknown-unknown と、Cargo.lock の wasm-bindgen と同じ版の wasm-bindgen-cli が要る。
set -euo pipefail
cd "$(dirname "$0")/../.."
target="${CARGO_TARGET_DIR:-target}"
built="$target/wasm32-unknown-unknown/release"
# 裏の処理は、画面と機能の指定が混ざって大きくならないよう、別に組む
cargo build --release --locked --target wasm32-unknown-unknown -p web
cargo build --release --locked --target wasm32-unknown-unknown -p platform-web --bin storage-worker
rm -rf dist && mkdir dist
for name in web storage-worker; do
  wasm-bindgen --target web --no-typescript --out-dir dist "$built/$name.wasm"
done
cp crates/web/www/* crates/platform-web/web/worker.js assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf dist/
