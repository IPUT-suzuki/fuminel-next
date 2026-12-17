# syntax=docker/dockerfile:1.10
# dev のページを組み立てて配信する。設定は docs/operations.md
FROM rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS build
RUN apt-get update \
  && apt-get install -y --no-install-recommends brotli ca-certificates curl git jq openssh-client \
  && rm -rf /var/lib/apt/lists/* \
  && rustup target add wasm32-unknown-unknown
# Cargo.lock の wasm-bindgen と同じ版にする
ADD --checksum=sha256:9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f \
  https://github.com/wasm-bindgen/wasm-bindgen/releases/download/0.2.130/wasm-bindgen-0.2.130-x86_64-unknown-linux-musl.tar.gz /tmp/wasm-bindgen.tar.gz
RUN tar -xzf /tmp/wasm-bindgen.tar.gz -C /usr/local/bin --strip-components=1 --wildcards '*/wasm-bindgen'
WORKDIR /src
COPY . .
# 同じ機械のほかのアプリを重くしないよう、同時に使う CPU を絞る
ENV CARGO_BUILD_JOBS=4
RUN --mount=type=secret,id=FUMINEL_GPUI_DEPLOY_KEY,env=FUMINEL_GPUI_DEPLOY_KEY \
    --mount=type=secret,id=FUMINEL_JLREQ_DEPLOY_KEY,env=FUMINEL_JLREQ_DEPLOY_KEY \
    --mount=type=tmpfs,target=/root/.ssh \
    --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    ./scripts/private-deps.sh \
    && PROFILE=release ./crates/web/build.sh \
    && ./spikes/crypto-bench/build.sh \
    && cp -r target/crypto-bench/full measure \
    && find dist measure -type f -size +1k -exec brotli -q 11 -k {} + \
    && find dist measure -type f -size +1k ! -name '*.br' -exec gzip -9 -k {} +

FROM caddy:2-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0
COPY deploy/Caddyfile /etc/caddy/Caddyfile
COPY deploy/sw.js /srv/sw.js
COPY --from=build /src/dist /srv
# 速さを測るページ（/measure/）。書く画面とは別のプログラムで、開いたときだけ読む
COPY --from=build /src/measure /srv/measure
EXPOSE 80
HEALTHCHECK --interval=10s --timeout=3s --start-period=5s CMD wget -q -O /dev/null http://127.0.0.1:80/healthz
