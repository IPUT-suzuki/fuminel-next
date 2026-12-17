#!/usr/bin/env bash
# Web 版を dist/ に作る。
# rustup の wasm32-unknown-unknown と、Cargo.lock の wasm-bindgen と同じ版の wasm-bindgen-cli が要る。
set -euo pipefail
cd "$(dirname "$0")/../.."
target="${CARGO_TARGET_DIR:-target}"
# 既定は LTO をかけない fast（手元と試験用）。配信と速さの測定は PROFILE=release を付ける
profile="${PROFILE:-fast}"
built="$target/wasm32-unknown-unknown/$profile"
# 裏の処理は、画面と機能の指定が混ざって大きくならないよう、別に組む
cargo build --profile "$profile" --locked --target wasm32-unknown-unknown -p web
cargo build --profile "$profile" --locked --target wasm32-unknown-unknown -p platform-web --bin storage-worker
# プログラムは、版の番号のフォルダ（dist/v/<番号>/）に置く。1回の読み込みは1つのフォルダの中で済み、入れ替えの途中でも
# 新旧が混ざらない。番号はフォルダの全部のファイルの名前と中身から作るので、中身が同じなら番号も同じになる（#84）
rm -rf dist && mkdir -p dist/fonts dist/stage
for name in web storage-worker; do
  wasm-bindgen --target web --no-typescript --out-dir dist/stage "$built/$name.wasm"
done
for file in crates/web/www/*; do
  case "$(basename "$file")" in index.html | boot.js) ;; *) cp "$file" dist/stage/ ;; esac
done
cp crates/platform-web/web/worker.js crates/fonts/web/fonts.js dist/stage/
split=assets/fonts/noto-serif-jp/split
cp "$split"/*.otf dist/fonts/
# 見た目ごとの書体。文言用だけ、選んだ見た目の分を先に読めるよう、「見た目: ファイル名」の表を書き込む
cp assets/fonts/looks/*.ttf dist/fonts/
looks=$(awk '$2 == "ui" { printf "%s\"%s\":\"%s\"", sep, $1, $3; sep = "," } BEGIN { printf "{" } END { printf "}" }' assets/fonts/looks/files.txt)
# プログラムを待たずに核を読み始められるよう、核の名前を書き込む
sed -i "s/CORE_FONT/$(head -n 1 "$split/files.txt")/" dist/stage/main.js
sed -i "s/LOOK_FONTS/$looks/" dist/stage/main.js
version=$(cd dist/stage && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -c1-16)
mkdir dist/v && mv dist/stage "dist/v/$version"
# 入口は、版の番号を持つ。毎回確かめて読まれる
# boot.js は、中身が変わったときだけアドレスの ?v= が変わるので、2回目からは通信せずに控えから読まれる（#128）
boot=$(sha256sum crates/web/www/boot.js | cut -c1-16)
cp crates/web/www/boot.js dist/
sed -e "s/BUILD_VERSION/$version/g" -e "s/BOOT_VERSION/$boot/g" crates/web/www/index.html > dist/index.html
