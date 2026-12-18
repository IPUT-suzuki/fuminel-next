use std::{cell::RefCell, collections::HashMap};

use gpui::{App, Hsla, Styled as _, Svg, px, svg};

use crate::look::Kind;

/// 画面で使う絵。線は、見本（#149）の SVG の path をそのまま使う。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Undo,
    Redo,
    /// 表示（書く向き、文字の大きさ、明るさ）：ルビと表示の Aa
    View,
    /// 本棚
    Shelf,
    /// 目次
    Contents,
    Search,
    Trash,
    Settings,
    Back,
    Plus,
    More,
    Close,
    /// ロックした行の鍵
    Lock,
}

impl Icon {
    pub const ALL: [Icon; 13] = [
        Icon::Undo,
        Icon::Redo,
        Icon::View,
        Icon::Shelf,
        Icon::Contents,
        Icon::Search,
        Icon::Trash,
        Icon::Settings,
        Icon::Back,
        Icon::Plus,
        Icon::More,
        Icon::Close,
        Icon::Lock,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Icon::Undo => "元に戻す",
            Icon::Redo => "やり直す",
            Icon::View => "表示",
            Icon::Shelf => "本棚",
            Icon::Contents => "目次",
            Icon::Search => "探す",
            Icon::Trash => "ゴミ箱",
            Icon::Settings => "設定",
            Icon::Back => "戻る",
            Icon::Plus => "足す",
            Icon::More => "ほか",
            Icon::Close => "閉じる",
            Icon::Lock => "ロック",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Icon::Undo | Icon::Redo => "M9 7 4 12l5 5M4 12h10a5 5 0 0 1 0 10",
            Icon::View => "M3 19 8.5 5 14 19M5 14h7M18 10v9M15 14.5h6",
            Icon::Shelf => {
                "M4 5.5A2.5 2.5 0 0 1 6.5 3H20v15H6.5A2.5 2.5 0 0 0 4 20.5zM4 20.5A2.5 2.5 0 0 0 6.5 21H20"
            }
            Icon::Contents => "M4 6h16M8 12h12M8 18h12M4 12h.01M4 18h.01",
            Icon::Search => "M11 5a6 6 0 1 0 0 12 6 6 0 0 0 0-12zM20 20l-4.6-4.6",
            Icon::Trash => "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13",
            Icon::Settings => "M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4",
            Icon::Back => "M15 5l-7 7 7 7",
            Icon::Plus => "M12 5v14M5 12h14",
            Icon::More => "M5 12h.01M12 12h.01M19 12h.01",
            Icon::Close => "M6 6l12 12M18 6 6 18",
            Icon::Lock => "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
        }
    }

    /// 線の太さ・端の形。ドットは角を丸めない。
    fn stroke(kind: Kind) -> (f32, &'static str) {
        match kind {
            Kind::Machine => (2., "round"),
            Kind::Morph => (2.2, "round"),
            Kind::Cursor => (2., "round"),
            Kind::Margin => (1.5, "round"),
            Kind::Dot => (3., "square"),
        }
    }

    fn source(self, kind: Kind) -> &'static [u8] {
        thread_local! {
            static MADE: RefCell<HashMap<(Icon, Kind), &'static [u8]>> = RefCell::new(HashMap::new());
        }
        MADE.with_borrow_mut(|made| {
            *made.entry((self, kind)).or_insert_with(|| {
                let (width, cap) = Self::stroke(kind);
                let join = if kind == Kind::Dot { "miter" } else { "round" };
                let path = self.path();
                // やり直すは、元に戻すを左右に返したもの
                let body = if self == Icon::Redo {
                    format!(r#"<g transform="matrix(-1 0 0 1 24 0)"><path d="{path}"/></g>"#)
                } else {
                    format!(r#"<path d="{path}"/>"#)
                };
                let svg = format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="{width}" stroke-linecap="{cap}" stroke-linejoin="{join}">{body}</svg>"##
                );
                Box::leak(svg.into_bytes().into_boxed_slice())
            })
        })
    }

    /// ふつうの大きさ（16px）で、余白の見た目の線で描く。
    pub fn draw(self, color: Hsla) -> Svg {
        self.drawn(color, 16., Kind::Margin)
    }

    /// 今の見た目の線で、`size` の大きさに描く。
    pub fn shown(self, color: Hsla, size: f32, cx: &App) -> Svg {
        self.drawn(color, size, crate::look(cx).kind)
    }

    pub(crate) fn drawn(self, color: Hsla, size: f32, kind: Kind) -> Svg {
        svg()
            .data(self.source(kind))
            .size(px(size))
            .flex_none()
            .text_color(color)
    }
}

/// 選んでいる印の三角（ドット）。字ではなく形で描くので、書体に左右されない。
pub fn marker(color: Hsla, size: f32) -> Svg {
    const TRIANGLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" shape-rendering="crispEdges"><path d="M3 1h2v2h2v2h2v2H7v2H5v2H3z" fill="#000"/></svg>"##;
    svg()
        .data(TRIANGLE)
        .size(px(size))
        .flex_none()
        .text_color(color)
}
