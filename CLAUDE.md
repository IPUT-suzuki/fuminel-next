# Fuminel（Rust 版）

日本語で長編を書く個人作家向けの小説エディタを、Rust で作り直すリポジトリ。まず Web で動かす。全体の方針と決定は #1 に書く。

今は段階3（#15）の途中。1つの作品を縦書き・横書きで書いて端末に残す画面と、5つの見た目（#217）がある。本棚・目次・設定の画面は作っている途中で、アカウントと同期の画面はまだ無い。全体の設計は `docs/design.md`、dev のページは `docs/operations.md`。

## コマンド

手元では変えた所だけを回し、全部は CI に任せる（`.claude/rules/tests.md`）。

| 目的 | コマンド |
|---|---|
| 整形 | `cargo fmt` |
| 変えた crate の試験 | `cargo nextest run -p <crate>`（1つだけなら `cargo nextest run -p <crate> <試験の名前>`）と、doctest のある crate は `cargo test --doc -p <crate>` |
| Web 版を作る（手元） | `./scripts/heavy.sh ./crates/web/build.sh`（`dist/` に出る。既定は LTO なしの fast。配信と速さの測定だけ `env PROFILE=release`） |
| 画面の試験を1つ回す | `cd crates/web/check && ../../../scripts/heavy.sh node check.mjs <試験の名前の一部>`（先に `build.sh`。初回は `pnpm install`。押す動きは `SLOW=4` でも） |
| 保存の試験を1つ回す | `cd crates/platform-web/check && ../../../scripts/heavy.sh sh -c './build.sh && node check.mjs <試験の名前の一部>'`（強制終了は `pnpm run kill 100`） |
| 1つの操作を4通り（パソコン・スマホ × 縦・横）で動かす | `node .claude/skills/verify/drive.mjs <台本> <写真のフォルダ>`（書き方は `verify` skill） |
| 画面をでたらめに操作する | `cd crates/web/check && node random.mjs <操作の数> [種]`（落ちたら `--shrink <並びのファイル>`、流し直しは `--replay`） |
| 組版の時間・画面の速さ | `cargo run --release -p tategaki --example time`・`./scripts/heavy.sh env PROFILE=release ./crates/web/build.sh && cd crates/web/check && pnpm run bench`（ほかの仕事が無いとき） |
| 暗号と同期の速さ | `./spikes/crypto-bench/build.sh && cd spikes/crypto-bench && pnpm install && pnpm run bench` |
| CI と同じものをまとめて（ふだんは使わない） | `./scripts/check.sh`・`./scripts/browser/run.sh web platform-web` |
| 鍵や `.env` を push の前に止める（clone ごとに1度） | `git config core.hooksPath scripts/hooks` |

組み立てと画面・保存の試験は重いので、`scripts/heavy.sh <コマンド>` で包む。VM 全体で1つずつ順に動き、待つ間は鍵を持つ側を1行で出す（入れ子と CI では待たない）。`flock` や `pgrep` で自分で待たない。

要るもの：Rust（版は `rust-toolchain.toml`）、`cargo-nextest`（公式の GitHub Releases から入れ、SHA-256 を照らす。CI の版は `check.yml`）、`wasm-bindgen-cli`（`Cargo.lock` の `wasm-bindgen` と同じ版）。`CARGO_TARGET_DIR` を scratch に作らない（毎回一から組むことになる）。組んだ crate は VM の sccache で worktree の間で使い回している（当たりは `sccache --show-stats`、設定は `docs/operations.md`）。

## 構成

| 場所 | 中身 |
|---|---|
| `crates/tategaki/` | 縦書き・横書きの本文を編集する中核。描画に依存しない |
| `crates/model/` | 作品の木と本文の形、変更を当てる処理。何にも依存しない |
| `crates/sync/` | 変更の記録、まとめ、端末どうしをそろえる処理 |
| `crates/crypto/` | 暗号化、鍵の受け渡し、署名、復元コード |
| `crates/app/` | 画面から呼ぶ操作と、保存の時機。画面にもブラウザにも依存しない |
| `crates/platform-web/` | ブラウザの保存（OPFS）と、書けるタブを1つに限る処理 |
| `crates/fonts/` | 本文の書体を、先に読む分と、出てきた字の分だけ後から読む分に分けて使う |
| `crates/ui/` | 画面の部品と色。文言に使う字を足したら `tools/fonts/ui.py` でフォントを作り直す |
| `crates/editor-view/` | 本文を gpui で描き、打鍵と変換を受ける部品 |
| `crates/web/` | Web 版の入口。画面を作り、端末の保存とつなぐ |
| `spikes/crypto-bench/` | 暗号と同期の速さを測る画面（dev の `/measure/`）。捨てる前提 |
| `tools/fonts/` | フォントを、先に読む分と後から読む分に分ける道具 |
| `Dockerfile`・`deploy/` | dev のページの組み立てと配信。手順は `docs/operations.md` |
| `assets/fonts/` | 同梱するフォントとライセンス |

## 開発の流れ

進め方の土台は `dev-workflow` skill。Fuminel では次のとおりにする（#282）。

1. 進行役（dev のチャット）が issue を書く。画面を変えるなら、操作と端末の表（`.claude/rules/tests.md`）も書く。PR は1つにつき1つの動き（表の数行ぶん）にし、いくつもの動きを含むなら出す前に子の issue に分ける。行の数は決めない。worker は大きさに合わせてコードを曲げず、分けたほうがよいと思ったら進行役に相談する。逆に、文書だけ・試験を定期の回へ移すだけ、のような小さい直しは、関係するものを1つの PR にまとめる
2. worker（sonnet）が実装する。手元では変えた crate と、変えた領域の試験だけを名前で回す
3. 手元で済む完了条件（速さの測定など）まで済ませて通ったら、worker は push し、進行役が draft の PR を出す。worker は CI をバックグラウンドで待ち、その間に `verify` skill で動かして写真を撮る。PR を出したあとの push は CI を初めから回し直すので、CI の失敗の直しと進行役の指示のほかは足さない
4. CI が落ちたら、落ちた試験だけを手元で回して直す。揺れた試験は回し直さない（`.claude/rules/tests.md` の「どこで回すか」）
5. 進行役は差分・写真・CI の結果を見て、dev へ入れる。main へはオーナーの了解のあとで入れる

## このプロジェクトだけの決まり

- 1つのリポジトリにまとめ、部品は crate で分ける。リポジトリを分けるのは、外部のライブラリを直した写しだけ（理由は #1）
- 直した写しは `IPUT-suzuki/fuminel-gpui` と `IPUT-suzuki/fuminel-jlreq`。どちらも作業は `fuminel` ブランチで行い、ここからは commit を固定して参照する。本家の変更を取り込みやすいよう、直すのは要る所だけにする
- 中核の crate から gpui を使わない
- 画面・入力・送り・組版・保存を変えたら、PR を dev に入れる前に `verify` skill で動かして確かめる。試験の作り方と回し方は `.claude/rules/tests.md`
- 読み上げ（アクセシビリティ）への対応は、今回の再構築では考えない（2026-12-15 オーナー決定）
- 弱点や不具合が見つかったら、その場で直さないものも issue に起票する（2026-12-15 オーナー決定）
