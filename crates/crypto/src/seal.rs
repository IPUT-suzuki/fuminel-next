//! 記録・まとめ・アカウントの記録を封じる、開ける。
//!
//! 流れは「圧縮 → 長さを隠す詰め物 → AES-256-GCM」。
//!
//! # 封じた入れ物の形
//!
//! ```text
//! 版(1) ‖ AES-256-GCM の暗号文 ‖ 検査の値(16)
//! ```
//!
//! 暗号文の中身（開けた後の形）は、次のとおり。
//!
//! ```text
//! 圧縮の印(1) ‖ 入れた長さ(4, LE) ‖ 元の長さ(4, LE) ‖ 中身 ‖ 0 の詰め物
//! ```
//!
//! 全体の長さは、種類ごとの単位（記録は 512 バイト）の倍数にそろえる。運営に見える
//! のは、この詰め物をした大きさだけになる。
//!
//! # 検査の値に含めるもの
//!
//! 版・種類・作品の id・端末の id・端末ごとの番号を、AES-GCM の追加認証データに入れる。
//! 別の作品・端末・番号・種類の入れ物と取り替えたり、抜き取って並べ替えたりすると、
//! 開けるときに認証に失敗する。
//!
//! # nonce を使い回さない作り
//!
//! AES-GCM は、同じ鍵で同じ nonce を2度使うと、秘密も改ざんの検査も破れる。
//! このため、nonce を乱数で選ばず、次の3つで「使い回せない」ようにしている。
//!
//! 1. **端末ごとに別の鍵**。作品の鍵と、作品の id・端末の id から HKDF-SHA256 で
//!    暗号化の鍵を作る。端末の id が違えば鍵が違うので、端末どうしで nonce が
//!    重なっても問題にならない。
//! 2. **nonce は端末ごとの番号から作る**。nonce は `種類(4) ‖ 番号(8, BE)` の12バイト。
//!    番号が違えば nonce が違う。
//! 3. **[`Sealer`] が番号の後戻りを断る**。`Sealer` は次に使える番号を持ち、
//!    それより小さい番号では封じない（[`Error::CounterReused`]）。封じる直前に番号を
//!    進めるので、途中で失敗しても同じ番号は2度使われない。`&mut self` を取り、
//!    `Clone` もできないので、同じ `Sealer` を2か所から同時に使うこともできない。
//!
//! 残る前提は2つ。呼ぶ側は、①端末ごとの番号を保存してから使い、再起動後は
//! 保存した値の続きから `Sealer::new` に渡す。②1つの端末の id を、同時に2つの
//! `Sealer`（例：2つのタブ）で使わない（設計書5章：後のタブは読むだけ）。
//! 番号の抜けや戻りを見つけるのは同期の層の仕事で、`Opener` は番号を覚えない
//! （設計書6章：番号が前より戻ったら、端末は同期を止めて知らせる）。

use std::collections::HashMap;

use aes_gcm::aead::{AeadInOut, Nonce};
use aes_gcm::{Aes256Gcm, KeyInit};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use crate::compress;
use crate::error::{Error, Result};
use crate::ids::{DeviceId, WorkId};
use crate::secret::WorkKey;

/// 形式の版。検査の値にも入る。
const VERSION: u8 = 1;
/// 版（1）と検査の値（16）。
const OVERHEAD: usize = 1 + 16;
/// 中身の頭（圧縮の印 1 + 入れた長さ 4 + 元の長さ 4）。
const INNER_HEADER: usize = 9;
/// 封じる前の中身の長さの上限。壊れた入力で、展開がメモリを使い切るのを防ぐ。
pub const MAX_PLAINTEXT: usize = 16 * 1024 * 1024;

/// 封じるものの種類。検査の値と nonce に入る。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    /// 変更の記録。512 バイト単位にそろえる
    Record,
    /// まとめ（約 64KB に分けた部分）。4096 バイト単位にそろえる
    Snapshot,
    /// アカウントに1つの記録（作品の一覧・設定）。512 バイト単位にそろえる
    Account,
}

impl Kind {
    fn tag(self) -> u8 {
        match self {
            Kind::Record => 1,
            Kind::Snapshot => 2,
            Kind::Account => 3,
        }
    }

    /// 長さをそろえる単位（バイト）。
    #[must_use]
    pub const fn block(self) -> usize {
        match self {
            Kind::Record | Kind::Account => 512,
            Kind::Snapshot => 4096,
        }
    }
}

/// 暗号化の鍵を作る。作品の鍵と、作品の id・端末の id から。
fn derive_cipher(work_key: &WorkKey, work: WorkId, device: DeviceId) -> Aes256Gcm {
    let mut info = [0u8; 23 + 32];
    info[..23].copy_from_slice(b"fuminel/v1/seal-key/aes");
    info[23..39].copy_from_slice(work.as_bytes());
    info[39..].copy_from_slice(device.as_bytes());
    let hkdf = Hkdf::<Sha256>::new(None, work_key.expose_secret());
    let mut okm = Zeroizing::new([0u8; 32]);
    // 出力 32 バイトは HKDF-SHA256 の上限（255 × 32）に収まるので、失敗しない
    hkdf.expand(&info, &mut *okm)
        .expect("HKDF の出力長は上限以内");
    Aes256Gcm::new(&(*okm).into())
}

/// 検査の値に入れる追加の認証データ。
fn aad(kind: Kind, work: WorkId, device: DeviceId, seq: u64) -> [u8; 42] {
    let mut out = [0u8; 42];
    out[0] = VERSION;
    out[1] = kind.tag();
    out[2..18].copy_from_slice(work.as_bytes());
    out[18..34].copy_from_slice(device.as_bytes());
    out[34..].copy_from_slice(&seq.to_be_bytes());
    out
}

fn nonce(kind: Kind, seq: u64) -> Nonce<Aes256Gcm> {
    let mut out = [0u8; 12];
    out[3] = kind.tag();
    out[4..].copy_from_slice(&seq.to_be_bytes());
    out.into()
}

/// 1つの端末が、1つの作品の記録・まとめを封じる。
///
/// 端末ごとの番号は全部の種類で共通の1つの数列にし、`Sealer` が後戻りを断る。
/// 詳しくはこのモジュールの説明を参照。
pub struct Sealer {
    cipher: Aes256Gcm,
    work: WorkId,
    device: DeviceId,
    next_seq: u64,
}

impl core::fmt::Debug for Sealer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Sealer")
            .field("work", &self.work)
            .field("device", &self.device)
            .field("next_seq", &self.next_seq)
            .finish_non_exhaustive()
    }
}

impl Sealer {
    /// `next_seq` は、この端末が次に使える番号。保存してある最後の番号の次を渡す。
    #[must_use]
    pub fn new(work_key: &WorkKey, work: WorkId, device: DeviceId, next_seq: u64) -> Self {
        Self {
            cipher: derive_cipher(work_key, work, device),
            work,
            device,
            next_seq,
        }
    }

    /// 次に使える番号。保存するのに使う。
    #[must_use]
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// 次の番号で封じる。使った番号と、封じた入れ物を返す。
    ///
    /// # Errors
    /// 中身が [`MAX_PLAINTEXT`] を超えるとき [`Error::TooLarge`]、番号が尽きたとき
    /// [`Error::CounterExhausted`]。
    pub fn seal_next(&mut self, kind: Kind, plaintext: &[u8]) -> Result<(u64, Vec<u8>)> {
        let seq = self.next_seq;
        let sealed = self.seal(kind, seq, plaintext)?;
        Ok((seq, sealed))
    }

    /// 指定の番号で封じる。番号は、これまでに使った番号より大きくなければならない。
    ///
    /// 同期の層が先に番号を決める場合に使う。
    ///
    /// # Errors
    /// 番号が `next_seq` より小さいとき [`Error::CounterReused`]。中身が大きすぎるとき
    /// [`Error::TooLarge`]。番号が最大（`u64::MAX`）のとき [`Error::CounterExhausted`]。
    pub fn seal(&mut self, kind: Kind, seq: u64, plaintext: &[u8]) -> Result<Vec<u8>> {
        if seq < self.next_seq {
            return Err(Error::CounterReused);
        }
        if plaintext.len() > MAX_PLAINTEXT {
            return Err(Error::TooLarge);
        }
        // 先に番号を進める。以後どこで失敗しても、同じ番号を2度使うことはない
        self.next_seq = seq.checked_add(1).ok_or(Error::CounterExhausted)?;

        let inner = pack(plaintext, kind.block());
        let mut out = Vec::with_capacity(OVERHEAD + inner.len());
        out.push(VERSION);
        out.extend_from_slice(&inner);
        // 版を除いた部分を暗号化する
        let mut body = out.split_off(1);
        drop(inner);
        let result = self.cipher.encrypt_in_place(
            &nonce(kind, seq),
            &aad(kind, self.work, self.device, seq),
            &mut body,
        );
        if result.is_err() {
            body.zeroize();
            return Err(Error::Authentication);
        }
        out.extend_from_slice(&body);
        debug_assert_eq!(out.len() % kind.block(), 0);
        Ok(out)
    }
}

/// 中身を、圧縮・詰め物をした形にする。長さは `block` の倍数から版と検査の値の分を引いた値。
fn pack(plaintext: &[u8], block: usize) -> Zeroizing<Vec<u8>> {
    let compressed = compress::compress(plaintext);
    let (flag, data): (u8, &[u8]) = if compressed.len() < plaintext.len() {
        (1, &compressed)
    } else {
        (0, plaintext)
    };
    let used = OVERHEAD + INNER_HEADER + data.len();
    let total = used.div_ceil(block) * block;
    let inner_len = total - OVERHEAD;
    let mut inner = Zeroizing::new(Vec::with_capacity(inner_len + 16));
    inner.push(flag);
    // 長さは MAX_PLAINTEXT（16MiB）以内で、圧縮後はそれより大きくならないので u32 に収まる
    inner.extend_from_slice(&u32::try_from(data.len()).unwrap_or(u32::MAX).to_le_bytes());
    inner.extend_from_slice(
        &u32::try_from(plaintext.len())
            .unwrap_or(u32::MAX)
            .to_le_bytes(),
    );
    inner.extend_from_slice(data);
    inner.resize(inner_len, 0);
    let mut compressed = compressed;
    compressed.zeroize();
    inner
}

/// 1つの作品の、封じた入れ物を開ける。どの端末が封じたものも開けられる。
pub struct Opener {
    work_key: WorkKey,
    work: WorkId,
    ciphers: HashMap<DeviceId, Aes256Gcm>,
}

impl core::fmt::Debug for Opener {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Opener")
            .field("work", &self.work)
            .finish_non_exhaustive()
    }
}

impl Opener {
    /// 作品の鍵を受け取って、開ける準備をする。鍵はこの `Opener` が持ち、落とすときに消す。
    #[must_use]
    pub fn new(work_key: WorkKey, work: WorkId) -> Self {
        Self {
            work_key,
            work,
            ciphers: HashMap::new(),
        }
    }

    /// 開く。どの端末の、何番目の、何の種類かを渡す。1つでも違えば認証に失敗する。
    ///
    /// 壊れた入力・短い入力・長さを偽った入力でも、パニックせずエラーを返す。
    ///
    /// # Errors
    /// - [`Error::InvalidLength`]：短すぎる、または単位の倍数でない
    /// - [`Error::TooLarge`]：大きすぎる
    /// - [`Error::InvalidFormat`]：版が違う、中身の並びが正しくない
    /// - [`Error::Authentication`]：認証に失敗した
    /// - [`Error::Decompress`]：展開に失敗した
    pub fn open(
        &mut self,
        device: DeviceId,
        seq: u64,
        kind: Kind,
        sealed: &[u8],
    ) -> Result<Vec<u8>> {
        // 暗号文の長さの上限：16MiB の中身が、圧縮で増えても最大でこの程度
        if sealed.len() > MAX_PLAINTEXT + MAX_PLAINTEXT / 8 + 4096 {
            return Err(Error::TooLarge);
        }
        if sealed.len() < OVERHEAD + INNER_HEADER || !sealed.len().is_multiple_of(kind.block()) {
            return Err(Error::InvalidLength);
        }
        if sealed[0] != VERSION {
            return Err(Error::InvalidFormat);
        }
        let mut body = Zeroizing::new(sealed[1..].to_vec());
        let mut decrypt = |cipher: &Aes256Gcm| {
            cipher
                .decrypt_in_place(
                    &nonce(kind, seq),
                    &aad(kind, self.work, device, seq),
                    &mut *body,
                )
                .map_err(|_| Error::Authentication)
        };
        if let Some(cipher) = self.ciphers.get(&device) {
            decrypt(cipher)?;
        } else {
            // 認証が通ってから覚える。偽の端末の id を並べられても、メモリが増えない
            let cipher = derive_cipher(&self.work_key, self.work, device);
            decrypt(&cipher)?;
            self.ciphers.insert(device, cipher);
        }
        unpack(&body)
    }
}

/// 開けた後の中身を、元の形に戻す。認証の後でも、書いた側の不具合に備えて全部確かめる。
fn unpack(inner: &[u8]) -> Result<Vec<u8>> {
    if inner.len() < INNER_HEADER {
        return Err(Error::InvalidFormat);
    }
    let flag = inner[0];
    let stored = u32::from_le_bytes([inner[1], inner[2], inner[3], inner[4]]) as usize;
    let original = u32::from_le_bytes([inner[5], inner[6], inner[7], inner[8]]) as usize;
    if original > MAX_PLAINTEXT {
        return Err(Error::TooLarge);
    }
    let end = INNER_HEADER
        .checked_add(stored)
        .filter(|end| *end <= inner.len())
        .ok_or(Error::InvalidFormat)?;
    let data = &inner[INNER_HEADER..end];
    // 詰め物は全部 0
    if inner[end..].iter().any(|byte| *byte != 0) {
        return Err(Error::InvalidFormat);
    }
    match flag {
        0 => {
            if stored != original {
                return Err(Error::InvalidFormat);
            }
            Ok(data.to_vec())
        }
        1 => {
            let out = compress::decompress(data, original)?;
            if out.len() != original {
                return Err(Error::InvalidFormat);
            }
            Ok(out)
        }
        _ => Err(Error::InvalidFormat),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 認証に失敗した端末の鍵は覚えない() {
        let work = WorkId::from_bytes([1; 16]);
        let device = DeviceId::from_bytes([2; 16]);
        let mut sealer = Sealer::new(&WorkKey::from_bytes([3; 32]), work, device, 0);
        let (seq, sealed) = sealer.seal_next(Kind::Record, b"abc").unwrap();
        let mut opener = Opener::new(WorkKey::from_bytes([3; 32]), work);
        for fake in 10..20 {
            let fake = DeviceId::from_bytes([fake; 16]);
            assert!(opener.open(fake, seq, Kind::Record, &sealed).is_err());
        }
        assert!(opener.ciphers.is_empty());
        for _ in 0..2 {
            let opened = opener.open(device, seq, Kind::Record, &sealed).unwrap();
            assert_eq!(opened, b"abc");
            assert_eq!(opener.ciphers.len(), 1);
        }
    }
}
