//! 試験で共通の道具。試験用の固定の乱数と、16 進の読み込み。
#![allow(dead_code)]

use core::convert::Infallible;

use rand_core::{TryCryptoRng, TryRng, utils};

/// 決まった値を順に返す乱数。標準の試験データを、この crate の関数に通すのに使う。
/// 足りなくなったら（試験が想定より多く乱数を読んだら）パニックして気づく。
pub struct SeedRng {
    bytes: Vec<u8>,
}

impl SeedRng {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    pub fn left(&self) -> usize {
        self.bytes.len()
    }
}

impl TryRng for SeedRng {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        utils::next_word_via_fill(self)
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        utils::next_word_via_fill(self)
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        dest.copy_from_slice(&self.bytes[..dest.len()]);
        self.bytes.drain(..dest.len());
        Ok(())
    }
}

impl TryCryptoRng for SeedRng {}

/// 試験用の乱数。OS の乱数。
pub fn os_rng() -> rand_core::UnwrapErr<getrandom::SysRng> {
    rand_core::UnwrapErr(getrandom::SysRng)
}

pub fn unhex(text: &str) -> Vec<u8> {
    hex::decode(text).unwrap_or_else(|error| panic!("16 進が正しくない：{error}"))
}

pub fn read_vectors(name: &str) -> String {
    let path = format!("{}/tests/vectors/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path} が読めない：{error}"))
}
