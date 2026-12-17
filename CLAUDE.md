# Fuminel（Rust 版）

日本語で長編を書く個人作家向けの小説エディタを、Rust で作り直すリポジトリ。まず Web で動かす。全体の方針と決定は #1 に書く。

今は段階3（#15）の途中。1つの作品を縦書き・横書きで書いて端末に残す画面と、5つの見た目（#217）がある。本棚・目次・設定の画面は作っている途中で、アカウントと同期の画面はまだ無い。全体の設計は `docs/design.md`、dev のページは `docs/operations.md`。

## コマンド

| 目的 | コマンド |
|---|---|
| まとめて確かめる（ふだんは CI に任せ、手元では変えた crate だけ） | `./scripts/check.sh` |
| ブラウザの試験を、組み立てからまとめて回す（ふだんは CI に任せる） | `./scripts/browser/run.sh web platform-web` |
| 鍵や `.env` を push の前に止める（clone ごとに1度） | `git config core.hooksPath scripts/hooks` |
| 中核の試験 | `cargo test -p tategaki` |
| 整形 | `cargo fmt` |
| 組版の時間 | `cargo run --release -p tategaki --example time` |
| Web 版を作る | `./crates/web/build.sh`（`dist/` に出る） |
| 画面をブラウザで確かめる | `cd crates/web/check && pnpm install && pnpm run check`（先に `build.sh`。写真は `pnpm run photo <フォルダ>`、時間は `pnpm run bench`） |
| 暗号と同期の速さを測る（Chromium の Worker） | `./spikes/crypto-bench/build.sh && cd spikes/crypto-bench && pnpm install && pnpm run bench`（`wasm-opt` は `node wasm-opt.mjs`） |
| 画面をでたらめに操作し続ける（短い回は CI。長い回は手元で） | `cd crates/web/check && node random.mjs <操作の数> [種]`（先に `build.sh`。落ちたら `--shrink <並びのファイル>`、流し直しは `--replay`） |
| 1つの操作を、パソコンとスマホ、縦書きと横書きで動かす | `node .claude/skills/verify/drive.mjs <台本> <写真のフォルダ>`（先に `build.sh`。書き方は `verify` skill） |
| 保存をブラウザで確かめる | `cd crates/platform-web/check && ./build.sh && pnpm install && pnpm run check`（強制終了は `pnpm run kill 100`、時間は `pnpm run time`） |

要るもの：Rust（版は `rust-toolchain.toml`）、`wasm-bindgen-cli`（`Cargo.lock` の `wasm-bindgen` と同じ版）。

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

## このプロジェクトだけの決まり

- 1つのリポジトリにまとめ、部品は crate で分ける。リポジトリを分けるのは、外部のライブラリを直した写しだけ（理由は #1）
- 直した写しは `IPUT-suzuki/fuminel-gpui` と `IPUT-suzuki/fuminel-jlreq`。どちらも作業は `fuminel` ブランチで行い、ここからは commit を固定して参照する。本家の変更を取り込みやすいよう、直すのは要る所だけにする
- 中核の crate から gpui を使わない
- 画面・入力・送り・組版・保存を変えたら、commit の前に `verify` skill で動かして確かめる。試験の作り方は `.claude/rules/tests.md`（#160）
- 読み上げ（アクセシビリティ）への対応は、今回の再構築では考えない（2026-12-15 オーナー決定）
- 弱点や不具合が見つかったら、その場で直さないものも issue に起票する（2026-12-15 オーナー決定）
