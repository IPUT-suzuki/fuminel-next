#!/usr/bin/env bash
# 鍵や、上げてはいけないファイルが commit に入っていないかを調べる。push の前（scripts/hooks/pre-push）と CI で使う。
# 使い方：./scripts/secrets.sh <git log に渡す範囲>…   例：origin/dev..HEAD、全部の履歴なら --all
# 途中の commit で足して、あとで消したものも見つける。見つけた値そのものは出さない。
# 誤って止まったときは、その行の終わりに gitleaks:allow と書くか、.gitleaks.toml に足す。
set -euo pipefail
[ $# -gt 0 ] || { echo "調べる範囲が要る（例：origin/dev..HEAD）" >&2; exit 2; }

version=8.30.1
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) kind=linux_x64 sum=551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb ;;
  Linux-aarch64) kind=linux_arm64 sum=e4a487ee7ccd7d3a7f7ec08657610aa3606637dab924210b3aee62570fb4b080 ;;
  Darwin-x86_64) kind=darwin_x64 sum=dfe101a4db2255fc85120ac7f3d25e4342c3c20cf749f2c20a18081af1952709 ;;
  Darwin-arm64) kind=darwin_arm64 sum=b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5 ;;
  *) echo "この機械で動く gitleaks が分からない" >&2; exit 1 ;;
esac
tool="${XDG_CACHE_HOME:-$HOME/.cache}/fuminel/gitleaks-$version"
if [ ! -x "$tool" ]; then
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  curl -fsSL --retry 3 "https://github.com/gitleaks/gitleaks/releases/download/v$version/gitleaks_${version}_$kind.tar.gz" -o "$work/gitleaks.tar.gz"
  got=$( (sha256sum "$work/gitleaks.tar.gz" 2>/dev/null || shasum -a 256 "$work/gitleaks.tar.gz") | cut -d' ' -f1)
  [ "$got" = "$sum" ] || { echo "gitleaks の中身が、決めたものと違う" >&2; exit 1; }
  tar -xzf "$work/gitleaks.tar.gz" -C "$work" gitleaks
  mkdir -p "$(dirname "$tool")" && mv "$work/gitleaks" "$tool"
fi

bad=
# 見本の .env.example だけは上げてよい
names=$(git -c core.quotePath=false log --diff-filter=ACMR --name-only --format= "$@" | sort -u |
  grep -iE '(^|/)(\.env(\.[^/]*)?|\.envrc|\.netrc|\.pgpass|id_(rsa|dsa|ecdsa|ed25519)|credentials(\.json)?|settings\.local\.json|\.DS_Store)$|\.(pem|key|p8|p12|pfx|jks|keystore|kdbx|sqlite3?|log|har)$' |
  grep -vE '(^|/)\.env\.example$' || true)
if [ -n "$names" ]; then
  printf '上げてはいけないファイルが入っている：\n%s\n' "$names" >&2
  bad=1
fi
found=$("$tool" git --no-banner --no-color --redact --verbose --log-level=error --log-opts="$*" . 2>&1) || bad=1
# 種類と場所だけを出す
grep -E '^(RuleID|File|Line|Commit):|ERR|FTL' <<< "$found" | head -40 >&2 || true
if [ -n "$bad" ]; then
  cat >&2 <<'HELP'

鍵や、上げてはいけないファイルが見つかったので止めた。
まだ上げていないなら、その commit を作り直してから push する。あとの commit で消すだけでは、履歴に残る。
もう上げてしまった鍵は、消しても見られたものとして、すぐに作り直す。
HELP
  exit 1
fi
