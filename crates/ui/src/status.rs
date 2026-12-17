//! 札（保存済みなど）。何かが進んでいる間だけ動き、そのほかは止まる。

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, App, Div, ElementId, IntoElement as _, ParentElement as _,
    SharedString, Styled, div, hsla, px,
};

use crate::{
    kit::{self, frame, inner},
    look::{Kind, Part, skin},
    motion::reduced_motion,
};

/// 札の状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// 済んでいる
    Idle,
    /// 進んでいる（動く）
    Busy,
    /// うまくいっていない
    Bad,
}

/// 小さな札。印と文言を並べる。`id` は、動く印の名前。
pub fn status(id: &'static str, text: impl Into<SharedString>, state: State, cx: &App) -> Div {
    compose(id, Some(text.into()), state, cx)
}

/// 札の印だけ。狭い画面で、字を出す場所が無いときに使う。
pub fn lamp(id: &'static str, state: State, cx: &App) -> Div {
    compose(id, None, state, cx)
}

fn compose(id: &'static str, text: Option<SharedString>, state: State, cx: &App) -> Div {
    let skin = skin(Part::Status, cx);
    let c = skin.c;
    let zm = skin.zm;
    let busy = state == State::Busy && skin.mo > 0. && !reduced_motion() && !cx.reduce_motion();
    let name: ElementId = SharedString::from(format!("{id}-lamp")).into();
    let still = |lamp: Div| -> gpui::AnyElement { lamp.into_any_element() };
    let (lamp, ink): (gpui::AnyElement, _) = match skin.kind {
        Kind::Machine => {
            let color = match state {
                State::Bad => c.danger,
                State::Busy => c.accent,
                State::Idle => crate::color::hex(0x3bd16f),
            };
            let lamp = div().flex_none().size(px(9. * zm)).rounded_full().bg(color);
            let lamp = if busy {
                lamp.with_animation(
                    name,
                    Animation::new(Duration::from_millis(480))
                        .repeat()
                        .with_steps(2),
                    |lamp, t| lamp.opacity(if t < 0.5 { 1. } else { 0.15 }),
                )
                .into_any_element()
            } else {
                still(lamp)
            };
            (lamp, c.lcd)
        }
        Kind::Morph => {
            let (color, radius) = match state {
                State::Busy => (c.pink, 5.),
                State::Bad => (c.danger, 13.),
                State::Idle => (c.accent, 13.),
            };
            let lamp = div()
                .flex_none()
                .size(px(26. * zm))
                .rounded(px(radius * skin.rd * zm))
                .bg(color);
            let lamp = if busy {
                lamp.with_animation(
                    name,
                    Animation::new(Duration::from_millis(700)).repeat(),
                    |lamp, t| lamp.opacity(if t < 0.5 { 1. } else { 0.4 }),
                )
                .into_any_element()
            } else {
                still(lamp)
            };
            (lamp, c.text)
        }
        Kind::Cursor => {
            let color = if state == State::Bad {
                c.danger
            } else {
                c.accent
            };
            let lamp = div()
                .flex_none()
                .w(px(4. * zm))
                .h(px(22. * zm))
                .rounded(skin.r(2.))
                .bg(color);
            let lamp = if busy {
                lamp.relative()
                    .with_animation(
                        name,
                        Animation::new(Duration::from_millis(450))
                            .repeat()
                            .with_easing(gpui::bounce(gpui::ease_in_out)),
                        move |lamp, t| lamp.left(px(16. * zm * t)),
                    )
                    .into_any_element()
            } else {
                still(lamp)
            };
            (lamp, c.text)
        }
        Kind::Margin => {
            let color = if state == State::Bad {
                c.danger
            } else {
                c.accent
            };
            let lamp = div().flex_none().size(px(6. * zm)).rounded_full().bg(color);
            let lamp = if busy {
                lamp.with_animation(
                    name,
                    Animation::new(Duration::from_millis(900))
                        .repeat()
                        .with_easing(gpui::pulsating_between(0.3, 1.)),
                    |lamp, t| lamp.opacity(t),
                )
                .into_any_element()
            } else {
                still(lamp)
            };
            (lamp, c.muted)
        }
        Kind::Dot => {
            let color = match state {
                State::Busy => c.yellow,
                State::Bad => c.danger,
                State::Idle => c.accent,
            };
            let lamp = div()
                .flex_none()
                .size(px(18. * zm))
                .m(px(3.))
                .bg(color)
                .shadow(frame(c.line, 3.));
            let lamp = if busy {
                lamp.relative()
                    .with_animation(
                        name,
                        Animation::new(Duration::from_millis(400))
                            .repeat()
                            .with_steps(2),
                        move |lamp, t| lamp.top(px(if t < 0.5 { 0. } else { -8. })),
                    )
                    .into_any_element()
            } else {
                still(lamp)
            };
            (lamp, c.text)
        }
    };
    let base = div()
        .flex()
        .items_center()
        .gap(skin.s(if skin.kind == Kind::Cursor { 12. } else { 10. }))
        .font_family(skin.kind.family())
        .font_weight(crate::button::weight(&skin))
        .text_size(kit::text_size(&skin));
    let base = match skin.kind {
        Kind::Machine => base
            .h(px(36. * zm))
            .px(skin.s(12.))
            .rounded(skin.r(7.))
            .bg(c.panel)
            .shadow(vec![inner(0., 2., 6., hsla(0., 0., 0., 0.6))]),
        _ => base,
    };
    let base = base.text_color(if state == State::Bad { c.danger } else { ink });
    match text {
        Some(text) => base.child(lamp).child(text),
        // 字が無いときは、機材の枠（横の余白）も付けず、印だけにする
        None => div().flex().items_center().child(lamp),
    }
}
