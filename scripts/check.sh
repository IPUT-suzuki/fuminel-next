#!/usr/bin/env bash
# 整形・lint・単体試験・Web 版のビルド。CI と同じものを手元で回す。
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --locked --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace --locked
cargo build -p tategaki-web --locked --target wasm32-unknown-unknown
