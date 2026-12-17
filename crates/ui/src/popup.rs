use gpui::{
    App, BoxShadow, Div, Hsla, InteractiveElement as _, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled, Window, div, hsla, point, prelude::FluentBuilder as _,
    px,
};
use gpui_base::Button;

use crate::{
    button::{button, ring, weight},
    kit::{self, black, frame, height, key, key_pressed, shadow},
    look::{Kind, Part, Skin, skin},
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

/// 浮かせる面（道具・知らせ・メニュー・窓）に共通の、書体と字の大きさ。
fn surface(skin: &Skin) -> Div {
    div()
        .font_family(skin.kind.family())
        .font_weight(weight(skin))
        .text_size(kit::text_size(skin))
}

/// 選んだ文字のそばに出す、小さな道具の帯。
pub fn tools(cx: &App) -> Div {
    let skin = skin(Part::Tools, cx);
    let c = skin.c;
    let base = surface(&skin)
        .flex()
        .occlude()
        .p(tools_pad(&skin))
        .bg(c.tools)
        .text_color(c.tools_text);
    match skin.kind {
        Kind::Machine => base
            .gap(skin.s(3.))
            .rounded(skin.r(9.))
            .shadow(lifted(6., 20., 0.3)),
        Kind::Morph => base
            .rounded(px(26. * skin.rd * skin.zm))
            .shadow(lifted(6., 20., 0.18)),
        Kind::Cursor => {
            base.rounded(skin.r(9.))
                .shadow(lifted(6., 20., if c.dark { 0.4 } else { 0.22 }))
        }
        Kind::Margin => base
            .rounded(skin.r(8.))
            .border_1()
            .border_color(c.line)
            .shadow(vec![shadow(0., 6., 18., 0., black(0.12))]),
        Kind::Dot => {
            // あとに書いたものが上に描かれる。外のふち（墨）を先に、内のふち（白）を後に
            let ring = vec![
                shadow(0., 0., 0., 6., c.tools),
                shadow(0., 0., 0., 3., Hsla::white()),
            ];
            base.shadow(ring)
        }
    }
}

fn tools_pad(skin: &Skin) -> gpui::Pixels {
    skin.s(if skin.kind == Kind::Machine { 5. } else { 3. })
}

/// 道具の帯の枠（内側の余白と線）の、左右または上下の合わせた長さ。
pub fn tools_frame(cx: &App) -> gpui::Pixels {
    tools_pad(&skin(Part::Tools, cx)) * 2. + px(2.)
}

fn tools_button_tall(skin: &Skin) -> f32 {
    match skin.kind {
        Kind::Machine => 40.,
        Kind::Morph => 48.,
        Kind::Dot => 44.,
        // 小さく控えめな帯。文字は左右に10pxずつ
        Kind::Cursor | Kind::Margin => 34.,
    }
}

/// 道具の帯の中のボタンの、左右の余白。
fn tools_button_pad(skin: &Skin) -> f32 {
    match skin.kind {
        Kind::Cursor | Kind::Margin => 10.,
        _ => 11.,
    }
}

/// 道具の帯の中のボタンの高さ。
pub fn tools_button_height(window: &Window, cx: &App) -> gpui::Pixels {
    let skin = skin(Part::Tools, cx);
    height(&skin, tools_button_tall(&skin), window)
}

/// 道具の帯の中のボタンの幅。文字の数から決める。
pub fn tools_button_width(label: &str, cx: &App) -> gpui::Pixels {
    let skin = skin(Part::Tools, cx);
    kit::text_size(&skin) * label.chars().count() as f32 + skin.s(tools_button_pad(&skin) * 2.)
}

/// 道具の帯の中のボタン。
pub fn tools_button(id: &'static str, label: &'static str, window: &Window, cx: &App) -> Button {
    let skin = skin(Part::Tools, cx);
    let c = skin.c;
    let base = button(id, window, cx)
        .h(tools_button_height(window, cx))
        .px(skin.s(tools_button_pad(&skin)))
        .font_family(skin.kind.family())
        .text_size(kit::text_size(&skin))
        .rounded(skin.r(5.))
        .text_color(c.tools_text);
    let focus = ring(Hsla::white());
    match skin.kind {
        Kind::Machine => {
            let shadows = key(&skin);
            let pressed = key_pressed(&skin);
            let (bg, text) = (c.key, c.text);
            base.m(px(0.))
                .pb(skin.s(4.))
                .bg(bg)
                .text_color(text)
                .shadow(shadows.clone())
                .hover(|style| style)
                .active(move |style| style.top(px(2.)).shadow(pressed))
                .focus_visible(move |style| style.shadow([shadows, focus].concat()))
                .child(label)
        }
        Kind::Morph => base
            .rounded(px(26. * skin.rd * skin.zm))
            .bg(gpui::transparent_black())
            .hover(|style| style.bg(kit::black(0.14)))
            .active(|style| style.bg(kit::black(0.28)))
            .focus_visible(move |style| style.shadow(focus))
            .child(label),
        Kind::Cursor => {
            let (accent, on_accent) = (c.accent, c.on_accent);
            base.hover(move |style| style.bg(accent).text_color(on_accent))
                .active(move |style| style.bg(accent).text_color(on_accent))
                .focus_visible(move |style| style.shadow(focus))
                .child(label)
        }
        Kind::Margin => {
            let tint = c.tint;
            base.hover(move |style| style.bg(tint))
                .active(move |style| style.bg(tint))
                .focus_visible(move |style| style.shadow(ring(c.accent)))
                .child(label)
        }
        Kind::Dot => {
            let (yellow, on_pop) = (c.yellow, c.on_pop);
            base.m(px(0.))
                .rounded(px(0.))
                .bg(gpui::transparent_black())
                .shadow(vec![])
                .hover(|style| style)
                .active(move |style| style.bg(yellow).text_color(on_pop))
                .focus_visible(move |style| style.shadow(focus))
                .child(label)
        }
    }
}

/// 下に短い間だけ出す知らせ。
pub fn toast(text: impl Into<SharedString>, cx: &App) -> Div {
    let skin = skin(Part::Notice, cx);
    let c = skin.c;
    // 狭い画面では、縮めて折り返す
    let base = surface(&skin)
        .min_w_0()
        .px(skin.s(16.))
        .py(skin.s(10.))
        .occlude();
    let base = match skin.kind {
        Kind::Machine => base
            .bg(c.panel)
            .text_color(c.lcd)
            .rounded(skin.r(8.))
            .shadow(lifted(6., 20., 0.3)),
        Kind::Morph => base
            .bg(c.yellow)
            .text_color(c.on_pop)
            .rounded_tl(px(24. * skin.rd * skin.zm))
            .rounded_tr(px(24. * skin.rd * skin.zm))
            .rounded_br(px(24. * skin.rd * skin.zm))
            .rounded_bl(px(5. * skin.rd * skin.zm))
            .shadow(lifted(6., 20., 0.16)),
        Kind::Cursor => base
            .bg(c.accent)
            .text_color(c.on_accent)
            .rounded(skin.r(10.))
            .shadow(lifted(6., 20., 0.2)),
        Kind::Margin => base
            .bg(c.text)
            .text_color(c.background)
            .rounded(skin.r(10.))
            .shadow(lifted(6., 20., if c.dark { 0.4 } else { 0.22 })),
        Kind::Dot => base.bg(c.tools).text_color(c.tools_text).shadow(vec![
            shadow(0., 0., 0., 3., Hsla::white()),
            shadow(0., 0., 0., 6., c.tools),
        ]),
    };
    base.child(text.into())
}

/// ボタンから開く、選ぶものを並べた面。
pub fn menu(cx: &App) -> Div {
    let skin = skin(Part::Menu, cx);
    let c = skin.c;
    let base = surface(&skin).text_color(c.text).bg(c.lift).p(skin.s(12.));
    match skin.kind {
        Kind::Machine => base
            .border_2()
            .border_color(c.line)
            .rounded(skin.r(12.))
            .shadow(lifted(10., 30., 0.3)),
        Kind::Morph => base
            .rounded(px(26. * skin.rd * skin.zm))
            .shadow(lifted(10., 34., 0.2)),
        Kind::Cursor | Kind::Margin => base
            .border_1()
            .border_color(c.line)
            .rounded(skin.r(12.))
            .shadow(lifted(10., 30., 0.16)),
        Kind::Dot => {
            let mut shadows = frame(c.line, 3.);
            // 外の地の色を、線の下に敷く（あとに書いたものが上に描かれる）
            shadows.insert(0, shadow(0., 0., 0., 6., c.background));
            base.shadow(shadows)
        }
    }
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
    let skin = skin(Part::Menu, cx);
    let c = skin.c;
    div()
        .id(label)
        .h(height(&skin, 32., window))
        .px(skin.s(10.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(24.))
        .rounded(skin.r(7.))
        .when(lit, |this| this.bg(c.tint))
        .when(enabled, |this| this.cursor_pointer())
        .when(!enabled, |this| this.opacity(0.45))
        .child(label)
        .child(
            div()
                .text_size(kit::small_size(&skin))
                .text_color(c.muted)
                .child(keys),
        )
}

/// 上の帯のすぐ下に出す知らせ。後ろにボタンを足せる。
pub fn notice(text: impl Into<SharedString>, cx: &App) -> Div {
    let skin = skin(Part::Notice, cx);
    let c = skin.c;
    let thick = match skin.kind {
        Kind::Machine => 2.,
        Kind::Dot => 3.,
        _ => 1.,
    };
    surface(&skin)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .pl(skin.s(16.))
        .pr(skin.s(12.))
        .py(skin.s(7.))
        .min_h(skin.s(48.))
        .bg(c.base)
        .text_color(c.text)
        .border_b(px(thick))
        .border_color(c.line)
        .child(div().flex_1().min_w_0().child(text.into()))
}
