use gpui::{
    App, BoxShadow, Div, Hsla, InteractiveElement as _, ParentElement as _, SharedString, Stateful,
    Styled, Window, div, hsla, point, prelude::FluentBuilder as _, px,
};
use gpui_base::Button;

use crate::{
    FONT, SMALL, TEXT,
    button::{button, ring},
    is_narrow, palette,
};

pub(crate) fn lifted(y: f32, blur: f32, alpha: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: hsla(0., 0., 0., alpha),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }]
}

fn floating(cx: &App) -> Div {
    let colors = palette(cx);
    let none = Hsla::default();
    div()
        .font_family(FONT)
        .text_size(TEXT)
        .bg(colors.float)
        .text_color(colors.float_text)
        .rounded(px(10.))
        .border_1()
        .border_color(if colors.dark { colors.float_line } else { none })
        .shadow(lifted(6., 20., if colors.dark { 0.4 } else { 0.22 }))
}

/// 選んだ文字のそばに出す、小さな道具の帯。
pub fn tools(cx: &App) -> Div {
    floating(cx).flex().p(px(3.)).occlude()
}

/// 道具の帯の中のボタン。
pub fn tools_button(id: &'static str, label: &'static str, window: &Window, cx: &App) -> Button {
    let colors = palette(cx);
    let (hover, float) = (colors.float_hover, colors.float);
    button(id, window, cx)
        .text_color(colors.float_text)
        .hover(move |style| style.bg(hover))
        .focus_visible(move |style| style.bg(float).shadow(ring(gpui::white())))
        .child(label)
}

/// 下に短い間だけ出す知らせ。
pub fn toast(text: impl Into<SharedString>, cx: &App) -> Div {
    // 狭い画面では、縮めて折り返す
    floating(cx)
        .min_w_0()
        .px(px(16.))
        .py(px(10.))
        .occlude()
        .child(text.into())
}

/// ボタンから開く、選ぶものを並べた面。
pub fn menu(cx: &App) -> Div {
    let colors = palette(cx);
    div()
        .font_family(FONT)
        .text_size(TEXT)
        .text_color(colors.text)
        .bg(colors.popup)
        .border_1()
        .border_color(colors.line)
        .rounded(px(12.))
        .p(px(12.))
        .shadow(lifted(10., 30., 0.16))
}

/// メニューの1行。`keys` は、同じことをするキー。
pub fn menu_item(
    label: &'static str,
    keys: &'static str,
    lit: bool,
    enabled: bool,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let colors = palette(cx);
    div()
        .id(label)
        .h(if is_narrow(window) { px(40.) } else { px(32.) })
        .px(px(10.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(24.))
        .rounded(px(7.))
        .when(lit, |this| this.bg(colors.hover))
        .when(enabled, |this| this.cursor_pointer())
        .when(!enabled, |this| this.opacity(0.45))
        .child(label)
        .child(div().text_size(SMALL).text_color(colors.muted).child(keys))
}

/// 上の帯のすぐ下に出す知らせ。後ろにボタンを足せる。
pub fn notice(text: impl Into<SharedString>, cx: &App) -> Div {
    let colors = palette(cx);
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .pl(px(16.))
        .pr(px(12.))
        .py(px(7.))
        .min_h(px(48.))
        .bg(colors.sunk)
        .border_b_1()
        .border_color(colors.line)
        .child(div().flex_1().min_w_0().child(text.into()))
}
