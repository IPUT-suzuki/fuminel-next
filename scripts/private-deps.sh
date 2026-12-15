#!/usr/bin/env bash
# 非公開の写し（fuminel-gpui・fuminel-jlreq）を、読み取り専用の鍵で取れるようにする。
# CI と Dockerfile から使う。手元の開発では要らない。
# 環境変数 FUMINEL_GPUI_DEPLOY_KEY・FUMINEL_JLREQ_DEPLOY_KEY に、秘密鍵か、それを base64 にしたものを渡す。
set -euo pipefail
umask 077
mkdir -p ~/.ssh
curl -fsS https://api.github.com/meta | jq -r '.ssh_keys[] | "github.com \(.)"' > ~/.ssh/known_hosts

add() {
  local repo=$1 key=$2
  [ -n "$key" ] || { echo "$repo の鍵がない" >&2; exit 1; }
  case "$key" in
    -----BEGIN*) printf '%s\n' "$key" ;;
    *) printf '%s' "$key" | base64 -d ;;
  esac > ~/.ssh/"$repo"
  cat >> ~/.ssh/config <<CONFIG
Host $repo
  HostName github.com
  HostKeyAlias github.com
  User git
  IdentityFile ~/.ssh/$repo
  IdentitiesOnly yes
CONFIG
  git config --global url."ssh://git@$repo/IPUT-suzuki/$repo".insteadOf "https://github.com/IPUT-suzuki/$repo"
}
add fuminel-gpui "${FUMINEL_GPUI_DEPLOY_KEY:-}"
add fuminel-jlreq "${FUMINEL_JLREQ_DEPLOY_KEY:-}"
