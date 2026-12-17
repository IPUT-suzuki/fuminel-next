#!/usr/bin/env bash
# 試作（#239）：今ある試験を、1つの環境で名前を指定して1つずつ流し、結果を <フォルダ>/results.txt にまとめる。
# 使い方：bash crates/web/check/env/spike.sh <safari|android> <フォルダ>
set -uo pipefail
cd "$(dirname "$0")/../../../.."
env=$1 out=$2
mkdir -p "$out"
export CHECK_ENV=$env CI=1
failed=0 count=0
run() {
  local dir=$1 name=$2 log
  count=$((count + 1))
  log="$out/$count-$(basename "$(dirname "$dir")").log"
  # macOS には timeout が無いので、時間の上限は workflow の timeout-minutes に任せる
  if (cd "$dir" && node check.mjs "$name") > "$log" 2>&1; then
    echo "成功　$count　$dir　$name" | tee -a "$out/results.txt"
  else
    echo "失敗　$count　$dir　$name" | tee -a "$out/results.txt"
    tail -30 "$log"
    failed=1
  fi
  # Safari は1台に1つしか session を持てない。終わったプロセスが閉じなかった session を片付ける
  if [ "$env" = safari ]; then pkill -x Safari; pkill -x safaridriver; sleep 2; fi
}
if [ "$env" = android ]; then
  adb devices
  adb shell getprop ro.build.version.release
  adb shell dumpsys package com.android.chrome | grep -m1 versionName | tee "$out/chrome-version.txt"
  run crates/web/check 'スマホ：本文を押すと、いつもキーボードを出す'
  run crates/web/check '変換の途中と確定で文字が消えず'
  run crates/web/check 'Android：押すと、今までどおり'
fi
if [ "$env" = safari ]; then
  node crates/web/check/env/diag-safari.mjs > "$out/diag-safari.log" 2>&1
  cat "$out/diag-safari.log"
  pkill -x Safari; pkill -x safaridriver; sleep 2
fi
run crates/web/check '矢印は書く向きに合わせて動く'
run crates/web/check '文字・改行・削除・切り取り・貼り付け・元に戻す・やり直す'
run crates/platform-web/check '打ち続けていても、2秒ごとに保存する'
run crates/platform-web/check '打つのをやめて0.5秒で保存し、閉じて開き直しても残る'
exit $failed
