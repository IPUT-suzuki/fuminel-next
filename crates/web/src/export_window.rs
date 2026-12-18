//! 書き出しの窓（#425）。`Desk` が持ち、本棚・作品の画面と左の帯の上に重ねる。
//!
//! 作品の全部か今の話を、ルビの書き方（カクヨム・青空文庫・なし）を選んで、テキストにして
//! ファイルに残すか、コピーする。本文の形と、書き方に表せない飾りの数は `app::export` が決める。
//! ここでは、窓と、ブラウザのダウンロード・クリップボードだけを扱う。

use std::{cell::Cell, rc::Rc, time::Duration};

use app::{Access, ExportOptions, Exported, SceneBreak, episode_of, export, file_name};
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, EventEmitter, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Pixels,
    Render, SharedString, Styled as _, Window, div, px, relative,
};
use js_sys::{Array, Object, Reflect};
use model::{NodeId, State, Style};
use wasm_bindgen::{JsCast as _, JsValue};

use crate::{
    book::{Book, Library},
    shelf_ops::{Spots, measured},
};

/// 作品を開いて読めるようになるのを待つ上限と、見る間隔。
const WAIT: Duration = Duration::from_secs(10);
const STEP: Duration = Duration::from_millis(40);
/// ダウンロードのために作った URL を、手放すまでの時間。
const KEEP_URL: Duration = Duration::from_secs(60);

pub enum ExportEvent {
    /// 窓が閉じた
    Closed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Range {
    All,
    Episode,
}

/// 窓の中身が出せるようになるまで。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Load {
    /// 作品を開いている
    Waiting,
    Ready,
    /// 開けなかった
    Failed,
}

pub struct ExportWindow {
    open: bool,
    book: Option<Book>,
    load: Load,
    range: Range,
    style: Style,
    /// 「今の話」の節。無ければ、範囲に「今の話」を出さない
    episode: Option<NodeId>,
    /// 選んだ形で書き出した結果。選び直すまで使い回す
    cache: Option<Exported>,
    /// 押した結果の知らせ
    status: Option<SharedString>,
    focus: FocusHandle,
    /// 開いた時刻。開いた直後の押しは、外を押したことにしない
    opened_at: Option<web_time::Instant>,
    spots: Spots,
    close_spot: Rc<Cell<Bounds<Pixels>>>,
}

impl EventEmitter<ExportEvent> for ExportWindow {}

/// 書き方の名前（試験が読む）。
fn style_id(style: Style) -> &'static str {
    match style {
        Style::Kakuyomu => "kakuyomu",
        Style::Aozora => "aozora",
        Style::Plain => "plain",
    }
}

impl ExportWindow {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            open: false,
            book: None,
            load: Load::Waiting,
            range: Range::All,
            style: Style::Kakuyomu,
            episode: None,
            cache: None,
            status: None,
            focus: cx.focus_handle(),
            opened_at: None,
            spots: Spots::default(),
            close_spot: Rc::default(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn show(
        &mut self,
        book: Book,
        scene: Option<NodeId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open = true;
        self.opened_at = Some(web_time::Instant::now());
        self.episode = Self::episode_of_scene(&book, scene);
        self.book = Some(book);
        self.range = Range::All;
        self.cache = None;
        self.status = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// 開いている作品の窓口で開く。今の場面の話が「今の話」。
    pub fn open_with(&mut self, book: Book, window: &mut Window, cx: &mut Context<Self>) {
        let scene = book.scene_node();
        self.load = Load::Ready;
        self.show(book, scene, window, cx);
    }

    /// 本棚の作品を、読むために開いて出す。開けるまでは「読み込んでいます」と出す。
    pub fn open_named(
        &mut self,
        name: String,
        library: &Library,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let book = Book::open(library.worker(), name, library.clone(), || {}, |_| {});
        self.load = Load::Waiting;
        self.show(book.clone(), None, window, cx);
        cx.spawn(async move |this, cx| {
            let mut waited = Duration::ZERO;
            let load = loop {
                if book.is_opened() {
                    break Load::Ready;
                }
                if book.access() == Access::Stopped || waited >= WAIT {
                    break Load::Failed;
                }
                cx.background_executor().timer(STEP).await;
                waited += STEP;
            };
            let _ = this.update(cx, |this, cx| {
                // 待つ間に閉じたか、別の作品で開き直したときは、何もしない
                if !this.open || this.book.as_ref().map(Book::name) != Some(book.name()) {
                    return;
                }
                this.load = load;
                this.episode = Self::episode_of_scene(&book, book.last_scene());
                cx.notify();
            });
        })
        .detach();
    }

    /// 閉じる。開いた作品の窓口は手放す。
    pub fn close(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.book = None;
        self.cache = None;
        self.status = None;
        self.spots
            .borrow()
            .values()
            .for_each(|at| at.set(Bounds::default()));
        cx.emit(ExportEvent::Closed);
        cx.notify();
    }

    /// `scene` がある話。ゴミ箱の中や、もう無い節は使わない。
    fn episode_of_scene(book: &Book, scene: Option<NodeId>) -> Option<NodeId> {
        let scene = scene?;
        book.with_state(|state| {
            let live = (state.nodes.get(&scene)).is_some_and(|node| node.trashed.is_none());
            live.then(|| episode_of(state, scene))
        })?
    }

    fn options(&self) -> ExportOptions {
        ExportOptions {
            style: self.style,
            titles: true,
            scene_break: SceneBreak::BlankLine,
        }
    }

    /// 選んだ範囲と書き方での、書き出した結果。
    fn exported(&self) -> Option<Exported> {
        let root = match self.range {
            Range::All => None,
            Range::Episode => Some(self.episode?),
        };
        let options = self.options();
        self.book
            .as_ref()?
            .with_state(|state| export(state, root, &options))
    }

    fn result(&mut self) -> Exported {
        if self.cache.is_none() {
            self.cache = self.exported();
        }
        self.cache.clone().unwrap_or_default()
    }

    /// 選び直したとき。前の結果と知らせは、もう当てはまらない。
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.cache = None;
        self.status = None;
        cx.notify();
    }

    /// 書き出すファイルの名前。
    fn file(&self) -> String {
        let book = self.book.as_ref();
        let work = book.map(Book::title).unwrap_or_default();
        let episode = (self.range == Range::Episode)
            .then(|| {
                let id = self.episode?;
                book?.with_state(|state| state.nodes.get(&id).map(|node| node.title.clone()))?
            })
            .flatten();
        file_name(&work, episode.as_deref())
    }

    // --- 押したとき ---

    fn save(&mut self, cx: &mut Context<Self>) {
        let text = self.result().text;
        let name = self.file();
        self.status = Some(match download(&name, &text) {
            Ok(url) => {
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(KEEP_URL).await;
                    let _ = web_sys::Url::revoke_object_url(&url);
                })
                .detach();
                format!("「{name}」としてファイルに残しました。").into()
            }
            Err(_) => "ファイルに残せませんでした。コピーして貼り付けてください。".into(),
        });
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let text = self.result().text;
        let written = cx.write_to_clipboard_async(ClipboardItem::new_string(text));
        cx.spawn(async move |this, cx| {
            let copied = written.await.is_ok();
            let _ = this.update(cx, |this, cx| {
                this.status = Some(
                    if copied {
                        "コピーしました。"
                    } else {
                        "コピーできませんでした。ファイルに残してください。"
                    }
                    .into(),
                );
                cx.notify();
            });
        })
        .detach();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.close(window, cx);
            cx.stop_propagation();
        }
    }

    fn spot(&self, key: &str) -> AnyElement {
        let cell = self
            .spots
            .borrow_mut()
            .entry(key.to_owned())
            .or_default()
            .clone();
        measured(cell)
    }

    // --- 描く ---

    fn row(&self, label: &'static str, control: AnyElement, cx: &App) -> AnyElement {
        let colors = ui::palette(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_size(ui::SMALL)
                    .text_color(colors.muted)
                    .child(label),
            )
            .child(control)
            .into_any_element()
    }

    fn render_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = ui::palette(cx).clone();
        let view = cx.weak_entity();
        let title = self
            .book
            .as_ref()
            .map(|book| ui::shown_title(&book.title()).to_owned())
            .unwrap_or_default();
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(ui::TITLE)
                    .font_weight(FontWeight::BOLD)
                    .child("書き出す"),
            )
            .child(
                ui::button("export-close", window, cx)
                    .relative()
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
                    .child(measured(self.close_spot.clone()))
                    .child("閉じる"),
            );
        let mut card = ui::menu(cx)
            .w(px(440.))
            .max_w(relative(1.))
            .max_h(relative(1.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(head);
        match self.load {
            Load::Waiting => {
                return card
                    .child(self.note("作品を読み込んでいます。", cx))
                    .into_any_element();
            }
            Load::Failed => {
                return card
                    .child(self.note("作品を開けませんでした。もう一度お試しください。", cx))
                    .into_any_element();
            }
            Load::Ready => {}
        }
        // 「今の話」が無いのに選んだままにしない（話がゴミ箱に入ったときなど）
        if self.episode.is_none() {
            self.range = Range::All;
        }
        let result = self.result();
        card = card.child(self.note(&format!("「{title}」を、テキストにして書き出します。"), cx));
        let range_choices: Vec<(u8, &'static str)> = if self.episode.is_some() {
            vec![(0, "作品の全部"), (1, "今の話")]
        } else {
            vec![(0, "作品の全部")]
        };
        let range = ui::segments(
            "export-range",
            &range_choices,
            u8::from(self.range == Range::Episode),
            {
                let view = view.clone();
                move |value, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.range = if value == 1 {
                            Range::Episode
                        } else {
                            Range::All
                        };
                        this.changed(cx);
                    });
                }
            },
            window,
            cx,
        );
        let mut range_row = div().flex().flex_col().gap(px(6.)).child(
            div()
                .relative()
                .child(range)
                .child(self.spot("export:range")),
        );
        if self.range == Range::Episode {
            let shown = self.episode_title().unwrap_or_default();
            range_row = range_row.child(
                div()
                    .text_size(ui::SMALL)
                    .text_color(colors.muted)
                    .truncate()
                    .child(format!("今の話：{}", ui::shown_title(&shown))),
            );
        }
        card = card.child(self.row("範囲", range_row.into_any_element(), cx));
        let style = ui::segments(
            "export-style",
            &[
                (Style::Kakuyomu, "カクヨム"),
                (Style::Aozora, "青空文庫"),
                (Style::Plain, "なし"),
            ],
            self.style,
            {
                let view = view.clone();
                move |value, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.style = value;
                        this.changed(cx);
                    });
                }
            },
            window,
            cx,
        );
        card = card.child(
            self.row(
                "ルビの書き方",
                div()
                    .relative()
                    .child(style)
                    .child(self.spot("export:style"))
                    .into_any_element(),
                cx,
            ),
        );
        if result.dropped > 0 {
            card = card.child(
                div()
                    .id("export-dropped")
                    .text_size(ui::SMALL)
                    .child(dropped_notice(result.dropped)),
            );
        }
        let empty = result.text.is_empty();
        if empty {
            card = card.child(self.note("書き出す本文が、まだありません。", cx));
        }
        let copy = ui::outlined("export-copy", window, cx)
            .relative()
            .disabled(empty)
            .on_click(cx.listener(|this, _, _, cx| this.copy(cx)))
            .child(self.spot("export:copy"))
            .child("コピー");
        let save = ui::filled("export-save", window, cx)
            .relative()
            .disabled(empty)
            .on_click(cx.listener(|this, _, _, cx| this.save(cx)))
            .child(self.spot("export:save"))
            .child("ファイルに残す");
        card = card.child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(px(8.))
                .child(copy)
                .child(save),
        );
        if let Some(status) = self.status.clone() {
            card = card.child(
                div()
                    .id("export-status")
                    .text_size(ui::SMALL)
                    .text_color(colors.muted)
                    .child(status),
            );
        }
        card.into_any_element()
    }

    fn note(&self, text: &str, cx: &App) -> AnyElement {
        div()
            .text_size(ui::SMALL)
            .text_color(ui::palette(cx).muted)
            .child(text.to_owned())
            .into_any_element()
    }

    /// 「今の話」の題名。
    fn episode_title(&self) -> Option<String> {
        let id = self.episode?;
        self.book
            .as_ref()?
            .with_state(|state: &State| state.nodes.get(&id).map(|node| node.title.clone()))?
    }

    // --- 試験 ---

    pub fn probe(&self, set: &dyn Fn(&str, JsValue)) {
        set("exportOpen", self.open.into());
        if !self.open {
            return;
        }
        set(
            "exportLoad",
            match self.load {
                Load::Waiting => "waiting",
                Load::Ready => "ready",
                Load::Failed => "failed",
            }
            .into(),
        );
        set(
            "exportRange",
            if self.range == Range::Episode {
                "episode"
            } else {
                "all"
            }
            .into(),
        );
        set("exportStyle", style_id(self.style).into());
        set("exportHasEpisode", self.episode.is_some().into());
        set(
            "exportStatus",
            self.status.as_ref().map(SharedString::to_string).into(),
        );
        let put = |item: &Object, key: &str, value: JsValue| {
            let _ = Reflect::set(item, &key.into(), &value);
        };
        let spots = Object::new();
        let add = |key: &str, at: Bounds<Pixels>| {
            let item = Object::new();
            put(&item, "x", f32::from(at.center().x).into());
            put(&item, "y", f32::from(at.center().y).into());
            put(&item, "w", f32::from(at.size.width).into());
            put(&item, "h", f32::from(at.size.height).into());
            put(&spots, key, item.into());
        };
        for (key, cell) in self.spots.borrow().iter() {
            let at = cell.get();
            if at.size.width > px(0.) {
                add(key, at);
            }
        }
        let close = self.close_spot.get();
        if close.size.width > px(0.) {
            add("export:close", close);
        }
        // 選択肢ごとの場所は、部品の幅を等分して出す
        let ranges: &[&str] = if self.episode.is_some() {
            &["all", "episode"]
        } else {
            &["all"]
        };
        let choices: [(&str, &[&str]); 2] = [
            ("range", ranges),
            ("style", &["kakuyomu", "aozora", "plain"]),
        ];
        for (id, values) in choices {
            let cell = self.spots.borrow().get(&format!("export:{id}")).cloned();
            if let Some(at) = cell
                .map(|cell| cell.get())
                .filter(|at| at.size.width > px(0.))
            {
                let step = at.size.width / values.len() as f32;
                for (index, value) in values.iter().enumerate() {
                    let part = Bounds::new(
                        gpui::point(at.origin.x + step * index as f32, at.origin.y),
                        gpui::size(step, at.size.height),
                    );
                    add(&format!("export:{id}:{value}"), part);
                }
            }
        }
        set("exportSpots", spots.into());
        let result = self.cache.as_ref();
        set(
            "exportDropped",
            result.map_or(JsValue::NULL, |result| (result.dropped as f64).into()),
        );
        set(
            "exportNotice",
            result
                .filter(|result| result.dropped > 0)
                .map_or(JsValue::NULL, |result| {
                    dropped_notice(result.dropped).into()
                }),
        );
        set(
            "exportEmpty",
            result.is_some_and(|result| result.text.is_empty()).into(),
        );
        set(
            "exportFile",
            if self.load == Load::Ready {
                self.file().into()
            } else {
                JsValue::NULL
            },
        );
    }
}

impl Render for ExportWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        // 窓が出ている間は、焦点を窓の中に置く（Esc を受けるため）
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        // もう出ていない所を、試験が押さないようにする
        self.spots
            .borrow()
            .values()
            .for_each(|at| at.set(Bounds::default()));
        self.close_spot.set(Bounds::default());
        let colors = ui::palette(cx).clone();
        let card = self.render_card(window, cx);
        let view = cx.weak_entity();
        div()
            .id("export-window")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event, window, cx| this.on_key(event, window, cx)))
            .child(
                div()
                    .id("export-shade")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(12.))
                    .bg(colors.shade)
                    .text_color(colors.text)
                    .font_family(ui::font(cx))
                    .text_size(ui::TEXT)
                    .block_mouse_except_scroll()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        let _ = view.update(cx, |this, cx| {
                            let early = this
                                .opened_at
                                .is_some_and(|at| at.elapsed() < Duration::from_millis(400));
                            if !early {
                                this.close(window, cx);
                            }
                        });
                    })
                    .child(
                        div()
                            .max_w(relative(1.))
                            .max_h(relative(1.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(card),
                    ),
            )
            .into_any_element()
    }
}

/// 書き方に表せない飾りがあるときの知らせ。
fn dropped_notice(count: usize) -> String {
    format!(
        "この書き方で表せないルビ・傍点が、{count}か所あります。その部分は、文字だけで書き出します。"
    )
}

/// テキストを、`name` のファイルとして、ブラウザのダウンロードで残す。あとで手放す URL を返す。
fn download(name: &str, text: &str) -> Result<String, JsValue> {
    let parts = Array::of1(&JsValue::from_str(text));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("text/plain;charset=utf-8");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("document が無い"))?;
    let link: web_sys::HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
    link.set_href(&url);
    link.set_download(name);
    link.set_attribute("hidden", "")?;
    let body = document
        .body()
        .ok_or_else(|| JsValue::from_str("body が無い"))?;
    body.append_child(&link)?;
    link.click();
    link.remove();
    Ok(url)
}
