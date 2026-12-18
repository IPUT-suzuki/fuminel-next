//! Fuminel の画面の部品と色。動きは `gpui-base` に任せ、ここでは見た目だけを決める。
//!
//! 使う前に [`init`] を呼ぶ。文言に使う字を足したら `tools/fonts/ui.py` でフォントを作り直す。

mod book;
mod brightness;
mod button;
mod choice;
mod color;
mod cover;
mod dialog;
mod field;
mod fontset;
mod glide;
mod grid;
mod icon;
mod kit;
mod look;
mod motion;
mod popup;
mod rail;
mod rows;
mod saved;
mod settings;
mod shelf;
mod status;
mod swatch;
mod switch;
mod theme;
pub mod typeset;

pub use book::{
    Marks, Open, Spine, book_kind, more_dots, open_book, open_excerpt, open_more_text, open_title,
    spine, spine_fit, spine_text,
};
pub use brightness::Theme;
pub use button::{button, danger, filled, hint, hinted, ink, outlined, quiet};
pub use choice::{segments, segments_spotted};
pub use color::{contrast, hex};
pub use cover::{
    COVER_LINES, Cover, Lead, cover, cover_button, cover_height, lead, phrases, wrap as wrap_title,
};
pub use dialog::dialog;
pub use field::field;
pub use fontset::{
    Role, is_loaded, number_font, register as register_font, set_body_font, title_bytes, title_font,
};
pub use glide::{Glide, Mark};
pub use grid::{Density, GRID_MIN, Grid, ShelfInfo, grid, lead_height, visible_covers};
pub use icon::Icon;
pub use look::{ACCENTS, Corner, Kind, Look, Motion, Part, Size, Skin, Tuning, apply, look, skin};
pub use motion::{Pace, Tween, ease_out, eased, lerp, reduced_motion, starts};
pub use popup::{
    menu, menu_item, notice, toast, tools, tools_button, tools_button_height, tools_button_width,
    tools_frame,
};
pub use rail::{Rail, rail, rail_width};
pub use rows::{Entry, Rows, drop_mark, grabbed, plain_rows, rows};
pub use saved::{Naming, SAVED_MAX, Saved, check_name, clean_name, decode_saved, encode_saved};
pub use settings::{
    Group, Setting, categories, category_row, fold, item_row, item_row_in, look_tiles, search,
    settings_backdrop, settings_card, settings_strip, used_text, window_pairs, window_palette,
    window_sample,
};
pub use shelf::{
    Dims, Length, MANY, TITLE_LINES, TITLE_PITCH, Titling, UNTITLED, count_label, date_min, dims,
    filter_by, is_untitled, length, more_button_height, more_reserve, open_title_size, pack,
    shown_title, sort_by_count, sort_by_title, spine_color, spine_title, spine_width, trash_detail,
};
pub use status::{State, lamp, status};
pub use swatch::swatch;
pub use switch::switch;
pub use theme::{
    BODY, Palette, SMALL, TEXT, TITLE, control_height, font, font_of, is_narrow, palette, set_dark,
    set_look,
};

use std::borrow::Cow;

use gpui::{App, Hsla};
use gpui_base::{input::CursorBlink, theme_tokens::ColorTokens};

pub use gpui_base::{
    Button, Popover, Root,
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
    set_look(Kind::DEFAULT, Tuning::default(), false, cx);
}

/// 部品の土台の色を、今の配色に合わせる。
fn sync_tokens(palette: &Palette, selection: Hsla, colors: &mut ColorTokens) {
    colors.foreground = palette.text;
    colors.muted_foreground = palette.muted;
    colors.primary = palette.accent;
    colors.ring = palette.accent;
    // 入力欄で選んだ字は、欄の字の色で読める色の上に出す（#468）
    colors.selection = selection;
}
