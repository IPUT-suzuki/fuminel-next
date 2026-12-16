//! 選んだ文字のそばに出す、道具の帯。

use gpui::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Pixels, Size, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px, size,
};
use ui::{InputEvent, InputState};

use crate::{
    geometry::beside,
    view::{EditorView, Mode, report},
};

const READING_WIDTH: Pixels = px(150.);

#[derive(Default)]
pub(crate) struct Tools {
    /// ルビの読みを入れる欄。開いている間は、ほかの道具の代わりに出す
    reading: Option<(Entity<InputState>, Subscription)>,
}

impl Tools {
    pub fn close(&mut self) {
        self.reading = None;
    }
}

/// 帯に並べるもの。大きさは描くまで分からないので、文字の数から決める。
struct Bar {
    items: Vec<AnyElement>,
    widths: Vec<Pixels>,
}

impl Bar {
    fn add(&mut self, item: impl IntoElement, width: Pixels) {
        self.items.push(item.into_any_element());
        self.widths.push(width);
    }

    fn size(&self, stacked: bool, height: Pixels) -> Size<Pixels> {
        let frame = px(8.);
        let widths = self.widths.iter().copied();
        if stacked {
            let widest = widths.fold(px(0.), Pixels::max);
            size(widest + frame, height * self.items.len() as f32 + frame)
        } else {
            let width = widths.fold(px(0.), |sum, width| sum + width);
            size(width + frame, height + frame)
        }
    }
}

fn button_width(label: &str) -> Pixels {
    ui::TEXT * label.chars().count() as f32 + px(20.)
}

impl EditorView {
    pub(crate) fn can_type(&self) -> bool {
        self.mode() != Mode::ReadOnly && !self.is_reading()
    }

    pub(crate) fn shows_tools(&self) -> bool {
        let selection = self.editor.selection();
        let choosing = self.is_dragging() || self.editor.marked().is_some();
        selection.start != selection.end && !choosing && self.menu.is_none()
    }

    /// 読みを入れる欄を開く。ルビがあれば、今の読みを入れておく。
    fn open_reading(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rubies = report(self.editor.decorations()).map(|now| now.rubies);
        let reading = rubies.unwrap_or_default().concat();
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder("読み");
            input.set_value(reading, window, cx);
            input
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(&input, window, |view, input, event, window, cx| {
            let done = matches!(event, InputEvent::PressEnter { .. });
            // 変換を確定する Enter では付けない
            if done && !input.read(cx).is_composing() {
                view.apply_reading(window, cx);
            }
        });
        self.tools.reading = Some((input, events));
        cx.notify();
    }

    fn apply_reading(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((input, _)) = &self.tools.reading {
            let reading = input.read(cx).value().to_string();
            self.ruby(reading, window, cx);
        }
        self.close_reading(window, cx);
    }

    fn close_reading(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tools.close();
        self.focus(window, cx);
        cx.notify();
    }

    fn reading_items(
        &self,
        input: &Entity<InputState>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Bar {
        let mut bar = Bar {
            items: Vec::new(),
            widths: Vec::new(),
        };
        let height = ui::control_height(window);
        let field = div()
            .id("reading")
            .w(READING_WIDTH)
            .h(height)
            .pr(px(3.))
            .flex()
            .items_center()
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    // 確定の Enter を、そのまま本文の改行にしない
                    "enter" => cx.stop_propagation(),
                    "escape" => {
                        cx.stop_propagation();
                        view.close_reading(window, cx);
                    }
                    _ => {}
                }
            }))
            .child(ui::field(input, window, cx).h(height - px(2.)).w_full());
        bar.add(field, READING_WIDTH);
        let apply = ui::tools_button("ruby-apply", "付ける", window, cx)
            .on_click(cx.listener(|view, _, window, cx| view.apply_reading(window, cx)));
        bar.add(apply, button_width("付ける"));
        bar
    }

    fn items(&mut self, window: &Window, cx: &mut Context<Self>) -> Bar {
        let now = report(self.editor.decorations()).unwrap_or_default();
        let reading = self.tools.reading.as_ref().map(|(input, _)| input.clone());
        if let Some(input) = reading.filter(|_| self.can_type()) {
            let mut bar = self.reading_items(&input, window, cx);
            if !now.rubies.is_empty() {
                let remove = ui::tools_button("ruby-remove", "外す", window, cx).on_click(
                    cx.listener(|view, _, window, cx| {
                        view.ruby(String::new(), window, cx);
                        view.close_reading(window, cx);
                    }),
                );
                bar.add(remove, button_width("外す"));
            }
            return bar;
        }
        let mut bar = Bar {
            items: Vec::new(),
            widths: Vec::new(),
        };
        let colors = ui::palette(cx);
        let on = colors.float_hover;
        if self.can_type() {
            if !now.takes_ruby && !now.rubies.is_empty() {
                // 段落をまたいで付けることはできないが、まとめて外すことはできる
                let remove = ui::tools_button("ruby-remove", "ルビを外す", window, cx).on_click(
                    cx.listener(|view, _, window, cx| {
                        view.ruby(String::new(), window, cx);
                        view.focus(window, cx);
                    }),
                );
                bar.add(remove, button_width("ルビを外す"));
            } else {
                let ruby = ui::tools_button("ruby", "ルビ", window, cx)
                    .disabled(!now.takes_ruby)
                    .when(!now.rubies.is_empty(), |this| this.bg(on))
                    .on_click(cx.listener(|view, _, window, cx| view.open_reading(window, cx)));
                bar.add(ruby, button_width("ルビ"));
            }
            let emphasis = now.emphasis;
            let emphasize = ui::tools_button("emphasis", "傍点", window, cx)
                .when(emphasis, |this| this.bg(on))
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.emphasize(!emphasis, window, cx);
                    view.focus(window, cx);
                }));
            bar.add(emphasize, button_width("傍点"));
        }
        let copy = ui::tools_button("copy", "コピー", window, cx).on_click(cx.listener(
            |view, _, window, cx| {
                view.copy(cx);
                view.focus(window, cx);
            },
        ));
        bar.add(copy, button_width("コピー"));
        if self.can_type() {
            let cut = ui::tools_button("cut", "切り取り", window, cx).on_click(cx.listener(
                |view, _, window, cx| {
                    view.cut(window, cx);
                    view.focus(window, cx);
                },
            ));
            bar.add(cut, button_width("切り取り"));
        }
        bar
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
        let bar = self.items(window, cx);
        let height = ui::control_height(window);
        // 読みの欄と、縦に積むと入らない低い画面では、縦書きでも横に並べる
        let fits = bar.size(true, height).height <= self.area.size.height;
        let stacked = page.vertical && self.tools.reading.is_none() && fits;
        let size = bar.size(stacked, height);
        // 分けているときは、右の面の幅に縛らず、左右を合わせた全体に収める
        let area = self.area;
        let at = beside(area, page.vertical, first, last, size);
        self.probe.tools = Some(area.origin + at);
        Some(
            ui::tools(cx)
                .absolute()
                .left(at.x)
                .top(at.y)
                .when(stacked, |this| this.flex_col())
                .children(bar.items),
        )
    }
}
