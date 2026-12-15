//! 鍵の受け渡し：ML-KEM-768 と X25519 の併用（X-Wing）。
//!
//! 組み方は IETF の X-Wing（draft 06）で、`x-wing` crate をそのまま使う。
//! 片方の方式（ML-KEM か X25519）だけが破れても、受け渡した秘密は守られる。
//! X25519 の「寄与しない点」（出力が全部 0 になる入力）は拒む
//! （`DecapsulationKeyRejectNonContrib`）。
//!
//! 秘密の運び方（[`seal_to`]・[`open_from`]）は、受け取る側の公開鍵で作った共有の秘密から
//! HKDF-SHA256 で暗号化の鍵を作り、AES-256-GCM で包む、KEM-DEM と呼ばれる標準の形。
//! 共有の秘密は呼ぶたびに新しいので、暗号化の鍵も毎回違い、nonce は固定の0でよい。
//!
//! 送る側の本人確認はこの層では行わない（送る側の署名は [`crate::sign`]）。
//! 「文脈」には、何のために渡すか（例：新しい端末の承認、アカウント、端末の id）を入れ、
//! 別の場面に流用されるのを防ぐ。

use aes_gcm::aead::{AeadInOut, Nonce};
use aes_gcm::{Aes256Gcm, KeyInit};
use hkdf::Hkdf;
use rand_core::CryptoRng;
use sha2::Sha256;
use x_wing::{
    DecapsulationKeyRejectNonContrib, Decapsulator, Encapsulate, KeyExport, TryDecapsulate,
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::error::{Error, Result};
use crate::secret::SharedSecret;

/// 公開鍵の長さ（ML-KEM-768 の 1184 + X25519 の 32）。
pub const PUBLIC_KEY_LEN: usize = 1216;
/// 共有の秘密を作るための暗号文の長さ（ML-KEM-768 の 1088 + X25519 の 32）。
pub const CIPHERTEXT_LEN: usize = 1120;
/// 秘密の鍵（種）の長さ。
pub const SEED_LEN: usize = 32;
/// 文脈の長さの上限。
pub const MAX_CONTEXT_LEN: usize = 1024;

const VERSION: u8 = 1;
const TAG_LEN: usize = 16;

/// 受け取る側の公開鍵。
#[derive(Clone, PartialEq, Eq)]
pub struct PublicKey(x_wing::EncapsulationKey);

impl core::fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("exchange::PublicKey(..)")
    }
}

impl PublicKey {
    /// 1216 バイトから作る。ML-KEM の公開鍵の検査（FIPS 203）に通らなければエラー。
    ///
    /// # Errors
    /// 長さが違う、または鍵として正しくないとき [`Error::InvalidKey`]。
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != PUBLIC_KEY_LEN {
            return Err(Error::InvalidKey);
        }
        x_wing::EncapsulationKey::try_from(bytes)
            .map(Self)
            .map_err(|_| Error::InvalidKey)
    }

    /// 1216 バイトにする。
    #[must_use]
    pub fn to_bytes(&self) -> [u8; PUBLIC_KEY_LEN] {
        let mut out = [0u8; PUBLIC_KEY_LEN];
        out.copy_from_slice(&self.0.to_bytes());
        out
    }
}

/// 受け取る側の秘密の鍵。32 バイトの種から作る。使い終えたらメモリを消す。
#[derive(ZeroizeOnDrop)]
pub struct SecretKey {
    #[zeroize(skip)]
    key: DecapsulationKeyRejectNonContrib,
    seed: [u8; SEED_LEN],
}

impl core::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("exchange::SecretKey(<秘密>)")
    }
}

impl SecretKey {
    /// 32 バイトの種から作る。
    #[must_use]
    pub fn from_seed(seed: [u8; SEED_LEN]) -> Self {
        let key = DecapsulationKeyRejectNonContrib::from(seed);
        Self { key, seed }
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
        PublicKey(self.key.encapsulation_key().clone())
    }

    /// 暗号文から共有の秘密を取り出す。
    ///
    /// # Errors
    /// 長さが違う、または X25519 の点が正しくないとき。ML-KEM は暗号文が書き換えられても
    /// エラーにせず、別の秘密を返す（暗黙の拒否）ので、後の認証で失敗する。
    pub fn decapsulate(&self, ciphertext: &[u8]) -> Result<SharedSecret> {
        let ct = x_wing::Ciphertext::try_from(ciphertext).map_err(|_| Error::InvalidLength)?;
        let shared = self
            .key
            .try_decapsulate(&ct)
            .map_err(|_| Error::Authentication)?;
        let mut out = [0u8; 32];
        out.copy_from_slice(&shared);
        Ok(SharedSecret(out))
    }
}

/// 公開鍵に対して、共有の秘密と、それを取り出すための暗号文を作る。
pub fn encapsulate<R: CryptoRng + ?Sized>(
    public: &PublicKey,
    rng: &mut R,
) -> ([u8; CIPHERTEXT_LEN], SharedSecret) {
    let (ct, shared) = public.0.encapsulate_with_rng(rng);
    let mut ciphertext = [0u8; CIPHERTEXT_LEN];
    ciphertext.copy_from_slice(&ct);
    let mut out = [0u8; 32];
    out.copy_from_slice(&shared);
    (ciphertext, SharedSecret(out))
}

fn cipher(shared: &SharedSecret, context: &[u8]) -> Aes256Gcm {
    let hkdf = Hkdf::<Sha256>::new(Some(b"fuminel/v1/exchange"), shared.expose_secret());
    let mut okm = Zeroizing::new([0u8; 32]);
    hkdf.expand(context_info(context).as_slice(), &mut *okm)
        .expect("HKDF の出力長は上限以内");
    Aes256Gcm::new(&(*okm).into())
}

fn context_info(context: &[u8]) -> Vec<u8> {
    let mut info = Vec::with_capacity(8 + context.len());
    info.extend_from_slice(b"key");
    // 文脈の長さは MAX_CONTEXT_LEN 以下なので u16 に収まる
    info.extend_from_slice(
        &u16::try_from(context.len())
            .unwrap_or(u16::MAX)
            .to_be_bytes(),
    );
    info.extend_from_slice(context);
    info
}

fn aad(ciphertext: &[u8], context: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(1 + ciphertext.len() + 2 + context.len());
    aad.push(VERSION);
    aad.extend_from_slice(ciphertext);
    aad.extend_from_slice(
        &u16::try_from(context.len())
            .unwrap_or(u16::MAX)
            .to_be_bytes(),
    );
    aad.extend_from_slice(context);
    aad
}

/// 秘密（主鍵・作品の鍵など）を、受け取る側の公開鍵で包む。
///
/// 形：`版(1) ‖ 鍵の暗号文(1120) ‖ AES-256-GCM の暗号文 ‖ 検査の値(16)`
///
/// # Errors
/// 文脈が長すぎるとき [`Error::InvalidContext`]。
pub fn seal_to<R: CryptoRng + ?Sized>(
    public: &PublicKey,
    context: &[u8],
    plaintext: &[u8],
    rng: &mut R,
) -> Result<Vec<u8>> {
    if context.is_empty() || context.len() > MAX_CONTEXT_LEN {
        return Err(Error::InvalidContext);
    }
    let (ct, shared) = encapsulate(public, rng);
    let cipher = cipher(&shared, context);
    let mut body = Zeroizing::new(plaintext.to_vec());
    cipher
        .encrypt_in_place(
            &Nonce::<Aes256Gcm>::default(),
            &aad(&ct, context),
            &mut *body,
        )
        .map_err(|_| Error::TooLarge)?;
    let mut out = Vec::with_capacity(1 + CIPHERTEXT_LEN + body.len());
    out.push(VERSION);
    out.extend_from_slice(&ct);
    out.extend_from_slice(&body);
    Ok(out)
}

/// [`seal_to`] で包まれたものを開ける。
///
/// # Errors
/// 短い・長さが合わないとき [`Error::InvalidLength`]、版が違うとき [`Error::InvalidFormat`]、
/// 鍵・文脈が違う、または書き換えられているとき [`Error::Authentication`]。
pub fn open_from(secret: &SecretKey, context: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
    if context.is_empty() || context.len() > MAX_CONTEXT_LEN {
        return Err(Error::InvalidContext);
    }
    if sealed.len() < 1 + CIPHERTEXT_LEN + TAG_LEN {
        return Err(Error::InvalidLength);
    }
    if sealed[0] != VERSION {
        return Err(Error::InvalidFormat);
    }
    let ct = &sealed[1..=CIPHERTEXT_LEN];
    let shared = secret.decapsulate(ct)?;
    let cipher = cipher(&shared, context);
    let mut body = sealed[1 + CIPHERTEXT_LEN..].to_vec();
    match cipher.decrypt_in_place(&Nonce::<Aes256Gcm>::default(), &aad(ct, context), &mut body) {
        Ok(()) => Ok(body),
        Err(_) => {
            body.zeroize();
            Err(Error::Authentication)
        }
    }
}
