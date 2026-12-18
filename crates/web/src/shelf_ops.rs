//! 本棚の、作品の操作（題名を変える・ゴミ箱に入れる）と、作品のゴミ箱（戻す・完全に消す）（#342）。
//!
//! 仕組みは `app::Shelf` にある。ここでは、押す所と窓と、結果の知らせを出す。
//! 題名の正しいものは作品の側にあるので、題名を変えるときは、作品を開いて書き、本棚に写して手放す。

use std::{collections::HashMap, rc::Rc, time::Duration};

use app::{Access, Erase, Row};
use gpui::{
    AnyElement, App, AsyncApp, Context, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    Task, Window, div, px, relative,
};
use js_sys::{Array, Date, Object, Reflect};
use wasm_bindgen::JsValue;

use crate::{
    book::Book,
    sheet::{self, Rename, Spots},
    shelf_view::{ShelfEvent, ShelfView},
};

/// 知らせを出しておく時間。
const NOTICE: Duration = Duration::from_secs(5);
/// 題名を変えるとき、作品が書けるようになるのと、保存が済むのを待つ上限。
const WAIT: Duration = Duration::from_secs(10);
const STEP: Duration = Duration::from_millis(40);

/// 本棚に重ねる窓と知らせの状態。
#[derive(Default)]
pub struct Ops {
    /// 作品の操作を開いている作品の名前
    menu: Option<String>,
    rename: Option<Rename<String>>,
    trash: bool,
    /// 「表示」の窓を開いているか（#412）
    pub(crate) display: bool,
    /// 完全に消すか確かめている作品（名前、題名）
    confirm: Option<(String, String)>,
    /// 完全に消すよう頼んだ作品の題名。結果の知らせに使う
    asked: HashMap<String, String>,
    toast: Option<(SharedString, Task<()>)>,
    /// 題名を変えるために開いている作品
    renaming: Option<Book>,
    spots: Spots,
    focus: Option<FocusHandle>,
}

impl Ops {
    /// `key` の場所を書く見えない要素。
    pub fn spot(&self, key: impl Into<String>) -> AnyElement {
        sheet::spot(&self.spots, key)
    }

    pub fn spots(&self) -> Spots {
        self.spots.clone()
    }

    /// 描き直す前に、前の場所を忘れる。もう出ていないものを、試験が押さないようにする。
    pub fn forget(&self) {
        sheet::forget(&self.spots);
    }

    fn open_window(&self) -> bool {
        self.menu.is_some()
            || self.rename.is_some()
            || self.trash
            || self.display
            || self.confirm.is_some()
    }
}

/// 背・開いた本の下端の中の「作品の操作」ボタン（#351）。点は、背の字数・日付と同じ濃さ。
/// 押せる高さはスマホで28px 以上。
pub fn more_button(
    name: &str,
    view: &gpui::WeakEntity<ShelfView>,
    spots: &Spots,
    narrow: bool,
    color: gpui::Hsla,
    cx: &App,
) -> AnyElement {
    let (id, key) = (format!("more-{name}"), format!("more:{name}"));
    let (view, name) = (view.clone(), name.to_owned());
    let press = move |cx: &mut App| {
        let _ = view.update(cx, |view, cx| {
            view.ops.toast = None;
            view.ops.menu = Some(name.clone());
            cx.notify();
        });
    };
    sheet::more_button(SharedString::from(id), key, press, spots, narrow, color, cx)
}

impl ShelfView {
    fn rows_all(&self) -> Vec<Row> {
        let rows = self
            .library
            .session()
            .map(|session| session.read(|s| s.rows()));
        rows.unwrap_or_default()
    }

    fn row_named(&self, name: &str) -> Option<Row> {
        self.rows_all().into_iter().find(|row| row.name == name)
    }

    fn trash_all(&self) -> Vec<Row> {
        let rows = self
            .library
            .session()
            .map(|session| session.read(|s| s.trash_rows()));
        rows.unwrap_or_default()
    }

    /// 帯の「ゴミ箱」から呼ぶ。
    pub fn open_trash(&mut self, cx: &mut Context<Self>) {
        self.ops.menu = None;
        self.ops.toast = None;
        self.ops.trash = true;
        cx.notify();
    }

    /// 結果の知らせを出す。
    pub fn say(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let hide = cx.spawn(async move |view, cx| {
            cx.background_executor().timer(NOTICE).await;
            let _ = view.update(cx, |view, cx| {
                view.ops.toast = None;
                cx.notify();
            });
        });
        self.ops.toast = Some((text.into(), hide));
        cx.notify();
    }

    /// 完全に消すよう頼んだ結果を受け取って、知らせる。本棚の記録が変わったときに呼ぶ。
    pub fn collect_outcomes(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.library.session() else {
            return;
        };
        let outcomes = session.update(|shelf, _| shelf.take_outcomes());
        for (name, outcome) in outcomes {
            let title = self.ops.asked.remove(&name).unwrap_or_default();
            let title = ui::shown_title(&title).to_owned();
            let text = match outcome {
                Erase::Done => format!("「{title}」を完全に消しました。"),
                Erase::Busy => format!(
                    "「{title}」は別のタブで開いているので、消していません。そのタブを閉じてから、もう一度お試しください。"
                ),
                Erase::NotTrashed => {
                    format!("「{title}」はゴミ箱に無かったので、何も消していません。")
                }
                Erase::Failed(_) => {
                    format!("「{title}」を消せませんでした。もう一度お試しください。")
                }
            };
            self.say(text, cx);
        }
        cx.notify();
    }

    /// Esc。いちばん上の窓を1つだけ閉じる。閉じたら真。
    fn close_top(&mut self, cx: &mut Context<Self>) -> bool {
        let composing = self
            .ops
            .rename
            .as_ref()
            .is_some_and(|rename| rename.composing(cx));
        if composing {
            return false;
        }
        let ops = &mut self.ops;
        let closed = if ops.confirm.is_some() {
            ops.confirm = None;
            true
        } else if ops.display {
            ops.display = false;
            true
        } else if ops.rename.is_some() {
            ops.rename = None;
            true
        } else if ops.menu.is_some() {
            ops.menu = None;
            true
        } else if ops.trash {
            ops.trash = false;
            true
        } else {
            false
        };
        if closed {
            cx.notify();
        }
        closed
    }

    /// 窓が出ている間、窓の中に焦点を置いておく（Esc を受けるため）。題名の欄が焦点を持つ間は、そのまま。
    pub fn keep_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FocusHandle {
        let (open, field) = (self.ops.open_window(), self.ops.rename.is_some());
        sheet::keep_focus(&mut self.ops.focus, open, field, window, cx)
    }

    /// Esc の押し。
    pub fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.close_top(cx) {
            cx.stop_propagation();
        }
    }

    fn now() -> u64 {
        (Date::now() * 1000.) as u64
    }

    fn trash_work(&mut self, name: &str, cx: &mut Context<Self>) {
        let title = self
            .row_named(name)
            .map(|row| row.title)
            .unwrap_or_default();
        let at = Self::now();
        let done = self.library.session().is_some_and(|session| {
            session
                .update(|shelf, now| shelf.trash(name, now, at))
                .is_ok()
        });
        self.ops.menu = None;
        let title = ui::shown_title(&title);
        if done {
            self.say(format!("「{title}」をゴミ箱に入れました。"), cx);
        } else {
            self.say(
                format!("「{title}」をゴミ箱に入れられませんでした。もう一度お試しください。"),
                cx,
            );
        }
    }

    fn restore_work(&mut self, name: &str, cx: &mut Context<Self>) {
        let title = self
            .trash_all()
            .into_iter()
            .find(|row| row.name == name)
            .map(|row| row.title)
            .unwrap_or_default();
        let done = self.library.session().is_some_and(|session| {
            session
                .update(|shelf, now| shelf.restore(name, now))
                .is_ok()
        });
        let title = ui::shown_title(&title);
        if done {
            self.say(format!("「{title}」を本棚に戻しました。"), cx);
        } else {
            self.say(format!("「{title}」を戻せませんでした。"), cx);
        }
    }

    fn erase_work(&mut self, name: &str, title: String, cx: &mut Context<Self>) {
        self.ops.confirm = None;
        let asked = self
            .library
            .session()
            .is_some_and(|session| session.update(|shelf, now| shelf.erase(name, now)).is_ok());
        if asked {
            crate::spots::forget(name);
            self.ops.asked.insert(name.to_owned(), title);
        } else {
            let title = ui::shown_title(&title).to_owned();
            self.say(format!("「{title}」を消せませんでした。"), cx);
        }
        cx.notify();
    }

    fn open_rename(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let before = self
            .row_named(name)
            .map(|row| row.title)
            .unwrap_or_default();
        self.ops.menu = None;
        self.ops.rename = Some(Rename::open(
            name.to_owned(),
            before,
            ui::UNTITLED,
            window,
            cx,
            |view: &mut Self, cx| view.finish_rename(cx),
        ));
        cx.notify();
    }

    /// 題名の窓で決めた。変えていなければ閉じるだけ。
    fn finish_rename(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = self.ops.rename.take() else {
            return;
        };
        let title = rename.value(cx);
        if title == rename.before || self.ops.renaming.is_some() {
            cx.notify();
            return;
        }
        self.retitle(rename.key, title, cx);
    }

    /// 作品を開き、書けるようになったら題名を書き、保存が済んだら本棚に写して手放す。
    /// 別のタブで開いている作品は、書けないので何も変えずに断る。
    fn retitle(&mut self, name: String, title: String, cx: &mut Context<Self>) {
        let before = self
            .row_named(&name)
            .map(|row| row.title)
            .unwrap_or_default();
        let book = Book::open(
            self.library.worker(),
            name,
            self.library.clone(),
            || {},
            |_| {},
        );
        self.ops.renaming = Some(book.clone());
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = write_title(&book, &title, cx).await;
            let _ = view.update(cx, |view, cx| {
                view.ops.renaming = None;
                let shown = ui::shown_title(&before).to_owned();
                match result {
                    Ok(()) => view.say(format!("題名を「{}」に変えました。", ui::shown_title(&title)), cx),
                    Err(Fail::Busy) => view.say(
                        format!(
                            "「{shown}」は別のタブで開いているので、題名を変えていません。そのタブを閉じてから、もう一度お試しください。"
                        ),
                        cx,
                    ),
                    Err(Fail::Other) => view.say(
                        format!("「{shown}」の題名を変えられませんでした。もう一度お試しください。"),
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    // --- 描く ---

    /// 重ねるもの全部。
    pub fn render_ops(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut layers = Vec::new();
        if self.ops.trash && self.ops.confirm.is_none() {
            layers.push(self.render_trash(window, cx));
        }
        if let Some(name) = self.ops.menu.clone() {
            layers.push(self.render_menu(&name, window, cx));
        }
        if self.ops.rename.is_some() {
            layers.push(self.render_rename(window, cx));
        }
        if let Some((name, title)) = self.ops.confirm.clone() {
            layers.push(self.render_confirm(&name, &title, window, cx));
        }
        if let Some((text, _)) = &self.ops.toast {
            let text = text.clone();
            layers.push(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(20.))
                    .px(px(16.))
                    .flex()
                    .justify_center()
                    .child(ui::toast(text, cx).max_w(px(560.)))
                    .into_any_element(),
            );
        }
        layers
    }

    fn render_menu(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self
            .row_named(name)
            .map(|row| row.title)
            .unwrap_or_default();
        let close = |view: &mut Self, cx: &mut Context<Self>| {
            view.ops.menu = None;
            cx.notify();
        };
        let head = sheet::head(
            ui::shown_title(&title).to_owned(),
            "ops-close",
            sheet::act(cx, close),
            &self.ops.spots,
            window,
            cx,
        );
        let target = name.to_owned();
        let rename = ui::menu_item("題名を変える", "", false, true, window, cx)
            .relative()
            .child(self.ops.spot("ops:rename"))
            .on_click(cx.listener({
                let target = target.clone();
                move |view, _, window, cx| view.open_rename(&target, window, cx)
            }))
            .into_any_element();
        let export = ui::menu_item("書き出す", "", false, true, window, cx)
            .relative()
            .child(self.ops.spot("ops:export"))
            .on_click(cx.listener({
                let target = target.clone();
                move |view, _, _, cx| {
                    view.ops.menu = None;
                    cx.emit(ShelfEvent::Export(target.clone()));
                    cx.notify();
                }
            }))
            .into_any_element();
        let trash = ui::menu_item("ゴミ箱に入れる", "", false, true, window, cx)
            .relative()
            .child(self.ops.spot("ops:trash"))
            .on_click(cx.listener(move |view, _, _, cx| view.trash_work(&target, cx)))
            .into_any_element();
        let card = sheet::menu_card(head, vec![rename, export, trash], cx);
        sheet::sheet("ops-sheet", card, sheet::act(cx, close), cx)
    }

    fn render_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(rename) = &self.ops.rename else {
            return div().into_any_element();
        };
        let close = |view: &mut Self, cx: &mut Context<Self>| {
            view.ops.rename = None;
            cx.notify();
        };
        let cancel: Rc<dyn Fn(&mut App)> = Rc::new(sheet::act(cx, close));
        let ok = sheet::act(cx, |view: &mut Self, cx| view.finish_rename(cx));
        let card = sheet::rename_card(
            &rename.input,
            cancel.clone(),
            ok,
            &self.ops.spots,
            window,
            cx,
        );
        sheet::sheet("rename-sheet", card, move |cx| cancel(cx), cx)
    }

    fn render_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = ui::palette(cx).clone();
        let rows = self.trash_all();
        let close = |view: &mut Self, cx: &mut Context<Self>| {
            view.ops.trash = false;
            cx.notify();
        };
        let head = sheet::head(
            "作品のゴミ箱",
            "trash-close",
            sheet::act(cx, close),
            &self.ops.spots,
            window,
            cx,
        );
        let items: Vec<AnyElement> = rows
            .iter()
            .map(|row| self.trash_row(row, window, cx))
            .collect();
        let body = if items.is_empty() {
            div()
                .py(px(20.))
                .text_center()
                .text_color(colors.muted)
                .child("ゴミ箱に入れた作品は、ありません。")
                .into_any_element()
        } else {
            div()
                .id("trash-list")
                .flex()
                .flex_col()
                .gap(px(4.))
                .max_h(px(360.))
                .overflow_y_scroll()
                .children(items)
                .into_any_element()
        };
        let card = ui::menu(cx)
            .w(px(520.))
            .max_w(relative(1.))
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .mb(px(8.))
                    .text_size(ui::SMALL)
                    .text_color(colors.muted)
                    .child("ゴミ箱に入れても、作品はこの端末に残っています。期限はありません。"),
            )
            .child(body);
        sheet::sheet("trash-sheet", card, sheet::act(cx, close), cx)
    }

    fn trash_row(&self, row: &Row, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = ui::palette(cx).clone();
        let erasing = self
            .library
            .session()
            .is_some_and(|session| session.read(|shelf| shelf.is_erasing(&row.name)));
        let day = row
            .trashed_at
            .map(|at| crate::shelf_view::day_label(at, true));
        let detail = ui::trash_detail(row.count, day.as_deref());
        let name = row.name.clone();
        let title = row.title.clone();
        let restore = ui::outlined("trash-restore", window, cx)
            .disabled(erasing)
            .on_click(cx.listener({
                let name = name.clone();
                move |view, _, _, cx| view.restore_work(&name, cx)
            }))
            .child(self.ops.spot(format!("restore:{name}")))
            .child("戻す");
        let erase = ui::danger("trash-erase", window, cx)
            .disabled(erasing)
            .on_click(cx.listener({
                let (name, title) = (name.clone(), title.clone());
                move |view, _, _, cx| {
                    view.ops.toast = None;
                    view.ops.confirm = Some((name.clone(), title.clone()));
                    cx.notify();
                }
            }))
            .child(self.ops.spot(format!("erase:{name}")))
            .child("完全に消す");
        div()
            .id(SharedString::from(format!("trash-{name}")))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .py(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(140.))
                    .child(
                        div()
                            .truncate()
                            .child(ui::shown_title(&row.title).to_owned()),
                    )
                    .child(
                        div()
                            .text_size(ui::SMALL)
                            .text_color(colors.muted)
                            .child(detail),
                    ),
            )
            .child(div().flex().gap(px(8.)).child(restore).child(erase))
            .into_any_element()
    }

    fn render_confirm(
        &mut self,
        name: &str,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cancel = ui::outlined("confirm-cancel", window, cx)
            .on_click(cx.listener(|view, _, _, cx| {
                view.ops.confirm = None;
                cx.notify();
            }))
            .child(self.ops.spot("confirm:cancel"))
            .child("やめる")
            .into_any_element();
        let (name, kept) = (name.to_owned(), title.to_owned());
        let erase = ui::danger("confirm-erase", window, cx)
            .on_click(cx.listener(move |view, _, _, cx| view.erase_work(&name, kept.clone(), cx)))
            .child(self.ops.spot("confirm:erase"))
            .child("完全に消す")
            .into_any_element();
        let shown = ui::shown_title(title).to_owned();
        ui::dialog(
            "この作品を完全に消しますか",
            format!("「{shown}」を、この端末から消します。本文も、元には戻せません。"),
            None,
            vec![cancel, erase],
            cx,
        )
        .into_any_element()
    }

    /// 試験のための状態。
    pub fn probe_ops(&self, set: &dyn Fn(&str, JsValue)) {
        let put = |item: &Object, key: &str, value: JsValue| {
            let _ = Reflect::set(item, &key.into(), &value);
        };
        let spots = Object::new();
        for (key, cell) in self.ops.spots.borrow().iter() {
            let at = cell.get();
            if at.size.width > px(0.) {
                let item = Object::new();
                put(&item, "x", f32::from(at.center().x).into());
                put(&item, "y", f32::from(at.center().y).into());
                put(&item, "w", f32::from(at.size.width).into());
                put(&item, "h", f32::from(at.size.height).into());
                put(&spots, key, item.into());
            }
        }
        set("spots", spots.into());
        set("menu", self.ops.menu.as_deref().into());
        set("renameOpen", self.ops.rename.is_some().into());
        set("renaming", self.ops.renaming.is_some().into());
        set("trashOpen", self.ops.trash.into());
        set(
            "confirm",
            self.ops
                .confirm
                .as_ref()
                .map(|(name, _)| name.as_str())
                .into(),
        );
        set(
            "toast",
            self.ops
                .toast
                .as_ref()
                .map(|(text, _)| text.to_string())
                .into(),
        );
        let rows = Array::new();
        for row in self.trash_all() {
            let item = Object::new();
            put(&item, "name", row.name.as_str().into());
            put(&item, "title", row.title.as_str().into());
            rows.push(&item);
        }
        set("trashRows", rows.into());
        set("windowOpen", self.ops.open_window().into());
    }
}

enum Fail {
    /// 別のタブで開いている
    Busy,
    Other,
}

/// 作品を開いて題名を書き、保存が済んで本棚に写るまで待つ。
async fn write_title(book: &Book, title: &str, cx: &mut AsyncApp) -> Result<(), Fail> {
    let mut waited = Duration::ZERO;
    loop {
        match book.access() {
            Access::Writing if book.is_opened() => break,
            Access::ReadOnly => return Err(Fail::Busy),
            Access::Stopped => return Err(Fail::Other),
            _ => {}
        }
        if waited >= WAIT {
            return Err(Fail::Other);
        }
        cx.background_executor().timer(STEP).await;
        waited += STEP;
    }
    if !book.set_title(title.to_owned()) {
        return Err(Fail::Busy);
    }
    waited = Duration::ZERO;
    while !book.is_saved() {
        if waited >= WAIT {
            return Err(Fail::Other);
        }
        cx.background_executor().timer(STEP).await;
        waited += STEP;
    }
    book.mirror_now();
    Ok(())
}
