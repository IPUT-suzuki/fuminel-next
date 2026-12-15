//! 原稿を、運営にも読めなくする部品。
//!
//! 設計書 6 章の「仕組み」を実装する。描画にも通信にも依存しない。
//!
//! | 用途 | 方式 | 場所 |
//! |---|---|---|
//! | 記録・まとめの封じ方 | 圧縮 → 長さを隠す詰め物 → AES-256-GCM | [`seal`] |
//! | 主鍵で作品の鍵を包む | HKDF-SHA256 の鍵 + AES-256-GCM | [`wrap`] |
//! | 鍵の受け渡し | ML-KEM-768 + X25519（X-Wing） | [`exchange`] |
//! | 端末の証明 | ML-DSA-65 + Ed25519（両方が通ったときだけ有効） | [`sign`] |
//! | 復元コード | 24語（BIP-0039 の英単語） | [`recovery`] |
//!
//! # 乱数
//!
//! この crate は乱数の元を持たない。乱数が要る関数は、呼び出し側が
//! [`rand_core::CryptoRng`] を渡す。ブラウザでは `crypto.getRandomValues`、ほかでは OS の
//! 乱数を包んで渡す。試験では `getrandom::SysRng` を使っている。
//!
//! # 秘密の扱い
//!
//! 秘密の値（鍵・種・共有の秘密・復元コード）は、使い終えたら（`Drop` で）メモリを消し、
//! `Debug` では中身を出さない。完全には消せない所もある：依存する crate の内部の途中の値
//! （ML-KEM・ML-DSA の展開後の鍵など）は各 crate の `zeroize` に頼る。また Rust や wasm の
//! 仕組み上、値を動かしたときの古い写しまでは消せない。

mod compress;
mod error;
pub mod exchange;
mod ids;
pub mod recovery;
pub mod seal;
mod secret;
pub mod sign;
pub mod wrap;

pub use error::{Error, Result};
pub use ids::{DeviceId, WorkId};
pub use rand_core;
pub use secret::{MasterKey, SharedSecret, WorkKey};
