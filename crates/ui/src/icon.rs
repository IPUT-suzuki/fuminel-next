use gpui::{Hsla, IntoElement, Styled as _, px, svg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Undo,
    Redo,
    /// 表示（書く向き、文字の大きさ、明るさ）
    View,
}

impl Icon {
    fn source(self) -> &'static [u8] {
        match self {
            Self::Undo => include_bytes!("../icons/undo.svg"),
            Self::Redo => include_bytes!("../icons/redo.svg"),
            Self::View => include_bytes!("../icons/view.svg"),
        }
    }

    pub fn draw(self, color: Hsla) -> impl IntoElement {
        let size = px(16.);
        svg()
            .data(self.source())
            .size(size)
            .flex_none()
            .text_color(color)
    }
}
