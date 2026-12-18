//! 左の帯。見た目ごとに、項目の形と、選んでいる印が違う。

use gpui::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_base::Button;

use crate::{
    button::{ring, weight},
    glide::{Glide, Mark},
    icon::Icon,
    kit::{self, dot_key, frame, key, key_pressed},
    look::{Kind, Part, skin},
    motion::{Pace, eased, lerp},
    theme::is_narrow,
};

/// 帯。`selected` は、選んでいる項目の番号。
pub struct Rail {
    id: &'static str,
    selected: Option<usize>,
    glide: Option<Glide>,
}

pub fn rail(id: &'static str, selected: Option<usize>, cx: &App) -> Rail {
    let skin = skin(Part::Rail, cx);
    let glide = (skin.kind == Kind::Cursor).then(|| {
        Glide::new(
            id,
            &skin,
            selected,
            skin.c.accent,
            10.,
            Mark::Block,
            Pace::Out,
        )
    });
    Rail {
        id,
        selected,
        glide,
    }
}

/// 左の帯の幅（大きさの倍率を掛ける前）。
pub fn rail_width(kind: Kind) -> f32 {
    match kind {
        Kind::Machine => 74.,
        Kind::Morph => 80.,
        Kind::Cursor => 72.,
        Kind::Margin => 64.,
        Kind::Dot => 80.,
    }
}

impl Rail {
    /// 帯の箱。項目（[`Rail::item`]）を、上から並べる。
    pub fn view(&self, items: Vec<AnyElement>, window: &Window, cx: &App) -> Div {
        self.view_with_foot(items, Vec::new(), window, cx)
    }

    /// [`Rail::view`] に、下に寄せる項目 `foot` を足す。上の項目との間は空ける。
    pub fn view_with_foot(
        &self,
        items: Vec<AnyElement>,
        foot: Vec<AnyElement>,
        window: &Window,
        cx: &App,
    ) -> Div {
        let skin = skin(Part::Rail, cx);
        let c = skin.c;
        let width = rail_width(skin.kind);
        let (gap, pad) = match skin.kind {
            Kind::Machine => (4., 7.),
            Kind::Morph => (8., 8.),
            Kind::Cursor => (2., 6.),
            Kind::Margin => (2., 6.),
            Kind::Dot => (11., 9.),
        };
        let _ = window;
        let background = match skin.kind {
            Kind::Machine => c.panel,
            Kind::Morph => c.background,
            _ => c.base,
        };
        div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .w(px(width * skin.zm))
            .py(px(if skin.kind == Kind::Morph { 12. } else { 8. } * skin.zm))
            .px(px(pad * skin.zm))
            .gap(px(gap * skin.zm))
            .bg(background)
            .children(self.glide.as_ref().map(Glide::mark))
            .children(items)
            .children((!foot.is_empty()).then(|| div().flex_1()))
            .children(foot)
    }

    /// 帯の項目。押したときの動きは、呼ぶ側が `on_click` で足す。
    pub fn item(
        &self,
        index: usize,
        id: &'static str,
        icon: Icon,
        label: &'static str,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let _ = (self.id, is_narrow(window));
        let skin = skin(Part::Rail, cx);
        let c = skin.c;
        let kind = skin.kind;
        let on = self.selected == Some(index);
        let tall = match kind {
            Kind::Machine => 56.,
            Kind::Morph => 64.,
            Kind::Cursor => 56.,
            Kind::Margin => 52.,
            Kind::Dot => 56.,
        };
        let (text, tint_text) = match kind {
            Kind::Machine => (c.text, c.text),
            Kind::Morph => (if on { c.on_accent } else { c.text }, c.on_accent),
            Kind::Cursor => (if on { c.on_accent } else { c.muted }, c.on_accent),
            Kind::Margin => (if on { c.text } else { c.muted }, c.text),
            Kind::Dot => (if on { c.on_pop } else { c.text }, c.on_pop),
        };
        let _ = tint_text;
        let item = Button::new(id)
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(3. * skin.zm))
            .w_full()
            .h(px(tall * skin.zm).max(px(52.)))
            .cursor_pointer()
            .font_family(kind.family())
            .font_weight(weight(&skin))
            .text_size(px(11. * skin.zm))
            .line_height(gpui::relative(1.2))
            .text_color(text)
            .focus_visible({
                let accent = c.accent;
                move |style| style.shadow(ring(accent))
            })
            .child(icon.shown(text, 19. * skin.zm, cx))
            .child(label)
            .children(self.glide.as_ref().map(|glide| glide.slot(index)));
        let item = match kind {
            Kind::Machine => {
                let pressed = key_pressed(&skin);
                item.rounded(skin.r(6.))
                    .pb(skin.s(4.))
                    .bg(c.key)
                    .shadow(key(&skin))
                    .active(move |style| style.top(px(3.)).shadow(pressed))
                    .when(on, |this| {
                        this.child(
                            div()
                                .absolute()
                                .right(skin.s(7.))
                                .top(skin.s(7.))
                                .size(skin.s(7.))
                                .rounded_full()
                                .bg(c.accent)
                                .shadow(vec![kit::shadow(
                                    0.,
                                    0.,
                                    0.,
                                    2.,
                                    gpui::hsla(c.accent.h, c.accent.s, c.accent.l, 0.35),
                                )]),
                        )
                    })
            }
            Kind::Morph => item.bg(if on { c.accent } else { c.soft }),
            Kind::Cursor => item.rounded(skin.r(10.)).hover(|style| style.bg(c.hover)),
            Kind::Margin => item
                .rounded(skin.r(10.))
                .when(on, |this| this.bg(c.background))
                .hover(|style| style.bg(c.hover)),
            Kind::Dot => {
                let (line, ye) = (c.line, c.yellow);
                item.mx(px(0.))
                    .bg(if on { ye } else { c.key })
                    .shadow(dot_key(&skin))
                    .active(move |style| style.top(px(3.)).left(px(3.)).shadow(frame(line, 3.)))
            }
        };
        if kind == Kind::Morph {
            let (round, square) = (32. * skin.rd * skin.zm, 12. * skin.rd * skin.zm);
            return eased(
                SharedString::from(format!("{id}-shape")),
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
