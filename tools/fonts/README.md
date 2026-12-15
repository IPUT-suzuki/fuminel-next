# フォントを分ける道具

Noto Serif JP を、先に読む分（核）と、後から読む分（部品）に分ける。結果の数字と分け方の理由は #22。

## 使い方

```sh
cd tools/fonts
uv venv .venv && uv pip install --python .venv/bin/python -r requirements.txt   # 初回だけ
.venv/bin/python corpus.py                       # 青空文庫の作品を corpus/ に取る（頻度の計測用。リポジトリには入れない）
.venv/bin/python split.py --control              # out/default/ に分けたフォントを作る（1〜2分）
.venv/bin/python -m unittest -v test_split       # 分けたフォントが元と同じ輪郭・幅・詰めを持つかを確かめる
.venv/bin/python analyze.py                      # 核の選び方と、残りの分け方を比べる（out/analysis.md）
```

画面の文言のフォント（`assets/fonts/noto-sans-jp-ui/`）は `.venv/bin/python ui.py` で作る。文言に使う字だけを Noto Sans JP から抜く。字が足りないと `cargo test -p ui` が失敗するので、そのときに作り直す。

組版の結果（字形番号・位置・行）の比較と、gpui の Web 版での確認は `spikes/font-split/`。

`split.py` の主な指定：

| 指定 | 意味 |
|---|---|
| `--core jis1` | 核の漢字。`jis1`（JIS 第1水準）、`freq:N`（頻度の高い N 字）、`jis1+N`（第1水準に頻度の高い N 字を足す）、`base`（漢字なし） |
| `--parts N` | 残りを分ける数 |
| `--order code` | 残りの並べ方。`code`（符号位置）、`jis`（第2水準の区点順）、`freq`（使われる頻度順） |
| `--balance bytes` | 部品の大きさをそろえる基準。`bytes`（輪郭の大きさ）、`count`（字数） |
| `--control` | 比べる用に、核の字だけを持つ `core-only.otf` も作る |
| `--same-family` | 部品に核と同じ書体名を付ける（gpui の選び方の実験用） |

## 出力

| ファイル | 中身 |
|---|---|
| `core-layout.otf` | 核の字の輪郭と、全部の字の文字表・幅・縦書きの置き換え（GSUB）・約物の詰め（GPOS）。組版はこれだけでできる |
| `part-NN.otf` | 輪郭だけ。字形番号ごとの持ち主が1つで、重ならない |
| `manifest.json` | 字形番号 → 持ち主（核・部品の番号）の表と、各ファイルの大きさ |

字形番号は分ける前と同じ（`retain_gids`）。部品の書体名は `Noto Serif JP Part NN`。gpui は書体名から1つのファイルしか選ばないので、字形番号を見て部品の書体名を選ぶのは呼ぶ側の仕事になる。

同じ入力と同じ fonttools の版なら、出力は毎回同じバイト列になる。

## 作り方の決まり

- 輪郭のヒント（hstem など）は残す。落とすと、gpui の描画が元と1画素ずつ変わる
- サブルーチンは展開する。部品ごとに共通部分を持つより、展開して圧縮したほうが小さい
- 別々の部品の字が並んだときだけ現れる字形（ccmp の合字など）は、最後の部品に入れる
- gpui は文字表に `m` が無い書体を主の書体にしないので、部品にも `m` の字形を入れる

## 青空文庫の文章

`corpus.py` が、著作権の切れた次の作品を青空文庫（https://www.aozora.gr.jp/）から取り、ルビと注記を外して `corpus/` に置く。

| 名前 | 作品 | 図書カード |
|---|---|---|
| kokoro | 夏目漱石『こころ』 | 773 |
| wagahai | 夏目漱石『吾輩は猫である』 | 789 |
| ginga | 宮沢賢治『銀河鉄道の夜』 | 456 |
| ningen | 太宰治『人間失格』 | 301 |
| rasho | 芥川龍之介『羅生門』 | 127 |
