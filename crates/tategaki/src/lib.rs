//! 縦書き・横書きの本文を編集する中核。描画には依存しない。
//!
//! 座標は2つの軸で表す。行に沿う軸が inline（縦書きでは下向き）、行から行へ進む軸が
//! block（縦書きでは左向き）。画面の x・y への変換は描く側が行う。

mod document;
mod editor;
mod layout;
mod notation;

pub use document::{Document, Mark, MarkKind, Paragraph, Pos};
pub use editor::{Editor, Movement};
pub use jlreq::Affinity;
pub use layout::{Glyph, GlyphKind, Metrics, ParagraphLayout, Span, Typesetter};
pub use notation::parse;

fn  bad(){}
