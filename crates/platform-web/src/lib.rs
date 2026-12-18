//! 端末の機能の窓口の Web 版。
//!
//! 画面は [`Session`] で作品を開く。保存は別の wasm（`storage-worker`）が裏で行い、
//! 同じ作品を書けるタブを1つに限る。どちらも画面の技術には依存しない。

pub mod decode;
pub mod slots;
pub mod store;

#[cfg(target_family = "wasm")]
mod browser;
#[cfg(target_family = "wasm")]
mod client;
#[cfg(target_family = "wasm")]
mod files;
#[cfg(target_family = "wasm")]
mod message;
#[cfg(target_family = "wasm")]
mod session;
#[cfg(target_family = "wasm")]
pub mod worker;
#[cfg(target_family = "wasm")]
mod works;

#[cfg(target_family = "wasm")]
pub use browser::{ask_keep, is_kept, keep_data, usage};
#[cfg(target_family = "wasm")]
pub use session::{Closing, Session, ShelfSession};
#[cfg(target_family = "wasm")]
pub use works::WebWorks;
