//! スイッチ。入り切りを、見た目ごとの形で見せる。

use gpui::{
    App, Div, Hsla, InteractiveElement as _, ParentElement as _, SharedString, Styled, Window, div,
    hsla, px,
};
use gpui_base::Button;

use crate::{
    button::ring,
    kit::{self, frame, key},
    look::{Kind, Part, skin},
    motion::{Pace, eased, lerp},
};

/// 入り切りのスイッチ。押したときの動きは、呼ぶ側が `on_click` で足す。
pub fn switch(id: &'static str, on: bool, window: &Window, cx: &App) -> Button {
    let skin = skin(Part::Switch, cx);
    let c = skin.c;
    let zm = skin.zm;
    let (w, h) = match skin.kind {
        Kind::Machine => (64., 34.),
        Kind::Morph => (72., 40.),
        Kind::Cursor => (58., 34.),
        Kind::Margin => (42., 24.),
        Kind::Dot => (60., 30.),
    };
    let _ = window;
    let button = Button::new(id)
        .relative()
        .flex_none()
        .w(px(w * zm))
        .h(px(h * zm))
        .cursor_pointer()
        .focus_visible({
            let accent = c.accent;
            move |style| style.shadow(ring(accent))
        });
    let target = if on { 1. } else { 0. };
    let ms = skin.ms(200.);
    match skin.kind {
        Kind::Machine => {
            let lamp = |left: f32, color: Hsla| {
                div()
                    .absolute()
                    .left(px(left * zm))
                    .top(px(13. * zm))
                    .size(px(8. * zm))
                    .rounded_full()
                    .bg(color)
            };
            let grip = hsla(0., 0., 0., 0.2);
            let knob = eased(
                SharedString::from(format!("{id}-knob")),
                div()
                    .absolute()
                    .top(px(4. * zm))
                    .w(px(30. * zm))
                    .h(px(26. * zm))
                    .rounded(skin.r(4.))
                    .bg(c.key)
                    .shadow({
                        let mut shadows = key(&skin);
                        shadows.truncate(2);
                        shadows
                    })
                    .child(
                        div()
                            .absolute()
                            .left(px(8. * zm))
                            .top(px(7. * zm))
                            .w(px(14. * zm))
                            .h(px(12. * zm))
                            .child(
                                div()
                                    .size_full()
                                    .border_l_1()
                                    .border_r_1()
                                    .border_color(grip),
                            ),
                    ),
                target,
                ms,
                Pace::Out,
                move |knob: Div, v| knob.left(px(lerp(4., 30., v) * zm)),
            );
            button
                .rounded(skin.r(7.))
                .bg(c.panel)
                .child(lamp(11., c.accent))
                .child(lamp(45., crate::color::hex(0x4b5057)))
                .child(knob)
        }
        Kind::Morph => {
            let track_radius = 20. * skin.rd * zm;
            let knob = eased(
                SharedString::from(format!("{id}-knob")),
                div().absolute().top(px(6. * zm)).size(px(28. * zm)),
                target,
                ms,
                Pace::Out,
                {
                    // 切は白い丸、入は黄色の丸
                    let (white, yellow, rd) =
                        (crate::color::hex(crate::color::WHITE), c.yellow, skin.rd);
                    move |knob: Div, v| {
                        knob.left(px(lerp(6., 38., v) * zm))
                            .rounded(px(14. * rd * zm))
                            .shadow(vec![kit::shadow(0., 1., 2., 0., kit::black(0.3))])
                            .bg(if v > 0.5 { yellow } else { white })
                    }
                },
            );
            button
                .rounded(px(track_radius))
                .bg(if on { c.accent } else { c.line })
                .child(knob)
        }
        Kind::Cursor => {
            let (muted, accent, rd) = (c.muted, c.accent, skin.rd);
            let mark = eased(
                SharedString::from(format!("{id}-mark")),
                div().absolute(),
                target,
                ms,
                Pace::Out,
                move |mark: Div, v| {
                    mark.left(px(lerp(5., 0., v) * zm))
                        .top(px(lerp(7., 0., v) * zm))
                        .w(px(lerp(5., 58., v) * zm))
                        .h(px(lerp(20., 34., v) * zm))
                        .rounded(px(lerp(2., 8., v) * rd * zm))
                        .bg(if v > 0.5 { accent } else { muted })
                },
            );
            button
                .rounded(skin.r(8.))
                .overflow_hidden()
                .bg(c.base)
                .child(mark)
        }
        Kind::Margin => {
            let (muted, on_accent, rd) = (c.muted, c.on_accent, skin.rd);
            let knob = eased(
                SharedString::from(format!("{id}-knob")),
                div()
                    .absolute()
                    .top(px(5. * zm))
                    .size(px(14. * zm))
                    .rounded_full(),
                target,
                ms,
                Pace::Out,
                move |knob: Div, v| {
                    knob.left(px(lerp(5., 23., v) * zm))
                        .bg(if v > 0.5 { on_accent } else { muted })
                },
            );
            let _ = rd;
            let track = button.rounded(px(12. * skin.rd * zm)).child(knob);
            if on {
                track.bg(c.accent)
            } else {
                track.border_1().border_color(c.muted)
            }
        }
        Kind::Dot => {
            let (ink, yellow) = (c.text, c.yellow);
            let knob = eased(
                SharedString::from(format!("{id}-knob")),
                div().absolute().top(px(2. * zm)).size(px(26. * zm)),
                target,
                ms,
                Pace::Steps(3),
                move |knob: Div, v| {
                    knob.left(px(lerp(2., 32., v) * zm))
                        .bg(if v > 0.5 { yellow } else { ink })
                },
            );
            button
                .m(px(3.))
                .bg(if on { c.accent } else { c.key })
                .shadow(frame(c.line, 3. * zm))
                .child(knob)
        }
    }
}
