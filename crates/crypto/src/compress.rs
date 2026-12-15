//! 圧縮と展開。
//!
//! 設計書の候補は `zstd` だったが、C の `zstd` は wasm32-unknown-unknown でのビルドに
//! clang が要り、この VM とCI の標準の道具では作れない。純 Rust の `ruzstd`・`lz4_flex`・
//! `miniz_oxide`・`brotli` を日本語の文章で比べ、圧縮率と wasm の大きさの釣り合いが
//! 最も良い `miniz_oxide`（deflate、レベル6）を選んだ。比べた値は issue #21 にある。

use crate::error::{Error, Result};

/// 圧縮のレベル。6 は圧縮率と速さの釣り合いが良い標準の値。
const LEVEL: u8 = 6;

pub(crate) fn compress(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(data, LEVEL)
}

/// 展開する。`limit` を超えて膨らむ入力は、そこで打ち切ってエラーにする。
pub(crate) fn decompress(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(data, limit).map_err(|error| {
        if error.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput {
            Error::TooLarge
        } else {
            Error::Decompress
        }
    })
}
