//! 暗号と同期の速さを、ブラウザ（Web の裏の処理）と実機で測る試作（捨てる前提）。
//!
//! 測る処理は `text`（決まった種で作る文章）と `work`（20万字の作品と、測る操作）にあり、
//! どの端末でも動く。ブラウザから呼ぶ入口は `web`。

mod text;
mod work;

pub use work::{Clock, Facts, Spec, Spread, TAIL, Work};

#[cfg(target_family = "wasm")]
mod web;
