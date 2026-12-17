#!/usr/bin/env bash
# 重い処理（組み立て、画面の試験）を、VM 全体で1つずつ通す。
# 使い方：./scripts/heavy.sh <コマンド…>
# VM 全体の鍵（既定 /tmp/fuminel-heavy.lock、HEAVY_LOCK で変えられる）を取ってからコマンドを動かし、終了コードをそのまま返す。
# 待つ間は、鍵を持つプロセスの PID・コマンド・worktree を1行出す。
# すでに鍵を持っている中（入れ子）と、CI では、待たずにそのまま動かす。
set -uo pipefail

[ $# -gt 0 ] || { echo "使い方：$0 <コマンド…>" >&2; exit 2; }
if [ -n "${CI:-}" ] || [ -n "${FUMINEL_HEAVY_HELD:-}" ]; then exec "$@"; fi

lock=${HEAVY_LOCK:-/tmp/fuminel-heavy.lock}
exec 9>>"$lock"
chmod a+rw "$lock" 2>/dev/null || true

if ! flock -n 9; then
  # 鍵を持つ側が、取ったときに自分の PID・コマンド・場所を鍵のファイルに書く。
  # 書いていない相手（flock で直に包んだ暫定の書き方）は、/proc/locks から探す
  holder=$(head -n1 "$lock" 2>/dev/null || true)
  if [ -z "$holder" ]; then
    inode=$(stat -c %i "$lock" 2>/dev/null || true)
    [ -n "$inode" ] && pid=$(awk -v i="$inode" '$2=="FLOCK" { split($6, a, ":"); if (a[3]==i) { print $5; exit } }' /proc/locks)
    if [ -n "${pid:-}" ] && [ -r "/proc/$pid/cmdline" ]; then
      holder="PID $pid $(tr '\0' ' ' < "/proc/$pid/cmdline") 場所 $(readlink "/proc/$pid/cwd" 2>/dev/null || true)"
    fi
  fi
  echo "待っている：${holder:-別の重い処理が鍵 $lock を持っている}" >&2
  flock 9
fi
printf 'PID %s %s 場所 %s\n' "$$" "$*" "$PWD" > "$lock" 2>/dev/null || true

export FUMINEL_HEAVY_HELD=1
# 子には鍵の fd を渡さない（子が増やした孫が鍵を握り続けないように）が、
# 鍵はこのシェルが持ち続ける
"$@" 9>&-
