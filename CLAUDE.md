# Fuminel（Rust 版）

日本語で長編を書く個人作家向けの小説エディタを、Rust で作り直すリポジトリ。まず Web で動かす。全体の方針と決定は #1 に書く。

今あるのは縦書きの試作（#2、採用と判定）だけ。全体の設計は `docs/design.md`。

## コマンド

| 目的 | コマンド |
|---|---|
| 中核の試験 | `cargo test -p tategaki` |
| lint | `cargo clippy -p tategaki --all-targets -- -D warnings` と `cargo clippy -p tategaki-web --target wasm32-unknown-unknown -- -D warnings` |
| 整形 | `cargo fmt` |
| 組版の時間 | `cargo run --release -p tategaki --example time` |
| 試作の Web 版を作る | `./spikes/tategaki-web/build.sh`（`dist/` に出る） |
| 試作をブラウザで確かめる | `cd spikes/tategaki-web && pnpm install && pnpm run check`（先に `build.sh`） |

要るもの：Rust（stable、`wasm32-unknown-unknown`）、`wasm-bindgen-cli`（`Cargo.lock` の `wasm-bindgen` と同じ版）。

## 構成

| 場所 | 中身 |
|---|---|
| `crates/tategaki/` | 縦書き・横書きの本文を編集する中核。描画に依存しない |
| `spikes/tategaki-web/` | gpui の Web 版で試す画面。捨てる前提 |
| `assets/fonts/` | 同梱するフォントとライセンス |

## このプロジェクトだけの決まり

- 1つのリポジトリにまとめ、部品は crate で分ける。リポジトリを分けるのは、外部のライブラリを直した写しだけ（理由は #1）
- 直した写しは `IPUT-suzuki/fuminel-gpui` と `IPUT-suzuki/fuminel-jlreq`。どちらも作業は `fuminel` ブランチで行い、ここからは commit を固定して参照する。本家の変更を取り込みやすいよう、直すのは要る所だけにする
- 中核の crate から gpui を使わない
- 読み上げ（アクセシビリティ）への対応は、今回の再構築では考えない（2026-12-15 オーナー決定）
- 弱点や不具合が見つかったら、その場で直さないものも issue に起票する（2026-12-15 オーナー決定）
