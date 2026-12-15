//! 作品と端末の識別子。どちらも秘密ではない（運営にも見える）。

use core::fmt;

use crate::error::{Error, Result};

macro_rules! id16 {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name([u8; 16]);

        impl $name {
            /// 16 バイトから作る。
            #[must_use]
            pub const fn from_bytes(bytes: [u8; 16]) -> Self {
                Self(bytes)
            }

            /// 長さを確かめて作る。
            ///
            /// # Errors
            /// 16 バイトでなければ [`Error::InvalidLength`]。
            pub fn from_slice(bytes: &[u8]) -> Result<Self> {
                Ok(Self(bytes.try_into().map_err(|_| Error::InvalidLength)?))
            }

            /// 中身。
            #[must_use]
            pub const fn as_bytes(&self) -> &[u8; 16] {
                &self.0
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "("))?;
                for byte in self.0 {
                    write!(f, "{byte:02x}")?;
                }
                f.write_str(")")
            }
        }
    };
}

id16! {
    /// 作品の id（16 バイト）。
    WorkId
}

id16! {
    /// 端末の id（16 バイト）。作品の中で、端末ごとに違う値にする。
    DeviceId
}
