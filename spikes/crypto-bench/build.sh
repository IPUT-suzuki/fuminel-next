#!/usr/bin/env bash
# 暗号と同期の計測ページ（dev の `/measure/`）を、target/crypto-bench/ に作る。
# rustup の wasm32-unknown-unknown と、Cargo.lock の wasm-bindgen と同じ版の wasm-bindgen-cli が要る。
#
#   ./build.sh            全部入りを作る（target/crypto-bench/full/）
#   ./build.sh sizes      部品ごとの大きさ測定用も作る（target/crypto-bench/{base,seal,kem,dsa,recovery}/）
#   OPT_LEVEL=s ./build.sh   最適化の水準を変えて作る（既定は workspace の 3）
set -euo pipefail
cd "$(dirname "$0")/../.."
target="${CARGO_TARGET_DIR:-target}"
out="$target/crypto-bench"
if [ -n "${OPT_LEVEL:-}" ]; then export CARGO_PROFILE_RELEASE_OPT_LEVEL="$OPT_LEVEL"; fi

build() { # 名前 cargo の機能の指定…
  local name="$1"; shift
  cargo build -j "${JOBS:-3}" --release --target wasm32-unknown-unknown -p crypto-bench "$@"
  rm -rf "$out/$name" && mkdir -p "$out/$name"
  wasm-bindgen --target web --no-typescript --out-dir "$out/$name" "$target/wasm32-unknown-unknown/release/crypto_bench.wasm"
  cp spikes/crypto-bench/www/* "$out/$name/"
}

build full
if [ "${1:-}" = "sizes" ]; then
  build base --no-default-features
  for part in seal kem dsa recovery; do
    build "$part" --no-default-features --features "$part"
  done
fi
