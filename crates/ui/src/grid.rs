//! 表紙の格子の寸法と、見える冊数の計算（#411）。gpui の `App` を使わないので、単体試験で数を確かめられる。
//!
//! 列の数は棚の幅で決める。表紙の幅は、棚の幅を列で等しく分けた値（整数）。高さは幅の 4/3（[`crate::cover_height`]）。
//! 最後に書いた本の横長の1枚（[`crate::Lead`]）は、格子の前に1枚だけ置く。

use crate::cover::cover_height;

/// 表紙の幅の下限。列の数は、これが入るだけ。1000px 幅のパソコンは5列、390px のスマホは2列になる。
pub const GRID_MIN: f32 = 150.;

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

/// 棚の幅（左の帯を引いたあと）から、格子の寸法を決める。
pub fn grid(shelf: f32, narrow: bool) -> Grid {
    let (gap, pad_side, pad_top, pad_bottom) = if narrow {
        (12., 16., 4., 20.)
    } else {
        (16., 24., 20., 28.)
    };
    let inner = (shelf - 2. * pad_side).max(0.);
    let cols = (((inner + gap) / (GRID_MIN + gap)).floor() as usize).max(1);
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
            let desktop = grid(1000. - rail_width(kind), false);
            assert_eq!(desktop.cols, 5, "{kind:?}");
            assert_eq!(grid(390., true).cols, 2);
        }
        // 狭ければ減り、広ければ増える。いつも1列はある
        assert_eq!(grid(0., true).cols, 1);
        assert_eq!(grid(200., true).cols, 1);
        assert_eq!(grid(600., true).cols, 3);
        assert_eq!(grid(1400., false).cols, 8);
        assert_eq!(grid(1920., false).cols, 11);
        for narrow in [false, true] {
            let mut before = 0;
            for shelf in (0..2400).step_by(10) {
                let cols = grid(shelf as f32, narrow).cols;
                // 広くなって列が減ることはない
                assert!(cols >= before, "{shelf}: {cols} < {before}");
                before = cols;
            }
        }
    }

    #[test]
    fn covers_fill_the_width_without_overflowing() {
        for narrow in [false, true] {
            for shelf in (200..2400).step_by(7) {
                let g = grid(shelf as f32, narrow);
                let used = g.cols as f32 * g.width + (g.cols - 1) as f32 * g.gap;
                let inner = shelf as f32 - 2. * g.pad_side;
                assert!(used <= inner, "{shelf}: {used} > {inner}");
                // 整数に丸めた分しか余らない
                assert!(inner - used < g.cols as f32 + 0.001, "{shelf}");
                if g.cols > 1 {
                    assert!(g.width >= GRID_MIN, "{shelf}: {}", g.width);
                }
            }
        }
    }

    #[test]
    fn rows_round_up() {
        let g = grid(390., true);
        assert_eq!(g.rows(0), 0);
        assert_eq!(g.rows(1), 1);
        assert_eq!(g.rows(2), 1);
        assert_eq!(g.rows(3), 2);
        assert_eq!(g.rows(40), 20);
        assert_eq!(grid(936., false).rows(40), 8);
    }

    #[test]
    fn forty_books_show_ten_on_a_desktop_and_four_on_a_phone() {
        for kind in KINDS {
            // パソコンは 1000×640。上の帯（48px）を引く。最後に書いた本の1枚がある
            let desktop = grid(1000. - rail_width(kind), false);
            let shown = visible_covers(&desktop, 640. - 48., true, false, 40);
            assert_eq!(shown, 10, "{kind:?}");
        }
        // スマホは 390×720。上の帯（48px）と、探す欄（約50px）を引く
        let phone = grid(390., true);
        let shown = visible_covers(&phone, 720. - 48. - 50., true, true, 40);
        assert!(shown >= 4, "{shown}");
    }

    #[test]
    fn visible_covers_count_whole_rows_only() {
        let g = grid(936., false);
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
