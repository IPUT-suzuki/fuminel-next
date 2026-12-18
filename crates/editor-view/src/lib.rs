//! 本文を gpui で描き、打鍵・変換・選択・スクロールを受ける部品。
//!
//! 本文の持ち主は [`Manuscript`] で、ここは写しを描くだけ。使う前に [`key_bindings`] を登録する。

mod bar;
mod geometry;
mod input;
mod keys;
mod menu;
mod paint;
mod tools;
mod view;
mod words;

pub use keys::{ELSEWHERE, SHOWN, key_bindings};
pub use tategaki::{Shelved, Viewpoint};
pub use view::{EditorEvent, EditorView, Manuscript, Mode, Probe, Style};
