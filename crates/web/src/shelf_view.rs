//! 本棚の仮の画面。端末にある作品を、最近書いた順に並べ、押すと開く。
//!
//! 見た目は #219 で作り直す。ここは、行き来を試せるだけの簡単な作りにする。

use std::{cell::Cell, cell::RefCell, rc::Rc};

use app::{Access, Row};
use fonts::Fonts;
use gpui::{
    AnyElement, Bounds, Context, EventEmitter, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, StatefulInteractiveElement as _, Styled as _, Window,
    canvas, div, prelude::FluentBuilder as _, px,
};
use js_sys::{Array, Object, Reflect};
use wasm_bindgen::JsValue;

use crate::{book::Library, messages};

const UNTITLED: &str = "無題の作品";
const ROW: f32 = 64.;

/// 根元（`Desk`）への知らせ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfEvent {
    /// この名前の作品を開く
    Open(String),
    /// 新しい作品を書き始める
    New,
    /// 新しい版を開く。保存が済んでから読み直す
    Renew,
}

impl EventEmitter<ShelfEvent> for ShelfView {}

pub struct ShelfView {
    library: Library,
    fonts: Fonts,
    /// 「開き直す」を押した
    renewing: bool,
    /// 一覧の各行と「新しい作品」の場所（試験用）
    rows: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    new_button: Rc<Cell<Bounds<Pixels>>>,
}

impl ShelfView {
    pub fn new(library: Library, fonts: Fonts) -> Self {
        Self {
            library,
            fonts,
            renewing: false,
            rows: Rc::default(),
            new_button: Rc::default(),
        }
    }

    /// 本棚の記録を読めたか、開けないと分かったか。それまでは何も出さない。
    pub fn can_draw(&self) -> bool {
        self.library.is_stopped()
            || self
                .library
                .session()
                .is_some_and(|s| s.read(|s| s.is_loaded()))
    }

    /// 作品の一覧。最近書いた順。
    ///
    /// 端末にフォルダが無い印（`missing`）は見ない。フォルダの名前の一覧は、作品を作った直後には古いことがあり、
    /// 作ったばかりの作品を隠してしまう。
    fn rows(&self) -> Vec<Row> {
        let read = |shelf: &app::Shelf<_, _>| shelf.rows();
        let rows = self.library.session().map(|session| session.read(read));
        rows.unwrap_or_default()
    }

    /// 本棚が開けているか。
    fn is_usable(&self) -> bool {
        self.library
            .session()
            .is_some_and(|session| session.read(|shelf| shelf.access() != Access::Stopped))
    }

    /// 試験のための状態。`rows` は `{ name, title, count, x, y }` の並び。
    pub fn probe(&self, set: &dyn Fn(&str, JsValue)) {
        let bounds = self.rows.borrow();
        let list = Array::new();
        for (index, row) in self.rows().iter().enumerate() {
            let item = Object::new();
            let put = |key: &str, value: JsValue| {
                let _ = Reflect::set(&item, &key.into(), &value);
            };
            put("name", row.name.as_str().into());
            put("title", row.title.as_str().into());
            put(
                "count",
                row.count.map_or(JsValue::NULL, |c| (c as f64).into()),
            );
            // まだ描いていない行には、場所が無い
            if let Some(at) = bounds.get(index).filter(|at| at.size.width > px(0.)) {
                put("x", f64::from(f32::from(at.center().x)).into());
                put("y", f64::from(f32::from(at.center().y)).into());
            }
            list.push(&item);
        }
        set("rows", list.into());
        let button = self.new_button.get();
        if button.size.width > px(0.) {
            set("newX", f32::from(button.center().x).into());
            set("newY", f32::from(button.center().y).into());
        }
        set("usable", self.is_usable().into());
        let outdated = self.fonts.is_outdated();
        set("notice", outdated.then_some(messages::NEW_VERSION).into());
    }
}

/// 1970年からのマイクロ秒を、端末の暦の日付にする。
fn day(micros: u64) -> String {
    let date = js_sys::Date::new(&JsValue::from_f64(micros as f64 / 1000.));
    format!(
        "{}/{:02}/{:02}",
        date.get_full_year(),
        date.get_month() + 1,
        date.get_date()
    )
}

fn with_commas(number: usize) -> String {
    crate::screen::with_commas(number)
}

fn measured(bounds: impl Fn(Bounds<Pixels>) + 'static) -> AnyElement {
    canvas(move |at, _, _| bounds(at), |_, (), _, _| {})
        .absolute()
        .size_full()
        .into_any_element()
}

impl Render for ShelfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = ui::palette(cx).clone();
        let rows = self.rows();
        let usable = self.is_usable();
        self.rows.borrow_mut().resize(rows.len(), Bounds::default());
        let list = rows.into_iter().enumerate().map(|(index, row)| {
            let name = row.name.clone();
            let bounds = self.rows.clone();
            let title = if row.title.is_empty() {
                UNTITLED.to_owned()
            } else {
                row.title.clone()
            };
            let count = row.count.map(|count| format!("{}字", with_commas(count)));
            let date = (row.changed > 0).then(|| day(row.changed));
            let detail = [count, date].into_iter().flatten().collect::<Vec<_>>();
            div()
                .id(("work", index))
                .relative()
                .flex_none()
                .h(px(ROW))
                .px(px(16.))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(4.))
                .border_b_1()
                .border_color(colors.line)
                .cursor_pointer()
                .hover(move |style| style.bg(colors.hover))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(ShelfEvent::Open(name.clone()))))
                .child(measured(move |at| {
                    if let Some(slot) = bounds.borrow_mut().get_mut(index) {
                        *slot = at;
                    }
                }))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(ui::BODY)
                        .text_size(ui::TITLE)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(ui::SMALL)
                        .text_color(colors.muted)
                        .child(detail.join("  ")),
                )
        });
        let list: Vec<_> = list.collect();
        let empty = usable && list.is_empty();
        let renew = self.fonts.is_outdated().then(|| {
            let button = ui::outlined("renew", window, cx)
                .disabled(self.renewing)
                .on_click(cx.listener(|view, _, _, cx| {
                    view.renewing = true;
                    cx.emit(ShelfEvent::Renew);
                    cx.notify();
                }))
                .child("開き直す");
            ui::notice(messages::NEW_VERSION, cx).child(button)
        });
        let new = self.new_button.clone();
        let make = ui::filled("new-work", window, cx)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ShelfEvent::New)))
            .child(measured(move |at| new.set(at)))
            .child("新しい作品");
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(colors.text)
            .font_family(ui::font(cx))
            .font_weight(FontWeight::NORMAL)
            .text_size(ui::TEXT)
            .child(
                div()
                    .flex_none()
                    .h(px(48.))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(colors.line)
                    .child(div().text_size(ui::TITLE).child("本棚"))
                    .when(usable, |this| this.child(make)),
            )
            .children(renew)
            .child(
                div()
                    .id("works")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(list)
                    .when(empty, |this| {
                        this.child(
                            div().p(px(16.)).text_color(colors.muted).child(
                                "まだ作品がありません。「新しい作品」から書き始められます。",
                            ),
                        )
                    })
                    .when(!usable, |this| {
                        this.child(
                            div().p(px(16.)).text_color(colors.danger).child(
                                "本棚を開けませんでした。作品は、アドレスから開けば書けます。",
                            ),
                        )
                    }),
            )
    }
}
