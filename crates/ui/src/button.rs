use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext as _, BoxShadow, Context, FontWeight, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled, Window, div, point,
    prelude::FluentBuilder as _, px,
};
use gpui_base::{Button, Toggle, ToggleGroup};

use crate::{SMALL, TEXT, control_height, is_narrow, palette, popup};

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

/// ふつうのボタン。枠も地の色も無い。
pub fn button(id: &'static str, window: &Window, cx: &App) -> Button {
    let colors = palette(cx);
    let (hover, accent, background) = (colors.hover, colors.accent, colors.background);
    Button::new(id)
        .flex_none()
        .h(control_height(window))
        .px(px(10.))
        .gap(px(6.))
        .rounded(px(8.))
        .text_size(TEXT)
        .text_color(colors.text)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        // 枠は影で描くので、地の色が無いと中まで塗られる
        .focus_visible(move |style| style.bg(background).shadow(ring(accent)))
        .styles(|styles| styles.disabled(|style| style.opacity(0.45).cursor_not_allowed()))
}

/// 枠のあるボタン。
pub fn outlined(id: &'static str, window: &Window, cx: &App) -> Button {
    let colors = palette(cx);
    button(id, window, cx)
        .border_1()
        .border_color(colors.line)
        .bg(colors.background)
        .hover(move |style| style.bg(colors.background.blend(colors.hover)))
}

/// いちばん押してほしいボタン。
pub fn filled(id: &'static str, window: &Window, cx: &App) -> Button {
    let colors = palette(cx);
    let (text, accent) = (colors.text, colors.accent);
    button(id, window, cx)
        .px(px(16.))
        .bg(colors.text)
        .text_color(colors.background)
        .hover(|style| style.opacity(0.85))
        .focus_visible(move |style| style.bg(text).shadow(ring(accent)))
}

/// 指したときに出す、短い説明。
pub fn hint(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| cx.new(|_| Hint(text)).into()
}

struct Hint(&'static str);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = popup::toast(self.0, cx).px(px(10.)).py(px(6.));
        div().pt(px(6.)).child(text.text_size(SMALL))
    }
}

/// いくつかの中から1つを選ぶ切り替え。
pub fn segments<T: Copy + PartialEq + 'static>(
    id: &'static str,
    choices: &[(T, &'static str)],
    current: T,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    segments_in(id, choices, current, false, choose, window, cx)
}

/// 横1列に入らない選びを、縦に並べる切り替え。
pub fn segments_stacked<T: Copy + PartialEq + 'static>(
    id: &'static str,
    choices: &[(T, &'static str)],
    current: T,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    segments_in(id, choices, current, true, choose, window, cx)
}

fn segments_in<T: Copy + PartialEq + 'static>(
    id: &'static str,
    choices: &[(T, &'static str)],
    current: T,
    stacked: bool,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let colors = palette(cx);
    let (hover, accent) = (colors.hover, colors.accent);
    let height = if is_narrow(window) { px(40.) } else { px(30.) };
    let choose = Rc::new(choose);
    ToggleGroup::new(id)
        .flex()
        .when(stacked, |this| this.flex_col())
        .p(px(2.))
        .border_1()
        .border_color(colors.line)
        .rounded(px(9.))
        .children(choices.iter().map(|&(value, label)| {
            let pressed = value == current;
            let choose = choose.clone();
            Toggle::new(SharedString::from(format!("{id}-{label}")))
                .pressed(pressed)
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .h(height)
                .rounded(px(7.))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .focus_visible(move |style| style.shadow(ring(accent)))
                .when(pressed, |this| this.bg(hover).font_weight(FontWeight::BOLD))
                .on_change(move |_, _, window, cx| choose(value, window, cx))
                .child(div().child(label))
        }))
}
