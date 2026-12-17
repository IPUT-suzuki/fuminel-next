//! 選んだ文字のそばに出す、道具の帯。

use std::time::Duration;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Pixels, Point, Size, Styled as _, Subscription, Window, div,
    point, prelude::FluentBuilder as _, px, size,
};
use ui::{InputEvent, InputState};
use web_time::Instant;

use crate::{
    geometry::beside,
    view::{EditorView, Mode, report},
};

const READING_WIDTH: Pixels = px(150.);

/// 帯が入れ替わってから、押しを受けない間。連打している間は、押すたびに延びる。
const SETTLE: Duration = Duration::from_millis(400);

/// 帯が別の帯に入れ替わった直後の押しを、受けないための記録。
///
/// 読みの欄が閉じて道具に替わると、「付ける」のあった所に別のボタンが出る。
/// 続けて押した2回目が、そのボタン（「切り取り」など）を押してしまわないようにする。
#[derive(Default)]
pub(crate) struct Swap {
    since: Option<Instant>,
}

impl Swap {
    fn mark_at(&mut self, now: Instant) {
        self.since = Some(now);
    }

    /// 押しを受けてよいか。受けないときは、そこから数え直す（連打が止まるまで受けない）。
    fn accepts_at(&mut self, now: Instant) -> bool {
        match self.since {
            Some(since) if now.saturating_duration_since(since) < SETTLE => {
                self.since = Some(now);
                false
            }
            _ => {
                self.since = None;
                true
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Tools {
    /// ルビの読みを入れる欄。開いている間は、ほかの道具の代わりに出す
    reading: Option<(Entity<InputState>, Subscription)>,
    /// 選んでいないとき、指でカーソルの所をもう一度押す・字の無い所を長押しすると出す帯（貼り付け、すべて選択）
    pub(crate) bare: bool,
    /// 描いた帯の、ボタンの中心。試験が押す所
    pub(crate) buttons: Vec<Point<Pixels>>,
    /// 描いた帯の大きさ
    pub(crate) size: Option<Size<Pixels>>,
    /// 帯が入れ替わった時刻。直後の押しを受けない
    swap: Swap,
}

impl Tools {
    pub fn close(&mut self) {
        self.reading = None;
        self.bare = false;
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

    /// 帯の左上が `origin` のときの、ボタンの中心。
    fn centers(&self, stacked: bool, height: Pixels, origin: Point<Pixels>) -> Vec<Point<Pixels>> {
        let frame = px(4.);
        let mut along = frame;
        let mut centers = Vec::new();
        for width in &self.widths {
            if stacked {
                centers.push(origin + point(frame + *width / 2., along + height / 2.));
                along += height;
            } else {
                centers.push(origin + point(along + *width / 2., frame + height / 2.));
                along += *width;
            }
        }
        centers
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
        self.mode() != Mode::ReadOnly
    }

    /// 帯のボタンの押しを受けてよいか。帯が入れ替わった直後は、同じ所に別のボタンが出ているので受けない。
    /// 帯が消えても、描き直すまでは押しが届くので、それも受けない。
    ///
    /// 受けなかった押しでも、ボタンに移った入力先は本文へ戻す。戻さないと、本文を押し直すまで打てない。
    fn accepts_press(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let accepted = self.shows_tools() && self.tools.swap.accepts_at(Instant::now());
        if !accepted && self.tools.reading.is_none() {
            self.focus(window, cx);
        }
        accepted
    }

    pub(crate) fn shows_tools(&self) -> bool {
        let selection = self.editor.selection();
        let choosing = self.is_dragging() || self.editor.marked().is_some();
        let wanted = selection.start != selection.end || self.tools.bare;
        wanted && !choosing && self.menu.is_none()
    }

    fn is_selecting(&self) -> bool {
        let selection = self.editor.selection();
        selection.start != selection.end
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
        let apply = ui::tools_button("ruby-apply", "付ける", window, cx).on_click(cx.listener(
            |view, _, window, cx| {
                if view.accepts_press(window, cx) {
                    view.apply_reading(window, cx);
                    // Enter や Esc で閉じたときは、押した所が無いので印を付けない
                    view.tools.swap.mark_at(Instant::now());
                }
            },
        ));
        bar.add(apply, button_width("付ける"));
        bar
    }

    /// 選んでいないときの帯。貼り付けと、すべて選択。
    fn bare_items(&mut self, window: &Window, cx: &mut Context<Self>) -> Bar {
        let mut bar = Bar {
            items: Vec::new(),
            widths: Vec::new(),
        };
        if self.can_type() {
            let paste = ui::tools_button("paste", "貼り付け", window, cx).on_click(cx.listener(
                |view, _, window, cx| {
                    if view.accepts_press(window, cx) {
                        view.paste(window, cx);
                        view.focus(window, cx);
                    }
                },
            ));
            bar.add(paste, button_width("貼り付け"));
        }
        if self.editor.document().utf16_len() > 0 {
            let all = ui::tools_button("select-all", "すべて選択", window, cx).on_click(
                cx.listener(|view, _, window, cx| {
                    if view.accepts_press(window, cx) {
                        view.select_all(window, cx);
                        view.focus(window, cx);
                    }
                }),
            );
            bar.add(all, button_width("すべて選択"));
        }
        bar
    }

    fn items(&mut self, window: &Window, cx: &mut Context<Self>) -> Bar {
        if !self.is_selecting() {
            return self.bare_items(window, cx);
        }
        let now = report(self.editor.decorations()).unwrap_or_default();
        let reading = self.tools.reading.as_ref().map(|(input, _)| input.clone());
        if let Some(input) = reading.filter(|_| self.can_type()) {
            let mut bar = self.reading_items(&input, window, cx);
            if !now.rubies.is_empty() {
                let remove = ui::tools_button("ruby-remove", "外す", window, cx).on_click(
                    cx.listener(|view, _, window, cx| {
                        if view.accepts_press(window, cx) {
                            view.ruby(String::new(), window, cx);
                            view.close_reading(window, cx);
                            view.tools.swap.mark_at(Instant::now());
                        }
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
                        if view.accepts_press(window, cx) {
                            view.ruby(String::new(), window, cx);
                            view.tools.swap.mark_at(Instant::now());
                            view.focus(window, cx);
                        }
                    }),
                );
                bar.add(remove, button_width("ルビを外す"));
            } else {
                let ruby = ui::tools_button("ruby", "ルビ", window, cx)
                    .disabled(!now.takes_ruby)
                    .when(!now.rubies.is_empty(), |this| this.bg(on))
                    .on_click(cx.listener(|view, _, window, cx| {
                        if view.accepts_press(window, cx) {
                            view.open_reading(window, cx);
                        }
                    }));
                bar.add(ruby, button_width("ルビ"));
            }
            let emphasis = now.emphasis;
            let emphasize = ui::tools_button("emphasis", "傍点", window, cx)
                .when(emphasis, |this| this.bg(on))
                .on_click(cx.listener(|view, _, window, cx| {
                    if view.accepts_press(window, cx) {
                        // 描いたときの値ではなく、今の値から決める。続けて押しても、1回ずつ入れ替わる
                        let now = report(view.editor.decorations()).unwrap_or_default();
                        view.emphasize(!now.emphasis, window, cx);
                        view.focus(window, cx);
                    }
                }));
            bar.add(emphasize, button_width("傍点"));
        }
        let copy = ui::tools_button("copy", "コピー", window, cx).on_click(cx.listener(
            |view, _, window, cx| {
                if view.accepts_press(window, cx) {
                    view.copy(cx);
                    view.focus(window, cx);
                }
            },
        ));
        bar.add(copy, button_width("コピー"));
        if self.can_type() {
            let cut = ui::tools_button("cut", "切り取り", window, cx).on_click(cx.listener(
                |view, _, window, cx| {
                    if view.accepts_press(window, cx) {
                        view.cut(window, cx);
                        view.focus(window, cx);
                    }
                },
            ));
            bar.add(cut, button_width("切り取り"));
            // 指には右クリックが無いので、メニューの代わりに、ここから貼り付ける
            if self.finger {
                let paste = ui::tools_button("paste", "貼り付け", window, cx).on_click(
                    cx.listener(|view, _, window, cx| {
                        if view.accepts_press(window, cx) {
                            view.paste(window, cx);
                            view.focus(window, cx);
                        }
                    }),
                );
                bar.add(paste, button_width("貼り付け"));
            }
        }
        bar
    }

    /// 本文に描いたカーソルの四角。見えていなければ `None`。
    pub(crate) fn caret_box(
        &mut self,
        page: &crate::geometry::Page,
    ) -> Option<gpui::Bounds<Pixels>> {
        let index = self.editor.document().locate(self.editor.head()).0;
        let visible = self.visible();
        let start = visible.iter().find(|(shown, _)| *shown == index)?.1;
        let caret = page.caret(start, report(self.editor.caret())?);
        page.bounds.intersects(&caret).then_some(caret)
    }

    pub(crate) fn render_tools(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        self.probe.tools = None;
        self.tools.buttons.clear();
        self.tools.size = None;
        if !self.shows_tools() {
            // 帯が消えたあとに新しく出る帯は、入れ替わりではない
            self.tools.swap = Swap::default();
            return None;
        }
        let page = self.page?;
        let (first, last) = if self.is_selecting() {
            let spans = self.spans(self.editor.selection());
            let bands: Vec<_> = spans
                .into_iter()
                .map(|(start, span)| page.band(start, span))
                .filter(|band| page.bounds.intersects(band))
                .collect();
            (*bands.first()?, *bands.last()?)
        } else {
            let caret = self.caret_box(&page)?;
            (caret, caret)
        };
        let bar = self.items(window, cx);
        if bar.items.is_empty() {
            // 読むだけの空の作品など、出せるものが無い
            return None;
        }
        let height = ui::control_height(window);
        // 読みの欄と、縦に積むと入らない低い画面では、縦書きでも横に並べる
        let fits = bar.size(true, height).height <= self.area.size.height;
        // 横書きでも、1列に入らない幅なら、縦に積む
        let narrow = bar.size(false, height).width > self.area.size.width - px(16.);
        let stacked = (page.vertical || narrow) && self.tools.reading.is_none() && fits;
        let size = bar.size(stacked, height);
        // 分けているときは、右の面の幅に縛らず、左右を合わせた全体に収める
        let area = self.area;
        let at = beside(area, page.vertical, first, last, size);
        self.probe.tools = Some(area.origin + at);
        self.tools.buttons = bar.centers(stacked, height, area.origin + at);
        self.tools.size = Some(size);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(widths: &[f32]) -> Bar {
        let mut bar = Bar {
            items: Vec::new(),
            widths: Vec::new(),
        };
        for &width in widths {
            bar.add(div(), px(width));
        }
        bar
    }

    #[test]
    fn buttons_stay_inside_the_bar_in_a_row_and_in_a_stack() {
        let bar = bar(&[46., 46., 59., 72., 72.]);
        let height = px(34.);
        for stacked in [false, true] {
            let size = bar.size(stacked, height);
            let origin = point(px(100.), px(50.));
            let centers = bar.centers(stacked, height, origin);
            assert_eq!(centers.len(), 5);
            for (center, width) in centers.iter().zip(&bar.widths) {
                // ボタンの四角が、帯の枠の内側に収まる
                let (half_width, half_height) = (*width / 2., height / 2.);
                assert!(center.x - half_width >= origin.x + px(4.) - px(0.01));
                assert!(center.y - half_height >= origin.y + px(4.) - px(0.01));
                assert!(center.x + half_width <= origin.x + size.width - px(4.) + px(0.01));
                assert!(center.y + half_height <= origin.y + size.height - px(4.) + px(0.01));
            }
        }
    }

    #[test]
    fn presses_right_after_a_swap_are_ignored_until_the_mashing_stops() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut swap = Swap::default();
        // 入れ替わっていなければ、いつでも受ける
        assert!(swap.accepts_at(at(0)));
        swap.mark_at(at(0));
        assert!(!swap.accepts_at(at(120)));
        // 連打は、止まるまで受けない（0.06秒おきに10回）
        for turn in 1..=10 {
            assert!(!swap.accepts_at(at(120 + turn * 60)));
        }
        // 最後の押しから0.4秒を過ぎたら、1回で効く。そのあとの押しも
        assert!(swap.accepts_at(at(720 + 401)));
        assert!(swap.accepts_at(at(720 + 402)));
    }

    #[test]
    fn a_press_after_the_wait_is_accepted() {
        let start = Instant::now();
        let mut swap = Swap::default();
        swap.mark_at(start);
        assert!(!swap.accepts_at(start + Duration::from_millis(399)));
        swap.mark_at(start);
        assert!(swap.accepts_at(start + Duration::from_millis(400)));
    }

    #[test]
    fn a_stack_is_as_wide_as_its_widest_button() {
        let bar = bar(&[46., 72., 59.]);
        let height = px(34.);
        assert_eq!(bar.size(true, height), size(px(80.), px(110.)));
        assert_eq!(bar.size(false, height), size(px(185.), px(42.)));
    }
}
