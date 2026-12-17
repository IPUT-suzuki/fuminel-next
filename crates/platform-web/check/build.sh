#!/usr/bin/env bash
# ブラウザの試験で開くものを target/platform-web/ に作る。
# rustup の wasm32-unknown-unknown と、Cargo.lock の wasm-bindgen と同じ版の wasm-bindgen-cli が要る。
set -euo pipefail
cd "$(dirname "$0")/../../.."
target="${CARGO_TARGET_DIR:-target}"
# 既定は LTO をかけない fast（手元と試験用）。配信と速さの測定は PROFILE=release を付ける
profile="${PROFILE:-fast}"
out="$target/platform-web"
built="$target/wasm32-unknown-unknown/$profile"
cargo build -j "${JOBS:-3}" --profile "$profile" --target wasm32-unknown-unknown -p platform-web \
  --bin storage-worker --example harness
rm -rf "$out" && mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" "$built/storage-worker.wasm"
wasm-bindgen --target web --no-typescript --out-dir "$out" "$built/examples/harness.wasm"
cp crates/platform-web/web/worker.js crates/platform-web/check/www/* "$out/"
