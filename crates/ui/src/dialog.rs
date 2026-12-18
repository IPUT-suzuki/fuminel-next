use gpui::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    Styled as _, div, px, relative,
};
use gpui_base::{AlertDialog, AlertDialogBackdrop, AlertDialogPopup};

use crate::{
    TITLE,
    button::weight,
    kit::{frame, shadow},
    look::{Kind, Part, skin},
    popup::lifted,
};

/// 答えるまで、後ろを触れないようにする窓。外を押しても、Esc でも閉じない。
pub fn dialog(
    title: impl Into<SharedString>,
    text: impl Into<SharedString>,
    note: Option<SharedString>,
    buttons: Vec<AnyElement>,
    cx: &mut App,
) -> impl IntoElement {
    let skin = skin(Part::Dialog, cx);
    let colors = skin.c.clone();
    let (kind, zm) = (skin.kind, skin.zm);
    let notes = note.map(|note| div().mb(px(16.)).text_color(colors.danger).child(note));
    let card = AlertDialogPopup::new()
        .w(px(400. * zm))
        .max_w(relative(0.92))
        .px(skin.s(22.))
        .pt(skin.s(22.))
        .pb(skin.s(18.))
        .bg(colors.lift)
        .text_color(colors.text)
        .font_family(kind.family())
        .font_weight(weight(&skin))
        .text_size(crate::kit::text_size(&skin))
        .line_height(relative(1.6));
    let card = card_style(card, &skin);
    let card = card
        .child(
            div()
                .mb(px(6.))
                .text_size(TITLE * zm)
                .font_weight(gpui::FontWeight::BOLD)
                .child(title.into()),
        )
        .child(
            div()
                .mb(px(16.))
                .text_color(colors.muted)
                .child(text.into()),
        )
        .children(notes)
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(px(8.))
                .children(buttons),
        );
    AlertDialog::new(cx)
        .close_on_escape(false)
        .backdrop(
            AlertDialogBackdrop::new()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(colors.shade)
                // 指の長押しも、後ろの本文に届けない
                .child(div().size_full().occlude()),
        )
        .popup(card)
}

/// 窓のカードの角・枠・影。見た目ごとに違う。`dialog` と設定の窓の両方から使う。
pub(crate) fn card_style<T: gpui::Styled>(card: T, skin: &crate::look::Skin<'_>) -> T {
    let (kind, rd, zm) = (skin.kind, skin.rd, skin.zm);
    let colors = &skin.c;
    match kind {
        Kind::Machine => card
            .rounded(skin.r(16.))
            .border_2()
            .border_color(colors.line)
            .shadow(lifted(18., 50., 0.35)),
        Kind::Morph => card
            .rounded(px(26. * rd * zm))
            .shadow(lifted(18., 50., 0.28)),
        Kind::Cursor | Kind::Margin => card.rounded(skin.r(16.)).shadow(lifted(18., 50., 0.28)),
        Kind::Dot => {
            let mut shadows = frame(colors.line, 3.);
            shadows.insert(0, shadow(0., 0., 0., 6., colors.background));
            card.shadow(shadows)
        }
    }
}
