#!/usr/bin/env bash
# Claude が止まる前に、軽い検査（scripts/check-quick.sh）を回す Stop hook。
# 終了コード：0 は止まってよい、2 は検査が落ちたので stderr を読んで直しに戻る（1 は hook 自体の故障と見なされる）。
# 次のときは、検査せずに 0：
#   - 作業ツリーが origin/dev から変わっていない（進行役の dev もここ）
#   - 作業ツリーがきれいで、HEAD が upstream に push 済み（CI 待ち・質問・詰まった報告など、意図した停止を止めない）
#   - この停止が、すでに hook による続きの途中（stop_hook_active。1回の停止で差し戻すのは1度まで）
#   - 同じ session で3回落ちて、すでに諦めた
# check-quick が時間切れのときは、失敗の数に入れず、1行出して 0。
set -uo pipefail
cd "${CLAUDE_PROJECT_DIR:-.}" || exit 0

input=$(cat 2>/dev/null || true)

# hook による続きの途中なら、もう差し戻さない
grep -Eq '"stop_hook_active" *: *true' <<<"$input" && exit 0

# dev そのものと、git の外では回さない
[ "$(git branch --show-current 2>/dev/null)" = dev ] && exit 0
git rev-parse --git-dir >/dev/null 2>&1 || exit 0

# origin/dev との共通の祖先から、commit 済み・未 commit・未追加のどれも変わっていなければ素通り
base=$(git merge-base HEAD origin/dev 2>/dev/null) || exit 0
untracked=$(git ls-files --others --exclude-standard | head -n1)
if git diff --quiet "$base" && [ -z "$untracked" ]; then
	exit 0
fi
# きれいで、HEAD が upstream に push 済みなら、意図した停止として通す
if git diff --quiet HEAD && [ -z "$untracked" ] && git merge-base --is-ancestor HEAD '@{u}' 2>/dev/null; then
	exit 0
fi

# session ごとの失敗の数。3回落ちたら「諦めた」と書き、同じ session の後の停止は通す
session=$(grep -o '"session_id" *: *"[A-Za-z0-9_-]*"' <<<"$input" | head -n1 | sed 's/.*"\([A-Za-z0-9_-]*\)"$/\1/')
counter="$(git rev-parse --git-path "fuminel-stop-fails-${session:-none}")"
find "$(dirname "$counter")" -maxdepth 1 -name 'fuminel-stop-fails-*' -mtime +1 -delete 2>/dev/null
fails=$(cat "$counter" 2>/dev/null || echo 0)
[ "$fails" = gaveup ] && exit 0

# hook に切られる前に自分で終わる（hook の timeout は settings.json で 150 秒）
out=$(timeout -k 5 130 bash scripts/check-quick.sh 2>&1)
rc=$?
if [ "$rc" -eq 124 ]; then
	echo "check-quick が時間切れ（CI で見る）" >&2
	exit 0
fi
if [ "$rc" -eq 0 ]; then
	rm -f "$counter"
	exit 0
fi

fails=$((fails + 1))
if [ "$fails" -ge 3 ]; then
	echo gaveup >"$counter"
	echo "check-quick が3回落ちたので、この session では諦めます。CI で確かめてください。" >&2
	exit 0
fi
echo "$fails" >"$counter"
{
	echo "$out" | tail -n 60
	echo
	echo "check-quick が落ちました（${fails}回目）。上の出力を読んで直してから、もう一度止まってください。"
} >&2
exit 2
