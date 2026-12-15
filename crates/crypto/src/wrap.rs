//! 主鍵で作品の鍵を包む、開ける。
//!
//! 包みの形（81 バイト）：
//!
//! ```text
//! 版(1) ‖ 塩(32) ‖ AES-256-GCM の暗号文(32) ‖ 検査の値(16)
//! ```
//!
//! 包むたびに乱数の「塩」を選び、主鍵と塩から HKDF-SHA256 で**そのたび別の**暗号化の鍵を
//! 作る。鍵が毎回違うので、nonce は固定の0でよい（同じ鍵で2度使うことが無い）。
//! 塩は256ビットなので、重なる確率は無視できる。追加認証データに版と作品の id を入れ、
//! 別の作品の包みと取り替えても開かない。

use aes_gcm::aead::{AeadInOut, Nonce};
use aes_gcm::{Aes256Gcm, KeyInit};
use hkdf::Hkdf;
use rand_core::CryptoRng;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::error::{Error, Result};
use crate::ids::WorkId;
use crate::secret::{MasterKey, WorkKey};

const VERSION: u8 = 1;
/// 包みの長さ。
pub const WRAPPED_LEN: usize = 1 + 32 + 32 + 16;

fn cipher(master: &MasterKey, salt: &[u8]) -> Aes256Gcm {
    let hkdf = Hkdf::<Sha256>::new(Some(salt), master.expose_secret());
    let mut okm = Zeroizing::new([0u8; 32]);
    hkdf.expand(b"fuminel/v1/wrap-work-key", &mut *okm)
        .expect("HKDF の出力長は上限以内");
    Aes256Gcm::new(&(*okm).into())
}

fn aad(work: WorkId) -> [u8; 17] {
    let mut out = [0u8; 17];
    out[0] = VERSION;
    out[1..].copy_from_slice(work.as_bytes());
    out
}

/// 作品の鍵を、主鍵で包む。
///
/// # Errors
/// 暗号化が失敗したとき [`Error::Authentication`]（通常は起きない）。
pub fn wrap_work_key<R: CryptoRng + ?Sized>(
    master: &MasterKey,
    work: WorkId,
    work_key: &WorkKey,
    rng: &mut R,
) -> Result<Vec<u8>> {
    let mut salt = [0u8; 32];
    rng.fill_bytes(&mut salt);
    let cipher = cipher(master, &salt);
    let mut body = Zeroizing::new(work_key.expose_secret().to_vec());
    cipher
        .encrypt_in_place(&Nonce::<Aes256Gcm>::default(), &aad(work), &mut *body)
        .map_err(|_| Error::Authentication)?;
    let mut out = Vec::with_capacity(WRAPPED_LEN);
    out.push(VERSION);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&body);
    Ok(out)
}

/// 包まれた作品の鍵を開ける。
///
/// # Errors
/// 長さが違うとき [`Error::InvalidLength`]、版が違うとき [`Error::InvalidFormat`]、
/// 主鍵・作品が違う、または書き換えられているとき [`Error::Authentication`]。
pub fn unwrap_work_key(master: &MasterKey, work: WorkId, wrapped: &[u8]) -> Result<WorkKey> {
    if wrapped.len() != WRAPPED_LEN {
        return Err(Error::InvalidLength);
    }
    if wrapped[0] != VERSION {
        return Err(Error::InvalidFormat);
    }
    let cipher = cipher(master, &wrapped[1..33]);
    let mut body = Zeroizing::new(wrapped[33..].to_vec());
    cipher
        .decrypt_in_place(&Nonce::<Aes256Gcm>::default(), &aad(work), &mut *body)
        .map_err(|_| Error::Authentication)?;
    WorkKey::from_slice(&body)
}
