use gpui::{
    App, Entity, Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, Styled,
    Window, div, prelude::FluentBuilder as _, px, relative,
};
use gpui_base::{Input, input::InputState};

use crate::{BODY, palette};

/// 1行の入力欄。元に戻す操作は欄の中だけに効く。
///
/// 何の字が入るか分からないので、本文の書体で出す。
pub fn field(input: &Entity<InputState>, window: &Window, cx: &App) -> impl Styled + IntoElement {
    let colors = palette(cx);
    let focused = input.focus_handle(cx).is_focused(window);
    div()
        .track_focus(&input.focus_handle(cx))
        .flex()
        .items_center()
        .h(px(32.))
        .px(px(8.))
        .rounded(px(7.))
        .border_1()
        .border_color(colors.line)
        .when(focused, |this| this.border_color(colors.accent))
        .bg(colors.background)
        .text_color(colors.text)
        .font_family(BODY)
        .line_height(relative(1.4))
        .child(div().flex_1().min_w_0().child(Input::new(input)))
}
