#!/usr/bin/env bash
# 整形・lint・単体試験・Web 版のビルド。CI と同じものを手元で回す。
# 引数は cargo test に渡す。--no-run なら、試験を組み立てるだけで動かさない。
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --locked --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace --locked "$@"
# 画面の試験の領域と、変えたファイルから回すものを決める処理
node --test scripts/browser/areas.test.mjs
# ブラウザの試験の道具（環境を選ぶ層、対象外の数え方）
node --test scripts/browser/suite.test.mjs scripts/browser/env/webdriver.test.mjs
# ブラウザの試験（scripts/browser/run.sh）が使うものと同じ設定で組む。CI では、別の機械が組むときに飛ばす
[ -z "${SKIP_WEB:-}" ] || exit 0
cargo build --profile fast -p web --locked --target wasm32-unknown-unknown
cargo build --profile fast -p platform-web --bin storage-worker --example harness --locked --target wasm32-unknown-unknown
