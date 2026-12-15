//! 選んだ文字のそばに出す、道具の帯。

use gpui::{Context, IntoElement, ParentElement as _, Styled as _, Window, px, size};

use crate::{
    geometry::beside,
    view::{EditorView, Mode},
};

#[derive(Default)]
pub(crate) struct Tools {}

impl Tools {
    pub fn close(&mut self) {}

    /// 選択か本文が変わった。
    pub fn reset(&mut self) {}
}

impl EditorView {
    pub(crate) fn can_type(&self) -> bool {
        self.mode() != Mode::ReadOnly
    }

    pub(crate) fn shows_tools(&self) -> bool {
        let selection = self.editor.selection();
        let choosing = self.is_dragging() || self.editor.marked().is_some();
        selection.start != selection.end && !choosing
    }

    pub(crate) fn render_tools(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        self.probe.tools = None;
        if !self.shows_tools() {
            return None;
        }
        let page = self.page?;
        let spans = self.spans(self.editor.selection());
        let bands: Vec<_> = spans
            .into_iter()
            .map(|(start, span)| page.band(start, span))
            .filter(|band| page.bounds.intersects(band))
            .collect();
        let (first, last) = (*bands.first()?, *bands.last()?);

        let mut buttons = vec![
            ui::tools_button("copy", "コピー", window, cx)
                .on_click(cx.listener(|view, _, _, cx| view.copy(cx))),
        ];
        let mut labels = vec![3];
        if self.can_type() {
            buttons.push(
                ui::tools_button("cut", "切り取り", window, cx)
                    .on_click(cx.listener(|view, _, window, cx| view.cut(window, cx))),
            );
            labels.push(4);
        }
        // 大きさは描くまで分からないので、文字の数から決める
        let height = ui::control_height(window);
        let widths = labels
            .iter()
            .map(|&label| ui::TEXT * label as f32 + px(20.));
        let frame = px(8.);
        let tools = if page.vertical {
            let widest = widths.fold(px(0.), gpui::Pixels::max);
            size(widest + frame, height * labels.len() as f32 + frame)
        } else {
            let width = widths.fold(px(0.), |sum, width| sum + width);
            size(width + frame, height + frame)
        };
        let at = beside(&page, first, last, tools);
        self.probe.tools = Some(page.bounds.origin + at);
        let bar = ui::tools(cx).absolute().left(at.x).top(at.y);
        let bar = if page.vertical { bar.flex_col() } else { bar };
        Some(bar.children(buttons))
    }
}
