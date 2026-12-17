//! 本文の書体（Noto Serif JP）を、先に読む分（核）と、後から読む分（部品）に分けて使う。
//!
//! 核は、全部の字の位置を決める表と、よく使う字の輪郭を持つ。組版は核だけでできるので、部品が後から
//! 届いても、行と字の位置は動かない。部品は残りの字の輪郭だけを持ち、その字を描くときに読む。
//! 分けたファイルは `tools/fonts/split.py` で作る。

mod files;
mod loading;
#[cfg(target_family = "wasm")]
mod web;

pub use files::{
    Owner, PARTS, core_file, family, look_file, look_files, owner, part_files, parts_for,
};
pub use loading::{Parts, Want, load};
#[cfg(target_family = "wasm")]
pub use web::{Fonts, install, read_file};

/// gpui での書体名。
pub const FAMILY: &str = "Noto Serif JP";
