# Fuminel（Rust 版）

日本語で長編を書く個人作家向けの小説エディタを、Rust で作り直すリポジトリ。まず Web で動かす。全体の方針と決定は #1、crate の構成を含む設計は `docs/design.md`、dev のページは `docs/operations.md`。今は段階3（#15）の途中。

## コマンド

手元では変えた所だけを回し、全部は CI に任せる（`.claude/rules/tests.md`）。

| 目的 | コマンド |
|---|---|
| 整形 | `cargo fmt` |
| 軽い検査（変えた crate の fmt・clippy・試験。2分以内） | `./scripts/check-quick.sh`（止まる前に Stop hook が回す。重い組み立てと画面の試験は入れない） |
| 変えた crate の試験 | `cargo nextest run -p <crate>`（1つだけなら `cargo nextest run -p <crate> <試験の名前>`）と、doctest のある crate は `cargo test --doc -p <crate>` |
| Web 版を作る（手元） | `./scripts/heavy.sh ./crates/web/build.sh`（`dist/` に出る。既定は LTO なしの fast。配信と速さの測定だけ `env PROFILE=release`） |
| 画面の試験を1つ回す | `cd crates/web/check && ../../../scripts/heavy.sh node check.mjs <試験の名前の一部>`（先に `build.sh`。初回は `pnpm install`。押す動きは `SLOW=4` でも） |
| 保存の試験を1つ回す | `cd crates/platform-web/check && ../../../scripts/heavy.sh sh -c './build.sh && node check.mjs <試験の名前の一部>'`（強制終了は `pnpm run kill 100`） |
| 1つの操作を4通り（パソコン・スマホ × 縦・横）で動かす | `node .claude/skills/verify/drive.mjs <台本> <写真のフォルダ>`（書き方は `verify` skill） |
| 画面をでたらめに操作する | `cd crates/web/check && node random.mjs <操作の数> [種]`（落ちたら `--shrink <並びのファイル>`、流し直しは `--replay`） |
| 組版の時間・画面の速さ | `cargo run --release -p tategaki --example time`・`./scripts/heavy.sh env PROFILE=release ./crates/web/build.sh && cd crates/web/check && pnpm run bench`（ほかの仕事が無いとき） |
| 暗号と同期の速さ | `./spikes/crypto-bench/build.sh && cd spikes/crypto-bench && pnpm install && pnpm run bench`（`spikes/` は捨てる前提） |
| CI と同じものをまとめて（ふだんは使わない） | `./scripts/check.sh`・`./scripts/browser/run.sh web platform-web` |
| 鍵や `.env` を push の前に止める（clone ごとに1度） | `git config core.hooksPath scripts/hooks` |

組み立てと画面・保存の試験は重いので、`scripts/heavy.sh <コマンド>` で包む。VM は共有で、全体で1つずつ順に動かすため（待つ間は鍵を持つ側を1行で出す。入れ子と CI では待たない）。`flock` や `pgrep` で自分で待たない。`scripts/check-quick.sh` は2分以内の軽いものだけなので包まない。

要るもの：Rust（版は `rust-toolchain.toml`）、`cargo-nextest`（公式の GitHub Releases から入れ、SHA-256 を照らす。CI の版は `check.yml`）、`wasm-bindgen-cli`（`Cargo.lock` の `wasm-bindgen` と同じ版）。`CARGO_TARGET_DIR` を scratch に作らない（毎回一から組むことになる）。組んだ crate は VM の sccache で worktree の間で使い回す（設定は `docs/operations.md`）。

## 開発の流れ

進め方の土台は `dev-workflow` skill。Fuminel では次のとおりにする（#282）。

1. 進行役（dev のチャット）が issue を書く。issue は worker 1人が1つの PR で済ませられるまとまり（例：目次の面を仕上げる）にし、完了条件は利用者の操作で結果を見る受け入れの試験として書く。細かい手順は書かない（worker が中で計画を立てる）。文書だけ・試験を定期の回へ移すだけ、のような小さい直しは1つの PR にまとめる
2. worker（sonnet）は、先に受け入れの試験を書き、まだ落ちる試験の一覧を進行役に見せて了解をもらってから実装する。試験を書き換えて通すことはしない。手元では変えた crate と、変えた領域の試験だけを名前で回す
3. worker は push し、進行役が draft の PR を出して `/code-review` を CI と並べて回す。worker は CI をバックグラウンドで待ち、その間に `verify` skill で動かして写真を撮る。PR を出したあとの push は CI を初めから回し直すので、CI の失敗の直し・レビューの指摘の直し・進行役の指示のほかは足さない
4. CI が落ちたら、落ちた試験だけを手元で回して直す。揺れた試験は回し直さず、Chromium なら #483、Safari なら #482 の印で定期の回へ移す（`.claude/rules/tests.md` の「どこで回すか」）
5. 進行役は写真・レビュー・CI の結果を見て、dev へ入れる。main へはオーナーの了解のあとで入れる

## このプロジェクトだけの決まり

- 1つのリポジトリにまとめ、部品は crate で分ける。リポジトリを分けるのは、外部のライブラリを直した写しだけ（理由は #1）
- 直した写しは `IPUT-suzuki/fuminel-gpui` と `IPUT-suzuki/fuminel-jlreq`。作業は `fuminel` ブランチで行い、ここからは commit を固定して参照する。本家の変更を取り込みやすいよう、直すのは要る所だけにする
- 中核の crate から gpui を使わない。gpui が合わない端末では、画面だけ別の技術に替えられるようにしておくため（`docs/design.md`）
- 画面の文言に使う字を足したら、`tools/fonts/ui.py` でフォントを作り直す。足りない字があると `crates/ui/tests/font.rs` が落ちる
- 合否の仕組みを担当が自分の判断で変えないよう、deny に入れたファイル（`.claude/hooks/`・`.claude/settings*.json`・`scripts/check-quick.sh`）は、進行役かオーナーの指示があるときだけ直す
- 画面・入力・送り・組版・保存を変えたら、PR を dev に入れる前に `verify` skill で動かして確かめる。試験の作り方と回し方は `.claude/rules/tests.md`
- 読み上げ（アクセシビリティ）への対応は、今回の再構築では考えない（2026-12-15 オーナー決定）
- 弱点や不具合が見つかったら、その場で直さないものも issue に起票する（2026-12-15 オーナー決定）
