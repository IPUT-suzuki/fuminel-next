#!/usr/bin/env bash
# Claude が止まる前に、軽い検査（scripts/check-quick.sh）を回す Stop hook。
# 終了コード：0 は止まってよい、2 は検査が落ちたので stderr を読んで直しに戻る（1 は hook 自体の故障と見なされる）。
# 作業ツリーが origin/dev から変わっていなければ、何もせず 0。進行役の dev は、ここで素通りする。
# 同じ session で3回落ちたら、直らない検査で止まり続けないよう、諦めて 0。
set -uo pipefail
cd "${CLAUDE_PROJECT_DIR:-.}" || exit 0

# dev そのものと、git の外では回さない
[ "$(git branch --show-current 2>/dev/null)" = dev ] && exit 0
git rev-parse --git-dir >/dev/null 2>&1 || exit 0

# origin/dev との共通の祖先から、commit 済み・未 commit・未追加のどれも変わっていなければ素通り
base=$(git merge-base HEAD origin/dev 2>/dev/null) || exit 0
if git diff --quiet "$base" && [ -z "$(git ls-files --others --exclude-standard | head -n1)" ]; then
	exit 0
fi

# session ごとの失敗の数
session=$(cat 2>/dev/null | grep -o '"session_id" *: *"[A-Za-z0-9_-]*"' | head -n1 | sed 's/.*"\([A-Za-z0-9_-]*\)"$/\1/')
counter="$(git rev-parse --git-path "fuminel-stop-fails-${session:-none}")"
find "$(dirname "$counter")" -maxdepth 1 -name 'fuminel-stop-fails-*' -mtime +1 -delete 2>/dev/null
fails=$(cat "$counter" 2>/dev/null || echo 0)

# hook に切られる前に自分で終わる（hook の timeout は settings.json で 150 秒）
out=$(timeout -k 5 130 bash scripts/check-quick.sh 2>&1)
rc=$?
if [ "$rc" -eq 0 ] || [ "$rc" -eq 124 ]; then
	rm -f "$counter"
	exit 0
fi

fails=$((fails + 1))
if [ "$fails" -ge 3 ]; then
	rm -f "$counter"
	echo "check-quick が3回落ちたので、止めずに諦めます。CI で確かめてください。" >&2
	exit 0
fi
echo "$fails" >"$counter"
{
	echo "$out" | tail -n 60
	echo
	echo "check-quick が落ちました（${fails}回目）。上の出力を読んで直してから、もう一度止まってください。"
} >&2
exit 2
