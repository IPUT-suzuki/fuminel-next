//! 24語の復元コード。
//!
//! 256 ビットの乱数を BIP-0039 の方式で24語にする（24語 = 256 ビット + 検査の 8 ビット）。
//! 単語の一覧は BIP-0039 の英語版（2048 語、`src/bip39_english.txt`）。主鍵は、この
//! 乱数から HKDF-SHA256 で作る。
//!
//! # 入力の寛容さ
//!
//! 日本語の入力方式のまま打たれても読めるよう、次を受け付ける。
//!
//! - 大文字・小文字の違い
//! - 全角の英字（`ＡＢＣ`）と、全角の空白（U+3000）
//! - 語の区切りは、空白・改行・`,`・読点（`、`）のどれでもよい
//! - 先頭の4文字以上が1語にだけ当てはまるとき、その語（BIP-0039 の一覧は、先頭4文字で
//!   語が決まる作りになっている。`tests/recovery.rs` で確かめている）
//!
//! ひらがなやカタカナは受け付けない。画面の側で、入力欄を半角英字にする。

use std::sync::OnceLock;

use hkdf::Hkdf;
use rand_core::CryptoRng;
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::error::{Error, Result};
use crate::secret::MasterKey;

/// 語の数。
pub const WORD_COUNT: usize = 24;
const ENTROPY_LEN: usize = 32;

static LIST: &str = include_str!("bip39_english.txt");

/// BIP-0039 英語の単語の一覧（2048 語、アルファベット順）。
#[must_use]
pub fn word_list() -> &'static [&'static str] {
    static WORDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| LIST.lines().collect())
}

/// 復元コード。使い終えたらメモリを消す。
#[derive(ZeroizeOnDrop)]
pub struct RecoveryCode {
    entropy: [u8; ENTROPY_LEN],
}

impl core::fmt::Debug for RecoveryCode {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("RecoveryCode(<秘密>)")
    }
}

impl RecoveryCode {
    /// 乱数から作る。
    #[must_use]
    pub fn generate<R: CryptoRng + ?Sized>(rng: &mut R) -> Self {
        let mut entropy = [0u8; ENTROPY_LEN];
        rng.fill_bytes(&mut entropy);
        let code = Self { entropy };
        entropy.zeroize();
        code
    }

    /// 256 ビットの値から作る（試験や、保管からの復元用）。
    #[must_use]
    pub fn from_entropy(entropy: [u8; ENTROPY_LEN]) -> Self {
        Self { entropy }
    }

    /// 24語を、空白で区切った文字列にする。
    #[must_use]
    pub fn to_words(&self) -> Zeroizing<String> {
        let checksum = Sha256::digest(self.entropy)[0];
        let mut bits = Zeroizing::new([0u8; ENTROPY_LEN + 1]);
        bits[..ENTROPY_LEN].copy_from_slice(&self.entropy);
        bits[ENTROPY_LEN] = checksum;
        let words = word_list();
        // 途中で伸びると、消えない写しが残る。語は最長8文字なので、始めに全部確保する
        let mut out = Zeroizing::new(String::with_capacity(WORD_COUNT * 9));
        for index in 0..WORD_COUNT {
            let mut value = 0usize;
            for bit in 0..11 {
                let at = index * 11 + bit;
                value = (value << 1) | usize::from((bits[at / 8] >> (7 - at % 8)) & 1);
            }
            if index > 0 {
                out.push(' ');
            }
            out.push_str(words[value]);
        }
        out
    }

    /// 打たれた文字列から読み取る。受け付ける形は、このモジュールの説明のとおり。
    ///
    /// # Errors
    /// 語が24でないとき [`Error::RecoveryWordCount`]、一覧に無い語または2つ以上に
    /// 当てはまる語があるとき [`Error::RecoveryUnknownWord`]、検査の値が合わないとき
    /// [`Error::RecoveryChecksum`]。
    pub fn parse(input: &str) -> Result<Self> {
        let words = word_list();
        let normalized = normalize(input);
        let tokens: Vec<&str> = normalized
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '、'))
            .filter(|token| !token.is_empty())
            .collect();
        if tokens.len() != WORD_COUNT {
            return Err(Error::RecoveryWordCount);
        }
        let mut indices = Zeroizing::new([0u16; WORD_COUNT]);
        for (slot, token) in indices.iter_mut().zip(&tokens) {
            *slot = resolve(words, token).ok_or(Error::RecoveryUnknownWord)?;
        }
        let mut bits = Zeroizing::new([0u8; ENTROPY_LEN + 1]);
        for (index, value) in indices.iter().enumerate() {
            for bit in 0..11 {
                let at = index * 11 + bit;
                if (value >> (10 - bit)) & 1 == 1 {
                    bits[at / 8] |= 1 << (7 - at % 8);
                }
            }
        }
        let mut entropy = [0u8; ENTROPY_LEN];
        entropy.copy_from_slice(&bits[..ENTROPY_LEN]);
        if Sha256::digest(entropy)[0] != bits[ENTROPY_LEN] {
            entropy.zeroize();
            return Err(Error::RecoveryChecksum);
        }
        let code = Self { entropy };
        entropy.zeroize();
        Ok(code)
    }

    /// 主鍵を作る。同じ復元コードからは、いつも同じ主鍵ができる。
    #[must_use]
    pub fn master_key(&self) -> MasterKey {
        let hkdf = Hkdf::<Sha256>::new(None, &self.entropy);
        let mut okm = Zeroizing::new([0u8; 32]);
        hkdf.expand(b"fuminel/v1/master-key", &mut *okm)
            .expect("HKDF の出力長は上限以内");
        MasterKey::from_bytes(*okm)
    }
}

/// 全角の英字・空白を半角にし、小文字にする。
fn normalize(input: &str) -> Zeroizing<String> {
    // どの文字も元より長くならない。始めに全部確保し、消えない写しを残さない
    let mut out = Zeroizing::new(String::with_capacity(input.len()));
    for c in input.chars() {
        out.push(match c {
            '\u{3000}' => ' ',
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(u32::from(c) - 0xFEE0)
                .unwrap_or(c)
                .to_ascii_lowercase(),
            _ => c.to_ascii_lowercase(),
        });
    }
    out
}

/// 1語を、一覧の番号にする。全部一致を先に、なければ4文字以上の接頭辞が1語にだけ当てはまるとき。
fn resolve(words: &[&str], token: &str) -> Option<u16> {
    if let Ok(index) = words.binary_search(&token) {
        return u16::try_from(index).ok();
    }
    if token.len() < 4 || !token.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let start = words.partition_point(|word| *word < token);
    let mut matches = words[start..]
        .iter()
        .take_while(|word| word.starts_with(token));
    let first = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    u16::try_from(start).ok().filter(|_| words[start] == *first)
}
