//! 圧縮と、暗号にしたときの大きさ。

use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};

use crate::Error;

/// AES-256-GCM の nonce 12B と検査の値 16B。
pub const CRYPTO_OVERHEAD: usize = 28;
/// 長さを隠す詰め物の単位。
pub const PADDING: usize = 512;

const LEVEL: u8 = 6;
/// 壊れたデータが際限なく膨らむのを防ぐ。
const LIMIT: usize = 64 << 20;

/// 縮むときだけ圧縮する。先頭の1バイトで、圧縮したかを示す。
pub(crate) fn pack(bytes: &[u8]) -> Vec<u8> {
    let compressed = compress_to_vec(bytes, LEVEL);
    let (flag, body) = if compressed.len() < bytes.len() {
        (1, &compressed[..])
    } else {
        (0, bytes)
    };
    let mut packed = Vec::with_capacity(body.len() + 1);
    packed.push(flag);
    packed.extend_from_slice(body);
    packed
}

pub(crate) fn unpack(packed: &[u8]) -> Result<Vec<u8>, Error> {
    match packed.split_first() {
        Some((0, body)) => Ok(body.to_vec()),
        Some((1, body)) => decompress_to_vec_with_limit(body, LIMIT).map_err(|_| Error::Malformed),
        _ => Err(Error::Malformed),
    }
}

/// 暗号の枠と詰め物を足した、送る大きさ。詰め物の長さを書く2バイトも数える。
pub fn sealed_size(packed: usize) -> usize {
    (packed + 2 + CRYPTO_OVERHEAD).next_multiple_of(PADDING)
}
