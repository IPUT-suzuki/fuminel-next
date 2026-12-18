//! 本棚の本。背表紙（[`spine`]）と、最後に書いた1冊を開いた形（[`open_book`]）。
//!
//! 見た目は `Part::Book` に選ばれた見た目で描き分ける（設計：#219）。題名は本文と同じ組版で組み、
//! 背はいつも縦書き。開いた本の文の続きは、作品の書き方（縦書き・横書き）に合わせる。
//! 組むのは [`crate::typeset`] で、組んだ結果は覚えているので、送るたびに組み直さない。

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Div, ElementId, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, div, hsla, prelude::FluentBuilder as _, px, relative,
};
use gpui_base::Button;

use crate::{
    BODY,
    color::hex,
    kit::{self, black, frame, inner, shadow},
    look::{Kind, Part, Skin, skin},
    shelf::{
        TITLE_PITCH, Titling, dims, length, open_title_size, spine_color, spine_title, spine_width,
    },
    theme::is_narrow,
    typeset::{self, Face, Fitted, Flow, Keep, Spec},
};

/// 押す所と題名の場所を、描いたときに書き込む入れ物（試験のための `probe` が読む）。
#[derive(Clone, Default)]
pub struct Marks {
    /// 本の全体
    pub book: Rc<Cell<Bounds<Pixels>>>,
    /// 題名の字の箱
    pub title: Rc<Cell<Bounds<Pixels>>>,
    /// 開いた本の、文の続きの字の箱
    pub excerpt: Rc<Cell<Bounds<Pixels>>>,
    /// 最後に書いた本の横長の1枚（[`crate::lead`]）の、「続きを書く」のボタン
    pub resume: Rc<Cell<Bounds<Pixels>>>,
}

/// 描いた所を `cell` に書く、見えない要素。
pub(crate) fn mark(cell: &Rc<Cell<Bounds<Pixels>>>) -> AnyElement {
    let cell = cell.clone();
    canvas(move |at, _, _| cell.set(at), |_, (), _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
}

/// 背の字（字数・日付）と同じ色。「作品の操作」の点に使う。
pub fn spine_text(cx: &App) -> Hsla {
    let skin = skin(Part::Book, cx);
    let c = skin.c;
    match skin.kind {
        Kind::Margin => c.muted,
        Kind::Morph => faded(hex(0x0d0d14), 0.78),
        Kind::Dot => faded(hex(0xffffff), 0.78),
        _ => faded(c.text, 0.78),
    }
}

/// 開いた本の下の段の、字数・日付と同じ色。「作品の操作」の点に使う。
pub fn open_more_text(cx: &App) -> Hsla {
    let skin = skin(Part::Book, cx);
    match skin.kind {
        Kind::Morph => faded(hex(0xffffff), 0.8),
        _ => skin.c.muted,
    }
}

/// 「…」の3つの点。線の細い見た目でも読めるよう、図形ではなく塗った点で描く。ドットは四角。
pub fn more_dots(color: Hsla, square: bool) -> Div {
    let dot = move || {
        div()
            .size(px(4.))
            .bg(color)
            .when(!square, |this| this.rounded_full())
    };
    div()
        .flex()
        .gap(px(3.))
        .child(dot())
        .child(dot())
        .child(dot())
}

/// 本を描く見た目。
pub fn book_kind(cx: &App) -> Kind {
    skin(Part::Book, cx).kind
}

/// 題名の文字。空の題名は、薄い色で出すので、呼ぶ側が `untitled` を渡す。
fn face(kind: Kind) -> Face {
    Face::Title(kind)
}

/// 背の題名を組み、背の幅を決める。
pub fn spine_fit(title: &str, count: Option<usize>, kind: Kind, narrow: bool) -> (Rc<Fitted>, f32) {
    let long = length(title);
    let fitted = typeset::fit_title(title, face(kind), spine_title(kind, narrow, long));
    let width = spine_width(count, fitted.lines(), long, kind, narrow);
    (fitted, width)
}

/// 背表紙の中身。
pub struct Spine {
    /// 作品の名前。背の色を決める
    pub name: String,
    pub title: Rc<Fitted>,
    /// 題名が無い（「無題の作品」を薄い色で出す）
    pub untitled: bool,
    pub width: f32,
    /// 字数（「3,210字」）
    pub count: Option<String>,
    /// 日付（「12月8日」）
    pub date: Option<String>,
    pub marks: Marks,
}

/// 題名の字と札の色。
struct Ink {
    /// 題名の札の地
    label: Option<Hsla>,
    glyph: Hsla,
    /// 指を乗せたときの字の色
    lit: Option<Hsla>,
}

fn faded(color: Hsla, by: f32) -> Hsla {
    hsla(color.h, color.s, color.l, color.a * by)
}

/// 題名の字を描く。`lit` があれば、指を乗せたときだけその色に替える。
fn glyphs(fitted: &Rc<Fitted>, ink: &Ink, group: Option<SharedString>) -> AnyElement {
    let (w, h) = (fitted.width(), fitted.height());
    match (ink.lit, group) {
        (Some(lit), Some(group)) => div()
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .child(
                div()
                    .id("glyphs")
                    .absolute()
                    .top_0()
                    .left_0()
                    .group_hover(group.clone(), |style| style.opacity(0.))
                    .group_active(group.clone(), |style| style.opacity(0.))
                    .child(typeset::draw(fitted, ink.glyph)),
            )
            .child(
                div()
                    .id("glyphs-lit")
                    .absolute()
                    .top_0()
                    .left_0()
                    .opacity(0.)
                    .group_hover(group.clone(), |style| style.opacity(1.))
                    .group_active(group, |style| style.opacity(1.))
                    .child(typeset::draw(fitted, lit)),
            )
            .into_any_element(),
        _ => typeset::draw(fitted, ink.glyph).into_any_element(),
    }
}

/// 背の題名の札の、縦・横の余白。
fn spine_label(kind: Kind) -> Option<(f32, f32)> {
    match kind {
        Kind::Machine => Some((9., 3.)),
        Kind::Dot => Some((7., 3.)),
        _ => None,
    }
}

fn spine_ink(skin: &Skin, untitled: bool) -> Ink {
    let c = skin.c;
    let fade = |color: Hsla| if untitled { faded(color, 0.55) } else { color };
    match skin.kind {
        Kind::Machine => Ink {
            label: Some(if c.dark { hex(0x17191c) } else { hex(0x2b2f35) }),
            glyph: fade(hex(0xf3f4f5)),
            lit: None,
        },
        Kind::Morph => Ink {
            label: None,
            glyph: fade(hex(0x0d0d14)),
            lit: None,
        },
        Kind::Cursor => Ink {
            label: None,
            glyph: if untitled { c.muted } else { c.text },
            lit: Some(c.on_accent),
        },
        Kind::Margin => Ink {
            label: None,
            glyph: if untitled { c.muted } else { c.text },
            lit: None,
        },
        Kind::Dot => Ink {
            label: Some(hex(0xffffff)),
            glyph: fade(hex(0x1b1d3a)),
            lit: None,
        },
    }
}

/// 背表紙。押す部品なので、`Button` を返す。押したときの動きは、呼ぶ側が `on_click` で足す。
pub fn spine(id: impl Into<ElementId>, spec: Spine, window: &Window, cx: &App) -> Button {
    let skin = skin(Part::Book, cx);
    let c = skin.c;
    let kind = skin.kind;
    let narrow = is_narrow(window);
    let d = dims(kind, narrow);
    let ink = spine_ink(&skin, spec.untitled);
    let group = SharedString::from(format!("spine-{}", spec.name));
    let tone = c.spines[spine_color(&spec.name)];

    let title = {
        let drawn = glyphs(&spec.title, &ink, Some(group.clone()));
        let (pad_v, pad_h) = spine_label(kind).unwrap_or((0., 0.));
        let boxed = div()
            .relative()
            .flex_none()
            .child(drawn)
            .child(mark(&spec.marks.title));
        let boxed = match ink.label {
            Some(label) => div()
                .h_full()
                .flex_none()
                .flex()
                .justify_center()
                .px(px(pad_h))
                .py(px(pad_v))
                .rounded(px(3.))
                .bg(label)
                .child(boxed),
            None => boxed,
        };
        let top = match kind {
            Kind::Machine => (8., 5., 6.),
            Kind::Morph => (24., 4., 0.),
            Kind::Cursor => (14., 4., 0.),
            Kind::Margin => (22., 4., 0.),
            Kind::Dot => (16., 4., 5.),
        };
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .justify_center()
            .overflow_hidden()
            .pt(px(top.0))
            .pb(px(top.1))
            .px(px(top.2))
            .child(boxed)
    };

    let note = |text: Option<String>| text.map(|text| div().child(text));
    let meta_color = match kind {
        Kind::Margin => Some(c.muted),
        _ => None,
    };
    let meta = div()
        .flex_none()
        .w_full()
        .pb(px(crate::shelf::more_button_height(narrow)))
        .flex()
        .flex_col()
        .items_center()
        .whitespace_nowrap()
        .text_size(px(11.5))
        .line_height(relative(1.4))
        .font_family(kind.family())
        .when_some(meta_color, |this, color| this.text_color(color))
        .when(meta_color.is_none(), |this| this.opacity(0.78))
        .children(note(spec.count))
        .children(note(spec.date));

    // 字より後ろに敷くもの（動くカーソルの帯）と、前に置くもの（ドットの上の破線）
    let back: Option<AnyElement> = (kind == Kind::Cursor).then(|| {
        div()
            .id("bar")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(4.))
            .bg(c.line)
            .group_hover(group.clone(), |style| style.h_full().bg(c.accent))
            .group_active(group.clone(), |style| style.h_full().bg(c.accent))
            .into_any_element()
    });
    let base = Button::new(id)
        .group(group.clone())
        .flex_none()
        .relative()
        .w(px(spec.width))
        .h(px(d.height))
        .flex_col()
        .items_stretch()
        .justify_start()
        .overflow_hidden()
        .font_family(kind.family())
        .text_color(c.text)
        .child(mark(&spec.marks.book))
        .children(back)
        .child(title)
        .child(meta);

    match kind {
        Kind::Machine => {
            let shadows = vec![
                inner(0., -5., 0., black(0.15)),
                shadow(0., 3., 6., 0., black(0.25)),
            ];
            let pressed = kit::key_pressed(&skin);
            base.rounded(skin.r(6.))
                .bg(c.key)
                .shadow(shadows)
                .hover(|style| style.top(px(-3.)))
                .active(move |style| style.top(px(4.)).shadow(pressed))
        }
        Kind::Morph => {
            let (big, small, mid) = (skin.r(30.), skin.r(6.), skin.r(14.));
            base.text_color(hex(0x0d0d14))
                .bg(tone)
                .rounded_tl(big)
                .rounded_tr(big)
                .rounded_bl(small)
                .rounded_br(small)
                .hover(move |style| style.rounded_tl(mid).rounded_tr(mid))
                .active(move |style| style.rounded(small))
        }
        Kind::Cursor => {
            let accent = c.accent;
            let on_accent = c.on_accent;
            base.rounded(skin.r(6.))
                .bg(c.lift)
                .when(!c.dark, |this| this.border_1().border_color(c.line))
                .hover(move |style| style.bg(accent).text_color(on_accent))
                .active(move |style| style.bg(accent).text_color(on_accent))
        }
        Kind::Margin => {
            let hover = c.hover;
            base.border_l_1()
                .border_color(c.line)
                .hover(move |style| style.bg(hover))
        }
        Kind::Dot => {
            let mut shadows = frame(c.line, 3.);
            shadows.push(shadow(5., 5., 0., 0., hsla(0.65, 0.35, 0.12, 0.22)));
            let still = shadows.clone();
            let strip = (0..(spec.width / 12.).ceil() as usize).map(|_| {
                div()
                    .flex_none()
                    .w(px(6.))
                    .h_full()
                    .mr(px(6.))
                    .bg(c.line)
                    .into_any_element()
            });
            let top = div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(9.))
                .overflow_hidden()
                .flex()
                .children(strip);
            base.bg(tone)
                .text_color(hex(0xffffff))
                .shadow(shadows)
                .child(top)
                .active(move |style| style.top(px(3.)).left(px(3.)).shadow(still))
        }
    }
}

/// 開いた本の中身。
pub struct Open {
    pub title: String,
    /// 文の続き。空なら出さない
    pub excerpt: String,
    /// 作品が横書きか
    pub horizontal: bool,
    /// 文の続きが無く、字数も0（「まだ1字も書いていません。」を出す）
    pub blank: bool,
    /// 場面の名前
    pub place: String,
    /// 「字数・日付」
    pub detail: String,
    /// 本の幅。パソコンは336、スマホは棚の幅いっぱい
    pub width: f32,
    pub marks: Marks,
    /// 「作品の操作」ボタン。下の段の、「続きを書く」の左に置く
    pub more: Option<AnyElement>,
}

/// 開いた本の、余白と下の段の高さ。
struct Frame {
    /// 上・右・下・左
    pad: [f32; 4],
    /// 題名の札の、縦・横の余白
    label: (f32, f32),
    /// 下の段の高さ
    foot: f32,
}

fn frame_of(kind: Kind, narrow: bool) -> Frame {
    let tall = |base: f32| if narrow { base.max(40.) } else { base };
    match kind {
        Kind::Machine => Frame {
            pad: [16., 18., 6., 18.],
            label: (10., 6.),
            foot: 8. + tall(38.) + 15.,
        },
        Kind::Morph => Frame {
            pad: [20., 26., 6., 18.],
            label: (0., 0.),
            foot: 8. + 42. + 10.,
        },
        Kind::Cursor => Frame {
            pad: [16., 24., 6., 18.],
            label: (0., 0.),
            foot: 1. + 8. + tall(38.) + 10.,
        },
        Kind::Margin => Frame {
            pad: [16., 18., 6., 18.],
            label: (0., 0.),
            foot: 8. + tall(34.) + 10.,
        },
        Kind::Dot => Frame {
            pad: [16., 18., 6., 18.],
            label: (10., 5.),
            foot: 3. + 8. + tall(38.) + 6. + 10.,
        },
    }
}

/// 開いた本の題名の組み方。
fn open_titling(kind: Kind, narrow: bool, title: &str) -> Titling {
    let size = open_title_size(kind, narrow, length(title));
    let frame = frame_of(kind, narrow);
    let height = dims(kind, narrow).height;
    Titling {
        size,
        pitch: size * TITLE_PITCH,
        extent: height - frame.pad[0] - frame.pad[2] - frame.foot - 2. * frame.label.0,
        max_lines: crate::shelf::TITLE_LINES,
    }
}

/// 開いた本の題名を組む。
pub fn open_title(kind: Kind, narrow: bool, title: &str) -> Rc<Fitted> {
    typeset::fit_title(title, face(kind), open_titling(kind, narrow, title))
}

/// 文の続きの、字の大きさと行の送り。
const EXCERPT_SIZE: f32 = 14.5;
const EXCERPT_PITCH: f32 = EXCERPT_SIZE * 1.95;
/// 題名と文の続きの間。
const GAP: f32 = 18.;

/// 文の続きを組む。入りきらなければ、頭を落として終わり（続きを書く所）を見せる。
pub fn open_excerpt(
    kind: Kind,
    narrow: bool,
    width: f32,
    title: &Fitted,
    text: &str,
    horizontal: bool,
) -> Rc<Fitted> {
    let frame = frame_of(kind, narrow);
    let height = dims(kind, narrow).height;
    let field_h = height - frame.pad[0] - frame.pad[2] - frame.foot;
    let title_w = title.breadth() + 2. * frame.label.1;
    let field_w = (width - frame.pad[1] - frame.pad[3] - title_w - GAP).max(0.);
    let spec = if horizontal {
        Spec {
            flow: Flow::Horizontal,
            size: EXCERPT_SIZE,
            pitch: EXCERPT_PITCH,
            extent: field_w,
            max_lines: (field_h / EXCERPT_PITCH).floor() as usize,
        }
    } else {
        Spec {
            flow: Flow::Vertical,
            size: EXCERPT_SIZE,
            pitch: EXCERPT_PITCH,
            extent: field_h,
            max_lines: (field_w / EXCERPT_PITCH).floor() as usize,
        }
    };
    typeset::fit(text, Face::Body, spec, Keep::Tail)
}

/// 開いた本。題名と文の続きを押しても、「続きを書く」と同じく開く。
pub fn open_book(
    spec: Open,
    on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + Clone + 'static,
    window: &Window,
    cx: &App,
) -> Div {
    let skin = skin(Part::Book, cx);
    let c = skin.c;
    let kind = skin.kind;
    let narrow = is_narrow(window);
    let d = dims(kind, narrow);
    let frame = frame_of(kind, narrow);
    let untitled = crate::shelf::is_untitled(&spec.title);
    let title = open_title(kind, narrow, &spec.title);
    let shown = if spec.excerpt.is_empty() && spec.blank {
        "まだ1字も書いていません。"
    } else {
        spec.excerpt.as_str()
    };
    let excerpt = open_excerpt(kind, narrow, spec.width, &title, shown, spec.horizontal);

    let (title_label, title_glyph) = match kind {
        Kind::Machine | Kind::Dot => (Some(c.accent), c.on_accent),
        _ if kind == Kind::Morph => (None, c.on_accent),
        _ => (None, c.text),
    };
    let faint = |color: Hsla| if untitled { faded(color, 0.6) } else { color };
    let ink = Ink {
        label: title_label,
        glyph: faint(title_glyph),
        lit: None,
    };
    let shown_text = match kind {
        Kind::Morph => c.on_accent,
        _ => c.text,
    };
    let weak = spec.excerpt.is_empty();
    let excerpt_color = {
        let base = if weak { c.muted } else { shown_text };
        if weak { base } else { faded(base, 0.92) }
    };

    let title_box = {
        let drawn = div()
            .relative()
            .flex_none()
            .child(glyphs(&title, &ink, None))
            .child(mark(&spec.marks.title));
        match ink.label {
            Some(label) => div()
                .flex_none()
                .px(px(frame.label.1))
                .py(px(frame.label.0))
                .rounded(skin.r(if kind == Kind::Machine { 4. } else { 0. }))
                .bg(label)
                .child(drawn)
                .into_any_element(),
            None => drawn.into_any_element(),
        }
    };
    let text_box = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .when(!spec.horizontal, |this| this.justify_end())
        .when(excerpt.lines() > 0, |this| {
            this.child(
                div()
                    .relative()
                    .flex_none()
                    .child(typeset::draw(&excerpt, excerpt_color))
                    .child(mark(&spec.marks.excerpt)),
            )
        });

    let go = Button::new("open-book")
        .flex_1()
        .min_h_0()
        .w_full()
        .flex_row_reverse()
        .items_start()
        .justify_start()
        .gap(px(GAP))
        .overflow_hidden()
        .pt(px(frame.pad[0]))
        .pr(px(frame.pad[1]))
        .pb(px(frame.pad[2]))
        .pl(px(frame.pad[3]))
        .on_click({
            let on_open = on_open.clone();
            move |event, window, cx| on_open(event, window, cx)
        })
        .child(title_box)
        .child(text_box);

    let foot_text = match kind {
        Kind::Morph => hex(0xffffff),
        _ => c.text,
    };
    let foot_weak = match kind {
        Kind::Morph => faded(hex(0xffffff), 0.8),
        _ => c.muted,
    };
    let resume = crate::filled("resume", window, cx)
        .on_click(move |event, window, cx| on_open(event, window, cx))
        .when(kind == Kind::Morph, |this| {
            this.h(px(42.)).bg(hex(0xffd43b)).text_color(hex(0x0d0d14))
        })
        .child("続きを書く");
    let foot = div()
        .flex_none()
        .w_full()
        .h(px(frame.foot))
        .flex()
        .items_center()
        .gap(px(8.))
        .pt(px(8.))
        .pb(px(match kind {
            Kind::Machine => 15.,
            _ => 10.,
        }))
        .pr(px(if kind == Kind::Dot { 14. } else { 10. }))
        .pl(px(if kind == Kind::Morph { 20. } else { 16. }))
        .when(matches!(kind, Kind::Machine | Kind::Cursor), |this| {
            this.border_t_1().border_color(c.line)
        })
        .when(kind == Kind::Dot, |this| {
            this.border_t(px(3.)).border_color(c.line)
        })
        .when(kind == Kind::Morph, |this| this.bg(hex(0x0d0d14)))
        .text_size(px(12.))
        .line_height(relative(1.45))
        .text_color(foot_text)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().font_family(BODY).child(spec.place))
                .child(div().truncate().text_color(foot_weak).child(spec.detail)),
        )
        .children(spec.more)
        .child(resume);

    let root = div()
        .relative()
        .flex_none()
        .w(px(spec.width))
        .h(px(d.height))
        .flex()
        .flex_col()
        .overflow_hidden()
        .font_family(kind.family())
        .text_color(c.text)
        .child(mark(&spec.marks.book))
        .child(go)
        .child(foot);

    match kind {
        Kind::Machine => root.rounded(skin.r(10.)).bg(c.key).shadow(vec![
            inner(0., -6., 0., black(0.15)),
            shadow(0., 4., 9., 0., black(0.28)),
        ]),
        Kind::Morph => root
            .bg(c.accent)
            .text_color(c.on_accent)
            .rounded_tl(skin.r(26.))
            .rounded_tr(skin.r(60.))
            .rounded_bl(skin.r(12.))
            .rounded_br(skin.r(12.)),
        Kind::Cursor => root
            .rounded(skin.r(10.))
            .bg(c.lift)
            .when(!c.dark, |this| this.border_1().border_color(c.line))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom_0()
                    .w(px(7.))
                    .bg(c.accent),
            ),
        Kind::Margin => root.bg(c.tint),
        Kind::Dot => root.bg(c.key).shadow(frame_shadow(c.line)),
    }
}

fn frame_shadow(line: Hsla) -> Vec<gpui::BoxShadow> {
    frame(line, 3.)
}
