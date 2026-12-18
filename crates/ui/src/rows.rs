//! 一覧の行（目次、ゴミ箱など）。選んでいる行の印は、見た目ごとに違う。

use gpui::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled, Window, canvas, div, fill, point, prelude::FluentBuilder as _, px, size,
};
use gpui_base::Button;

use crate::{
    button::{ring, weight},
    glide::{Glide, Mark},
    icon::Icon,
    kit::{self, black, height, inner},
    look::{Kind, Part, skin},
    motion::{Pace, eased, lerp},
};

/// 行の並び。`selected` は、選んでいる行の番号。
pub struct Rows {
    selected: Option<usize>,
    glide: Option<Glide>,
}

pub fn rows(id: &'static str, selected: Option<usize>, cx: &App) -> Rows {
    let skin = skin(Part::Row, cx);
    let glide = (skin.kind == Kind::Cursor).then(|| {
        Glide::new(
            id,
            &skin,
            selected,
            skin.c.accent,
            8.,
            Mark::Block,
            Pace::Out,
        )
    });
    Rows { selected, glide }
}

/// 1行の中身。
pub struct Entry {
    pub id: ElementId,
    pub label: SharedString,
    /// 右端の数（字数など）
    pub count: Option<SharedString>,
    /// 章の中の行は、字下げする
    pub indent: bool,
    /// 長さの目安（0〜1）。機材の行の下に目盛りで出す
    pub fill: Option<f32>,
    /// 薄く出す（中身の無い話など）
    pub dim: bool,
    /// ロックしている行。字数の左に鍵を出す
    pub locked: bool,
    /// 字数の右に置く部品（行の操作の「…」など）。押しを行に渡さないのは、部品の側で決める
    pub trailing: Option<AnyElement>,
}

/// 行の高さの基準（大きさの倍率を掛ける前）。
fn tall_of(kind: Kind) -> f32 {
    match kind {
        Kind::Machine => 44.,
        Kind::Morph => 44.,
        Kind::Cursor => 38.,
        Kind::Margin => 40.,
        Kind::Dot => 38.,
    }
}

/// 行の下の空き。
fn gap_of(kind: Kind) -> f32 {
    match kind {
        Kind::Machine => 3.,
        Kind::Morph => 4.,
        _ => 0.,
    }
}

/// 動くカーソルを持たない行の並び。仮想リストのように、見えている行だけを作るときに使う。
/// 選んでいる行の印は、行が自分で描く。
pub fn plain_rows(selected: Option<usize>, cx: &App) -> Rows {
    let _ = cx;
    Rows {
        selected,
        glide: None,
    }
}

impl Rows {
    /// 行1つぶん（空きを含む）の高さ。仮想リストは、全部の行がこの高さのときだけ使える。
    pub fn pitch(window: &Window, cx: &App) -> gpui::Pixels {
        let skin = skin(Part::Row, cx);
        height(&skin, tall_of(skin.kind), window) + skin.s(gap_of(skin.kind))
    }

    /// 押せない見出しの行。行と同じ高さで、字を下に寄せる。
    pub fn heading(
        &self,
        label: SharedString,
        locked: bool,
        trailing: Option<AnyElement>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let skin = skin(Part::Row, cx);
        div()
            .relative()
            .w_full()
            .h(Self::pitch(window, cx))
            .flex()
            .items_end()
            .pl(px(8. * skin.zm))
            .pb(skin.s(6.))
            .text_size(kit::small_size(&skin))
            .text_color(skin.c.muted)
            .font_family(skin.kind.family())
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(trailing.is_some(), |this| {
                        this.pr(px(if locked { 62. } else { 40. }))
                    })
                    .child(label),
            )
            .children(trailing.map(|trailing| {
                // 字は行の下に寄っているので、部品も下に寄せる
                div()
                    .absolute()
                    .bottom_0()
                    .right(px(2.))
                    .flex()
                    .items_center()
                    .when(locked, |this| {
                        this.child(Icon::Lock.shown(skin.c.muted, 14. * skin.zm, cx))
                    })
                    .child(trailing)
            }))
            .into_any_element()
    }

    /// 行を並べる箱。行は、`Rows::row` で作る。
    pub fn view(&self, rows: Vec<AnyElement>) -> Div {
        div()
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .children(self.glide.as_ref().map(Glide::mark))
            .children(rows)
    }

    pub fn row(&self, index: usize, entry: Entry, window: &Window, cx: &App) -> AnyElement {
        let skin = skin(Part::Row, cx);
        let c = skin.c;
        let kind = skin.kind;
        let on = self.selected == Some(index);
        let tall = tall_of(kind);
        let text = match kind {
            Kind::Cursor if on => c.on_accent,
            Kind::Morph if on => c.on_pop,
            _ if entry.dim => c.muted,
            _ => c.text,
        };
        let mut left = match kind {
            Kind::Dot => 24.,
            _ => 8.,
        };
        if entry.indent {
            left += match kind {
                Kind::Dot => 14.,
                Kind::Morph => 0.,
                _ => 16.,
            };
        }
        let has_count = entry.count.is_some();
        let muted = if (kind == Kind::Cursor && on) || (kind == Kind::Morph && on) {
            text
        } else {
            c.muted
        };
        let lock = entry.locked.then(|| {
            div()
                .flex_none()
                .ml_auto()
                .child(Icon::Lock.shown(muted, 14. * skin.zm, cx))
        });
        let count = entry.count.map(|count| {
            div()
                .when(!entry.locked, |this| this.ml_auto())
                .flex_none()
                .font_family(crate::fontset::number_font(kind))
                .text_size(kit::small_size(&skin))
                .text_color(if kind == Kind::Cursor && on {
                    c.on_accent
                } else if kind == Kind::Morph && on {
                    c.on_pop
                } else {
                    c.muted
                })
                .child(count)
        });
        // 字数が無い行は、字数の代わりに部品を右端へ寄せる
        let trailing = entry.trailing.map(|trailing| {
            div()
                .flex_none()
                .when(!has_count && !entry.locked, |this| this.ml_auto())
                .child(trailing)
        });
        let label_font = crate::fontset::title_font(kind, &entry.label);
        let shape = SharedString::from(format!("{}-shape", entry.id));
        let item = Button::new(entry.id)
            .relative()
            .w_full()
            .h(height(&skin, tall, window))
            .pl(px(left * skin.zm))
            .pr(skin.s(if kind == Kind::Morph { 16. } else { 8. }))
            .gap(skin.s(8.))
            .justify_start()
            .cursor_pointer()
            .font_family(kind.family())
            .font_weight(weight(&skin))
            .text_size(kit::text_size(&skin))
            .text_color(text)
            .focus_visible({
                let accent = c.accent;
                move |style| style.shadow(ring(accent))
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(label_font)
                    .child(entry.label),
            )
            .children(lock)
            .children(count)
            .children(trailing)
            .children(self.glide.as_ref().map(|glide| glide.slot(index)));
        let item = match kind {
            Kind::Machine => {
                let ticks = entry
                    .fill
                    .map(|fill| tick_bar(fill, if on { c.accent } else { c.line }, skin.zm));
                item.rounded(skin.r(4.))
                    .mb(skin.s(3.))
                    .pb(skin.s(if ticks.is_some() { 11. } else { 4. }))
                    .bg(c.key)
                    .shadow(vec![inner(0., -3. * skin.zm, 0., black(0.13))])
                    .when(on, |this| this.text_color(c.text))
                    .children(ticks)
            }
            Kind::Morph => item
                .mb(skin.s(4.))
                .bg(if on { c.pink } else { c.soft })
                .when(entry.indent, |this| {
                    this.ml(skin.s(14.)).w(gpui::relative(0.94))
                }),
            Kind::Cursor => item
                .when(on && self.glide.is_none(), |this| this.bg(c.accent))
                .hover(|style| style.bg(c.hover)),
            Kind::Margin => item
                .rounded(skin.r(6.))
                .when(on, |this| this.bg(c.tint))
                .hover(|style| style.bg(c.hover)),
            Kind::Dot => item
                .when(on, |this| {
                    this.child(
                        div()
                            .absolute()
                            .left(px((left - 16.) * skin.zm))
                            .child(crate::icon::marker(c.accent, 12. * skin.zm)),
                    )
                })
                .hover(|style| style.bg(c.hover)),
        };
        if kind == Kind::Morph {
            let (round, square) = (22. * skin.rd * skin.zm, 8. * skin.rd * skin.zm);
            return eased(
                shape,
                item,
                if on { 1. } else { 0. },
                skin.ms(200.),
                Pace::Out,
                move |item, value| item.rounded(px(lerp(round, square, value))),
            )
            .into_any_element();
        }
        item.into_any_element()
    }
}

/// 機材の行の下の目盛り。5px の目盛りを、2px あけて並べる。
fn tick_bar(fill: f32, color: gpui::Hsla, zm: f32) -> impl IntoElement {
    div()
        .absolute()
        .left(px(8. * zm))
        .right(px(8. * zm))
        .bottom(px(7. * zm))
        .h(px(4. * zm))
        .child(
            canvas(
                move |bounds, _, _| bounds,
                move |_, bounds, window, _| {
                    let width = f32::from(bounds.size.width) * fill.clamp(0., 1.);
                    let (tick, gap) = (5. * zm, 2. * zm);
                    let mut x = 0.;
                    while x + tick <= width + 0.5 {
                        let origin = point(bounds.origin.x + px(x), bounds.origin.y);
                        window.paint_quad(fill_quad(
                            origin,
                            tick,
                            f32::from(bounds.size.height),
                            color,
                        ));
                        x += tick + gap;
                    }
                },
            )
            .size_full(),
        )
}

fn fill_quad(
    origin: gpui::Point<gpui::Pixels>,
    width: f32,
    height: f32,
    color: gpui::Hsla,
) -> gpui::PaintQuad {
    fill(
        gpui::Bounds::new(origin, size(px(width), px(height))),
        color,
    )
}

/// つかんで動かしている行の写し。指やマウスの下に、浮かせて重ねる（#468）。
pub fn grabbed(row: impl IntoElement, cx: &App) -> Div {
    let c = skin(Part::Row, cx).c;
    div()
        .bg(c.lift)
        .rounded(px(8.))
        .shadow(crate::popup::lifted(6., 18., 0.28))
        .child(row)
}

/// 置く所に出す線。`depth` は字下げ（場面の下は 1）。
pub fn drop_mark(depth: usize, cx: &App) -> Div {
    let c = skin(Part::Row, cx).c;
    div()
        .h(px(2.))
        .ml(px(10. + 16. * depth as f32))
        .mr(px(10.))
        .rounded_full()
        .bg(c.accent)
}
