//! 切り替え。いくつかの中から1つを選ぶ。選んだ印は、見た目ごとに動き方が違う。

use std::rc::Rc;

use gpui::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled, Window,
    div, prelude::FluentBuilder as _, px,
};
use gpui_base::{Toggle, ToggleGroup};

use crate::{
    BODY,
    button::{ring, weight},
    color::legible,
    glide::{Glide, Mark},
    kit::{self, frame, height},
    look::{Kind, Part, skin},
    motion::{Pace, eased, lerp},
};

/// 3か所以上で使う。引数は変えない。
pub fn segments<T: Copy + PartialEq + 'static>(
    id: &'static str,
    choices: &[(T, &'static str)],
    current: T,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    segments_spotted(id, choices, current, choose, |_| None, window, cx)
}

/// `segments` に、選択肢ごとの場所を測る見えない要素（`spot(番号)`）を足したもの。
/// 選択肢の幅は字の数で変わるので、試験が押す場所は、等分でなく測る。
pub fn segments_spotted<T: Copy + PartialEq + 'static>(
    id: &'static str,
    choices: &[(T, &'static str)],
    current: T,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
    spot: impl Fn(usize) -> Option<gpui::AnyElement>,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let skin = skin(Part::Segments, cx);
    let c = skin.c;
    let kind = skin.kind;
    let selected = choices.iter().position(|(value, _)| *value == current);
    let choose = Rc::new(choose);
    let tall = match kind {
        Kind::Machine => 32.,
        Kind::Morph => 38.,
        Kind::Cursor => 32.,
        Kind::Margin => 32.,
        Kind::Dot => 34.,
    };
    let h = height(&skin, tall, window);
    let glide = match kind {
        Kind::Machine => Some(Glide::new(
            id,
            &skin,
            selected,
            c.key,
            5.,
            Mark::Block,
            Pace::Out,
        )),
        Kind::Cursor => Some(Glide::new(
            id,
            &skin,
            selected,
            c.accent,
            6.,
            Mark::Block,
            Pace::Out,
        )),
        Kind::Margin => Some(Glide::new(
            id,
            &skin,
            selected,
            c.accent,
            0.,
            Mark::Underline(2. * skin.zm),
            Pace::Out,
        )),
        Kind::Dot => Some(Glide::new(
            id,
            &skin,
            selected,
            c.accent,
            0.,
            Mark::Block,
            Pace::Steps(4),
        )),
        Kind::Morph => None,
    };
    let panel_text = legible(crate::color::hex(0x9aa0a8), c.panel, 4.5);
    let group = ToggleGroup::new(id).flex().relative();
    let group = match kind {
        Kind::Machine => group
            .p(skin.s(4.))
            .gap(skin.s(3.))
            .bg(c.panel)
            .rounded(skin.r(9.)),
        Kind::Morph => group.gap(skin.s(6.)),
        Kind::Cursor => group.bg(c.base).rounded(skin.r(8.)),
        Kind::Margin => group.gap(skin.s(10.)),
        Kind::Dot => group.m(px(3.)).bg(c.key).shadow(frame(c.line, 3.)),
    };
    let group = group
        .font_family(if kind == Kind::Margin {
            BODY
        } else {
            kind.family()
        })
        .font_weight(weight(&skin))
        .text_size(if kind == Kind::Margin {
            px(15. * skin.zm)
        } else {
            kit::text_size(&skin)
        });
    let (accent, on_accent, pink, yellow, on_pop) =
        (c.accent, c.on_accent, c.soft, c.yellow, c.on_pop);
    let (text, muted, key_ink) = (c.text, c.muted, c.text);
    let morph_ms = skin.ms(200.);
    let radius = skin.rd * skin.zm;
    group
        .children(glide.as_ref().map(Glide::mark))
        .children(choices.iter().enumerate().map(|(index, &(value, label))| {
            let pressed = value == current;
            let choose = choose.clone();
            let item = Toggle::new(SharedString::from(format!("{id}-{label}")))
                .pressed(pressed)
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .relative()
                .px(skin.s(10.))
                .h(h)
                .cursor_pointer()
                .focus_visible(move |style| style.shadow(ring(accent)))
                .on_change(move |_, _, window, cx| choose(value, window, cx));
            let item = match kind {
                Kind::Machine => item
                    .rounded(skin.r(5.))
                    .pb(skin.s(2.))
                    .text_color(if pressed { key_ink } else { panel_text })
                    .when(pressed, |this| {
                        this.child(
                            div()
                                .absolute()
                                .right(skin.s(9.))
                                .top(skin.s(9.))
                                .size(skin.s(6.))
                                .rounded_full()
                                .bg(accent),
                        )
                    }),
                Kind::Cursor => item
                    .rounded(skin.r(6.))
                    .px(skin.s(14.))
                    .text_color(if pressed { on_accent } else { text }),
                Kind::Margin => item
                    .px(skin.s(4.))
                    .text_color(if pressed { text } else { muted }),
                Kind::Dot => item
                    .text_color(if pressed { on_accent } else { text })
                    .when(pressed, |this| {
                        this.child(
                            div()
                                .mr(px(6.))
                                .child(crate::icon::marker(on_accent, 12. * skin.zm)),
                        )
                    }),
                Kind::Morph => item.px(skin.s(14.)).text_color(if pressed {
                    if index % 2 == 0 { on_accent } else { on_pop }
                } else {
                    text
                }),
            };
            let item = item
                .when(glide.is_some(), |this| {
                    this.children(glide.as_ref().map(|glide| glide.slot(index)))
                })
                .child(div().relative().child(label))
                .children(spot(index));
            if kind == Kind::Morph {
                // 選ぶと、丸が四角に変わる。角の値を動かす
                let fill = if index % 2 == 0 { accent } else { yellow };
                let (round, square) = (f32::from(h) / 2. * radius, 10. * radius);
                eased(
                    SharedString::from(format!("{id}-{label}-shape")),
                    item,
                    if pressed { 1. } else { 0. },
                    morph_ms,
                    Pace::Out,
                    move |item, value| {
                        let corner = px(lerp(round, square, value));
                        let item: Toggle = if pressed {
                            item.bg(fill)
                        } else {
                            item.bg(pink)
                        };
                        let item = item.rounded(corner);
                        if pressed && index % 2 == 1 {
                            item.rounded_bl(px(6. * radius))
                        } else {
                            item
                        }
                    },
                )
                .into_any_element()
            } else {
                item.into_any_element()
            }
        }))
}
