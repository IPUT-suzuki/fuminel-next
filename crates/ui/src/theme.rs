use gpui::{App, Global, Hsla, Pixels, Window, px, rgb, rgba};

/// 画面の文言の書体。
pub const FONT: &str = "Noto Sans JP UI";
/// 本文と題名の書体。
pub const BODY: &str = "Noto Serif JP";

pub const SMALL: Pixels = px(12.);
pub const TEXT: Pixels = px(13.);
pub const TITLE: Pixels = px(15.);

/// これより狭い画面では、文言を省いて絵だけにし、押す所を広げる。
const NARROW: Pixels = px(620.);

#[derive(Clone, Debug)]
pub struct Palette {
    pub dark: bool,
    pub background: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub line: Hsla,
    pub accent: Hsla,
    pub hover: Hsla,
    pub selection: Hsla,
    pub popup: Hsla,
    pub danger: Hsla,
    pub sunk: Hsla,
    /// 本文の上に浮かせる道具と知らせ
    pub float: Hsla,
    pub float_text: Hsla,
    pub float_hover: Hsla,
    pub float_line: Hsla,
    pub shade: Hsla,
}

impl Global for Palette {}

impl Palette {
    fn light() -> Self {
        Self {
            dark: false,
            background: rgb(0xffffff).into(),
            text: rgb(0x1c1c1f).into(),
            muted: rgb(0x62646c).into(),
            line: rgb(0xe4e5e9).into(),
            accent: rgb(0x2952cc).into(),
            hover: rgba(0x0000000d).into(),
            selection: rgb(0xd6e0fb).into(),
            popup: rgb(0xffffff).into(),
            danger: rgb(0xc4321f).into(),
            sunk: rgb(0xf6f7f9).into(),
            float: rgb(0x26262a).into(),
            float_text: rgb(0xffffff).into(),
            float_hover: rgba(0xffffff24).into(),
            float_line: rgba(0x00000000).into(),
            shade: rgba(0x00000047).into(),
        }
    }

    fn dark() -> Self {
        Self {
            dark: true,
            background: rgb(0x1c1c1e).into(),
            text: rgb(0xf2f2f4).into(),
            muted: rgb(0xa4a5ad).into(),
            line: rgb(0x38383c).into(),
            accent: rgb(0x7d9cf5).into(),
            hover: rgba(0xffffff12).into(),
            selection: rgb(0x2c3a5e).into(),
            popup: rgb(0x2a2a2d).into(),
            danger: rgb(0xf07a68).into(),
            sunk: rgb(0x242427).into(),
            float: rgb(0x3a3a3f).into(),
            float_line: rgb(0x55555c).into(),
            ..Self::light()
        }
    }
}

pub fn palette(cx: &App) -> &Palette {
    cx.global::<Palette>()
}

pub fn set_dark(dark: bool, cx: &mut App) {
    let palette = if dark {
        Palette::dark()
    } else {
        Palette::light()
    };
    let theme = gpui_base::Theme::global_mut(cx);
    theme.appearance = if dark {
        gpui_base::ThemeAppearance::Dark
    } else {
        gpui_base::ThemeAppearance::Light
    };
    crate::sync_tokens(&palette, &mut theme.tokens.colors);
    cx.set_global(palette);
    cx.refresh_windows();
}

pub fn is_narrow(window: &Window) -> bool {
    window.viewport_size().width <= NARROW
}

/// 押す所の高さ。狭い画面は指で押すので広げる。
pub fn control_height(window: &Window) -> Pixels {
    if is_narrow(window) { px(40.) } else { px(34.) }
}
