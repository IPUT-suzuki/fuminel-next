# Fuminel

日本語で長編を書く個人作家のための小説エディタ。Rust で作り直していて、まず Web 版から作る。

**開発中で、まだ公開していない。** 今あるのは、1つの作品を書いて端末に残す画面まで。本棚・アカウント・同期はこれから作る。

## 特徴

- 縦書きと横書きで書ける。ルビ、傍点、禁則、ぶら下げにも対応する
- 20万字の作品でも、打った字がすぐ出ることを目標にする
- 原稿は端末で暗号化してから同期し、運営にも読めないようにする（これから作る）

## 文書

| 文書 | 中身 |
|---|---|
| [docs/design.md](docs/design.md) | 全体の設計 |
| [docs/operations.md](docs/operations.md) | 開発用のページの運用 |
| [CLAUDE.md](CLAUDE.md) | コマンドの一覧、フォルダの構成、開発の決まり |

## 開発

Rust（版は `rust-toolchain.toml`）、`wasm-bindgen-cli`（`Cargo.lock` の `wasm-bindgen` と同じ版）、Node.js、pnpm が要る。直した gpui と jlreq の写しは非公開なので、今は、読む権限のある人しか組み立てられない。

```sh
git config core.hooksPath scripts/hooks   # 鍵や .env を、push の前に見つけて止める
./scripts/check.sh                        # 整形・lint・単体試験・組み立て
./crates/web/build.sh                     # Web 版を dist/ に作る
./scripts/browser/run.sh web platform-web # ブラウザの試験
```

## ライセンス

見るのは自由だが、使用・複製・改変・再配布には許可が要る。くわしくは [LICENSE.md](LICENSE.md)。
