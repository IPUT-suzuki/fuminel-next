# 運用・公開

dev のページの置き場所、新しくなる仕組み、戻し方。サーバー（Proxmox・Coolify・Cloudflare）全体の正本は my-home リポジトリ。

## 公開先

| 環境 | アドレス | ブランチ | 出るもの | 見られる人 |
|---|---|---|---|---|
| dev | `https://fuminel-dev.mobula-labs.dev` | `dev` | 書く画面（`crates/web`） | オーナーだけ（Cloudflare Access） |

本番（`https://fuminel.mobula-labs.dev`）は旧版のリポジトリの「準備中」のページのまま。新しい版では、まだ作っていない。

## 速さを測るページ（/measure/）

dev のページの `/measure/`（`https://fuminel-dev.mobula-labs.dev/measure/`）で、20万字の作品を開く・記録を当てる・まとめ直す・暗号にする時間を、開いた端末で測る。オーナーが iPhone で開いて「測る」を押すと、結果が出る。開発機の Chromium では17秒、4倍遅くしても36秒かかった（iPhone は未測定）。結果は「結果をコピー」で文字にして、チャットに貼れる。測る処理は画面とは別の裏の処理（Worker）で動き、結果はどこにも送らない。書く画面とは別のプログラムで、`/measure/` を開いたときだけ読む。書く画面が初めて開くときに読む量は変わらない。

- 置き場所：`Dockerfile` が `spikes/crypto-bench/build.sh` で作り、`/srv/measure/` に置く。配信の決まり（`deploy/Caddyfile` の CSP など）は書く画面と同じ。Cloudflare Access でオーナーだけが開ける
- 測るときは、省電力モードを切り、充電しながら、ほかのアプリを閉じる。機種の手がかり（ユーザーエージェント、コア数）は結果に入る
- 手元で確かめる：`./spikes/crypto-bench/build.sh && cd spikes/crypto-bench && pnpm install && pnpm run bench`。Chromium で同じページを開き、全部の項目の数が出ることを確かめる。`--rates 1,4` は CDP の CPU の制限（Worker には効かない）、`--contend 4` はコアを分け合って4倍遅くする、`--photo <ファイル>` は幅390px の写真、`--url <アドレス>` は Docker の箱の Caddy を指す
- `wasm-opt` で書く画面のプログラムがどれだけ小さくなるかは、`PROFILE=release ./crates/web/build.sh` のあとに `node spikes/crypto-bench/wasm-opt.mjs` で測る。binaryen は公式の配布物を、版と SHA-256 を固定して取る
- 仮説：旧版を開いたことのある端末では、残った旧版の Service Worker が `/measure/` を横取りして、旧版の画面を出すことがある（確かめていない。新しい `/` にその Service Worker は無い）。そうなったら `/` を1度開く。`deploy/sw.js` が旧版の Service Worker を外す

## 部品の見本を見る（?parts）

5つの見た目の部品を、全部並べて見るためのもの（#217）。dev のページのアドレスの終わりに `?parts` を付けて開く（例：`https://fuminel-dev.mobula-labs.dev/?parts`）と、作品は開かず、部品の見本だけが出る。上の切り替えで見た目・明暗・角・動き・大きさ・色を替えると、下の部品がすぐ変わる。「部品ごとの差し替え」で、部品を選んで別の見た目にもできる。「窓を開く」で窓、「動かす」で保存の札の動きが見られる。

開いたときの見た目と明暗は、この端末に残した設定（`fuminel-look`、`fuminel-theme`）に従う。ここでの切り替えは端末に残さず、調整は開くたびに初期値から始まる。作品も保存も開かないので、書いた文章には触らない。付けなければ、何も読まず、何も変わらない。

## 画面の位置の値を見る（?viewport）

iPhone で画面が下へずれたとき（#130）、原因を見るためのもの。dev のページのアドレスの終わりに `?viewport` を付けて開く（例：`https://fuminel-dev.mobula-labs.dev/?viewport`）と、見えている範囲の左下（キーボードに隠れない所）に、黒地に緑の文字で値が出る。押しても邪魔にならず（`pointer-events: none`）、0.5秒ごとに書き換わる。付けなければ、何も作らず、何も動かさない。本文や題名は出さない。

| 表示 | 意味 |
|---|---|
| `offsetTop` `height` `scale` | ブラウザの `visualViewport` の値。`offsetTop` が0より大きいまま動かなければ、ブラウザが画面を動かしている。`scale` が1でなければ、指で拡大している |
| `innerHeight` `scrollY` | ページ（layout viewport）の高さと、送られている量。キーボードが出ていると、Safari では `height` だけが小さくなる |
| `canvas 上端` `高さ` | 本文を描く canvas の位置と高さ |
| `入力欄 フォーカス` `inputmode` | 変換を受ける見えない入力欄に焦点があるか。`inputmode` が `text` ならキーボードを頼んでいて、`none` なら頼んでいない |
| `画面 上端` `高さ` | 画面が使っている位置と高さ。全面なら「全面」。キーボードが出ている間は、`offsetTop` と `height` に合わせた値になる |

見るとき：キーボードを開いたまま、送る・行の上端を押す・下端を押す、を繰り返し、ずれたら画面を撮って送る。`offsetTop` が大きいのに「画面 上端」が0なら、画面は正しく全面に戻している。逆に、キーボードを閉じて `入力欄 フォーカス` が「なし」になっても `画面 上端` が戻らなければ、読み直しか、キーボードが無いと見なす処理が働いていない。

## 書けるまでの時間を見る（?times）

iPhone で、開いてから書けるまでの時間と内訳を見るためのもの（#128）。dev のページのアドレスの終わりに `?times` を付けて開く（例：`https://fuminel-dev.mobula-labs.dev/?times`）と、書けるようになったあとに、時間の表が画面の真ん中に出る。押すと消える。付けなければ、`times.js` を読まず、何も出さない（読むファイルの数も、開くまでの時間も変わらない）。`/measure/` は別のページで、起動した直後に書く画面を開いた時間は測れないので、こちらで測る。

時刻は、ページを開き始めてからのミリ秒。「差」は前の行からの差。プログラムの準備（`init()`）とフォントの読み込みは並んで進むので、終わった順に並べている。

| 行 | 時刻を取る所 |
|---|---|
| ページの受け取りが始まった・終わった | `performance.getEntriesByType('navigation')` の `responseStart`・`responseEnd` |
| 入口（boot.js）を受け取った | `boot.js` の `resource` の `responseEnd`。2回目からは控えから読むので、ページの受け取りが終わった時刻とほぼ同じ |
| 入口が動き始めた | `boot.js` の先頭（`fuminel:boot`） |
| 画面のプログラムが動き始めた | `main.js` で、静的な import を読み終えた所（`fuminel:main`）。main.js・fonts.js・web.js を読む時間が、前の行との差に入る |
| プログラムの受け取りが終わった | `web_bg.wasm` の `resource` の `responseEnd` |
| プログラムの準備が終わった | `main.js` で `init()` が終わった |
| フォントを控えに見つけた | `fonts.js` の `read` が Cache Storage に見つけた所（`fuminel:font-found`）。通信で読んだときは `-` |
| フォントを読み終えた | `main.js` で `read(核のフォント)` が終わった |
| 画面を作り始めた | `app.start` を呼ぶ前 |
| 画面の準備が終わった | `Screen::new` に入った所 |
| 作品を開けた | 初めて作品が開いた所（`on_work_changed`） |
| 書けるようになった | `app.start` に渡す `ready` が呼ばれた所 |

表の下に、「書く権利：取れた」か「書く権利：取れなかった（読むだけで開いた）」（`fuminel:read-only` の印の有無）、ブラウザの名前と版、画面の大きさ、プログラムとフォントが端末の控えから来たか、本文の字数が出る。「端末の控え」は、`transferSize` が 0（フォントは Cache Storage から読むので、通信の記録そのものが無い）のとき。通信したが小さいだけ（確かめの応答）のときは「通信」と出る。本文と題名は出さず、どこにも送らない。

印（`performance.mark`、名前は `fuminel:` で始まる）は、`?times` が無くても付ける。数が決まっていて軽い。表を作る処理は `www/times.js` で、`?times` のときだけ読む。

測るとき：もう一度測るときは、ブラウザを終わらせてから開く（表にも1行出る）。省電力モードを切り、充電しながら、ほかのアプリを閉じる。表は写真に撮って送る。

## iPhone で起きたことを記録する（?record）

iPhone だけで起きて VM で再現できない不具合（#130・#144・#163）を、同じ順と値で試験に流すためのもの（#162）。dev のページのアドレスの終わりに `?record` を付けて開く（例：`https://fuminel-dev.mobula-labs.dev/?record`）と、画面の左下に「記録をコピー」が出る。付けなければ、`record.js` を読まず、何も出さない（読むファイルの数も、開くまでの時間も変わらない）。

- 取るとき：`?record` を付けて開き、不具合が出る操作をしてから、「記録をコピー」を押してチャットに貼る。コピーが断られたら、記録を全部選んだ窓が出るので、長押しして標準の「コピー」で取る。「閉じる」で消える
- 入るもの：指（`pointer*`・`touch*`・`click`）、打鍵の名前、入力と変換の字数、入力欄のフォーカスと `inputmode` と `focus()`・`blur()` の呼び出し、見えている範囲、クリップボードの頼みと答え（断られた `error.name`、頼んだ出来事、`userActivation`、かかった時間）、ページの出来事。新しいほうから3,000件。どれも `[ミリ秒, 種類, 値…]`
- 入らないもの：本文・題名・クリップボードの中身・`error.message`。1文字のキーは「字」とだけ書き、入力は字数だけにする。どこにも送らない
- 流す：取った記録を `crates/web/check/records/` に置き、`replay.mjs` の `replay(screen, record)` で流す。`node take.mjs` は、Chromium で取った記録を作り直す（`../build.sh` のあと。速さを測るなら `PROFILE=release`）

## 新しくなる仕組み

PR を `dev` に取り込むと、Coolify が `Dockerfile` で組み立て、成功したら入れ替える。失敗したときは前の版が動き続ける。

`Dockerfile` は2段で、Rust の Web 版を作る段（`PROFILE=release ./crates/web/build.sh`）と、できたファイルを Caddy で配る段がある。配信の見出しは `deploy/Caddyfile` にある。大きいファイルは組み立てのときに brotli と gzip で縮めておく。

前の版のフォントは残さない。フォントを作り直した版に入れ替えると、前の版を開いたままの画面は、まだ読んでいない部品が 404 になり、利用者に開き直しを勧める。

### dist/ の置き方と、キャッシュ（#84）

```
dist/
  index.html        毎回確かめる。版の番号を持つのはここだけ
  boot.js           index.html が `./boot.js?v=<中身の SHA-256 の頭16文字>` で読む。2回目からは通信しない。明るさを決め、index.html が指す版の main.js を読む
  v/<番号>/         いつまでも残してよい（immutable）。main.js・web.js・web_bg.wasm・app.css・fonts.js・worker.js・storage-worker*・record.js・times.js・viewport.js・rescue.js
  fonts/            名前に中身の SHA-256 が入っている。いつまでも残してよい
```

- 番号は、`v/<番号>/` に入れる全部のファイルの名前と中身から作る SHA-256 の頭16文字（`build.sh`）。中身が同じなら番号も同じなので、フォントや文書だけの変更では、プログラムを読み直させない。核のフォントの名前は `main.js` に入るので、核を作り直すと番号も変わる
- 1回の読み込みは、index.html が指す1つのフォルダの中だけで済む。版の入れ替えの途中に開いても、新旧のプログラムは混ざらない。裏の処理（`worker.js`）のアドレスは、`main.js` が自分のアドレスから作って渡すので、同じ版のものを使う。フォントのアドレス（`/fonts/…`）は、版に関わらず同じ（端末に残したフォントを、アドレスで探しているため）
- `deploy/Caddyfile`：`/v/*` の、あるファイルだけに `public, max-age=31536000, immutable` を付ける。無いファイルの 404 は `no-store` にして、途中のキャッシュにも残さない。`index.html` と、`?v=` の無い `boot.js` は `private, no-cache`。`?v=` の付いた `boot.js` は `public, max-age=31536000, immutable`（`/boot.js` はいつもサーバーにあるので、入れ替えの途中も 404 にならない）。同じ版を2度目に開くときは、`index.html` だけを頼み、`boot.js` も `v/` のファイルも通信しない
- 前の版のフォルダは残さない。組み立てが前の版を知らなくて済み、開き直せば足りるため

#### 読み込みの途中で版が入れ替わったとき

サーバーには今の版だけがあるので、古い `index.html` が指す `v/<古い番号>/…` は 404 になる。

1. 画面を作る前にプログラムを読めなかったら（`main.js`・`web.js`・`web_bg.wasm`・`fonts.js`・`app.css`・`worker.js`・`storage-worker*`）、`boot.js` が `index.html` を、キャッシュを使わずに読み直す。版の番号が違えば、画面を開き直す。書いた文章は端末にあるので、そのまま残る
2. 番号が同じか、読み直せなければ、「読み込めませんでした。つながりを確かめて、開き直してください。」と「開き直す」を出す
3. 同じ番号へ続けて開き直さない。開き直した先の番号を `sessionStorage` の `fuminel-reopened` に残す。使えないブラウザでは、自動では開き直さず、2 を出す

すでに開いている画面は、必要なプログラムを読み終えているので、そのまま使える。裏の処理は `worker.js`・`storage-worker.js`・`storage-worker_bg.wasm` を、画面を作る前に（フォントとプログラムの準備と並べて）読んでおく。読めなかったときに 1 へ進めるためで、読んだものは Worker が通信せずに使う。

## Coolify の設定（2026-12-15）

| 項目 | 値 |
|---|---|
| プロジェクト / 環境 | `Fuminel` / `dev` |
| アプリ（uuid） | `fuminel-next-dev`（`cweolsdmcjuwoj5gaba450fz`） |
| ソース | GitHub App `mochi-coolify`（`IPUT-suzuki/fuminel-next`、ブランチ `dev`）、Auto Deploy オン |
| ポート / 確認先 | 80 / `GET http://127.0.0.1:80/healthz` |
| 組み立ての秘密 | `FUMINEL_GPUI_DEPLOY_KEY`・`FUMINEL_JLREQ_DEPLOY_KEY`（組み立てのときだけ。Use Build Secrets オン） |
| Traefik のラベル | 手で書いたもの。`http` の入口と `Host` だけで、ミドルウェアなし |

- 組み立ての秘密は、写し `fuminel-gpui`・`fuminel-jlreq` を読むだけの鍵を base64 にしたもの。作り直すときは、`ssh-keygen` で作り、公開鍵を写しのリポジトリの Deploy keys に読み取り専用で登録し、秘密鍵を `base64 -w0` にして Coolify に入れ、手元の分を消す
- ラベルにミドルウェアを書かない。名前を全アプリで共有していて、中身の違う定義が1つでも入ると、ほかのアプリが 503 になる
- Coolify の画面でドメインを変えない。ラベルが作り直される

## 組み立ての使い回し（sccache、#285）

VM の利用者全体の設定で、worktree の間で組んだ crate を使い回す。リポジトリの設定にも CI にも入れない（CI に無く、GitHub で料金が出うる設定を避けるため）。

- 入れ方：mozilla/sccache の GitHub Releases の `sccache-v<版>-x86_64-unknown-linux-musl.tar.gz` を取り、同じ場所の `.sha256` と照らしてから `~/.local/bin/sccache` に置く（今は 0.21.0）
- `~/.cargo/config.toml` に `[build]` の `rustc-wrapper = "/home/aidev/.local/bin/sccache"`
- `~/.config/sccache/config` の先頭に `basedirs = ["/home/aidev/orca/workspaces/fuminel-next"]`（#295。worktree のパスの違いを当たりの鍵から外す。0.21 の機能で、環境変数 `SCCACHE_BASEDIRS` でも同じ）。続けて `[cache.disk]` の `dir = "/home/aidev/.cache/sccache"`、`size = 64424509440`（60GiB。ディスクは 385GB 空き）
- 当たりは `sccache --show-stats`（`--zero-stats` で数え直し）。止めるときは `RUSTC_WRAPPER= cargo ...`
- 新しい worktree の最初の組み立て（目安）：`cargo test -p tategaki --no-run` 12秒 → 7秒、`PROFILE=fast ./crates/web/build.sh` は、sccache を入れる前が 91秒、入れて 73秒（#285。どちらも fast が既定になる前の数字）。fast が既定になったあとの今日の測定（#295）は、`basedirs` なし 51秒（外れ59）、あり 43秒（外れ17）
- #295 の測定（dev の fast、新しい worktree の最初の組み立て、外れ数）：`basedirs` なし 51秒・外れ59、あり 43秒・外れ17。残る17は自分の crate と gpui 系で、当たらない。試した別の方法：`--remap-path-prefix=$PWD=/w`（`RUSTFLAGS`）は引数が worktree ごとに違うので、全部が外れる（96秒・外れ288）。固定のパスへの置き換えは worktree 名を含むので同じ。そのため入れていない。`RUSTFLAGS` を変えると全部組み直しになり、ほかの設定とも混ざる
- 外れ17の理由（#309）：build script の出力（`OUT_DIR`）を `include!` する crate（`rustversion` など）の proc-macro を、sccache は保存しない（`crate-type (proc-macro)`）。worktree ごとに組み直され、ソースの名前に `<worktree>/target/...` の絶対パスが入るので、`.so` が worktree ごとに変わる（`cmp` で `.rustc` の中の16バイトだけが違った）。その `.so` は、使う crate の鍵に中身が入るので、使う crate（`inventory`、gpui 系、自分の crate まで）が連なって外れる。残る3つ（`proc_macro2`・`thiserror`・`anyhow`）は、build script が呼ぶ「試し組み」（`--emit=dep-info,metadata`）で、毎回外れるが一瞬
- 直し方：`~/.local/lib/rustc-remap/rustc`（下のシェルスクリプト）を作り、`~/.cargo/config.toml` の `[build]` に `rustc = "/home/aidev/.local/lib/rustc-remap/rustc"`。`--out-dir` の `<根>/target/` から worktree の根を求め、`--remap-path-prefix=<根>=/w` を足して本物の rustc を動かす。sccache の前（`rustc-wrapper` の側）に足すと、引数が鍵に入って全部外れる（#295 と同じ）。sccache が呼ぶ rustc の側に足すので、鍵に入らない。名前は `rustc` でなければならない（`rustc-remap` だと clippy-driver が rustc と見なさず、`cargo clippy` が「multiple input filenames」で動かない）。`-vV` や `--print` は `--out-dir` が無いのでそのまま通る。副作用：VM で組む成果物のデバッグ情報とパニックの場所に、worktree の絶対パスの代わりに `/w/...` が入る。CI と配信の組み立ては変わらない
- 測定（#309、dev、新しい worktree の最初の `PROFILE=fast ./crates/web/build.sh`）：前 43秒・外れ17（再現して、同じ17を確かめた）、後 27秒・外れ3（もう1つの worktree は 22秒・外れ6）。確かめた：`cargo clippy -p app --all-targets -- -D warnings`、`cargo test -p model`、`cargo fmt --check`
- スクリプトの中身：

  ```sh
  #!/bin/sh
  rustc=$HOME/.cargo/bin/rustc
  prev=; root=
  for a in "$@"; do
    if [ "$prev" = "--out-dir" ]; then
      case "$a" in */target/*) root=${a%%/target/*} ;; esac
    fi
    prev=$a
  done
  if [ -n "$root" ]; then exec "$rustc" "--remap-path-prefix=$root=/w" "$@"; fi
  exec "$rustc" "$@"
  ```

- 外すとき：`~/.cargo/config.toml` の `rustc = ...` の1行を消す。試すときは、VM 全体の設定に入れず、環境変数 `CARGO_BUILD_RUSTC` をそのコマンドだけに付ける
- incremental は変えない。dev の incremental は自分の crate（パスの依存）だけで、パスが worktree ごとに違うので、sccache の当たりにならない。外の crate は incremental ではなく、`CARGO_INCREMENTAL=0` でも時間は同じだった（#285 の測定で、7秒・73秒に対して 6秒・72秒。73秒は fast が既定になる前の数字）。2回目以降の組み直しは incremental のほうが速いので、そのままにする
- mold は入れない（#300）。rustc 1.100 は x86_64 Linux で既定が lld で、`~/.cargo/config.toml` に mold（`-fuse-ld=mold`）を足すと、dev の組み立てが `cargo test -p tategaki --no-run` で 4.4秒 → 5.1秒、`-p app` で 2.9秒 → 3.1秒、小さな変更の組み直しで 4.0秒 → 4.8秒と、かえって遅かった（mold 3.0.0、3回の中央値）。試したいときは mold を `~/.local` に入れて `[target.x86_64-unknown-linux-gnu]` の `rustflags` に `"-C", "link-arg=-fuse-ld=mold", "-C", "link-arg=-B<mold の bin>"` を足し、戻すときはその2行を消す。リポジトリの `.cargo/config.toml` には入れない
- `[profile.dev]` の `debug = "line-tables-only"`（`Cargo.toml`）：`-p tategaki` 3.5秒（以前 4.4秒）、`-p app` 2.6秒（2.9秒）、組み直し 3.2秒（4.0秒）。panic の場所は出る。変数の中身をデバッガで見たいときだけ `CARGO_PROFILE_DEV_DEBUG=2` で戻す

## 入口

インターネット → Cloudflare（Access でオーナーだけを通す）→ Tunnel → Traefik → アプリ。振り分けの正本は my-home の `cloudflared/ingress.json` で、旧版のときのものをそのまま使う。**Access のアプリを、DNS か振り分けより先に消さない。** 先に消すと、誰にでも見えるようになる。

## 書いた文章の置き場所

文章は、開いたブラウザの中（そのアドレスの OPFS）だけにある。サーバーには送らないので、版を入れ替えても、戻しても、サーバーの側で消えることは無い。ブラウザのサイトのデータを消すと、文章も消える。

保存の形が変わる版を出したあとで前の版に戻すと、前の版は新しい形を読めず「文章を読めませんでした」と出す。文章のファイルは消さないので、新しい版に戻せば読める。

## 旧版との関係

同じアドレスを、旧版（`IPUT-suzuki/Fuminel`）の `fuminel-dev`（`ambvocymo23hatgn7ujhjhpc`）と `fuminel-dev-api`（`jlqa1xuodeedoyqgwqajawmt`）が使っていた。2026-12-15 に、環境変数ごと Coolify から消した（オーナー決定）。旧版のリポジトリと Supabase は残っている。

旧版を開いたことのあるブラウザは、旧版の Service Worker が古い画面を出す。`deploy/sw.js` がそれを外すので、1度開けば新しい画面に替わる。ブラウザに残った旧版の原稿（IndexedDB）には触らない。

## 戻し方

- 前の版に戻す：Coolify のアプリの Rollback で前のイメージを選ぶ。そのあと必ず `git revert` の PR を `dev` に取り込み、ブランチとそろえる
- すぐ止める：Coolify で `fuminel-next-dev` を Stop する
- 旧版に戻す：Coolify のアプリを作り直す必要がある。設定は旧版のリポジトリの `docs/operations.md` にある
