//! 色の見本。押して、色を選ぶ。

use gpui::{App, Hsla, InteractiveElement as _, Styled, Window, px};
use gpui_base::Button;

use crate::{
    button::ring,
    kit::{frame, height, shadow},
    look::{Kind, Part, skin},
};

/// 色の見本の丸（ドットは四角）。選んでいるものは、外に輪が付く。
pub fn swatch(id: &'static str, color: Hsla, selected: bool, window: &Window, cx: &App) -> Button {
    let skin = skin(Part::Swatch, cx);
    let c = skin.c;
    let side = height(&skin, 34., window);
    let button = Button::new(id)
        .flex_none()
        .size(side)
        .bg(color)
        .cursor_pointer()
        .focus_visible({
            let accent = c.accent;
            move |style| style.shadow(ring(accent))
        });
    if skin.kind == Kind::Dot {
        let mut shadows = if selected {
            frame(c.line, 3.)
        } else {
            frame(c.line, 1.)
        };
        if selected {
            shadows.insert(0, shadow(0., 0., 0., 6., c.lift));
        }
        button.rounded(px(0.)).m(px(3.)).shadow(shadows)
    } else {
        button.rounded_full().shadow(if selected {
            vec![
                shadow(0., 0., 0., 2., c.lift),
                shadow(0., 0., 0., 4., c.text),
            ]
        } else {
            vec![shadow(0., 0., 0., 1., c.line)]
        })
    }
}
