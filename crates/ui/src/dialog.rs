use gpui::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, div, px, relative,
};
use gpui_base::{AlertDialog, AlertDialogBackdrop, AlertDialogPopup};

use crate::{FONT, TEXT, TITLE, palette, popup::lifted};

/// 答えるまで、後ろを触れないようにする窓。外を押しても、Esc でも閉じない。
pub fn dialog(
    title: impl Into<SharedString>,
    text: impl Into<SharedString>,
    note: Option<SharedString>,
    buttons: Vec<AnyElement>,
    cx: &mut App,
) -> impl IntoElement {
    let colors = palette(cx).clone();
    let notes = note.map(|note| div().mb(px(16.)).text_color(colors.danger).child(note));
    let card = AlertDialogPopup::new()
        .w(px(400.))
        .max_w(relative(0.92))
        .px(px(22.))
        .pt(px(22.))
        .pb(px(18.))
        .rounded(px(16.))
        .bg(colors.popup)
        .text_color(colors.text)
        .font_family(FONT)
        .text_size(TEXT)
        .line_height(relative(1.6))
        .shadow(lifted(16., 50., 0.28))
        .child(
            div()
                .mb(px(6.))
                .text_size(TITLE)
                .font_weight(FontWeight::BOLD)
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
