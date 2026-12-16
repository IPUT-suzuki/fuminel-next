//! Fuminel の画面の部品と色。動きは `gpui-base` に任せ、ここでは見た目だけを決める。
//!
//! 使う前に [`init`] を呼ぶ。文言に使う字を足したら `tools/fonts/ui.py` でフォントを作り直す。

mod button;
mod dialog;
mod field;
mod icon;
mod popup;
mod theme;

pub use button::{button, filled, hint, outlined, segments, segments_stacked};
pub use dialog::dialog;
pub use field::field;
pub use icon::Icon;
pub use popup::{menu, menu_item, notice, toast, tools, tools_button};
pub use theme::{
    BODY, FONT, Palette, SMALL, TEXT, TITLE, control_height, is_narrow, palette, set_dark,
};

use std::borrow::Cow;

use gpui::App;
use gpui_base::{input::CursorBlink, theme_tokens::ColorTokens};

pub use gpui_base::{
    Popover, Root,
    input::{InputEvent, InputState},
};

/// 画面の文言のフォント。使う字だけを抜いてあるので、足りない字はほかのフォントで出る。
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    let regular = include_bytes!("../../../assets/fonts/noto-sans-jp-ui/NotoSansJPUI-Regular.otf");
    let bold = include_bytes!("../../../assets/fonts/noto-sans-jp-ui/NotoSansJPUI-Bold.otf");
    vec![Cow::Borrowed(regular), Cow::Borrowed(bold)]
}

pub fn init(cx: &mut App) {
    gpui_base::init(cx);
    // 点滅させると、何もしていない間も描き続けることになる
    gpui_base::Theme::global_mut(cx).cursor_blink = CursorBlink::steady();
    set_dark(false, cx);
}

/// 部品の土台の色を、今の配色に合わせる。
fn sync_tokens(palette: &Palette, colors: &mut ColorTokens) {
    colors.foreground = palette.text;
    colors.muted_foreground = palette.muted;
    colors.primary = palette.accent;
    colors.ring = palette.accent;
    colors.selection = palette.selection;
}
