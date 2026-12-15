# 分けたフォントの試験（#22）

分けたフォントを後から足しても、縦書きの字形・位置・行が変わらないかを確かめる試作。捨てる前提。フォントの作り方は `tools/fonts/README.md`。

## 試験

先に `tools/fonts` で `split.py --control` と `split.py --same-family --parts 8 --out out/samefamily` を実行し、`corpus.py` で青空文庫の本文を取っておく。

| 何を確かめるか | コマンド | 場所 |
|---|---|---|
| 元のフォントと核だけで、字形番号・位置・行・カーソル位置が同じか（縦書きと横書き） | `cargo test -p font-split --release -j 3 -- --ignored --nocapture` | `tests/layout_compare.rs` |
| 分けたフォントの中身（輪郭・表・決定性） | `cd tools/fonts && .venv/bin/python -m unittest -v test_split` | `tools/fonts/test_split.py` |
| gpui の Web 版で、後から部品を足したときの組版と絵 | `./spikes/font-split/build.sh` のあと `cd spikes/font-split && pnpm install && node check.mjs` | `check.mjs`、写真は `screenshots/` |

`layout_compare` は `#[ignore]` にしてある。分けたフォントと青空文庫の本文が要るので、workspace 全体の試験には入れない。青空文庫の本文はリポジトリに入れない。

写真：

| ファイル | 内容 |
|---|---|
| `full-canvas.png` | 元のフォントで縦書き |
| `split-0-core-only.png` | 核だけ。部品の字は仮の四角 |
| `split-1-partial.png` | 部品を一部足した途中 |
| `split-2-all-loaded.png` | 部品を全部足したあと（元と同じ位置） |
| `split-preloaded.png` | 最初の描画の前に全部足した（元と1画素も違わない） |
| `same-family-*.png` | 部品に核と同じ書体名を付けた場合 |
| `*-strip.png` | 同じ文を、gpui の標準の文字描画で出した帯 |

## プログラムの大きさの測り方

測ったのは 縦書きの試作（#44 で `crates/web` に替えて消した）の wasm（初回の読み込み量の代わり）。brotli の最大（11）で圧縮した大きさ。

```sh
# 1. 設定を変えて作る（opt-level の例）
CARGO_PROFILE_RELEASE_OPT_LEVEL=z cargo build --release --target wasm32-unknown-unknown -p web -j 3
wasm-bindgen --target web --out-dir out/ target/wasm32-unknown-unknown/release/tategaki_web.wasm
# 2. wasm-opt（binaryen version_134）。-all は付けない（付けると node で読めない wasm になった）
wasm-opt -Oz --strip-debug --strip-producers out/tategaki_web_bg.wasm -o out/opt.wasm
# 3. brotli で測る
python3 -c "import brotli,sys; d=open(sys.argv[1],'rb').read(); print(len(d), len(brotli.compress(d,quality=11,lgwin=24)))" out/opt.wasm
```

測った結果（初回に読む量はフォントの核 1.13MB をこれに足す）：

| 構成 | 生 | brotli |
|---|---:|---:|
| 現状（opt-level=3、名前あり） | 15.89MB | 4.37MB |
| opt-level=s | 13.73MB | 4.03MB |
| opt-level=z | 13.40MB | 3.87MB |
| opt-level=z ＋ wasm-opt -Oz ＋ 名前の削除 | 9.79MB | 3.68MB |
| 上に加えて、ICU の辞書を外す | 7.46MB | 2.05MB |
| 名前だけ削る | 14.11MB | 4.23MB |

効かなかったもの：`image` の機能を png・jpeg・webp・gif に絞る（4.03MB のまま）。リンク時に使われない分は、もともと消えている。

ICU の辞書を外すには、`fuminel-jlreq` の `LineSegmenter::new_auto`（`crates/jlreq/src/engine/lowering.rs`）と `WordSegmenter::new_auto`（`crates/jlreq/src/result.rs`）を `new_for_non_complex_scripts` に替える。縦書きと横書きの3,792段落で、行と位置は変わらなかった。語の範囲を返す `word_range_at` は変わり、「吾輩は猫である」が1語になった。
