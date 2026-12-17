//! 選んだ文字のそばに出す、道具の帯。

use std::time::Duration;

use gpui::{
    AnyElement, AppContext as _, Bounds, ClickEvent, Context, Entity, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Point,
    Size, Styled as _, Subscription, Window, div, point, prelude::FluentBuilder as _, px, size,
};
use ui::{InputEvent, InputState};
use web_time::Instant;

use crate::{
    geometry::{Page, beside},
    view::{EditorView, Mode, report},
};

const READING_WIDTH: Pixels = px(150.);

/// 帯が入れ替わってから、押しを受けない間。連打している間は、押すたびに延びる。
const SETTLE: Duration = Duration::from_millis(400);

/// 同じ所を続けて押しているとみなす近さ。
const SAME_PLACE: Pixels = px(24.);

/// 「コピーしました」を出しておく間。
const COPIED: Duration = Duration::from_millis(1200);

/// 道具の「コピー」で写せたあとの、帯のようす。選び直すか、書き換えると、ふだんの帯に戻る。
pub(crate) enum Copied {
    /// 帯の代わりに「コピーしました」を出している
    Shown {
        /// 消す時刻。知らせの上を押している間は延ばす
        until: Instant,
        /// 出していた帯の大きさ。続けて押した指が下の本文に届かないよう、同じ広さで押しを受け止める
        size: Size<Pixels>,
        /// 帯の左上から見た、「コピー」のボタンの中心。そこに出す
        at: Point<Pixels>,
    },
    /// 知らせが消えた。帯も出さない
    Gone,
}

/// 指の下に新しいボタンが出た直後の押しを、受けないための記録。
///
/// 読みの欄が閉じて道具に替わると、「付ける」のあった所に別のボタンが出る。
/// 続けて押した2回目が、そのボタン（「切り取り」など）を押してしまわないようにする。
/// 本文を押して帯が出たときも同じだが、離れた所のボタンをすぐ押すことはあるので、同じ所の押しだけを断る。
#[derive(Default)]
pub(crate) struct Swap {
    since: Option<Instant>,
    /// 印を付けてから、新しい帯がまだ画面に出ていない
    unseen: bool,
    /// 断るのを、この近くの押しに限る。無ければ、どこの押しも断る
    place: Option<Point<Pixels>>,
}

impl Swap {
    fn mark_at(&mut self, now: Instant) {
        *self = Self {
            since: Some(now),
            unseen: true,
            place: None,
        };
    }

    /// `place` を押した。続けて同じ所を押しても、そこに出たボタンの押しにしない。
    pub fn mark_near(&mut self, now: Instant, place: Point<Pixels>) {
        self.mark_at(now);
        self.place = Some(place);
    }

    /// 新しい帯が画面に出た。ここから数え直す。重い端末では、描く間に時間が過ぎてしまうため。
    fn seen_at(&mut self, now: Instant) {
        if std::mem::take(&mut self.unseen) && self.since.is_some() {
            self.since = Some(now);
        }
    }

    /// 今、押しを受けない間か（試験用）。押しを受けて数え直すことはしない。
    pub fn is_busy_at(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|since| self.unseen || now.saturating_duration_since(since) < SETTLE)
    }

    /// 押しを受けてよいか。受けないときは、そこから数え直す（連打が止まるまで受けない）。
    fn accepts_at(&mut self, now: Instant, at: Point<Pixels>) -> bool {
        let near = |place| (at - place).magnitude() <= f64::from(SAME_PLACE);
        let near = self.place.is_none_or(near);
        match self.since {
            Some(since)
                if near && (self.unseen || now.saturating_duration_since(since) < SETTLE) =>
            {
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
    /// 帯が入れ替わったか、本文を押した時刻。直後の押しを受けない
    pub(crate) swap: Swap,
    /// 道具の「コピー」で写せたか
    pub(crate) copied: Option<Copied>,
    /// 帯を閉じた回数。同じ所を選び直しても変わるので、前の帯で頼んだコピーの答えと分かる
    closed: u64,
}

impl Tools {
    pub fn close(&mut self) {
        self.reading = None;
        self.bare = false;
        self.copied = None;
        self.closed += 1;
    }
}

/// 帯に並べるもの。大きさは描くまで分からないので、文字の数から決める。
struct Bar {
    items: Vec<AnyElement>,
    widths: Vec<Pixels>,
    /// 帯の枠（内側の余白と線）の、左右または上下の合わせた長さ
    frame: Pixels,
}

impl Bar {
    fn add(&mut self, item: impl IntoElement, width: Pixels) {
        self.items.push(item.into_any_element());
        self.widths.push(width);
    }

    /// 帯の左上が `origin` のときの、ボタンの中心。
    fn centers(&self, stacked: bool, height: Pixels, origin: Point<Pixels>) -> Vec<Point<Pixels>> {
        let frame = self.frame / 2.;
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
        let frame = self.frame;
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

impl EditorView {
    pub(crate) fn can_type(&self) -> bool {
        self.mode() != Mode::ReadOnly
    }

    /// 帯のボタンの押しを受けてよいか。押した所に新しいボタンが出た直後は受けない（[`Swap`]）。
    /// 帯が消えても、描き直すまでは押しが届くので、それも受けない。
    ///
    /// 受けなかった押しでも、ボタンに移った入力先は本文へ戻す。戻さないと、本文を押し直すまで打てない。
    fn accepts_press(
        &mut self,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (now, at) = (Instant::now(), event.position());
        let accepted = self.shows_tools() && self.tools.swap.accepts_at(now, at);
        if !accepted && self.tools.reading.is_none() {
            self.focus(window, cx);
        }
        accepted
    }

    pub(crate) fn shows_tools(&self) -> bool {
        let selection = self.editor.selection();
        let choosing = self.is_dragging() || self.editor.marked().is_some();
        let wanted = selection.start != selection.end || self.tools.bare;
        wanted && !choosing && self.menu.is_none() && self.tools.copied.is_none()
    }

    /// 道具の「コピー」。写せたと分かってから「コピーしました」に替え、少しして消す。
    /// 選んだ所は残すので、続けて別の所へ移って貼り付けられる。
    fn copy_from_tools(&mut self, pressed: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(written) = self.write_selection(cx) else {
            return;
        };
        let near = |button: &&Point<Pixels>| (**button - pressed).magnitude();
        let buttons = self.tools.buttons.iter();
        let button = buttons.min_by(|a, b| near(a).total_cmp(&near(b))).copied();
        let (Some(button), Some(origin), Some(size)) = (button, self.probe.tools, self.tools.size)
        else {
            return;
        };
        let closed = self.tools.closed;
        cx.spawn(async move |view, cx| {
            if !written.await {
                return;
            }
            view.update(cx, |view, cx| {
                // 待つ間に選び直したり、帯が替わったりしたら、その帯を隠さない。同じ所を選び直したときも
                let same = view.tools.closed == closed;
                if same && view.shows_tools() && view.tools.reading.is_none() {
                    let until = Instant::now() + COPIED;
                    let at = button - origin;
                    view.tools.copied = Some(Copied::Shown { until, size, at });
                    cx.notify();
                }
            })
            .ok();
            while let Ok(Some(left)) = view.update(cx, |view, cx| view.hide_notice(cx)) {
                cx.background_executor().timer(left).await;
            }
        })
        .detach();
    }

    /// 時刻が来ていれば「コピーしました」を消す。まだなら、あとどれだけ出しておくかを返す。
    fn hide_notice(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let Some(Copied::Shown { until, .. }) = self.tools.copied else {
            return None;
        };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.tools.copied = Some(Copied::Gone);
            cx.notify();
            return None;
        }
        Some(left)
    }

    /// 連打している間は、知らせを出し続ける。途中で消すと、残りの押しが本文に届いて、選んだ所が外れる。
    fn keep_notice(&mut self) {
        if let Some(Copied::Shown { until, .. }) = &mut self.tools.copied {
            *until = Instant::now() + COPIED;
        }
    }

    /// コピーのあと消えた帯を、選んだ所を指で押して、また出す。出したら true。
    pub(crate) fn show_tools_again(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let gone = matches!(self.tools.copied, Some(Copied::Gone));
        let Some(page) = self.page.filter(|_| gone && self.finger) else {
            return false;
        };
        let spans = self.spans(self.editor.selection());
        let mut bands = spans
            .into_iter()
            .map(|(start, span)| page.band(start, span));
        if !bands.any(|band| band.contains(&position)) {
            return false;
        }
        self.tools.copied = None;
        cx.notify();
        true
    }

    /// 帯のあった所に出す「コピーしました」。
    fn copied_notice(&mut self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let Some(Copied::Shown { size, at, .. }) = self.tools.copied else {
            return None;
        };
        let page = self.page?;
        let (first, last) = self.tools_anchor(&page)?;
        let origin = beside(self.area, page.vertical, first, last, size);
        let label = "コピーしました";
        let own = gpui::size(
            ui::tools_button_width(label, cx) + px(8.),
            ui::tools_button_height(window, cx) + px(8.),
        );
        // 「コピー」の真上に重ねる。画面の端では、はみ出さない所までずらす
        let (edge, area) = (px(8.), self.area.size);
        let left = (origin.x + at.x - own.width / 2.).min(area.width - own.width - edge);
        let top = (origin.y + at.y - own.height / 2.).min(area.height - own.height - edge);
        let keep = cx.listener(|view, _: &MouseDownEvent, _, _| view.keep_notice());
        let press = cx.listener(|view, _: &MouseDownEvent, _, _| view.keep_notice());
        let notice = ui::tools(cx)
            .absolute()
            .left(left.max(edge))
            .top(top.max(edge))
            .w(own.width)
            .h(own.height)
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, press)
            .child(label);
        let shield = div()
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(size.width)
            .h(size.height)
            .occlude()
            .on_mouse_down(MouseButton::Left, keep);
        let whole = div().absolute().top_0().left_0().size_0();
        Some(whole.child(shield).child(notice).into_any_element())
    }

    /// 帯をそばに置く、選んだ所の始めと終わりの四角。見えていなければ `None`。
    fn tools_anchor(&mut self, page: &Page) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        let spans = self.spans(self.editor.selection());
        let bands = spans
            .into_iter()
            .map(|(start, span)| page.band(start, span));
        let bands: Vec<_> = bands.filter(|band| page.bounds.intersects(band)).collect();
        Some((*bands.first()?, *bands.last()?))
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
            frame: ui::tools_frame(cx),
        };
        let height = ui::tools_button_height(window, cx);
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
            |view, event, window, cx| {
                if view.accepts_press(event, window, cx) {
                    view.apply_reading(window, cx);
                    // Enter や Esc で閉じたときは、押した所が無いので印を付けない
                    view.tools.swap.mark_at(Instant::now());
                }
            },
        ));
        bar.add(apply, ui::tools_button_width("付ける", cx));
        bar
    }

    /// 選んでいないときの帯。貼り付けと、すべて選択。
    fn bare_items(&mut self, window: &Window, cx: &mut Context<Self>) -> Bar {
        let mut bar = Bar {
            items: Vec::new(),
            widths: Vec::new(),
            frame: ui::tools_frame(cx),
        };
        if self.can_type() {
            let paste = ui::tools_button("paste", "貼り付け", window, cx).on_click(cx.listener(
                |view, event, window, cx| {
                    if view.accepts_press(event, window, cx) {
                        view.paste(window, cx);
                        view.focus(window, cx);
                    }
                },
            ));
            bar.add(paste, ui::tools_button_width("貼り付け", cx));
        }
        if self.editor.document().utf16_len() > 0 {
            let all = ui::tools_button("select-all", "すべて選択", window, cx).on_click(
                cx.listener(|view, event, window, cx| {
                    if view.accepts_press(event, window, cx) {
                        view.select_all(window, cx);
                        // 選んだ文の道具に替わり、「切り取り」が同じ所に出ることがある
                        view.tools.swap.mark_near(Instant::now(), event.position());
                        view.focus(window, cx);
                    }
                }),
            );
            bar.add(all, ui::tools_button_width("すべて選択", cx));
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
                    cx.listener(|view, event, window, cx| {
                        if view.accepts_press(event, window, cx) {
                            view.ruby(String::new(), window, cx);
                            view.close_reading(window, cx);
                            view.tools.swap.mark_at(Instant::now());
                        }
                    }),
                );
                bar.add(remove, ui::tools_button_width("外す", cx));
            }
            return bar;
        }
        let mut bar = Bar {
            items: Vec::new(),
            widths: Vec::new(),
            frame: ui::tools_frame(cx),
        };
        let colors = ui::palette(cx);
        let on = colors.tools_on;
        if self.can_type() {
            if !now.takes_ruby && !now.rubies.is_empty() {
                // 段落をまたいで付けることはできないが、まとめて外すことはできる
                let remove = ui::tools_button("ruby-remove", "ルビを外す", window, cx).on_click(
                    cx.listener(|view, event, window, cx| {
                        if view.accepts_press(event, window, cx) {
                            view.ruby(String::new(), window, cx);
                            view.tools.swap.mark_at(Instant::now());
                            view.focus(window, cx);
                        }
                    }),
                );
                bar.add(remove, ui::tools_button_width("ルビを外す", cx));
            } else {
                let ruby = ui::tools_button("ruby", "ルビ", window, cx)
                    .disabled(!now.takes_ruby)
                    .when(!now.rubies.is_empty(), |this| this.bg(on))
                    .on_click(cx.listener(|view, event, window, cx| {
                        if view.accepts_press(event, window, cx) {
                            view.open_reading(window, cx);
                        }
                    }));
                bar.add(ruby, ui::tools_button_width("ルビ", cx));
            }
            let emphasis = now.emphasis;
            let emphasize = ui::tools_button("emphasis", "傍点", window, cx)
                .when(emphasis, |this| this.bg(on))
                .on_click(cx.listener(|view, event, window, cx| {
                    if view.accepts_press(event, window, cx) {
                        // 描いたときの値ではなく、今の値から決める。続けて押しても、1回ずつ入れ替わる
                        let now = report(view.editor.decorations()).unwrap_or_default();
                        view.emphasize(!now.emphasis, window, cx);
                        view.focus(window, cx);
                    }
                }));
            bar.add(emphasize, ui::tools_button_width("傍点", cx));
        }
        let copy = ui::tools_button("copy", "コピー", window, cx).on_click(cx.listener(
            |view, event, window, cx| {
                if view.accepts_press(event, window, cx) {
                    view.copy_from_tools(event.position(), cx);
                    view.focus(window, cx);
                }
            },
        ));
        bar.add(copy, ui::tools_button_width("コピー", cx));
        if self.can_type() {
            let cut = ui::tools_button("cut", "切り取り", window, cx).on_click(cx.listener(
                |view, event, window, cx| {
                    if view.accepts_press(event, window, cx) {
                        view.cut(window, cx);
                        view.focus(window, cx);
                    }
                },
            ));
            bar.add(cut, ui::tools_button_width("切り取り", cx));
            // 指には右クリックが無いので、メニューの代わりに、ここから貼り付ける
            if self.finger {
                let paste = ui::tools_button("paste", "貼り付け", window, cx).on_click(
                    cx.listener(|view, event, window, cx| {
                        if view.accepts_press(event, window, cx) {
                            view.paste(window, cx);
                            view.focus(window, cx);
                        }
                    }),
                );
                bar.add(paste, ui::tools_button_width("貼り付け", cx));
            }
        }
        bar
    }

    /// 本文に描いたカーソルの四角。見えていなければ `None`。
    pub(crate) fn caret_box(&mut self, page: &Page) -> Option<Bounds<Pixels>> {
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
    ) -> Option<AnyElement> {
        self.probe.tools = None;
        self.tools.buttons.clear();
        self.tools.size = None;
        if matches!(self.tools.copied, Some(Copied::Shown { .. })) {
            return self.copied_notice(window, cx);
        }
        if !self.shows_tools() {
            // 帯が消えたあとに新しく出る帯は、入れ替わりではない
            self.tools.swap = Swap::default();
            return None;
        }
        let page = self.page?;
        let (first, last) = if self.is_selecting() {
            self.tools_anchor(&page)?
        } else {
            let caret = self.caret_box(&page)?;
            (caret, caret)
        };
        let bar = self.items(window, cx);
        if bar.items.is_empty() {
            // 読むだけの空の作品など、出せるものが無い
            return None;
        }
        let height = ui::tools_button_height(window, cx);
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
        if self.tools.swap.unseen {
            // 次のコマが始まるのは、この帯が画面に出たあと
            cx.on_next_frame(window, |view, _, _| view.tools.swap.seen_at(Instant::now()));
        }
        Some(
            ui::tools(cx)
                .absolute()
                .left(at.x)
                .top(at.y)
                .when(stacked, |this| this.flex_col())
                .children(bar.items)
                .into_any_element(),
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
            frame: px(8.),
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
        let here = Point::default();
        // 入れ替わっていなければ、いつでも受ける
        assert!(swap.accepts_at(at(0), here));
        swap.mark_at(at(0));
        swap.seen_at(at(0));
        assert!(!swap.accepts_at(at(120), here));
        // 連打は、止まるまで受けない（0.06秒おきに10回）
        for turn in 1..=10 {
            assert!(!swap.accepts_at(at(120 + turn * 60), here));
        }
        // 最後の押しから0.4秒を過ぎたら、1回で効く。そのあとの押しも
        assert!(swap.accepts_at(at(720 + 401), here));
        assert!(swap.accepts_at(at(720 + 402), here));
    }

    #[test]
    fn a_press_after_the_wait_is_accepted() {
        let start = Instant::now();
        let (mut swap, here) = (Swap::default(), Point::default());
        swap.mark_at(start);
        assert!(!swap.accepts_at(start + Duration::from_millis(399), here));
        swap.mark_at(start);
        swap.seen_at(start);
        assert!(swap.accepts_at(start + Duration::from_millis(400), here));
    }

    #[test]
    fn the_wait_starts_when_the_new_bar_is_on_screen() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let (mut swap, here) = (Swap::default(), Point::default());
        swap.mark_near(start, here);
        // 描くのに1秒かかっても、出る前の押しと、出た直後の押しは受けない
        assert!(!swap.accepts_at(at(900), here));
        swap.seen_at(at(1000));
        assert!(!swap.accepts_at(at(1100), here));
        swap.seen_at(at(1200));
        assert!(swap.accepts_at(at(1500), here));
    }

    #[test]
    fn a_quick_press_is_ignored_only_where_the_text_was_pressed() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let (mut swap, pressed) = (Swap::default(), point(px(200.), px(136.)));
        swap.mark_near(start, pressed);
        // 指の少しのずれは、同じ所
        assert!(!swap.accepts_at(at(100), pressed + point(px(10.), px(-12.))));
        assert!(!swap.accepts_at(at(300), pressed));
        // 離れたボタンは、すぐ押しても効く
        assert!(swap.accepts_at(at(350), pressed + point(px(0.), px(40.))));
        swap.mark_near(start, pressed);
        swap.seen_at(start);
        assert!(swap.accepts_at(at(400), pressed));
    }

    #[test]
    fn a_stack_is_as_wide_as_its_widest_button() {
        let bar = bar(&[46., 72., 59.]);
        let height = px(34.);
        assert_eq!(bar.size(true, height), size(px(80.), px(110.)));
        assert_eq!(bar.size(false, height), size(px(185.), px(42.)));
    }
}
