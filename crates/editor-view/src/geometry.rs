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
/// 1行の字数の下限
const FEWEST_COLUMNS: f32 = 4.;
/// スクロールバーの、面の端からのすき間。両端の側と、本文と反対の側。
const BAR_END: f32 = 8.;
const BAR_SIDE: f32 = 3.;
/// 長い本文でもつかめる、つまみの短さの限り
const SHORTEST_THUMB: f32 = 36.;
/// 横書きの1行の長さの上限（字数）。広い画面で行が長くなりすぎないようにする
const LONGEST_LINE: f32 = 40.;
/// 分けた面の、上下左右の余白
const SPLIT_MARGIN: f32 = 8.;
/// 2つの面の間の線の太さ
pub(crate) const DIVIDER: f32 = 1.;
/// 右の拡大の面で、カーソルが端から何字より内側なら動かさないか
const KEEP_INSIDE: f32 = 2.;
/// 打ったり動かしたりしたあと、カーソルを置く所。右の拡大の面の、行に沿う長さの何割か（真ん中）
const INLINE_AT: f32 = 0.5;
/// 打っている間、カーソルが真ん中より手前へ戻っても、面を動かさない字数
const BACK_ALLOWED: f32 = 6.;
/// 同じく、行の進む向きで、右の端から面の幅の何割か。真ん中より少し左に置く
const BLOCK_AT: f32 = 0.55;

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
    /// 本文を縮めて写す割合。分けた左の面だけが 1 より小さい
    scale: f32,
    /// 面のはじめに来る本文の、行に沿う位置と、行の進む向きの位置。分けた面だけが 0 でない
    along: f32,
    across: f32,
    /// 1行の長さ。分けた面は、分ける前の面のものを使い続ける
    line: f32,
    /// 字を描く、行に沿う長さ。右の拡大の面だけが、行の一部しか描かない
    window: Option<f32>,
}

/// キーボードで画面が隠れているときの、左の引きと右の拡大。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Split {
    pub hold: Page,
    pub pull: Page,
    pub metrics: Metrics,
}

impl Split {
    /// `bounds` は隠れていない所の本文の面、`hidden` は隠れている高さ。
    ///
    /// 1行の長さは、キーボードを閉じているときの面（`bounds` に隠れた高さを足したもの）で決める。
    /// キーボードの出し入れや、出ている間の高さの揺れで、折り返しの場所が動かない。
    pub fn new(
        bounds: Bounds<Pixels>,
        hidden: f32,
        font_size: f32,
        narrow: bool,
        along: f32,
    ) -> Self {
        let whole = Bounds::new(
            bounds.origin,
            size(bounds.size.width, bounds.size.height + px(hidden.max(0.))),
        );
        let metrics = Page::new(whole, true, font_size, narrow).metrics();
        let left = ((f32::from(bounds.size.width) - DIVIDER) / 2.).floor();
        let height = bounds.size.height;
        let pull = Bounds::new(bounds.origin, size(px(left), height));
        let hold = Bounds::new(
            point(bounds.origin.x + px(left + DIVIDER), bounds.origin.y),
            size(bounds.size.width - px(left + DIVIDER), height),
        );
        Self {
            hold: Page::zoomed(hold, font_size, metrics.line_extent, along),
            pull: Page::pulled(pull, font_size, metrics.line_extent),
            metrics,
        }
    }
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
        // 行頭の余白から回す。回しても足りない、とても低い面だけ、行の字数を1つ減らす
        let inline = f32::from(if vertical {
            bounds.size.height
        } else {
            bounds.size.width
        });
        let missing = |columns: f32| {
            let tail = inline - head - columns * font_size;
            font_size + CARET_WIDTH / 2. - tail
        };
        let mut columns = Self::columns(inline - head - foot, font_size);
        if missing(columns) > head - SHORTEST_HEAD && columns > FEWEST_COLUMNS {
            columns -= 1.;
        }
        let line = columns * font_size;
        let missing = missing(columns);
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
            scale: 1.,
            along: 0.,
            across: 0.,
            line,
            window: None,
        }
    }

    /// 本文の字と字の間の、行の幅の真ん中に置くための余り。
    fn gap(&self) -> f32 {
        self.font_size * (PITCH - 1.) / 2.
    }

    /// 面の端から、はじめの行の手前までの余白。
    fn margin(&self) -> f32 {
        self.before - self.gap() * self.scale
    }

    /// 右の拡大の面。行の一部だけを、`along` から写す。行の長さは `line` のまま。
    pub fn zoomed(bounds: Bounds<Pixels>, font_size: f32, line: f32, along: f32) -> Self {
        let inline = f32::from(bounds.size.height);
        let rows = Self::columns(inline - SPLIT_MARGIN * 2., font_size);
        let window = rows * font_size;
        let mut page = Self::new(bounds, true, font_size, true);
        let gap = page.gap();
        page.head = SPLIT_MARGIN;
        page.foot = inline - SPLIT_MARGIN - window;
        page.before = SPLIT_MARGIN + gap;
        page.after = SPLIT_MARGIN + gap;
        page.line = line;
        page.window = Some(window);
        page.along = along.clamp(0., page.longest_shift());
        page
    }

    /// 左の引きの面。1行がぶら下がりとカーソルの分まで入る大きさに縮める。設定の字より大きくはしない。
    pub fn pulled(bounds: Bounds<Pixels>, font_size: f32, line: f32) -> Self {
        let inline = f32::from(bounds.size.height);
        let whole = line + font_size + CARET_WIDTH;
        let scale = ((inline - SPLIT_MARGIN * 2.) / whole).clamp(0.05, 1.);
        let mut page = Self::new(bounds, true, font_size, true);
        let gap = page.gap() * scale;
        page.scale = scale;
        page.head = SPLIT_MARGIN;
        page.foot = (inline - SPLIT_MARGIN - whole * scale).max(0.);
        page.before = SPLIT_MARGIN + gap;
        page.after = SPLIT_MARGIN + gap;
        page.line = line;
        page
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// 右の拡大の面で、行に沿って送れる、いちばん先の位置。行のおわりの、ぶら下がった字とカーソルまで。
    pub fn longest_shift(&self) -> f32 {
        let window = self.window.unwrap_or(0.);
        (self.line + self.font_size - window).max(0.)
    }

    /// 字を描く、行に沿う長さ。
    pub fn window(&self) -> f32 {
        self.window.unwrap_or_else(|| self.inline_extent())
    }

    pub fn along(&self) -> f32 {
        self.along
    }

    pub fn slid(self, along: f32) -> Self {
        Self { along, ..self }
    }

    /// 面のはじめに、本文の `across` が来るようにする。
    pub fn moved_to(self, across: f32) -> Self {
        Self { across, ..self }
    }

    pub fn across(&self) -> f32 {
        self.across
    }

    /// 本文の `block` が、面の行の進む向きの真ん中に来る `across`。
    pub fn centering(&self, block: f32) -> f32 {
        block - (self.block_extent() / 2. - self.margin()) / self.scale
    }

    /// この面に収まる、本文の行の進む向きの範囲。行の手前の余白を含む。
    pub fn blocks(&self) -> (f32, f32) {
        let margin = self.margin();
        (
            self.across - margin / self.scale,
            self.across + (self.block_extent() - margin) / self.scale,
        )
    }

    /// 描く範囲。右の拡大の面は、行の一部しか描かない。端に来たカーソルが欠けないよう、少し長くする。
    pub fn clip(&self) -> Bounds<Pixels> {
        self.cut(CARET_WIDTH / 2.)
    }

    /// 字を描く範囲。次の字のはしが出ないよう、行の一部ちょうどにする。
    pub fn ink_clip(&self) -> Bounds<Pixels> {
        self.cut(0.)
    }

    fn cut(&self, more: f32) -> Bounds<Pixels> {
        match self.window {
            Some(window) => Bounds::new(
                point(self.bounds.left(), self.bounds.top() + px(self.head)),
                size(self.bounds.size.width, px(window + more)),
            ),
            None => self.bounds,
        }
    }

    /// 本文の `blocks` と `inline` の範囲を、この面の四角にする。面の外は切る。
    pub fn region(&self, blocks: (f32, f32), inline: (f32, f32)) -> Bounds<Pixels> {
        let margin = self.margin();
        let to = |block: f32| margin + (block - self.across) * self.scale;
        let (near, far) = (to(blocks.0), to(blocks.1));
        let (top, bottom) = (
            self.head + (inline.0 - self.along) * self.scale,
            self.head + (inline.1 - self.along) * self.scale,
        );
        let area = self.bounds;
        let whole = Bounds::new(
            point(area.right() - px(far), area.top() + px(top)),
            size(px(far - near), px(bottom - top)),
        );
        whole.intersect(&area)
    }

    pub fn pitch(&self) -> f32 {
        self.font_size * PITCH
    }

    /// 分けた面か。
    pub fn is_split(&self) -> bool {
        self.window.is_some() || self.scale != 1.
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
        (extent / font_size + 0.001).floor().max(FEWEST_COLUMNS)
    }

    pub fn metrics(&self) -> Metrics {
        Metrics {
            font_size: self.font_size,
            line_pitch: self.pitch(),
            line_extent: self.line,
            vertical: self.vertical,
        }
    }

    /// カーソルのある行を収める範囲。
    pub fn text_extent(&self) -> f32 {
        ((self.block_extent() - self.before - self.after) / self.scale).max(self.font_size)
    }

    /// カーソルのある行を、表示の先頭からどれだけの所に置くか。行の真ん中が、面の右の端から `BLOCK_AT` に来る。
    pub fn caret_block(&self) -> f32 {
        (BLOCK_AT * self.block_extent() - self.margin() - self.pitch() / 2.).max(0.)
    }

    /// 面の端まで見えている、本文の範囲。表示の先頭より前は負になる。
    pub fn visible(&self) -> (f32, f32) {
        (
            self.across - self.before / self.scale,
            self.across + (self.block_extent() - self.before) / self.scale,
        )
    }

    pub fn to_screen(self, block: f32, inline: f32) -> Point<Pixels> {
        let bounds = self.bounds;
        let block = px(self.before + (block - self.across) * self.scale);
        let inline = px(self.head + (inline - self.along) * self.scale);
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
        (
            (f32::from(block) - self.before) / self.scale + self.across + self.gap(),
            (f32::from(inline) - self.head) / self.scale + self.along,
        )
    }

    /// `block` の行の、`start` から `length` の区間を覆う、太さ `thickness` の四角。文字の幅の中心に合わせる。
    fn strip(&self, block: f32, start: f32, length: f32, thickness: f32) -> Bounds<Pixels> {
        let middle = block + self.font_size / 2.;
        let near = self.to_screen(middle - thickness / 2., start);
        let (length, thickness) = (length * self.scale, thickness * self.scale);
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
        // 縮めた面でも、カーソルの太さは変えない
        let width = CARET_WIDTH / self.scale;
        self.strip(
            block,
            span.start - width / 2.,
            width,
            self.font_size * CARET,
        )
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

/// 右の拡大の面で、カーソルをどう見せるかの決まり。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Follow {
    /// 決まった所（真ん中）に置く。文が変わったときと、キーでカーソルを動かしたとき
    Center,
    /// 面の端から2字より内側なら動かさない。本文を押したときは、指の下の字が逃げないように
    Edge,
    /// 打っている間。前へは真ん中に置くよう進み、後ろへは [`BACK_ALLOWED`] 字まで動かさない。
    /// 変換で字数が減っても、消しても、面が細かく行き来しないように
    Typing,
}

impl Follow {
    /// 2つの頼みが重なったら、置き直すほうが勝つ。強さは `Center` ＞ `Typing` ＞ `Edge`。
    pub fn merge(self, other: Self) -> Self {
        let strength = |rule| match rule {
            Self::Center => 2,
            Self::Typing => 1,
            Self::Edge => 0,
        };
        if strength(self) >= strength(other) {
            self
        } else {
            other
        }
    }
}

/// 右の拡大の面で、カーソル（行の中の位置 `caret`）が見えるように、行に沿う位置 `shift` を決める。
///
/// `Center` は、カーソルを面の真ん中に置く。`Edge` は、面の端から2字より内側なら動かさず、外に出たら真ん中へ動かす。
/// `Typing` は、カーソルが真ん中より先へ出たら、真ん中に置くよう前へ動かす。真ん中より手前なら、
/// [`BACK_ALLOWED`] 字までは動かさず、それを超えたら、その字数の所に収まる分だけ戻す。
/// どれも、行のはじめより前と、行のおわり（`longest`）より先にはずらさない。動かすときは、字の大きさの倍数にそろえる。
pub(crate) fn follow(
    rule: Follow,
    shift: f32,
    caret: f32,
    window: f32,
    font_size: f32,
    longest: f32,
) -> f32 {
    let inner = KEEP_INSIDE * font_size;
    if rule == Follow::Edge && caret >= shift + inner && caret <= shift + window - inner {
        return shift;
    }
    let want = ((caret - window * INLINE_AT) / font_size).round() * font_size;
    if rule == Follow::Typing {
        // 打ちながら、後ろへ戻るのは `back` まで。面からカーソルが出ないよう、窓の中に収める
        let back = (BACK_ALLOWED * font_size).min(window * (1. - INLINE_AT) - font_size);
        return shift.clamp(want, want + back.max(0.)).clamp(0., longest);
    }
    want.clamp(0., longest)
}

/// 選んだ文字のそばに、道具の帯を置く位置。`area`（分けた面なら、左右を合わせた全体）の左上から測る。
///
/// `first` と `last` は、見えている選択の、はじめとおわりの行の四角。
pub(crate) fn beside(
    area: Bounds<Pixels>,
    vertical: bool,
    first: Bounds<Pixels>,
    last: Bounds<Pixels>,
    tools: gpui::Size<Pixels>,
) -> Point<Pixels> {
    let (edge, gap) = (px(8.), px(10.));
    let at = if vertical {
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
            for tall in 130..900 {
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
                    assert!(end >= FEWEST_COLUMNS * font_size, "{name}");
                    if vertical && tall >= 160 {
                        // 行の字数を減らすのは、とても低い面だけ
                        let margin = if narrow { [24., 24.] } else { [36., 30.] };
                        let margin = margin.map(|most: f32| most.min(tall as f32 / 12.));
                        let room = tall as f32 - margin[0] - margin[1];
                        assert_eq!(end, Page::columns(room, font_size) * font_size, "{name}");
                    }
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

    fn split() -> Split {
        let bounds = Bounds::new(point(px(0.), px(48.)), size(px(390.), px(372.)));
        Split::new(bounds, 300., 18., true, 0.)
    }

    #[test]
    fn a_scaled_and_slid_page_goes_back_to_the_line_it_was_drawn_on() {
        let both = split();
        for (page, along, across) in [
            (both.hold, 54., 0.),
            (both.pull, 0., 70.),
            (both.pull, 0., -40.),
        ] {
            let page = page.slid(along).moved_to(across);
            for line in 0..5 {
                let drawn = page.text_box(0., span(line, 90., 108.));
                let (block, inline) = page.to_text(drawn.center());
                assert_eq!((block / page.pitch()).floor() as usize, line);
                assert!((inline - 99.).abs() < 0.01, "{inline}");
            }
        }
    }

    #[test]
    fn an_unscaled_unslid_page_is_the_same_as_before() {
        for vertical in [true, false] {
            let page = page(vertical);
            let (block, inline) = page.to_text(page.to_screen(36., 45.));
            assert_eq!((block, inline), (36. + page.gap(), 45.));
            assert_eq!(
                page.visible(),
                (-page.before, page.block_extent() - page.before)
            );
        }
    }

    #[test]
    fn the_split_keeps_the_line_of_the_whole_page() {
        let bounds = Bounds::new(point(px(0.), px(48.)), size(px(390.), px(372.)));
        let closed = Bounds::new(point(px(0.), px(48.)), size(px(390.), px(672.)));
        let whole = Page::new(closed, true, 18., true).metrics();
        // 隠れている高さが揺れても、行は変わらない
        for hidden in [300., 301., 320.] {
            let split = Split::new(bounds, hidden - (hidden - 300.), 18., true, 0.);
            assert_eq!(split.metrics, whole);
            assert_eq!(split.hold.metrics(), whole);
            assert_eq!(split.pull.metrics(), whole);
        }
    }

    #[test]
    fn the_pulled_page_holds_the_whole_line_and_the_zoomed_page_a_part() {
        let both = split();
        let line = both.metrics.line_extent;
        let (pull, hold) = (both.pull, both.hold);
        assert!(pull.scale() < 1. && pull.scale() > 0.4, "{}", pull.scale());
        // ぶら下がった字と、その後ろのカーソルまで、面に収まる
        let end = pull.text_box(0., span(0, line, line + 18.));
        let caret = pull.caret(0., span(0, line + 18., line + 18.));
        assert!(end.bottom() <= pull.bounds.bottom() && caret.bottom() <= pull.bounds.bottom());
        assert!(pull.text_box(0., span(0, 0., 1.)).top() >= pull.bounds.top());
        // 右は設定の大きさのまま。行のおわりまで送ると、ぶら下がりまで見える
        assert_eq!(hold.scale(), 1.);
        assert!(hold.window() < line);
        let last = hold.slid(hold.longest_shift());
        let end = last.text_box(0., span(0, line, line + 18.));
        let caret = last.caret(0., span(0, line + 18., line + 18.));
        let clip = last.clip();
        assert!(end.bottom() <= clip.bottom() && caret.bottom() <= clip.bottom() + px(2.));
        assert_eq!(hold.slid(1e6).along(), 1e6);
        assert_eq!(
            Page::zoomed(hold.bounds, 18., line, 1e6).along(),
            hold.longest_shift()
        );
        // 2つの面の間に線を1本あけて、全体の幅をちょうど使う
        assert_eq!(pull.bounds.right() + px(DIVIDER), hold.bounds.left());
        assert_eq!(hold.bounds.right(), px(390.));
    }

    #[test]
    fn the_pulled_caret_stays_two_pixels_wide() {
        let pull = split().pull;
        let caret = pull.caret(0., span(0, 90., 90.));
        assert_eq!(caret.size.height, px(2.));
    }

    #[test]
    fn the_region_is_what_the_zoomed_page_shows() {
        let both = split();
        let hold = both.hold.slid(36.);
        let pull = both.pull.moved_to(both.pull.centering(80.));
        let region = pull.region(hold.blocks(), (36., 36. + hold.window()));
        // 右の面の字と同じ字が、領域の中にある
        let from = hold.text_box(72., span(1, 90., 108.));
        let (block, inline) = hold.to_text(from.center());
        let seen = pull.text_box(block - hold.gap() - 9., span(0, inline - 9., inline + 9.));
        assert!(region.contains(&seen.center()), "{region:?} {seen:?}");
    }

    #[test]
    fn edge_rule_moves_the_zoomed_page_only_when_the_caret_leaves_the_middle() {
        let (window, size, longest) = (360., 18., 360.);
        let at = |shift, caret| follow(Follow::Edge, shift, caret, window, size, longest);
        // 内側なら動かさない
        for caret in [36., 100., 324.] {
            assert_eq!(at(0., caret), 0.);
        }
        assert_eq!(at(72., 108.), 72.);
        assert_eq!(at(72., 396.), 72.);
        // 端から2字より外なら、真ん中に置く
        let moved = at(0., 330.);
        assert_eq!(moved % size, 0.);
        assert!((330. - moved - window / 2.).abs() <= size / 2., "{moved}");
        // 行のはじめから収まるなら 0 に戻る
        assert_eq!(at(72., 0.), 0.);
        assert_eq!(at(72., 60.), 0.);
        // 行のおわりより先へは送らない
        assert_eq!(at(0., 10_000.), longest);
        assert_eq!(at(0., 5.), 0.);
    }

    #[test]
    fn center_rule_keeps_the_caret_in_the_middle_except_near_the_ends() {
        let (window, size, longest) = (342., 18., 36. * 18. + 18. - 342.);
        let at = |shift, caret| follow(Follow::Center, shift, caret, window, size, longest);
        // 行のはじめの近くでは動かさず、上から打ち始める
        assert_eq!(at(0., 0.), 0.);
        assert_eq!(at(0., window / 2. - size), 0.);
        // 真ん中まで来たら、1字ずつ動く
        let mut shift = 0.;
        let mut moves = 0;
        for column in 0..=37 {
            let caret = column as f32 * size;
            let next = at(shift, caret);
            assert!(caret >= next && caret <= next + window, "{column}");
            if (next - shift).abs() > 0. && next < longest {
                assert_eq!(next - shift, size, "{column}");
                assert!((caret - next - window / 2.).abs() <= size / 2., "{column}");
            }
            moves += usize::from(next != shift);
            shift = next;
        }
        // 行のおわりに近づくと止まり、カーソルが下へ進む
        assert_eq!(shift, longest);
        assert!(moves > 3, "{moves}");
        // 動かしたくないときの `Edge` と違い、内側でも真ん中へ寄る
        assert_ne!(at(0., 250.), 0.);
        // 短い行は動かない
        assert_eq!(at(0., 5. * size), 0.);
        // 次の行のはじめに戻ると 0 になる
        assert_eq!(at(shift, 0.), 0.);
    }

    #[test]
    fn typing_rule_follows_forward_and_ignores_a_small_step_back() {
        let (window, size, longest) = (342., 18., 60. * 18. - 342.);
        let at = |shift, caret| follow(Follow::Typing, shift, caret, window, size, longest);
        let middle = |caret: f32| ((caret - window / 2.) / size).round() * size;
        // 前へは、真ん中に置くよう、1字ずつ付いていく。後ろへは戻らない
        let mut shift = 0.;
        for column in 0..=58 {
            let caret = column as f32 * size;
            let next = at(shift, caret);
            assert!(next >= shift, "{column}");
            assert!(caret >= next && caret <= next + window, "{column}");
            if next != shift && next < longest {
                assert_eq!(next, middle(caret), "{column}");
                assert_eq!(next % size, 0., "{column}");
            }
            shift = next;
        }
        // 6字までの後戻りは動かさない
        let (shift, caret) = (middle(30. * size), 30. * size);
        for back in 0..=6 {
            assert_eq!(at(shift, caret - back as f32 * size), shift, "{back}");
        }
        // 7字の後戻りは、6字の所に収まる分だけ戻す
        let moved = at(shift, caret - 7. * size);
        assert_eq!(moved, shift - size);
        assert_eq!(moved % size, 0.);
        // もっと戻っても、収まる分だけ。カーソルは面の中にある
        let far = caret - 20. * size;
        let moved = at(shift, far);
        assert_eq!(moved, middle(far) + 6. * size);
        assert!(far >= moved && far <= moved + window);
        // 行のはじめでは0。改行して行のはじめに戻ると0
        assert_eq!(at(0., 0.), 0.);
        assert_eq!(at(shift, 0.), 0.);
        assert_eq!(at(shift, 3. * size), 0.);
        // 行のおわりより先へは送らない。おわりで止まっている間の後戻りも動かさない
        assert_eq!(at(0., 10_000.), longest);
        assert_eq!(at(longest, 58. * size), longest);
        assert_eq!(at(longest, 56. * size), longest);
        // 貼り付けなどで遠くへ飛んでも、必ず見える
        for (shift, caret) in [(0., 50. * size), (longest, 2. * size), (200., 0.)] {
            let next = at(shift, caret);
            assert!(caret >= next && caret <= next + window, "{shift} {caret}");
        }
    }

    #[test]
    fn typing_rule_keeps_the_caret_in_a_narrow_window() {
        // 面が狭くて6字を許すとカーソルが出てしまうときは、見える範囲に収める
        let (window, size, longest) = (90., 18., 1000.);
        for caret in [0., 100., 300., 700.] {
            for shift in [0., 54., 288., 990.] {
                let next = follow(Follow::Typing, shift, caret, window, size, longest);
                assert!(caret >= next && caret <= next + window, "{shift} {caret}");
            }
        }
    }

    #[test]
    fn follow_rules_merge_by_strength() {
        use Follow::{Center, Edge, Typing};
        for (a, b, to) in [
            (Center, Typing, Center),
            (Typing, Center, Center),
            (Center, Edge, Center),
            (Typing, Edge, Typing),
            (Edge, Typing, Typing),
            (Edge, Edge, Edge),
            (Typing, Typing, Typing),
            (Center, Center, Center),
        ] {
            assert_eq!(a.merge(b), to, "{a:?} {b:?}");
        }
    }

    #[test]
    fn the_caret_line_sits_a_little_left_of_the_middle() {
        let split = Split::new(
            Bounds::new(point(px(0.), px(0.)), size(px(390.), px(420.))),
            300.,
            18.,
            true,
            0.,
        );
        let hold = split.hold;
        let at = hold.caret_block() + hold.margin() + hold.pitch() / 2.;
        let width = hold.block_extent();
        assert!((at / width - BLOCK_AT).abs() < 0.01, "{at} {width}");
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
                let at = beside(page.bounds, vertical, drawn, drawn, tools) + page.bounds.origin;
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
