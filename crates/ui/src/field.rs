use gpui::{
    App, Entity, Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, Styled,
    Window, div, prelude::FluentBuilder as _, px, relative,
};
use gpui_base::{Input, input::InputState};

use crate::{
    BODY,
    kit::{black, frame, height, inner, shadow, white},
    look::{Kind, Part, skin},
};

/// 1行の入力欄。元に戻す操作は欄の中だけに効く。
///
/// 何の字が入るか分からないので、本文の書体で出す。
pub fn field(input: &Entity<InputState>, window: &Window, cx: &App) -> impl Styled + IntoElement {
    let skin = skin(Part::Field, cx);
    let c = skin.c;
    let focused = input.focus_handle(cx).is_focused(window);
    let base = div()
        .track_focus(&input.focus_handle(cx))
        .flex()
        .items_center()
        .font_family(BODY)
        .line_height(relative(1.4))
        .child(div().flex_1().min_w_0().child(Input::new(input)));
    match skin.kind {
        Kind::Machine => base
            .h(height(&skin, 40., window))
            .px(skin.s(12.))
            .rounded(skin.r(7.))
            .bg(c.panel)
            .text_color(c.lcd)
            .shadow(vec![
                inner(0., 3., 8., black(0.7)),
                shadow(0., 1., 0., 0., white(0.5)),
            ])
            .when(focused, |this| this.border_2().border_color(c.accent)),
        Kind::Morph => base
            .h(height(&skin, 44., window))
            .px(skin.s(18.))
            .rounded(px(if focused { 8. } else { 22. } * skin.rd * skin.zm))
            .bg(c.yellow)
            .text_color(c.on_pop),
        Kind::Cursor => base
            .h(height(&skin, 40., window))
            .px(skin.s(2.))
            .border_b(px(3.))
            .border_color(if focused { c.accent } else { c.line })
            .text_color(c.text),
        Kind::Margin => base
            .h(height(&skin, 34., window))
            .px(skin.s(10.))
            .rounded(skin.r(9.))
            .bg(c.hover)
            // 地は透けた色なので、枠を影（下に敷く）で描くと、欄の中が枠の色で塗れて字が読めない。枠は縁で描く（#468）
            .border_2()
            .border_color(if focused {
                c.accent
            } else {
                gpui::transparent_black()
            })
            .text_color(c.text),
        Kind::Dot => base
            .m(px(3.))
            .h(height(&skin, 38., window))
            .px(skin.s(10.))
            .bg(c.panel)
            .text_color(white(1.))
            .shadow(if focused {
                frame(c.yellow, 3.)
            } else {
                frame(c.line, 3.)
            }),
    }
}
