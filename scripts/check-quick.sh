#!/usr/bin/env bash
# 2分以内で終わる軽い検査。Stop hook（.claude/hooks/on-stop.sh）が、作業のたびに回す。
# 回すもの：整形、変えた crate の lint と試験、変えた道具の試験。
# 重い組み立て（gpui・wasm の crate）と画面の試験は入れない。CI（scripts/check.sh、ブラウザの試験）に任せる。
# 変えた場所は、origin/dev との共通の祖先からの差分（commit 済みも、未 commit も、まだ追加していないファイルも）で決める。
# 途中の段が落ちても最後まで続け、最後に落ちた段の一覧を出す。落ちたものがあれば終了コード 1。
# 上限は CHECK_QUICK_BUDGET 秒（既定 110）。越えた段は打ち切って「時間切れ」と出し、落ちたとは数えない。
# 重い処理ではないので、heavy.sh では包まない。VM の共有のため、cargo は nice -n 10 で回す。
set -uo pipefail
cd "$(dirname "$0")/.."

budget=${CHECK_QUICK_BUDGET:-110}
start=$SECONDS
failed=()
skipped=()

# 段を1つ動かす。落ちたら名前を覚えて次へ進む。上限が来たら、その段を切って以降を飛ばす
step() {
	local name="$1" left rc
	shift
	left=$((budget - (SECONDS - start)))
	if [ "$left" -le 0 ]; then
		echo "== ${name}: 上限（${budget}秒）に達したので飛ばす"
		skipped+=("${name}")
		return
	fi
	echo "== ${name}"
	timeout -k 5 "$left" "$@"
	rc=$?
	if [ "$rc" -eq 124 ] || [ "$rc" -eq 137 ]; then
		echo "-- ${name}: 上限（${budget}秒）で打ち切った"
		skipped+=("${name}")
	elif [ "$rc" -ne 0 ]; then
		failed+=("${name}")
	fi
}

# crate の名前が、軽く組めるか。gpui か wasm-bindgen 系を、使う側の crate も含めて持たないもの。
# [target.*wasm*] の依存は、ネイティブでは組まないので数えない。--all-targets で組む dev-dependencies は数える
light() {
	local seen=" " todo=("$1") c toml dep body
	# web は依存がすべて wasm 側にあり、ネイティブでは何も組まない。本物の組み立てと検査は CI（wasm32）が見る
	[ "$1" = web ] && return 1
	while [ "${#todo[@]}" -gt 0 ]; do
		c=${todo[${#todo[@]} - 1]}
		unset "todo[$((${#todo[@]} - 1))]"
		case "$seen" in *" $c "*) continue ;; esac
		seen+="$c "
		toml=crates/$c/Cargo.toml
		[ -f "$toml" ] || return 1
		body=$(awk '/^\[/ { skip = ($0 ~ /^\[target\..*wasm/) } !skip' "$toml")
		if grep -Eq '^(gpui|gpui-base|gpui_platform|wasm-bindgen|web-sys|js-sys)\b' <<<"$body"; then
			return 1
		fi
		for dep in $(grep -o 'path = "\.\./[^"/]*"' <<<"$body" | sed 's/path = "\.\.\///; s/"//'); do
			todo+=("$dep")
		done
	done
	return 0
}

# origin/dev が無いときは HEAD からの差分だけ見る
base=$(git merge-base HEAD origin/dev 2>/dev/null || echo HEAD)
files=$({
	git diff --name-only "$base"
	git ls-files --others --exclude-standard
} | sort -u)

# 変えた crate（軽いものだけ。重いものは名前だけ出して CI に任せる）
crates=()
heavy=()
all_light() {
	local d
	for d in crates/*/; do
		d=${d#crates/}
		d=${d%/}
		light "$d" && crates+=("$d")
	done
}
if grep -Eq '^(Cargo\.toml|Cargo\.lock|rust-toolchain\.toml)$' <<<"$files"; then
	# 全体の設定が変わったときは、軽い crate を全部見る
	all_light
else
	for c in $(grep -o '^crates/[^/]*' <<<"$files" | sed 's|crates/||' | sort -u); do
		[ -f "crates/$c/Cargo.toml" ] || continue
		if light "$c"; then crates+=("$c"); else heavy+=("$c"); fi
	done
fi

echo "変えた crate（軽い）：${crates[*]:-なし}"
[ "${#heavy[@]}" -eq 0 ] || echo "CI に任せる crate（重い）：${heavy[*]}"

step "整形（cargo fmt）" nice -n 10 cargo fmt --all --check
for c in "${crates[@]}"; do
	step "lint（clippy -p ${c}）" nice -n 10 cargo clippy -p "$c" --all-targets --locked -- -D warnings
	step "試験（nextest -p ${c}）" nice -n 10 cargo nextest run -p "$c" --locked --no-fail-fast
	step "試験（doctest -p ${c}）" nice -n 10 cargo test --doc -p "$c" --locked
done
# 画面の試験を選ぶ道具の試験。道具を変えたときだけ
if grep -Eq '^scripts/(browser/|changed\.mjs)' <<<"$files"; then
	step "道具の試験（node --test）" node --test scripts/browser/areas.test.mjs scripts/browser/balance.test.mjs scripts/browser/suite.test.mjs scripts/browser/env/webdriver.test.mjs
fi

echo
echo "check-quick: $((SECONDS - start))秒"
if [ "${#skipped[@]}" -gt 0 ]; then
	echo "check-quick: 時間切れで見ていない段（CI で見る）:"
	for name in "${skipped[@]}"; do
		echo "  - ${name}"
	done
fi
if [ "${#failed[@]}" -eq 0 ]; then
	echo "check-quick: 通りました"
	exit 0
fi
echo "check-quick: 次の段が失敗しました:"
for name in "${failed[@]}"; do
	echo "  - ${name}"
done
exit 1
