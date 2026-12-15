//! 分けたフォントを後から足しても、縦書きの字形と位置が変わらないかを確かめる試作。
pub mod split;

#[cfg(target_family = "wasm")]
mod web;
