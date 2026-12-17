#!/usr/bin/env bash
# ブラウザの試験を、まっさらな機械で組み立てから回す。CI で使う。
# 使い方：./scripts/browser/run.sh [--build | --test] [--shard=1/3] web platform-web
# --build は組み立てるだけ、--test は組み立て済みのものを試すだけ。--shard は、何台かに分けるときの自分の番。
# CHECK_ENV で、試験を動かす環境を選ぶ（既定は chromium）。
# 組み立てには rustup の wasm32-unknown-unknown、試験には node と pnpm が要る。Chromium と wasm-bindgen は、無ければ取る。
set -euo pipefail
cd "$(dirname "$0")/../.."

build=1 test=1 shard=1/1
while [[ ${1:-} == --* ]]; do
  case $1 in
    --build) test= ;;
    --test) build= ;;
    --shard=*) shard=${1#--shard=} ;;
    *) echo "知らない指定：$1" >&2; exit 2 ;;
  esac
  shift
done

if [ -n "$build" ]; then
  version=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
  if [ "$(wasm-bindgen --version 2>/dev/null)" != "wasm-bindgen $version" ]; then
    # 取る場所と SHA-256 は Dockerfile と同じ
    url=$(grep -o 'https://[^ ]*wasm-bindgen-[^ ]*\.tar\.gz' Dockerfile)
    sum=$(grep -B1 "$url" Dockerfile | grep -o 'sha256:[0-9a-f]*' | cut -d: -f2)
    [[ $url == */$version/* ]] || { echo "Dockerfile の wasm-bindgen が、Cargo.lock の $version と違う" >&2; exit 1; }
    bin=$(mktemp -d)
    curl -fsSL --retry 3 "$url" -o "$bin/wasm-bindgen.tar.gz"
    echo "$sum  $bin/wasm-bindgen.tar.gz" | sha256sum --check --quiet
    tar -xzf "$bin/wasm-bindgen.tar.gz" -C "$bin" --strip-components=1 --wildcards '*/wasm-bindgen'
    export PATH="$bin:$PATH"
  fi
fi

# LTO をかけない。check.sh が組んだものを使い回せる
export PROFILE=fast
checks=()
for name in "$@"; do
  case $name in
    web) [ -z "$build" ] || ./crates/web/build.sh ;;
    platform-web) [ -z "$build" ] || ./crates/platform-web/check/build.sh ;;
    *) echo "知らない試験：$name" >&2; exit 2 ;;
  esac
  [ -z "$test" ] || pnpm --dir "crates/$name/check" install --frozen-lockfile
  checks+=("crates/$name/check/check.mjs")
done
[ -n "$test" ] || exit 0
# Chromium を取るのは、Chromium で試すときだけ
[ "${CHECK_ENV:-chromium}" != chromium ] || pnpm --dir "crates/$1/check" exec playwright install --no-shell chromium
# 待つ時間の長い試験が多いので、CPU の数より1つ多く動かす
# macOS には nproc が無い
cpus=$(nproc 2>/dev/null || sysctl -n hw.ncpu)
node scripts/browser/parallel.mjs "--shard=$shard" $((cpus + 1)) "${checks[@]}"
