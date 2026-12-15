//! 秘密の値の入れ物。使い終えたらメモリを消し、`Debug` では中身を出さない。

use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::{Error, Result};

macro_rules! secret_key {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Zeroize, ZeroizeOnDrop)]
        pub struct $name([u8; 32]);

        impl $name {
            /// 32 バイトから作る。渡した配列は、呼んだ側で消すこと。
            #[must_use]
            pub fn from_bytes(bytes: [u8; 32]) -> Self {
                Self(bytes)
            }

            /// 長さを確かめて作る。
            ///
            /// # Errors
            /// 32 バイトでなければ [`Error::InvalidLength`]。
            pub fn from_slice(bytes: &[u8]) -> Result<Self> {
                let array: [u8; 32] = bytes.try_into().map_err(|_| Error::InvalidLength)?;
                Ok(Self(array))
            }

            /// 乱数から作る。
            #[must_use]
            pub fn generate<R: rand_core::CryptoRng + ?Sized>(rng: &mut R) -> Self {
                let mut bytes = [0u8; 32];
                rng.fill_bytes(&mut bytes);
                let key = Self(bytes);
                bytes.zeroize();
                key
            }

            /// 中身を見る。保管（端末での包み方）のためだけに使う。ログや画面に出さない。
            #[must_use]
            pub fn expose_secret(&self) -> &[u8; 32] {
                &self.0
            }
        }

        impl core::fmt::Debug for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str(concat!(stringify!($name), "(<秘密>)"))
            }
        }
    };
}

secret_key! {
    /// 主鍵。アカウントに1つ。復元コードから作り直せる。作品の鍵を包むのに使う。
    MasterKey
}

secret_key! {
    /// 作品の鍵。作品ごとに別の値。記録とまとめの暗号化に使う。
    WorkKey
}

/// 共有された秘密（鍵の受け渡しの結果）。使い終えたら消す。
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct SharedSecret(pub(crate) [u8; 32]);

impl SharedSecret {
    /// 中身を見る。
    #[must_use]
    pub fn expose_secret(&self) -> &[u8; 32] {
        &self.0
    }
}

impl core::fmt::Debug for SharedSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("SharedSecret(<秘密>)")
    }
}
