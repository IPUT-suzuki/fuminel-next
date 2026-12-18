use gpui::{
    AnyView, App, AppContext as _, BoxShadow, Context, FontWeight, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled, Window, div,
    point, prelude::FluentBuilder as _, px,
};
use gpui_base::Button;

use crate::{
    SMALL,
    kit::{self, black, dot_key, frame, height, key, key_pressed},
    look::{Kind, Part, Skin, skin},
    popup,
};

/// キーで選んでいるときの枠。
pub(crate) fn ring(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: false,
    }]
}

/// ボタンの中の絵の色。字と同じ色にする（絵は、置いた所の字の色を受け継がない）。
/// `main` は、いちばん押してほしいボタン（`filled`）。それ以外は、ふつうの字の色。
pub fn ink(main: bool, cx: &App) -> Hsla {
    let skin = skin(Part::Button, cx);
    let c = skin.c;
    if !main {
        return c.text;
    }
    match skin.kind {
        Kind::Cursor | Kind::Margin => c.background,
        _ => c.on_accent,
    }
}

/// ボタンの形。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    /// ふつう。見た目によっては、地も枠も無い
    Plain,
    /// 枠のあるもの
    Outline,
    /// いちばん押してほしいもの
    Main,
    /// 消すなど、取り返しのつかないもの
    Danger,
    /// 枠も地も無い、字だけのもの。指したときだけ薄く塗る
    Quiet,
}

pub(crate) fn weight(skin: &Skin) -> FontWeight {
    FontWeight(skin.kind.weight())
}

/// ふつうのボタン。見た目によっては、枠も地の色も無い。
pub fn button(id: &'static str, window: &Window, cx: &App) -> Button {
    dress(id, Variant::Plain, window, cx)
}

/// 枠のあるボタン。
pub fn outlined(id: &'static str, window: &Window, cx: &App) -> Button {
    dress(id, Variant::Outline, window, cx)
}

/// いちばん押してほしいボタン。
pub fn filled(id: &'static str, window: &Window, cx: &App) -> Button {
    dress(id, Variant::Main, window, cx)
}

/// 字だけのボタン（並べ替えなど）。どの見た目でも、枠も地の色も影も無い。
pub fn quiet(id: &'static str, window: &Window, cx: &App) -> Button {
    dress(id, Variant::Quiet, window, cx)
}

/// 消すなど、取り返しのつかない操作のボタン。
pub fn danger(id: &'static str, window: &Window, cx: &App) -> Button {
    dress(id, Variant::Danger, window, cx)
}

fn dress(id: &'static str, variant: Variant, window: &Window, cx: &App) -> Button {
    let skin = skin(Part::Button, cx);
    let c = skin.c;
    let tall = match skin.kind {
        Kind::Machine => 38.,
        Kind::Morph => 46.,
        Kind::Cursor => 38.,
        Kind::Margin => 34.,
        Kind::Dot => 38.,
    };
    let h = height(&skin, tall, window);
    let base = Button::new(id)
        .flex_none()
        .relative()
        .h(h)
        .gap(skin.s(6.))
        .font_family(skin.kind.family())
        .font_weight(weight(&skin))
        .text_size(kit::text_size(&skin))
        .text_color(c.text)
        .cursor_pointer();
    let ring_color = c.accent;
    if variant == Variant::Quiet {
        let hover = c.hover;
        return base
            .px(skin.s(10.))
            .rounded(skin.r(8.))
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(hover))
            .focus_visible(move |style| style.shadow(ring(ring_color)))
            .styles(|styles| styles.disabled(|style| style.opacity(0.45).cursor_not_allowed()));
    }
    match skin.kind {
        Kind::Machine => {
            let (bg, text) = match variant {
                Variant::Main => (c.accent, c.on_accent),
                Variant::Danger => (c.key, c.danger),
                _ => (c.key, c.text),
            };
            let shadows = key(&skin);
            let with_ring = [shadows.clone(), ring(ring_color)].concat();
            let pressed = key_pressed(&skin);
            base.px(skin.s(16.))
                .pb(skin.s(4.))
                .rounded(skin.r(7.))
                .bg(bg)
                .text_color(text)
                .shadow(shadows)
                .hover(move |style| style.bg(crate::color::mix(bg, gpui::white(), 0.04)))
                .active(move |style| style.top(px(3.)).shadow(pressed))
                .focus_visible(move |style| style.shadow(with_ring))
                .when(variant == Variant::Main, |this| this.child(lamp(&skin)))
                .styles(|styles| {
                    styles.disabled(|style| style.opacity(0.5).cursor_not_allowed().shadow(vec![]))
                })
        }
        Kind::Morph => {
            let (bg, text) = match variant {
                Variant::Main => (c.accent, c.on_accent),
                Variant::Danger => (c.pink, c.on_pop),
                _ => (c.soft, c.text),
            };
            let pill = px(f32::from(h) / 2. * skin.rd);
            base.px(skin.s(24.))
                .rounded(pill)
                .bg(bg)
                .text_color(text)
                .hover(move |style| style.rounded(px(f32::from(h) / 2. * skin.rd * 0.6)))
                .active(move |style| style.rounded(px(8. * skin.rd * skin.zm)))
                .focus_visible(move |style| style.shadow(ring(ring_color)))
                .styles(|styles| styles.disabled(|style| style.opacity(0.5).cursor_not_allowed()))
        }
        Kind::Cursor => {
            let marked = variant != Variant::Plain;
            let (bg, text, bar) = match variant {
                Variant::Main => (c.text, c.background, c.accent),
                Variant::Danger => (c.lift, c.text, crate::color::hex(0xff4d4d)),
                Variant::Outline => (c.lift, c.text, c.accent),
                Variant::Plain | Variant::Quiet => (c.background, c.text, c.accent),
            };
            let hover = c.hover;
            let (accent, on_accent) = (c.accent, c.on_accent);
            base.px(skin.s(if marked { 20. } else { 12. }))
                .pl(skin.s(if marked { 22. } else { 12. }))
                .rounded(skin.r(8.))
                .text_color(text)
                .when(marked, |this| this.bg(bg).child(bar_mark(&skin, bar)))
                .when(variant == Variant::Plain, |this| {
                    this.hover(move |style| style.bg(hover))
                })
                .when(marked, |this| {
                    this.hover(move |style| style.bg(accent).text_color(on_accent))
                })
                .active(move |style| style.bg(accent).text_color(on_accent))
                .focus_visible(move |style| style.shadow(ring(ring_color)))
                .styles(|styles| styles.disabled(|style| style.opacity(0.45).cursor_not_allowed()))
        }
        Kind::Margin => {
            let (bg, text) = match variant {
                Variant::Main => (c.text, c.background),
                Variant::Danger => (c.background, c.danger),
                _ => (c.background, c.text),
            };
            let (tint, accent, on_accent) = (c.tint, c.accent, c.on_accent);
            base.px(skin.s(if variant == Variant::Main { 16. } else { 10. }))
                .rounded(skin.r(6.))
                .text_color(text)
                .when(variant != Variant::Plain, |this| this.bg(bg))
                .when(
                    matches!(variant, Variant::Outline | Variant::Danger),
                    |this| this.border_1().border_color(c.line),
                )
                .when(variant == Variant::Main, |this| {
                    this.hover(|style| style.opacity(0.88))
                        .active(move |style| style.bg(accent).text_color(on_accent).opacity(1.))
                })
                .when(variant != Variant::Main, |this| {
                    this.hover(move |style| style.bg(tint))
                        .active(move |style| style.bg(tint))
                })
                .focus_visible(move |style| style.shadow(ring(ring_color)))
                .styles(|styles| styles.disabled(|style| style.opacity(0.45).cursor_not_allowed()))
        }
        Kind::Dot => {
            let (bg, text) = match variant {
                Variant::Main => (c.accent, c.on_accent),
                Variant::Danger => (c.yellow, c.on_pop),
                _ => (c.key, c.text),
            };
            let still = frame(c.line, 3. * skin.zm);
            let with_ring = [dot_key(&skin), ring(ring_color)].concat();
            let (line, ink) = (c.line, c.text);
            base.px(skin.s(16.))
                .m(px(3.))
                .bg(bg)
                .text_color(text)
                .shadow(dot_key(&skin))
                .active(move |style| style.top(px(3.)).left(px(3.)).shadow(still))
                .focus_visible(move |style| style.shadow(with_ring))
                .when(variant == Variant::Main, |this| {
                    this.child(crate::icon::marker(c.on_accent, 12. * skin.zm))
                })
                .styles(move |styles| {
                    styles.disabled(move |style| {
                        style
                            .bg(Hsla::default())
                            .shadow(vec![])
                            .m(px(0.))
                            .border_2()
                            .border_dashed()
                            .border_color(line)
                            .text_color(ink)
                            .opacity(0.62)
                            .cursor_not_allowed()
                    })
                })
        }
    }
}

/// 機材のキーの左にある、小さなランプ。
fn lamp(skin: &Skin) -> impl IntoElement {
    div()
        .flex_none()
        .size(skin.s(7.))
        .mr(skin.s(3.))
        .rounded_full()
        .bg(black(0.25))
}

/// 動くカーソルのボタンの左にある、色の短い棒。
fn bar_mark(skin: &Skin, color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .left(skin.s(5.))
        .top(skin.s(11.))
        .bottom(skin.s(11.))
        .w(skin.s(4.))
        .rounded(skin.r(2.))
        .bg(color)
}

/// 指したときに出す、短い説明。
pub fn hint(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| cx.new(|_| Hint(text)).into()
}

/// ボタンに説明を付ける。`touch` が真（指で使っているとき）は付けない。
///
/// 説明の付いたものを長く押すと、gpui は説明を出して、押したことにしない。説明は
/// 「Ctrl+Z」などマウスとキーボード向けで、指では要らない。
pub fn hinted(button: Button, text: &'static str, touch: bool) -> Button {
    button.when(!touch, |this| this.tooltip(hint(text)))
}

struct Hint(&'static str);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = popup::toast(self.0, cx).px(px(10.)).py(px(6.));
        div().pt(px(6.)).child(text.text_size(SMALL))
    }
}
