//! 変更の記録とまとめの形、端末への保存、同期。
//!
//! 通信・ファイル・時計には触らない。[`Replica`] に届いたものを渡し、送るものと保存するものを受け取る。

mod codec;
mod edit;
mod file;
mod message;
mod pack;
mod record;
mod replica;
mod snapshot;

pub use edit::{Author, Pos, anchor, append_paragraph, edit, replace, rewrite, rewrite_by};
pub use file::{Damaged, readable};
pub use message::{Blob, ToDevice, ToServer, Upload};
pub use pack::{CRYPTO_OVERHEAD, PADDING, sealed_size};
pub use record::{Record, Sealed, Stamp};
pub use replica::{Replica, Save, Stored};
pub use snapshot::{Head, PartKind, Snapshot};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// 形に合わないバイト列
    Malformed,
    /// 知らない版の形。アプリを新しくする必要がある
    Format,
    /// まとめの部分が足りない
    MissingPart(Stamp),
    /// まとめを開き直した中身が、元と違う
    SnapshotDiffers,
    /// 届いた番号が続いていない
    Gap { expected: u64, got: u64 },
    /// 同じ端末の番号で、手元に無い記録がクラウドにある。
    /// 保存したはずの記録が端末から消えたか、端末のデータが写された
    IdentityReused,
    /// ロックした本文は書き換えられない
    Locked,
    /// 見ていた段落の版が、今の版と違う
    Stale,
    /// 端末のファイルの途中が壊れている
    Damaged(Damaged),
}
