//! 端末の証明：ML-DSA-65 と Ed25519 の両方で署名する。
//!
//! **両方が通ったときだけ有効**。片方が破れても、もう片方で守られる。
//! 署名は重いので、つなぐとき（サーバーが出した1回限りの値への署名）と、危ない操作の
//! ときだけに使う。書き込みごとには使わない。
//!
//! # 署名する中身と文脈
//!
//! 文脈は用途ごとに分ける（[`Purpose`]）。ある用途の署名は、別の用途では通らない。
//!
//! - ML-DSA-65：FIPS 204 の `ML-DSA.Sign`（外部の純粋な形）に、メッセージと文脈をそのまま渡す。
//!   署名は乱数を混ぜる形（hedged）で作る。
//! - Ed25519：RFC 8032 の純粋な Ed25519（決定的）に、
//!   `"fuminel/v1/ed25519" ‖ 0x00 ‖ 文脈の長さ(1) ‖ 文脈 ‖ メッセージ` を渡す。
//!   Ed25519 の標準には文脈を渡す口が無い（Ed25519ctx は別の方式）ので、先頭に付ける。
//!   確認は `verify_strict`（小さい位数の点と、署名の変形を拒む）。
//!
//! 2つの署名を並べるだけで、新しい方式は作っていない。IETF の合成署名
//! （draft-ietf-lamps-pq-composite-sigs）とは形式が違い、互換は無い。

use ed25519_dalek::Signer as _;
use ml_dsa::{EncodedSignature, EncodedVerifyingKey, ExpandedSigningKey, KeyExport, MlDsa65};
use rand_core::CryptoRng;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::{Error, Result};

/// 公開鍵の長さ（ML-DSA-65 の 1952 + Ed25519 の 32）。
pub const PUBLIC_KEY_LEN: usize = 1952 + 32;
/// 署名の長さ（ML-DSA-65 の 3309 + Ed25519 の 64）。
pub const SIGNATURE_LEN: usize = 3309 + 64;
/// 秘密の鍵（種）の長さ（ML-DSA 用 32 + Ed25519 用 32）。
pub const SEED_LEN: usize = 64;

const ED_DOMAIN: &[u8] = b"fuminel/v1/ed25519";

/// 署名の用途。用途ごとに別の文脈になり、他の用途の署名としては通らない。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Purpose {
    /// サーバーとつなぐとき（1回限りの値への署名）
    Connect,
    /// 新しい端末を承認するとき
    ApproveDevice,
    /// 端末を外すとき
    RemoveDevice,
    /// アカウントを消すとき
    DeleteAccount,
}

impl Purpose {
    /// 文脈の文字列。
    #[must_use]
    pub const fn context(self) -> &'static [u8] {
        match self {
            Purpose::Connect => b"fuminel/v1/sign/connect",
            Purpose::ApproveDevice => b"fuminel/v1/sign/approve-device",
            Purpose::RemoveDevice => b"fuminel/v1/sign/remove-device",
            Purpose::DeleteAccount => b"fuminel/v1/sign/delete-account",
        }
    }
}

fn ed_message(context: &[u8], message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ED_DOMAIN.len() + 2 + context.len() + message.len());
    out.extend_from_slice(ED_DOMAIN);
    out.push(0);
    // 文脈は 255 バイト以内の定数なので u8 に収まる
    out.push(u8::try_from(context.len()).unwrap_or(u8::MAX));
    out.extend_from_slice(context);
    out.extend_from_slice(message);
    out
}

/// 署名する側の秘密の鍵。64 バイトの種から作る。使い終えたらメモリを消す。
#[derive(ZeroizeOnDrop)]
pub struct SecretKey {
    seed: [u8; SEED_LEN],
    ml: ExpandedSigningKey<MlDsa65>,
    ed: ed25519_dalek::SigningKey,
}

impl core::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("sign::SecretKey(<秘密>)")
    }
}

impl SecretKey {
    /// 64 バイトの種から作る。前半 32 バイトが ML-DSA-65、後半が Ed25519。
    #[must_use]
    pub fn from_seed(seed: [u8; SEED_LEN]) -> Self {
        let mut ml_seed = ml_dsa::Seed::default();
        ml_seed.copy_from_slice(&seed[..32]);
        let ml = ExpandedSigningKey::<MlDsa65>::from_seed(&ml_seed);
        ml_seed.zeroize();
        let mut ed_seed = [0u8; 32];
        ed_seed.copy_from_slice(&seed[32..]);
        let ed = ed25519_dalek::SigningKey::from_bytes(&ed_seed);
        ed_seed.zeroize();
        Self { seed, ml, ed }
    }

    /// 乱数から鍵の組を作る。
    #[must_use]
    pub fn generate<R: CryptoRng + ?Sized>(rng: &mut R) -> (Self, PublicKey) {
        let mut seed = [0u8; SEED_LEN];
        rng.fill_bytes(&mut seed);
        let secret = Self::from_seed(seed);
        seed.zeroize();
        let public = secret.public_key();
        (secret, public)
    }

    /// 種を見る。保管のためだけに使う。
    #[must_use]
    pub fn expose_seed(&self) -> &[u8; SEED_LEN] {
        &self.seed
    }

    /// 対になる公開鍵。
    #[must_use]
    pub fn public_key(&self) -> PublicKey {
        PublicKey {
            ml: self.ml.verifying_key(),
            ed: self.ed.verifying_key(),
        }
    }

    /// 署名する。ML-DSA-65 と Ed25519 の2つの署名を並べた 3373 バイトを返す。
    ///
    /// # Errors
    /// 署名が作れなかったとき [`Error::InvalidSignature`]（通常は起きない）。
    pub fn sign<R: CryptoRng + ?Sized>(
        &self,
        purpose: Purpose,
        message: &[u8],
        rng: &mut R,
    ) -> Result<[u8; SIGNATURE_LEN]> {
        let context = purpose.context();
        let ml = self
            .ml
            .sign_randomized(message, context, rng)
            .map_err(|_| Error::InvalidSignature)?;
        let ed = self.ed.sign(&ed_message(context, message));
        let mut out = [0u8; SIGNATURE_LEN];
        out[..3309].copy_from_slice(&ml.encode());
        out[3309..].copy_from_slice(&ed.to_bytes());
        Ok(out)
    }
}

/// 署名を確かめる側の公開鍵。
#[derive(Clone, PartialEq)]
pub struct PublicKey {
    ml: ml_dsa::VerifyingKey<MlDsa65>,
    ed: ed25519_dalek::VerifyingKey,
}

impl core::fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("sign::PublicKey(..)")
    }
}

impl PublicKey {
    /// 1984 バイトから作る。
    ///
    /// # Errors
    /// 長さが違う、または Ed25519 の公開鍵が正しくないとき [`Error::InvalidKey`]。
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != PUBLIC_KEY_LEN {
            return Err(Error::InvalidKey);
        }
        let encoded = EncodedVerifyingKey::<MlDsa65>::try_from(&bytes[..1952])
            .map_err(|_| Error::InvalidKey)?;
        let ml = ml_dsa::VerifyingKey::<MlDsa65>::decode(&encoded);
        let ed_bytes: [u8; 32] = bytes[1952..].try_into().map_err(|_| Error::InvalidKey)?;
        let ed =
            ed25519_dalek::VerifyingKey::from_bytes(&ed_bytes).map_err(|_| Error::InvalidKey)?;
        Ok(Self { ml, ed })
    }

    /// 1984 バイトにする。
    #[must_use]
    pub fn to_bytes(&self) -> [u8; PUBLIC_KEY_LEN] {
        let mut out = [0u8; PUBLIC_KEY_LEN];
        out[..1952].copy_from_slice(&self.ml.to_bytes());
        out[1952..].copy_from_slice(self.ed.as_bytes());
        out
    }

    /// 署名を確かめる。ML-DSA-65 と Ed25519 の**両方**が通ったときだけ `Ok`。
    ///
    /// 両方を必ず確かめてから結果を返す（片方が通らなくても、もう片方を飛ばさない）。
    ///
    /// # Errors
    /// 長さが違う、または署名が通らないとき [`Error::InvalidSignature`]。
    pub fn verify(&self, purpose: Purpose, message: &[u8], signature: &[u8]) -> Result<()> {
        if signature.len() != SIGNATURE_LEN {
            return Err(Error::InvalidSignature);
        }
        let context = purpose.context();
        let ml_ok = EncodedSignature::<MlDsa65>::try_from(&signature[..3309])
            .ok()
            .and_then(|encoded| ml_dsa::Signature::<MlDsa65>::decode(&encoded))
            .is_some_and(|sig| self.ml.verify_with_context(message, context, &sig));
        let ed_ok = <[u8; 64]>::try_from(&signature[3309..])
            .ok()
            .map(|bytes| ed25519_dalek::Signature::from_bytes(&bytes))
            .is_some_and(|sig| {
                self.ed
                    .verify_strict(&ed_message(context, message), &sig)
                    .is_ok()
            });
        if ml_ok & ed_ok {
            Ok(())
        } else {
            Err(Error::InvalidSignature)
        }
    }
}
