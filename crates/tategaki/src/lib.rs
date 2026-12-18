//! 縦書き・横書きの本文を編集する中核。描画には依存しない。
//!
//! 座標は2つの軸で表す。行に沿う軸が inline（縦書きでは下向き）、行から行へ進む軸が
//! block（縦書きでは左向き）。画面の x・y への変換は描く側が行う。
//!
//! 本文の持ち主は `model` で、[`Editor`] は自分では本文を直さない。書き換えは [`model::Edit`] にして返す。
//! 呼ぶ側は、それを記録にしてから [`Editor::done`] を呼ぶ。ほかの端末の変更が入ったときは
//! [`Editor::refresh`] を呼ぶ。変換の途中の文字だけは、記録にせず [`Editor`] が持つ。

mod diff;
mod document;
mod editor;
mod history;
mod layout;
mod paragraph;

pub use document::{Document, Paragraph};
pub use editor::{Decorations, Editor, Movement, Outline, Shelved, Viewpoint};
pub use jlreq::Affinity;
pub use layout::{Glyph, GlyphKind, Goal, Metrics, Span, Typesetter};
pub use model::parse;
pub use model::{Edit, Pos};
pub use paragraph::ParagraphLayout;
