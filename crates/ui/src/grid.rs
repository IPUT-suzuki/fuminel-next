//! 表紙の格子の寸法と、見える冊数の計算（#411）。gpui の `App` を使わないので、単体試験で数を確かめられる。
//!
//! 列の数は棚の幅で決める。表紙の幅は、棚の幅を列で等しく分けた値（整数）。高さは幅の 4/3（[`crate::cover_height`]）。
//! 最後に書いた本の横長の1枚（[`crate::Lead`]）は、格子の前に1枚だけ置く。

use crate::cover::cover_height;

/// 表紙の幅の下限。列の数は、これが入るだけ。1000px 幅のパソコンは5列、390px のスマホは2列になる。
pub const GRID_MIN: f32 = 150.;

/// 表紙の大きさ。列の数と間隔が変わる（#412）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Density {
    /// 詰める
    Tight,
    /// ふつう
    #[default]
    Normal,
    /// ゆったり
    Roomy,
}

impl Density {
    pub const ALL: [Density; 3] = [Density::Tight, Density::Normal, Density::Roomy];

    /// 端末に残す名前。
    pub fn id(self) -> &'static str {
        match self {
            Density::Tight => "tight",
            Density::Normal => "normal",
            Density::Roomy => "roomy",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|density| density.id() == id)
    }

    /// 窓に出す名前。
    pub fn name(self) -> &'static str {
        match self {
            Density::Tight => "詰める",
            Density::Normal => "ふつう",
            Density::Roomy => "ゆったり",
        }
    }

    /// 表紙の幅の下限。列の数は、これが入るだけ。
    pub fn min_width(self, narrow: bool) -> f32 {
        match (self, narrow) {
            (Density::Tight, true) => 110.,
            (Density::Tight, false) => 120.,
            (Density::Normal, _) => GRID_MIN,
            (Density::Roomy, _) => 200.,
        }
    }

    /// (表紙の間, 棚の左右の余白)
    fn spacing(self, narrow: bool) -> (f32, f32) {
        match (self, narrow) {
            (Density::Tight, true) => (8., 12.),
            (Density::Tight, false) => (10., 20.),
            (Density::Normal, true) => (12., 16.),
            (Density::Normal, false) => (16., 24.),
            (Density::Roomy, true) => (16., 20.),
            (Density::Roomy, false) => (24., 32.),
        }
    }
}

/// 本棚の表紙に出す情報（#412）。端末に残す形（[`ShelfInfo::encode`]）も持つ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShelfInfo {
    /// 字数
    pub count: bool,
    /// 最後に書いた日
    pub date: bool,
    /// 文の続き
    pub excerpt: bool,
}

impl ShelfInfo {
    pub const DEFAULT: ShelfInfo = ShelfInfo {
        count: true,
        date: true,
        excerpt: true,
    };

    pub fn encode(self) -> String {
        [
            (self.count, "count"),
            (self.date, "date"),
            (self.excerpt, "excerpt"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect::<Vec<_>>()
        .join(",")
    }

    /// 知らない名前は無視する。
    pub fn decode(text: &str) -> Self {
        let has = |name| text.split(',').any(|part| part == name);
        Self {
            count: has("count"),
            date: has("date"),
            excerpt: has("excerpt"),
        }
    }
}

/// 表紙の格子の寸法。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// 列の数
    pub cols: usize,
    /// 表紙の幅
    pub width: f32,
    /// 表紙の間（縦も横も）
    pub gap: f32,
    /// 棚の左右の余白
    pub pad_side: f32,
    pub pad_top: f32,
    pub pad_bottom: f32,
}

impl Grid {
    /// 表紙の高さ。
    pub fn height(&self) -> f32 {
        cover_height(self.width)
    }

    /// 段から段への送り（表紙の高さ + 間）。
    pub fn pitch(&self) -> f32 {
        self.height() + self.gap
    }

    /// `count` 冊を並べる段の数。
    pub fn rows(&self, count: usize) -> usize {
        count.div_ceil(self.cols)
    }
}

/// 棚の幅（左の帯を引いたあと）と大きさから、格子の寸法を決める。
pub fn grid(shelf: f32, narrow: bool, density: Density) -> Grid {
    let (gap, pad_side) = density.spacing(narrow);
    let (pad_top, pad_bottom) = if narrow { (4., 20.) } else { (20., 28.) };
    let inner = (shelf - 2. * pad_side).max(0.);
    let cols = (((inner + gap) / (density.min_width(narrow) + gap)).floor() as usize).max(1);
    let width = ((inner - gap * (cols - 1) as f32) / cols as f32)
        .floor()
        .max(1.);
    Grid {
        cols,
        width,
        gap,
        pad_side,
        pad_top,
        pad_bottom,
    }
}

/// 最後に書いた本の、横長の1枚の高さ。
pub fn lead_height(narrow: bool) -> f32 {
    if narrow { 80. } else { 88. }
}

/// 縦 `height` の棚に、送らずに全部見える表紙の数。段の途中までしか見えない段は数えない。
/// `lead` は、格子の前に横長の1枚を置くか。`count` は並べる冊数。
pub fn visible_covers(grid: &Grid, height: f32, lead: bool, narrow: bool, count: usize) -> usize {
    let top = grid.pad_top
        + if lead {
            lead_height(narrow) + grid.gap
        } else {
            0.
        };
    // 最後の段の下の間は要らない
    let rows = ((height - top + grid.gap) / grid.pitch()).floor().max(0.) as usize;
    (rows * grid.cols).min(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, rail_width};

    const KINDS: [Kind; 5] = [
        Kind::Machine,
        Kind::Morph,
        Kind::Cursor,
        Kind::Margin,
        Kind::Dot,
    ];

    #[test]
    fn columns_follow_the_width() {
        // パソコン 1000px 幅（左の帯を引いたあと）は5列、スマホ 390px は2列
        for kind in KINDS {
            let desktop = grid(1000. - rail_width(kind), false, Density::Normal);
            assert_eq!(desktop.cols, 5, "{kind:?}");
            assert_eq!(grid(390., true, Density::Normal).cols, 2);
        }
        // 狭ければ減り、広ければ増える。いつも1列はある
        assert_eq!(grid(0., true, Density::Normal).cols, 1);
        assert_eq!(grid(200., true, Density::Normal).cols, 1);
        assert_eq!(grid(600., true, Density::Normal).cols, 3);
        assert_eq!(grid(1400., false, Density::Normal).cols, 8);
        assert_eq!(grid(1920., false, Density::Normal).cols, 11);
        for narrow in [false, true] {
            let mut before = 0;
            for shelf in (0..2400).step_by(10) {
                let cols = grid(shelf as f32, narrow, Density::Normal).cols;
                // 広くなって列が減ることはない
                assert!(cols >= before, "{shelf}: {cols} < {before}");
                before = cols;
            }
        }
    }

    #[test]
    fn covers_fill_the_width_without_overflowing() {
        for density in Density::ALL {
            for narrow in [false, true] {
                for shelf in (200..2400).step_by(7) {
                    let g = grid(shelf as f32, narrow, density);
                    let used = g.cols as f32 * g.width + (g.cols - 1) as f32 * g.gap;
                    let inner = shelf as f32 - 2. * g.pad_side;
                    assert!(used <= inner, "{density:?} {shelf}: {used} > {inner}");
                    // 整数に丸めた分しか余らない
                    assert!(inner - used < g.cols as f32 + 0.001, "{shelf}");
                    if g.cols > 1 {
                        assert!(g.width >= density.min_width(narrow), "{shelf}: {}", g.width);
                    }
                }
            }
        }
    }

    #[test]
    fn density_changes_columns_and_gap() {
        // パソコン（左の帯を引いた 928px）：詰めるほど列が多く、間が狭い
        let [tight, normal, roomy] = Density::ALL.map(|density| grid(928., false, density));
        assert_eq!((tight.cols, normal.cols, roomy.cols), (6, 5, 3));
        assert!(tight.gap < normal.gap && normal.gap < roomy.gap);
        // スマホ 390px：3列・2列・1列
        let [tight, normal, roomy] = Density::ALL.map(|density| grid(390., true, density));
        assert_eq!((tight.cols, normal.cols, roomy.cols), (3, 2, 1));
        assert!(tight.gap < normal.gap && normal.gap < roomy.gap);
        // 選ばない端末は、ふつう
        assert_eq!(Density::default(), Density::Normal);
    }

    #[test]
    fn shelf_info_round_trips() {
        for bits in 0..8u8 {
            let info = ShelfInfo {
                count: bits & 1 != 0,
                date: bits & 2 != 0,
                excerpt: bits & 4 != 0,
            };
            assert_eq!(ShelfInfo::decode(&info.encode()), info, "{bits}");
        }
        // 知らない名前は無視する
        let only_count = ShelfInfo::decode("count,goal");
        assert!(only_count.count && !only_count.date && !only_count.excerpt);
    }

    #[test]
    fn density_names_round_trip() {
        for density in Density::ALL {
            assert_eq!(Density::from_id(density.id()), Some(density));
        }
        assert_eq!(Density::from_id("huge"), None);
    }

    #[test]
    fn rows_round_up() {
        let g = grid(390., true, Density::Normal);
        assert_eq!(g.rows(0), 0);
        assert_eq!(g.rows(1), 1);
        assert_eq!(g.rows(2), 1);
        assert_eq!(g.rows(3), 2);
        assert_eq!(g.rows(40), 20);
        assert_eq!(grid(936., false, Density::Normal).rows(40), 8);
    }

    #[test]
    fn forty_books_show_ten_on_a_desktop_and_four_on_a_phone() {
        for kind in KINDS {
            // パソコンは 1000×640。上の帯（48px）を引く。最後に書いた本の1枚がある
            let desktop = grid(1000. - rail_width(kind), false, Density::Normal);
            let shown = visible_covers(&desktop, 640. - 48., true, false, 40);
            assert_eq!(shown, 10, "{kind:?}");
        }
        // スマホは 390×720。上の帯（48px）と、探す欄（約50px）を引く
        let phone = grid(390., true, Density::Normal);
        let shown = visible_covers(&phone, 720. - 48. - 50., true, true, 40);
        assert!(shown >= 4, "{shown}");
    }

    #[test]
    fn visible_covers_count_whole_rows_only() {
        let g = grid(936., false, Density::Normal);
        // 段の高さに1pxでも足りなければ、その段は数えない
        let two_rows = g.pad_top + 2. * g.height() + g.gap;
        assert_eq!(visible_covers(&g, two_rows, false, false, 40), 10);
        assert_eq!(visible_covers(&g, two_rows - 1., false, false, 40), 5);
        // 冊数より多くは数えない
        assert_eq!(visible_covers(&g, 10_000., false, false, 7), 7);
        assert_eq!(visible_covers(&g, 0., false, false, 7), 0);
        // 最後に書いた本の1枚を置けば、その分だけ減る
        assert!(
            visible_covers(&g, two_rows, true, false, 40)
                < visible_covers(&g, two_rows, false, false, 40)
        );
    }
}
