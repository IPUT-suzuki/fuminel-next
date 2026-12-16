//! 本文の位置と、画面の位置の行き来。

use gpui::{Bounds, Pixels, Point, point, px, size};
use tategaki::{Metrics, Span};

/// 行から行への間隔。文字の大きさの何倍か。
const PITCH: f32 = 2.;
/// 選択の帯の太さ。行の間を少し残す。
const BAND: f32 = 1.4;
const CARET: f32 = 1.15;
const CARET_WIDTH: f32 = 2.;
/// 行頭の余白を、ぶら下がった字のために削るときの下限
const SHORTEST_HEAD: f32 = 6.;
/// スクロールバーの、面の端からのすき間。両端の側と、本文と反対の側。
const BAR_END: f32 = 8.;
const BAR_SIDE: f32 = 3.;
/// 長い本文でもつかめる、つまみの短さの限り
const SHORTEST_THUMB: f32 = 36.;
/// 横書きの1行の長さの上限（字数）。広い画面で行が長くなりすぎないようにする
const LONGEST_LINE: f32 = 40.;

/// 本文を置く面。
///
/// 行に沿う軸を inline、行から行へ進む軸を block と呼ぶ（`tategaki` と同じ）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Page {
    pub bounds: Bounds<Pixels>,
    pub vertical: bool,
    pub font_size: f32,
    /// 余白。行頭、行末、はじめの行の前、おわりの行の後ろ
    head: f32,
    foot: f32,
    before: f32,
    after: f32,
}

/// スクロールバーのつまみ。バーの、はじめの行の側の端から測る。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Thumb {
    pub start: f32,
    pub length: f32,
}

impl Page {
    pub fn new(bounds: Bounds<Pixels>, vertical: bool, font_size: f32, narrow: bool) -> Self {
        let width = f32::from(bounds.size.width);
        // 横向きのスマホでキーボードを出すと、行に使える高さがほとんど残らない。余白を詰めて字に回す
        let room = f32::from(bounds.size.height) / 12.;
        let (head, foot, before, after) = match (vertical, narrow) {
            (true, false) => (room.min(36.), room.min(30.), 48., 48.),
            (true, true) => (room.min(24.), room.min(24.), 20., 20.),
            (false, _) => {
                let side = (width / 2. - LONGEST_LINE / 2. * font_size).max(24.);
                (side, side, 36., 36.)
            }
        };
        // 行の終わりにぶら下がった句読点と、その後ろのカーソルは、行の外の余白に出る。収まるように、
        // 行頭の余白から回す。行の字数は変えない
        let inline = f32::from(if vertical {
            bounds.size.height
        } else {
            bounds.size.width
        });
        let columns = Self::columns(inline - head - foot, font_size);
        let tail = inline - head - columns * font_size;
        let missing = font_size + CARET_WIDTH / 2. - tail;
        let moved = missing.min(head - SHORTEST_HEAD).max(0.);
        let (head, foot) = (head - moved, foot + moved);
        // 行の幅の真ん中に文字を置く
        let gap = font_size * (PITCH - 1.) / 2.;
        Self {
            bounds,
            vertical,
            font_size,
            head,
            foot,
            before: before + gap,
            after: after + gap,
        }
    }

    pub fn pitch(&self) -> f32 {
        self.font_size * PITCH
    }

    fn inline_extent(&self) -> f32 {
        let size = self.bounds.size;
        f32::from(if self.vertical {
            size.height
        } else {
            size.width
        })
    }

    pub fn block_extent(&self) -> f32 {
        let size = self.bounds.size;
        f32::from(if self.vertical {
            size.width
        } else {
            size.height
        })
    }

    /// 1行に入る字数。割り算の誤差で1字減らさない
    fn columns(extent: f32, font_size: f32) -> f32 {
        (extent / font_size + 0.001).floor().max(4.)
    }

    pub fn metrics(&self) -> Metrics {
        let extent = self.inline_extent() - self.head - self.foot;
        Metrics {
            font_size: self.font_size,
            line_pitch: self.pitch(),
            line_extent: Self::columns(extent, self.font_size) * self.font_size,
            vertical: self.vertical,
        }
    }

    /// カーソルのある行を収める範囲。
    pub fn text_extent(&self) -> f32 {
        (self.block_extent() - self.before - self.after).max(self.font_size)
    }

    /// 面の端まで見えている、本文の範囲。表示の先頭より前は負になる。
    pub fn visible(&self) -> (f32, f32) {
        (-self.before, self.block_extent() - self.before)
    }

    pub fn to_screen(self, block: f32, inline: f32) -> Point<Pixels> {
        let bounds = self.bounds;
        let (block, inline) = (px(self.before + block), px(self.head + inline));
        if self.vertical {
            point(bounds.right() - block, bounds.top() + inline)
        } else {
            point(bounds.left() + inline, bounds.top() + block)
        }
    }

    /// 画面の位置を、本文の block と inline にする。行の間は、近い方の行に含める。
    pub fn to_text(self, position: Point<Pixels>) -> (f32, f32) {
        let (block, inline) = if self.vertical {
            (
                self.bounds.right() - position.x,
                position.y - self.bounds.top(),
            )
        } else {
            (
                position.y - self.bounds.top(),
                position.x - self.bounds.left(),
            )
        };
        let gap = self.font_size * (PITCH - 1.) / 2.;
        (
            f32::from(block) - self.before + gap,
            f32::from(inline) - self.head,
        )
    }

    /// `block` の行の、`start` から `length` の区間を覆う、太さ `thickness` の四角。文字の幅の中心に合わせる。
    fn strip(&self, block: f32, start: f32, length: f32, thickness: f32) -> Bounds<Pixels> {
        let middle = block + self.font_size / 2.;
        let near = self.to_screen(middle - thickness / 2., start);
        if self.vertical {
            Bounds::new(
                point(near.x - px(thickness), near.y),
                size(px(thickness), px(length)),
            )
        } else {
            Bounds::new(near, size(px(length), px(thickness)))
        }
    }

    /// 段落の始まり `start` から数えた行の区間を、文字の幅の四角にする。
    pub fn text_box(&self, start: f32, span: Span) -> Bounds<Pixels> {
        let block = start + span.line as f32 * self.pitch();
        let length = (span.end - span.start).max(1.);
        self.strip(block, span.start, length, self.font_size)
    }

    /// 選択の帯。
    pub fn band(&self, start: f32, span: Span) -> Bounds<Pixels> {
        let block = start + span.line as f32 * self.pitch();
        let length = span.end - span.start;
        self.strip(block, span.start, length, self.font_size * BAND)
    }

    /// カーソル。行頭で欠けないよう、区間の始まりをまたいで置く。
    pub fn caret(&self, start: f32, span: Span) -> Bounds<Pixels> {
        let block = start + span.line as f32 * self.pitch();
        let at = span.start - CARET_WIDTH / 2.;
        self.strip(block, at, CARET_WIDTH, self.font_size * CARET)
    }

    /// 変換中の文字に引く線。縦書きでは右、横書きでは下に引く。
    pub fn underline(&self, start: f32, span: Span) -> Bounds<Pixels> {
        let mut line = self.text_box(start, span);
        if self.vertical {
            line.origin.x += line.size.width + px(1.);
            line.size.width = px(1.5);
        } else {
            line.origin.y += line.size.height + px(1.);
            line.size.height = px(1.5);
        }
        line
    }

    /// つまみが動ける長さ。
    pub fn track(&self) -> f32 {
        (self.block_extent() - BAR_END * 2.).max(0.)
    }

    /// 本文の長さ `total` のうち、`position` から見えているときのつまみ。全部が見えるなら `None`。
    ///
    /// おわりの行が見えたら端に着ける。その先の余白まで送っても、端に着いたままにする。
    pub fn thumb(&self, position: f32, total: f32) -> Option<Thumb> {
        let (view, track) = (self.text_extent(), self.track());
        let hidden = total - view;
        if hidden <= 0. {
            return None;
        }
        let length = (track * view / total).max(SHORTEST_THUMB).min(track);
        Some(Thumb {
            start: (track - length) * (position / hidden).clamp(0., 1.),
            length,
        })
    }

    pub fn thumb_bounds(&self, thumb: Thumb, thickness: f32) -> Bounds<Pixels> {
        let area = self.bounds;
        let (start, length) = (px(BAR_END + thumb.start), px(thumb.length));
        let (side, thickness) = (px(BAR_SIDE), px(thickness));
        if self.vertical {
            Bounds::new(
                point(
                    area.right() - start - length,
                    area.bottom() - side - thickness,
                ),
                size(length, thickness),
            )
        } else {
            Bounds::new(
                point(area.right() - side - thickness, area.top() + start),
                size(thickness, length),
            )
        }
    }

    /// バーをつかめる所。本文の字のある所より外に収める。
    pub fn bar_area(&self, narrow: bool) -> Bounds<Pixels> {
        let area = self.bounds;
        let depth: f32 = if narrow { 24. } else { 16. };
        let depth = px(depth.min(self.foot));
        if self.vertical {
            Bounds::new(
                point(area.left(), area.bottom() - depth),
                size(area.size.width, depth),
            )
        } else {
            Bounds::new(
                point(area.right() - depth, area.top()),
                size(depth, area.size.height),
            )
        }
    }

    /// 画面の位置を、バーの端から測った長さにする。
    pub fn along_bar(&self, position: Point<Pixels>) -> f32 {
        let along = if self.vertical {
            self.bounds.right() - position.x
        } else {
            position.y - self.bounds.top()
        };
        f32::from(along) - BAR_END
    }

    /// 位置が面の外にはみ出した分を、行の進む向きで返す。前にはみ出すと負。
    pub fn outside(&self, position: Point<Pixels>) -> f32 {
        let gap = self.font_size * (PITCH - 1.) / 2.;
        let block = self.to_text(position).0 - gap + self.before;
        block.min(0.) + (block - self.block_extent()).max(0.)
    }
}

/// 選んだ文字のそばに、道具の帯を置く位置。面の左上から測る。
///
/// `first` と `last` は、見えている選択の、はじめとおわりの行の四角。
pub(crate) fn beside(
    page: &Page,
    first: Bounds<Pixels>,
    last: Bounds<Pixels>,
    tools: gpui::Size<Pixels>,
) -> Point<Pixels> {
    let (edge, gap) = (px(8.), px(10.));
    let area = page.bounds;
    let at = if page.vertical {
        let right = first.right() + gap;
        let left = last.left() - gap - tools.width;
        let fits = right + tools.width <= area.right() - edge;
        point(if fits { right } else { left }, first.top())
    } else {
        let above = first.top() - edge - tools.height;
        let fits = above >= area.top() + edge;
        let below = last.bottom() + edge;
        point(first.left(), if fits { above } else { below })
    };
    let (x, y) = (at.x - area.left(), at.y - area.top());
    let room = |whole: Pixels, own: Pixels| (whole - own - edge).max(edge);
    point(
        x.max(edge).min(room(area.size.width, tools.width)),
        y.max(edge).min(room(area.size.height, tools.height)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(vertical: bool) -> Page {
        let bounds = Bounds::new(point(px(0.), px(48.)), size(px(900.), px(552.)));
        Page::new(bounds, vertical, 18., false)
    }

    fn span(line: usize, start: f32, end: f32) -> Span {
        Span { line, start, end }
    }

    #[test]
    fn a_point_goes_back_to_the_line_it_was_drawn_on() {
        for vertical in [true, false] {
            let page = page(vertical);
            for line in 0..5 {
                let drawn = page.text_box(0., span(line, 36., 54.));
                let (block, inline) = page.to_text(drawn.center());
                assert_eq!((block / page.pitch()).floor() as usize, line);
                assert_eq!(inline, 45.);
            }
        }
    }

    #[test]
    fn lines_advance_to_the_left_or_down() {
        let next = |vertical| {
            let page = page(vertical);
            let first = page.text_box(0., span(0, 0., 18.)).origin;
            page.text_box(0., span(1, 0., 18.)).origin - first
        };
        assert_eq!(next(true), point(px(-36.), px(0.)));
        assert_eq!(next(false), point(px(0.), px(36.)));
    }

    #[test]
    fn a_wide_page_keeps_horizontal_lines_at_forty_characters() {
        assert_eq!(page(false).metrics().line_extent, 720.);
    }

    #[test]
    fn the_thumb_runs_from_the_first_line_to_the_last() {
        for vertical in [true, false] {
            let page = page(vertical);
            let view = page.text_extent();
            assert_eq!(page.thumb(0., view), None);
            let total = view * 4.;
            let first = page.thumb(0., total).unwrap();
            assert_eq!(first.start, 0.);
            assert_eq!(first.length, page.track() / 4.);
            for position in [total - view, total] {
                let last = page.thumb(position, total).unwrap();
                assert_eq!(last.start + last.length, page.track());
            }
            assert_eq!(page.thumb(0., view * 500.).unwrap().length, SHORTEST_THUMB);
        }
    }

    #[test]
    fn the_room_after_a_line_holds_a_hung_character_and_the_caret_behind_it() {
        for (vertical, narrow) in [(true, false), (true, true), (false, false), (false, true)] {
            let wide = if narrow { 390. } else { 900. };
            // 縦書きで高さが 155 より低いと、行の字数を減らさない限り収まらない
            for tall in (160..900).step_by(7) {
                let bounds = Bounds::new(point(px(0.), px(48.)), size(px(wide), px(tall as f32)));
                for font_size in [16., 18., 21.] {
                    let page = Page::new(bounds, vertical, font_size, narrow);
                    let end = page.metrics().line_extent;
                    // 句読点が枠の外に1文字分ぶら下がり、その後ろにカーソルがある
                    let hung = page.text_box(0., span(0, end, end + font_size));
                    let caret = page.caret(0., span(0, end + font_size, end + font_size));
                    let (inside, from_edge) = if vertical {
                        (page.bounds.bottom(), page.bounds.top())
                    } else {
                        (page.bounds.right(), page.bounds.left())
                    };
                    let reach = |area: Bounds<Pixels>| {
                        if vertical {
                            area.bottom()
                        } else {
                            area.right()
                        }
                    };
                    let start = |area: Bounds<Pixels>| {
                        if vertical { area.top() } else { area.left() }
                    };
                    let name = format!("{vertical} {narrow} {tall} {font_size}");
                    assert!(reach(hung) <= inside && reach(caret) <= inside, "{name}");
                    assert!(
                        start(page.text_box(0., span(0, 0., 1.))) >= from_edge,
                        "{name}"
                    );
                    // 行の字数は、余白を回しても変わらない
                    assert!(end >= 4. * font_size, "{name}");
                }
            }
        }
    }

    #[test]
    fn the_hanging_room_does_not_cost_a_character() {
        // 余白が足りる広さでは、字数も位置も変えない
        let bounds = Bounds::new(point(px(0.), px(48.)), size(px(390.), px(700.)));
        let page = Page::new(bounds, true, 18., true);
        assert_eq!(page.metrics().line_extent, 36. * 18.);
        let first = page.text_box(0., span(0, 0., 18.)).origin;
        assert_eq!(first.y, px(48. + 24.));
    }

    #[test]
    fn the_bar_stays_off_the_text() {
        for (vertical, narrow) in [(true, false), (true, true), (false, false), (false, true)] {
            let wide = if narrow { 390. } else { 900. };
            for tall in 500..540 {
                let bounds = Bounds::new(point(px(0.), px(48.)), size(px(wide), px(tall as f32)));
                for font_size in [15., 18., 21.] {
                    let page = Page::new(bounds, vertical, font_size, narrow);
                    let end = page.metrics().line_extent;
                    let last = page.text_box(0., span(0, end - font_size, end));
                    let area = page.bar_area(narrow);
                    assert!(!area.intersects(&last), "{vertical} {narrow} {tall}");
                    let thumb = page.thumb(0., 9999.).unwrap();
                    let drawn = page.thumb_bounds(thumb, 8.);
                    assert!(area.contains(&drawn.center()));
                    assert!(!drawn.intersects(&last));
                    // はじめのつまみは、はじめの行の側にある
                    let first = page.text_box(0., span(0, 0., 1.)).center();
                    assert!(page.along_bar(first) < 99.);
                }
            }
        }
    }

    #[test]
    fn tools_sit_beside_the_selection_without_covering_it() {
        for vertical in [true, false] {
            let page = page(vertical);
            let tools = if vertical {
                size(px(80.), px(144.))
            } else {
                size(px(240.), px(42.))
            };
            for line in [0, 3, 8] {
                let drawn = page.band(0., span(line, 36., 90.));
                let at = beside(&page, drawn, drawn, tools) + page.bounds.origin;
                let placed = Bounds::new(at, tools);
                assert!(!placed.intersects(&drawn), "{vertical} {line}: {placed:?}");
                assert!(placed.left() >= page.bounds.left() + px(8.));
                assert!(placed.top() >= page.bounds.top() + px(8.));
                assert!(placed.right() <= page.bounds.right() - px(8.));
                assert!(placed.bottom() <= page.bounds.bottom() - px(8.));
            }
        }
    }
}
