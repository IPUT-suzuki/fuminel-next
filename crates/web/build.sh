#!/usr/bin/env bash
# Web 版を dist/ に作る。
# rustup の wasm32-unknown-unknown と、Cargo.lock の wasm-bindgen と同じ版の wasm-bindgen-cli が要る。
set -euo pipefail
cd "$(dirname "$0")/../.."
target="${CARGO_TARGET_DIR:-target}"
# PROFILE=fast にすると、LTO をかけずに速く組む（CI の試験用）
profile="${PROFILE:-release}"
built="$target/wasm32-unknown-unknown/$profile"
# 裏の処理は、画面と機能の指定が混ざって大きくならないよう、別に組む
cargo build --profile "$profile" --locked --target wasm32-unknown-unknown -p web
cargo build --profile "$profile" --locked --target wasm32-unknown-unknown -p platform-web --bin storage-worker
rm -rf dist && mkdir dist
for name in web storage-worker; do
  wasm-bindgen --target web --no-typescript --out-dir dist "$built/$name.wasm"
done
cp crates/web/www/* crates/platform-web/web/worker.js crates/fonts/web/fonts.js dist/
split=assets/fonts/noto-serif-jp/split
mkdir dist/fonts && cp "$split"/*.otf dist/fonts/
# プログラムを待たずに核を読み始められるよう、核の名前を書き込む
sed -i "s/CORE_FONT/$(head -n 1 "$split/files.txt")/" dist/main.js
