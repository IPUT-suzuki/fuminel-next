//! 本棚の寸法と、本を段に並べる計算。gpui の `App` を使わないので、単体試験で見える冊数を確かめられる。
//!
//! 値は #149 の見本の CSS から写した（設計：#219）。本の大きさは「部品の大きさ」の倍率を掛けない。

use std::{cmp::Ordering, ops::Range};

use crate::look::Kind;

/// 題名が空の作品に出す名前。薄い色で出す。
pub const UNTITLED: &str = "無題の作品";

/// この冊数からは、探す欄と並べ替えを出す。
pub const MANY: usize = 8;

/// 「作品の操作」ボタンの押せる高さ。背・開いた本の中の下端に置く（#351）。スマホは28px 以上。
pub fn more_button_height(narrow: bool) -> f32 {
    if narrow { 28. } else { 30. }
}

/// 背の下端に、ボタンのために空ける高さ。字数・日付の下の余白（8px）を、ボタンが使う。
pub fn more_reserve(narrow: bool) -> f32 {
    more_button_height(narrow) - 8.
}

/// ゴミ箱の一覧の、題名の下の1行。「1,820字　12月1日に入れた」。どちらも無ければ空。
pub fn trash_detail(count: Option<usize>, day: Option<&str>) -> String {
    let count = count_label(count);
    let day = day.map(|day| format!("{day}に入れた"));
    [count, day]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("　")
}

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

/// 日付「10月26日」（11.5px）の幅。折り返さずに入る長さ。
const DATE_WIDTH: f32 = 50.;

/// 背の左右の余白（日付の両わき）。機材は背の縁の影が内側に食い込む。
fn date_side(kind: Kind) -> f32 {
    match kind {
        Kind::Machine => 2.,
        _ => 0.,
    }
}

/// 日付が割れない、背の幅の下限。
pub fn date_min(kind: Kind) -> f32 {
    SPINE_MIN.max(DATE_WIDTH + 2. * date_side(kind))
}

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
    let floor = date_min(kind);
    let by_count = floor + share * thick;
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

/// 出している題名（題名の無い作品は「無題の作品」）に、探す言葉が含まれるもの。英字の大文字と小文字は区別しない。
/// 探す言葉が空なら、全部。`title` は、作品から題名を取り出す。
pub fn filter_by<T: Clone>(rows: &[T], query: &str, title: impl Fn(&T) -> &str) -> Vec<T> {
    if query.is_empty() {
        return rows.to_vec();
    }
    let query = query.to_ascii_lowercase();
    rows.iter()
        .filter(|row| {
            shown_title(title(row))
                .to_ascii_lowercase()
                .contains(&query)
        })
        .cloned()
        .collect()
}

/// 字数の多い順に並べる。同じものは、元の並びのまま。読めない字数は最後。
pub fn sort_by_count<T>(rows: &mut [T], count: impl Fn(&T) -> Option<usize>) {
    rows.sort_by(|a, b| match (count(a), count(b)) {
        (Some(a), Some(b)) => b.cmp(&a),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    });
}

/// 題名の順に並べる。題名の無い作品は最後。同じものは、元の並びのまま。
/// `compare` は題名どうしの比べ方（画面では日本語の並び）。
pub fn sort_by_title<T>(
    rows: &mut [T],
    title: impl Fn(&T) -> &str,
    compare: impl Fn(&str, &str) -> Ordering,
) {
    rows.sort_by(|a, b| {
        let (a, b) = (title(a), title(b));
        is_untitled(a)
            .cmp(&is_untitled(b))
            .then_with(|| compare(a, b))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Kind; 5] = [
        Kind::Machine,
        Kind::Morph,
        Kind::Cursor,
        Kind::Margin,
        Kind::Dot,
    ];

    #[test]
    fn more_button_fits_in_the_spine_and_is_big_enough_to_press() {
        for narrow in [false, true] {
            assert!(more_button_height(narrow) >= if narrow { 28. } else { 30. });
            // 字数・日付の下の余白（8px）に収まらない分だけ、背の下を空ける
            assert_eq!(more_reserve(narrow), more_button_height(narrow) - 8.);
        }
    }

    #[test]
    fn trash_detail_joins_count_and_day_and_skips_missing() {
        assert_eq!(
            trash_detail(Some(1820), Some("12月1日")),
            "1,820字　12月1日に入れた"
        );
        assert_eq!(trash_detail(None, Some("今日")), "今日に入れた");
        assert_eq!(trash_detail(Some(0), None), "0字");
        assert_eq!(trash_detail(None, None), "");
    }

    #[test]
    fn length_is_counted_by_chars_and_blank_counts_as_untitled() {
        assert_eq!(length("123456789"), Length::Short);
        assert_eq!(length("1234567890"), Length::Medium);
        assert_eq!(length("123456789012345"), Length::Medium);
        assert_eq!(length("1234567890123456"), Length::Long);
        // 空は「無題の作品」の5字。空白だけも同じ
        assert_eq!(length(""), Length::Short);
        assert_eq!(length("　 "), Length::Short);
        // 絵文字や珍しい漢字も1字
        assert_eq!(length("😀😀😀😀😀😀😀😀😀"), Length::Short);
        assert_eq!(length("𠮷野家𠮷野家𠮷野家𠮷野家"), Length::Medium);
    }

    #[test]
    fn untitled_shows_its_name() {
        assert_eq!(shown_title(""), UNTITLED);
        assert_eq!(shown_title(" \u{3000}"), UNTITLED);
        assert_eq!(shown_title("夜"), "夜");
    }

    #[test]
    fn pack_fills_rows_and_keeps_wide_books_alone() {
        // 入るだけ詰める。間（gap）も数える
        assert_eq!(pack(&[50., 50., 50.], 110., 5.), vec![0..2, 2..3]);
        assert_eq!(pack(&[50., 50., 50.], 160., 5.), vec![0..3]);
        // ちょうど入る
        assert_eq!(pack(&[50., 50.], 105., 5.), vec![0..2]);
        assert_eq!(pack(&[50., 50.], 104.9, 5.), vec![0..1, 1..2]);
        // 棚より広い本は、それだけで1段
        assert_eq!(pack(&[10., 300., 10.], 100., 0.), vec![0..1, 1..2, 2..3]);
        assert_eq!(pack(&[], 100., 0.), Vec::<Range<usize>>::new());
        assert_eq!(pack(&[40.], 0., 0.), vec![0..1]);
    }

    #[test]
    fn pack_covers_every_book_once_in_order() {
        let widths: Vec<f32> = (0..300).map(|k| 50. + (k * 37 % 45) as f32).collect();
        for shelf in [0., 80., 358., 960.] {
            let rows = pack(&widths, shelf, 9.);
            let mut next = 0;
            for row in &rows {
                assert_eq!(row.start, next);
                assert!(row.end > row.start, "空の段がある");
                if row.len() > 1 {
                    let used: f32 =
                        widths[row.clone()].iter().sum::<f32>() + 9. * (row.len() - 1) as f32;
                    assert!(used <= shelf, "段が棚より広い");
                }
                next = row.end;
            }
            assert_eq!(next, widths.len());
        }
    }

    #[test]
    fn spine_width_grows_with_count_and_stops_at_150_thousand() {
        for kind in KINDS {
            for narrow in [false, true] {
                let at = |count| spine_width(count, 1, Length::Short, kind, narrow);
                let floor = date_min(kind);
                assert_eq!(at(None), floor);
                assert_eq!(at(Some(0)), floor);
                let thick = if narrow { 26. } else { 44. };
                assert_eq!(at(Some(150_000)), floor + thick);
                assert_eq!(at(Some(10_000_000)), at(Some(150_000)));
                assert!(at(Some(1_000)) < at(Some(50_000)));
                assert!(at(Some(50_000)) < at(Some(150_000)));
            }
        }
    }

    #[test]
    fn spine_width_takes_title_columns_when_wider_than_count() {
        // 字数が少なくても、題名の列が多ければ列の幅を取る
        let few = spine_width(Some(10), 1, Length::Short, Kind::Margin, false);
        let many = spine_width(Some(10), 3, Length::Short, Kind::Margin, false);
        assert_eq!(few, 50.);
        // 日付が割れない下限は、機材だけ50より広い
        assert_eq!(date_min(Kind::Machine), 54.);
        assert_eq!(date_min(Kind::Dot), 50.);
        assert_eq!(date_min(Kind::Margin), 50.);
        // 3列 × 18 × 1.3 + 12 = 82.2
        assert_eq!(many, 82.);
        // 機材とドットは余白が広い
        assert_eq!(
            spine_width(Some(10), 3, Length::Short, Kind::Machine, false),
            92.
        );
        assert_eq!(
            spine_width(Some(10), 3, Length::Short, Kind::Dot, false),
            90.
        );
        // 厚い本は、題名の列が少なければ字数で決まる
        assert_eq!(
            spine_width(Some(150_000), 1, Length::Long, Kind::Margin, false),
            94.
        );
    }

    #[test]
    fn spine_title_shrinks_with_length_and_loses_room_by_look() {
        for kind in KINDS {
            for narrow in [false, true] {
                let short = spine_title(kind, narrow, Length::Short);
                let medium = spine_title(kind, narrow, Length::Medium);
                let long = spine_title(kind, narrow, Length::Long);
                assert!(short.size > medium.size && medium.size > long.size);
                assert_eq!(long.pitch, long.size * TITLE_PITCH);
                assert_eq!(long.max_lines, TITLE_LINES);
            }
        }
        assert_eq!(spine_title(Kind::Margin, false, Length::Short).extent, 154.);
        assert_eq!(
            spine_title(Kind::Machine, false, Length::Short).extent,
            132.
        );
        assert_eq!(spine_title(Kind::Margin, true, Length::Short).extent, 112.);
    }

    #[test]
    fn dims_differ_for_narrow_and_look() {
        for kind in KINDS {
            assert_eq!(dims(kind, false).open_width, Some(336.));
            assert_eq!(dims(kind, true).open_width, None);
            assert!(dims(kind, true).height < dims(kind, false).height);
        }
        // 余白は、本の間を空けない
        assert_eq!(dims(Kind::Margin, false).book_gap, 0.);
        assert_eq!(dims(Kind::Margin, true).book_gap, 0.);
        assert!(dims(Kind::Dot, false).pad_side > dims(Kind::Machine, false).pad_side);
    }

    #[test]
    fn count_label_writes_thousands_and_tenths_of_ten_thousand() {
        assert_eq!(count_label(None), None);
        assert_eq!(count_label(Some(0)).as_deref(), Some("0字"));
        assert_eq!(count_label(Some(999)).as_deref(), Some("999字"));
        assert_eq!(count_label(Some(3_210)).as_deref(), Some("3,210字"));
        assert_eq!(count_label(Some(9_999)).as_deref(), Some("9,999字"));
        assert_eq!(count_label(Some(10_000)).as_deref(), Some("1万字"));
        assert_eq!(count_label(Some(61_999)).as_deref(), Some("6.1万字"));
        assert_eq!(count_label(Some(60_999)).as_deref(), Some("6万字"));
        assert_eq!(count_label(Some(1_000_000)).as_deref(), Some("100万字"));
    }

    #[test]
    fn spine_color_is_stable_and_in_range() {
        assert_eq!(spine_color("seed1"), spine_color("seed1"));
        let colors: std::collections::HashSet<usize> =
            (0..40).map(|k| spine_color(&format!("seed{k}"))).collect();
        assert!(colors.iter().all(|color| *color < 4));
        assert_eq!(colors.len(), 4, "40冊で4色とも使う");
        // FNV-1a（32bit）の既知の値：空は 0x811c9dc5、4で割った余りは1
        assert_eq!(spine_color(""), 1);
    }

    #[derive(Clone, Debug, PartialEq)]
    struct Book {
        title: &'static str,
        count: Option<usize>,
    }

    fn book(title: &'static str, count: Option<usize>) -> Book {
        Book { title, count }
    }

    #[test]
    fn filter_matches_shown_title_ignoring_ascii_case() {
        let rows = [
            book("星の王子", Some(1)),
            book("Rust 入門", Some(2)),
            book("", Some(3)),
            book("  ", None),
        ];
        let titles = |found: Vec<Book>| found.iter().map(|b| b.title).collect::<Vec<_>>();
        assert_eq!(titles(filter_by(&rows, "", |b| b.title)).len(), 4);
        assert_eq!(titles(filter_by(&rows, "星", |b| b.title)), ["星の王子"]);
        assert_eq!(titles(filter_by(&rows, "rust", |b| b.title)), ["Rust 入門"]);
        assert_eq!(titles(filter_by(&rows, "RUST", |b| b.title)), ["Rust 入門"]);
        // 題名が空の作品は、「無題の作品」に当たる
        assert_eq!(titles(filter_by(&rows, "無題", |b| b.title)), ["", "  "]);
        assert!(filter_by(&rows, "ぜったいにない", |b| b.title).is_empty());
    }

    #[test]
    fn sort_by_count_puts_unreadable_last_and_keeps_ties_in_order() {
        let mut rows = vec![
            book("a", Some(10)),
            book("b", None),
            book("c", Some(300)),
            book("d", Some(10)),
            book("e", None),
        ];
        sort_by_count(&mut rows, |b| b.count);
        let order: Vec<_> = rows.iter().map(|b| b.title).collect();
        assert_eq!(order, ["c", "a", "d", "b", "e"]);
    }

    #[test]
    fn sort_by_title_puts_untitled_last_and_keeps_ties_in_order() {
        let mut rows = vec![
            book("", Some(1)),
            book("ろ", Some(2)),
            book("い", Some(3)),
            book(" ", Some(4)),
            book("い", Some(5)),
        ];
        sort_by_title(&mut rows, |b| b.title, |a, b| a.cmp(b));
        let order: Vec<_> = rows.iter().map(|b| b.count.unwrap()).collect();
        assert_eq!(order, [3, 5, 2, 1, 4]);
    }
}
