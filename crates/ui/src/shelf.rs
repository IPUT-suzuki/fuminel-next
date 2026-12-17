//! 本棚の寸法と、本を段に並べる計算。gpui の `App` を使わないので、単体試験で見える冊数を確かめられる。
//!
//! 値は #149 の見本の CSS から写した（設計：#219）。本の大きさは「部品の大きさ」の倍率を掛けない。

use std::ops::Range;

use crate::look::Kind;

/// 題名が空の作品に出す名前。薄い色で出す。
pub const UNTITLED: &str = "無題の作品";

/// 空（空白だけも含む）の題名か。
pub fn is_untitled(title: &str) -> bool {
    title.trim().is_empty()
}

/// 背や窓に出す題名。空なら [`UNTITLED`]。探す欄も、この出している文字に当てる。
pub fn shown_title(title: &str) -> &str {
    if is_untitled(title) { UNTITLED } else { title }
}

/// 題名の長さの段。題名の大きさを決める。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    /// 9字まで
    Short,
    /// 10〜15字
    Medium,
    /// 16字から
    Long,
}

/// 題名の長さの段。`char` の数で決め、空の題名は [`UNTITLED`] の5字として数える。
pub fn length(title: &str) -> Length {
    match shown_title(title).chars().count() {
        0..=9 => Length::Short,
        10..=15 => Length::Medium,
        _ => Length::Long,
    }
}

/// 題名の組み方。縦書きの部品（[`crate::vertical`]）に渡す。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Titling {
    pub size: f32,
    /// 行から行への送り
    pub pitch: f32,
    /// 1行（縦書きでは1列）の長さ
    pub extent: f32,
    /// 入らなければ、「…」で切る行の数
    pub max_lines: usize,
}

/// 題名の行送りは、大きさのこの倍。
pub const TITLE_PITCH: f32 = 1.3;
/// 題名の行の数の上限。
pub const TITLE_LINES: usize = 3;

/// 棚と段の寸法。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dims {
    /// 本の高さ
    pub height: f32,
    /// 段の間（縦）
    pub row_gap: f32,
    /// 本の間（横）
    pub book_gap: f32,
    /// 棚の余白
    pub pad_top: f32,
    pub pad_side: f32,
    pub pad_bottom: f32,
    /// 開いた本の幅。`None` は、棚の幅いっぱいで1段を占める
    pub open_width: Option<f32>,
}

pub fn dims(kind: Kind, narrow: bool) -> Dims {
    let dot = kind == Kind::Dot;
    let margin = kind == Kind::Margin;
    if narrow {
        Dims {
            height: 206.,
            row_gap: if dot { 17. } else { 12. },
            book_gap: if margin {
                0.
            } else if dot {
                13.
            } else {
                7.
            },
            pad_top: if dot { 12. } else { 10. },
            pad_side: if dot { 17. } else { 14. },
            pad_bottom: if dot { 22. } else { 20. },
            open_width: None,
        }
    } else {
        Dims {
            height: 238.,
            row_gap: if dot { 20. } else { 16. },
            book_gap: if margin {
                0.
            } else if dot {
                14.
            } else {
                9.
            },
            pad_top: if dot { 18. } else { 14. },
            pad_side: if dot { 24. } else { 22. },
            pad_bottom: if dot { 28. } else { 26. },
            open_width: Some(336.),
        }
    }
}

/// 背の題名の欄の長さから引く量。札や余白の分。
fn spine_loss(kind: Kind) -> f32 {
    match kind {
        Kind::Machine => 22.,
        Kind::Morph => 12.,
        Kind::Dot => 20.,
        Kind::Cursor | Kind::Margin => 0.,
    }
}

/// 背の題名の組み方。
pub fn spine_title(kind: Kind, narrow: bool, length: Length) -> Titling {
    let size = match (narrow, length) {
        (false, Length::Short) => 18.,
        (false, Length::Medium) => 15.5,
        (false, Length::Long) => 14.,
        (true, Length::Short) => 17.,
        (true, Length::Medium) => 14.5,
        (true, Length::Long) => 13.,
    };
    let base = if narrow { 112. } else { 154. };
    Titling {
        size,
        pitch: size * TITLE_PITCH,
        extent: base - spine_loss(kind),
        max_lines: TITLE_LINES,
    }
}

/// 開いた本の題名の大きさ。
pub fn open_title_size(kind: Kind, narrow: bool, length: Length) -> f32 {
    match length {
        // スマホの機材とドットは、9字までを少し小さくする
        Length::Short if narrow && matches!(kind, Kind::Machine | Kind::Dot) => 21.,
        Length::Short => 25.,
        Length::Medium => 19.,
        Length::Long => 16.,
    }
}

/// 背の幅の下限。字数が少ない本の幅。
const SPINE_MIN: f32 = 50.;

/// 背の幅。字数が多いほど厚くし、15万字で止める。題名の列が多ければ、列の幅を取る。
///
/// `columns` は題名を組んだ列の数。四捨五入した値を返す。
pub fn spine_width(
    count: Option<usize>,
    columns: usize,
    length: Length,
    kind: Kind,
    narrow: bool,
) -> f32 {
    let thick = if narrow { 26. } else { 44. };
    let share = (count.unwrap_or(0) as f32 / 150_000.).sqrt().min(1.);
    let by_count = SPINE_MIN + share * thick;
    let size = spine_title(kind, narrow, length).size;
    let margin = match kind {
        Kind::Machine => 22.,
        Kind::Dot => 20.,
        _ => 12.,
    };
    let by_title = columns as f32 * size * TITLE_PITCH + margin;
    by_count.max(by_title).round()
}

/// 字数の書き方。1万字未満は「3,210字」、1万字からは0.1万の位で切り捨てて「6.1万字」（「.0」は書かない）。
/// 読めない（`None`）ときは出さない。
pub fn count_label(count: Option<usize>) -> Option<String> {
    let count = count?;
    if count < 10_000 {
        let digits = count.to_string();
        let mut label = String::new();
        for (at, digit) in digits.chars().enumerate() {
            if at > 0 && (digits.len() - at) % 3 == 0 {
                label.push(',');
            }
            label.push(digit);
        }
        return Some(format!("{label}字"));
    }
    // 0.1万（1,000字）の数
    let tenths = count / 1000;
    Some(if tenths % 10 == 0 {
        format!("{}万字", tenths / 10)
    } else {
        format!("{}.{}万字", tenths / 10, tenths % 10)
    })
}

/// 本を段に分ける。`widths` は並びの順の幅（開いた本があれば先頭）。
///
/// 右から左へ、入るだけ同じ段に詰める。入らなければ次の段にする。棚より広い本は、それだけで1段。
/// 返すのは、段ごとの `widths` の範囲。
pub fn pack(widths: &[f32], shelf: f32, gap: f32) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    let mut used = 0.;
    for (at, width) in widths.iter().enumerate() {
        let next = if at == start {
            *width
        } else {
            used + gap + width
        };
        if at > start && next > shelf {
            rows.push(start..at);
            start = at;
            used = *width;
        } else {
            used = next;
        }
    }
    if start < widths.len() {
        rows.push(start..widths.len());
    }
    rows
}

/// 背の色の番号（0〜3）。作品の名前の FNV-1a（32bit）を4で割った余り。並べ替えで色が変わらない。
pub fn spine_color(name: &str) -> usize {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in name.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    (hash % 4) as usize
}
