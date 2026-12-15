use crate::{Mark, ParaId};

/// 本文の位置。段落と、その中の UTF-8 のバイト位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pos {
    pub para: ParaId,
    pub byte: usize,
}

/// 本文の範囲の置き換え。本文のエディタが作り、記録を作る側に渡す。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: Pos,
    pub end: Pos,
    /// 改行で段落を分ける
    pub text: String,
    /// 置き換えたあとの飾り。`text` の何行目かと、その段落の中での飾り。
    ///
    /// 文字が今と同じなら、範囲にかかる飾りをこのとおりにする。文字が替わるなら、入れた文字の傍点だけを
    /// このとおりにし、ほかは足りない飾りを足すだけで、今ある飾りは外さない。目印はどちらでも外さない。
    /// `None` なら、書き換えたときの飾りの規則に任せる
    pub marks: Option<Vec<(usize, Mark)>>,
}
