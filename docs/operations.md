# 運用・公開

dev のページの置き場所、新しくなる仕組み、戻し方。サーバー（Proxmox・Coolify・Cloudflare）全体の正本は my-home リポジトリ。

## 公開先

| 環境 | アドレス | ブランチ | 出るもの | 見られる人 |
|---|---|---|---|---|
| dev | `https://fuminel-dev.mobula-labs.dev` | `dev` | 書く画面（`crates/web`） | オーナーだけ（Cloudflare Access） |

本番（`https://fuminel.mobula-labs.dev`）は旧版のリポジトリの「準備中」のページのまま。新しい版では、まだ作っていない。

## 新しくなる仕組み

PR を `dev` に取り込むと、Coolify が `Dockerfile` で組み立て、成功したら入れ替える。失敗したときは前の版が動き続ける。

`Dockerfile` は2段で、Rust の Web 版を作る段（`crates/web/build.sh`）と、できたファイルを Caddy で配る段がある。配信の見出しは `deploy/Caddyfile` にある。大きいファイルは組み立てのときに brotli と gzip で縮めておく。`/fonts/` のフォントは、名前に中身の SHA-256 が入っているので、ブラウザにいつまでも残させる。ほかのファイルは、毎回新しいかを確かめさせる。

前の版のフォントは残さない。フォントを作り直した版に入れ替えると、前の版を開いたままの画面は、まだ読んでいない部品が 404 になり、利用者に開き直しを勧める。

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
