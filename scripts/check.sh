#!/usr/bin/env bash
# 整形・lint・単体試験・Web 版のビルド。CI と同じものを手元で回す。
<<<<<<< HEAD
# 引数は cargo nextest run と cargo test --doc に渡す。--no-run なら、試験を組み立てるだけで動かさない。
# 試験は cargo-nextest（回し直しなし）と、nextest が回さない doctest の2段。
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --locked --target wasm32-unknown-unknown -- -D warnings
cargo nextest run --workspace --locked "$@"
# doctest は組み立てだけにできない（--no-run を受け付けない）ので、--no-run のときは飛ばす
case " $* " in *" --no-run "*) ;; *) cargo test --doc --workspace --locked "$@" ;; esac
=======
# 引数は cargo test に渡す。--no-run なら、試験を組み立てるだけで動かさない。
# 途中の段が落ちても最後まで続け、落ちた段の名前を最後にまとめて出す。
set -uo pipefail
cd "$(dirname "$0")/.."

failed=()

# 段を1つ動かす。落ちたら名前を覚えて、次の段へ進む
step() {
	local name="$1"
	shift
	echo "== ${name}"
	if ! "$@"; then
		failed+=("${name}")
	fi
}

step "整形（cargo fmt）" cargo fmt --all --check
step "lint（clippy、ネイティブ）" cargo clippy --workspace --all-targets --locked -- -D warnings
step "lint（clippy、wasm32）" cargo clippy --workspace --locked --target wasm32-unknown-unknown -- -D warnings
step "試験（cargo test）" cargo test --workspace --locked --no-fail-fast "$@"
>>>>>>> origin/dev
# 画面の試験の領域と、変えたファイルから回すものを決める処理
step "画面の試験の領域（areas.test.mjs）" node --test scripts/browser/areas.test.mjs
step "ブラウザの試験の道具（環境を選ぶ層、対象外の数え方）" node --test scripts/browser/suite.test.mjs scripts/browser/env/webdriver.test.mjs
# ブラウザの試験（scripts/browser/run.sh）が使うものと同じ設定で組む。CI では、別の機械が組むときに飛ばす
if [ -z "${SKIP_WEB:-}" ]; then
	step "Web 版の組み立て（web）" cargo build --profile fast -p web --locked --target wasm32-unknown-unknown
	step "Web 版の組み立て（platform-web）" cargo build --profile fast -p platform-web --bin storage-worker --example harness --locked --target wasm32-unknown-unknown
fi

echo
if [ "${#failed[@]}" -eq 0 ]; then
	echo "check: すべて通りました"
	exit 0
fi
echo "check: 次の段が失敗しました:"
for name in "${failed[@]}"; do
	echo "  - ${name}"
done
exit 1
