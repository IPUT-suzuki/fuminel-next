//! 書く画面。上の帯、知らせ、本文、窓を並べ、作品の状態の変化を映す。

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use app::{Access, Carry, Problem, StorageError};
use editor_view::{EditorEvent, EditorView, Mode, Shelved};
use fonts::Fonts;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context, Entity, EventEmitter,
    FontWeight, InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement as _, Pixels, Render, SharedString, Styled as _, Subscription,
    Task, Window, actions, canvas, div, prelude::FluentBuilder as _, px,
};
use js_sys::Function;
use platform_web::Closing;
use ui::{Icon, InputEvent, InputState};
use wasm_bindgen::JsValue;

use crate::{
    book::{Book, Library},
    messages,
    settings::{self, SIZES, Settings},
    side::{Side, Toc},
};

actions!(screen, [Save]);

pub fn key_bindings() -> Vec<KeyBinding> {
    // ブラウザの「ページを保存」を出さずに、すぐ保存する
    vec![
        KeyBinding::new("ctrl-s", Save, None),
        KeyBinding::new("cmd-s", Save, None),
    ]
}

pub(crate) const UNTITLED: &str = "無題の作品";

/// 打ち続けている間は「保存しています」のままにして、ちらつかせない。
const SETTLED: Duration = Duration::from_millis(400);
/// 編集を渡した相手がすぐ閉じると、書く権利が戻ってくる。それを待つ時間。
const RETURNING: Duration = Duration::from_millis(800);
const TOAST: Duration = Duration::from_secs(6);
/// キーボードが動いている間に、画面を組み直す間隔。
const KEYBOARD_STEP: Duration = Duration::from_millis(150);

/// 保存できなくなったときの窓で、押したこと。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rescue {
    Asking,
    CopyFailed,
    Copied,
    /// コピーする前に「開き直す」を押した
    Confirming,
}

/// 根元（`Desk`）への知らせ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenEvent {
    /// 利用者が「本棚へ」を押した
    ToShelf,
    /// 「表示」の「ほかの設定」が押された
    OpenSettings,
    /// 目次の上の「書き出す」が押された
    OpenExport,
    /// 目次の上の「読み込む」が押された
    OpenImport,
    /// 閉じる流れ（[`Screen::leave`]）が済んだ。書いたものは、全部端末に残っている
    Left,
    /// 閉じる流れをやめて、作品に残る。保存できなかったときなど
    Stayed,
}

impl EventEmitter<ScreenEvent> for Screen {}

#[derive(Clone, Copy)]
enum Answer {
    Copy,
    /// 作品を開けなかったときに、本棚へ戻る
    Shelf,
    /// 「開き直す」と出し、保存できていない文を捨ててよいか確かめる
    Ask,
    Reopen,
    Back,
    Discard,
}

struct Dialog {
    title: &'static str,
    text: &'static str,
    note: Option<&'static str>,
    buttons: &'static [Answer],
}

thread_local! {
    /// 題名のボタンの位置と大きさ（左・上・幅・高さ）。試験が、押せる大きさかを見る
    static TITLE_BOUNDS: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([0.; 4]) };
}

/// 直している途中の、上の帯の名前。
struct TitleField {
    input: Entity<InputState>,
    /// 名前を直している節。欄を開いたときの帯の節で、途中で場面を移っても変わらない
    target: model::NodeId,
    /// 直し始める前の題名。取りやめたら、ここに戻す
    before: String,
    /// 確定したが、まだ書けていない
    confirmed: bool,
    _events: Subscription,
}

pub struct Screen {
    /// 設定が替わったら、本文の組み方を合わせる
    _settings: Subscription,
    /// 「表示」のメニューの「ほかの設定」の場所（試験用）
    more_spot: Rc<Cell<Bounds<Pixels>>>,
    /// 「表示」のメニューの選択肢の場所（`view:<direction|size|theme>:<値>`）。試験の `viewSpots` が読む
    view_spots: crate::sheet::Spots,
    pub(crate) book: Book,
    fonts: Fonts,
    pub(crate) editor: Entity<EditorView>,
    /// 開いている左の面。パソコンは作品を開いたときに目次を開いておく
    pub(crate) side: Option<Side>,
    /// 画面の大きさが決まったら、広ければ目次を開く（まだ決めていない）
    pub(crate) side_auto: bool,
    pub(crate) toc: Toc,
    /// 離れた場面ごとの、元に戻す控え。作品を閉じるまで覚える（#379）。古いものから捨てる
    pub(crate) shelved: std::collections::VecDeque<(model::NodeId, Shelved)>,
    /// 上の帯に出している名前（試験用。描くたびに替える）
    bar: std::cell::RefCell<Option<app::Banner>>,
    /// 面を閉じた直後に、連打の続きの押しを本文に届けない（#319）
    pub(crate) carry: Carry,
    /// 作品を開けるか、開けないと分かったら1度だけ呼ぶ
    ready: Option<Function>,
    opened: bool,
    menu_open: bool,
    title: Option<TitleField>,
    /// 画面に「保存済み」と出しているか
    saved: bool,
    settling: Option<Task<()>>,
    returning: Option<Task<()>>,
    pub(crate) toast: Option<(SharedString, Task<()>)>,
    rescue: Rescue,
    /// 保存できていない文を捨ててよいと決めた
    leaving: bool,
    /// キーボードが出ている間の、画面を収めている所
    room: Option<Room>,
    /// 組み直したばかりで、次に `room` を変えるのを待っている
    resting: Option<Task<()>>,
    /// 新しい版を開くために、保存が済むのを待っている
    renewing: bool,
    /// 本棚へ戻るために、保存が済むのを待っている（[`Self::leave`]）
    departing: bool,
    /// 本棚へ戻る流れが済んだと、根元に知らせた
    left: bool,
    /// 窓のボタンの場所（試験用）
    dialog_buttons: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// ブラウザに、データを消さないよう頼んだ
    kept: bool,
    _edited: Subscription,
}

/// キーボードが出ている間の、隠れていない所の上端と高さ。
#[derive(Clone, Copy, PartialEq)]
struct Room {
    top: Pixels,
    height: Pixels,
    /// キーボードなどに隠れている高さ
    hidden: Pixels,
}

impl Room {
    /// 何も隠れていなければ `None`。
    fn now(window: &Window) -> Option<Self> {
        let (whole, seen) = (window.viewport_size(), window.visual_viewport_bounds());
        let hidden = whole.height - seen.size.height;
        // 画面を指で拡大しているときは、幅も狭く見える。そのときは組み直さない
        let zoomed = seen.size.width < whole.width - px(1.);
        (hidden > px(24.) && !zoomed).then_some(Self {
            top: seen.origin.y,
            height: seen.size.height,
            hidden,
        })
    }
}

impl Screen {
    /// `name` の作品を開く。`ready` は、作品か、開けない理由を描けるようになったときに呼ぶ。
    pub fn new(
        fonts: Fonts,
        library: Library,
        name: String,
        ready: Option<Function>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = settings::get(cx);
        // 題名用・数字用の書体は、画面が出たあとに読む
        crate::looks::load_used(cx);
        let changed = Self::from_outside(window, cx, |screen, (), window, cx| {
            screen.on_work_changed(window, cx);
        });
        let closing = Self::from_outside(window, cx, Self::on_closing);
        let book = Book::open(
            library.worker(),
            name,
            library.clone(),
            move || changed(()),
            closing,
        );
        let manuscript = book.clone();
        let editor = cx.new(|cx| {
            let style = settings.style(false);
            EditorView::new(fonts.core().to_vec(), manuscript, style, window, cx)
        });
        let edited = cx.subscribe_in(&editor, window, Self::on_editor_event);
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        // 保存の機能が無いブラウザでは、開く前に分かる
        cx.on_next_frame(window, Self::on_work_changed);
        let observed = cx.observe_global_in::<Settings>(window, |screen, window, cx| {
            screen.sync_layout(window, cx);
            cx.notify();
        });
        Self {
            _settings: observed,
            more_spot: Rc::default(),
            view_spots: Rc::default(),
            book,
            fonts,
            editor,
            side: None,
            side_auto: true,
            toc: Toc::new(),
            shelved: std::collections::VecDeque::new(),
            bar: std::cell::RefCell::new(None),
            carry: Carry::new(),
            ready,
            opened: false,
            menu_open: false,
            title: None,
            saved: true,
            settling: None,
            returning: None,
            toast: None,
            rescue: Rescue::Asking,
            leaving: false,
            room: None,
            resting: None,
            renewing: false,
            departing: false,
            left: false,
            dialog_buttons: Rc::default(),
            kept: false,
            _edited: edited,
        }
    }

    /// 作品を開けたか、開けない理由を出しているか。それまでは、根元が地の色だけの画面を出す。
    pub fn is_shown(&self) -> bool {
        self.opened || self.book.access() == Access::Stopped
    }

    /// 作品の知らせは gpui の外から届くので、画面を借りてから渡す。
    fn from_outside<T: 'static>(
        window: &Window,
        cx: &Context<Self>,
        run: fn(&mut Self, T, &mut Window, &mut Context<Self>),
    ) -> impl Fn(T) + use<T> {
        let (app, window, screen) = (cx.to_async(), window.window_handle(), cx.weak_entity());
        move |value| {
            let ran = app.update(|cx| {
                window.update(cx, |_, window, cx| {
                    screen.update(cx, |screen, cx| run(screen, value, window, cx))
                })
            });
            let _ = ran;
        }
    }

    /// 画面が使っている位置と高さ（`?viewport` の表示用）。全面を使っているときは `None`。
    pub fn room_text(&self) -> Option<String> {
        self.room.map(|room| {
            format!(
                "{} {}",
                f32::from(room.top).round(),
                f32::from(room.height).round()
            )
        })
    }

    /// 閉じると失う文があるか。
    pub fn has_unsaved(&self, cx: &App) -> bool {
        let text = self.is_at_risk() && self.rescue != Rescue::Copied;
        self.opened && !self.leaving && (text || self.unsaved_any_title(cx))
    }

    /// 描けなくなったので、保存の間隔を待たずに、今ある本文と打ちかけの題名を保存へ回す（#357）。
    /// 閉じるとき（`Closing::Leaving`）と同じく、題名の欄に打ちかけの字を入れてから呼ぶ。
    pub fn save_now(&mut self, cx: &mut Context<Self>) {
        if self.flush_titles(cx) {
            self.settle(cx);
            cx.notify();
        }
        self.book.save_now();
    }

    /// 画面にある本文が、端末に残っていないか。
    fn is_at_risk(&self) -> bool {
        let lost = matches!(
            self.book.problem(),
            Some(Problem::Stopped(StorageError::Gone | StorageError::Data(_)))
        );
        lost || !self.book.is_saved()
    }

    // --- 作品の変化 ---

    /// もうすぐ書けなくなるので、打ちかけの文字を入れる。
    fn on_closing(&mut self, reason: Closing, window: &mut Window, cx: &mut Context<Self>) {
        if reason == Closing::HandingOver {
            self.editor
                .update(cx, |editor, cx| editor.take_in(window, cx));
        }
        // ページを離れるか隠すので、場面ごとの位置を端末に残す
        if reason == Closing::Leaving {
            self.keep_place(cx);
            self.book.save_spots();
        }
        // 移せずに戻ることも、隠れただけのこともあるので、欄は閉じない
        if self.flush_titles(cx) {
            self.settle(cx);
            cx.notify();
        }
    }

    /// 本文の字数。
    pub fn text_length(&self, cx: &App) -> usize {
        self.editor.read(cx).text().chars().count()
    }

    fn on_work_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let access = self.book.access();
        if self.book.is_opened() {
            let mode = self.editor.read(cx).mode();
            let next = match access {
                Access::Writing if self.book.scene_locked() => Mode::ReadOnly,
                Access::Writing => Mode::Writable,
                Access::HandingOver => Mode::Waiting,
                Access::ReadOnly if mode != Mode::ReadOnly => Mode::Waiting,
                _ => Mode::ReadOnly,
            };
            let gained = mode != Mode::Writable && next == Mode::Writable;
            // 別のタブが保存したものを、読み直しているかもしれない
            let reading =
                next == Mode::ReadOnly && !matches!(access, Access::Stopped | Access::Writing);
            if !self.opened || gained || reading {
                self.book.find_scene();
            }
            let first = !std::mem::replace(&mut self.opened, true);
            if first {
                crate::mark("opened");
                // 書く権利が取れず、読むだけで開いたことを、?times の表に出す
                if access != Access::Writing {
                    crate::mark("read-only");
                }
            }
            self.editor.update(cx, |editor, cx| {
                if first {
                    editor.open(window, cx);
                } else if gained || reading {
                    editor.refresh(window, cx);
                }
                editor.set_mode(next, window, cx);
            });
            if first {
                // 見えていない所の字も先に頼み、動かした先で四角が出にくいようにする
                self.fonts.prepare(&self.editor.read(cx).text());
            }
            self.returning = (next == Mode::Waiting).then(|| self.give_up_later(window, cx));
            self.sort_title(window, cx);
        }
        if let Some(ready) = self
            .ready
            .take_if(|_| self.opened || access == Access::Stopped)
        {
            // 描いた画面を見せてから、読み込み中の画面を外す
            cx.on_next_frame(window, move |_, window, cx| {
                cx.on_next_frame(window, move |screen, _, _| {
                    let _ = ready.call0(&JsValue::NULL);
                    screen.book.open_shelf();
                });
                cx.notify();
            });
        }
        if self.book.has_written() && !self.kept && self.book.is_saved() {
            self.kept = true;
            platform_web::keep_data();
        }
        self.refresh_toc();
        self.renew(window, cx);
        self.depart(window, cx);
        self.settle(cx);
        cx.notify();
    }

    /// 別のタブが書いているので読むだけ（ロックで読むだけのときは偽）。
    fn reading_other(&self, cx: &App) -> bool {
        self.editor.read(cx).mode() == Mode::ReadOnly && self.book.access() != Access::Writing
    }

    /// 今の場面のロックに合わせて、本文を読むだけにする・戻す。
    pub(crate) fn sync_lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.opened || self.book.access() != Access::Writing {
            return;
        }
        let next = if self.book.scene_locked() {
            Mode::ReadOnly
        } else {
            Mode::Writable
        };
        self.editor
            .update(cx, |editor, cx| editor.set_mode(next, window, cx));
        self.sort_title(window, cx);
        cx.notify();
    }

    /// 書く権利が戻ってこなければ、読むだけにする。
    fn give_up_later(&self, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |screen, cx| {
            cx.background_executor().timer(RETURNING).await;
            screen
                .update_in(cx, |screen, window, cx| {
                    if screen.book.access() == Access::ReadOnly {
                        screen.book.find_scene();
                        screen.editor.update(cx, |editor, cx| {
                            editor.set_mode(Mode::ReadOnly, window, cx);
                            editor.refresh(window, cx);
                        });
                        screen.sort_title(window, cx);
                        screen.renew(window, cx);
                        screen.depart(window, cx);
                        cx.notify();
                    }
                })
                .ok();
        })
    }

    pub(crate) fn settle(&mut self, cx: &mut Context<Self>) {
        if !self.book.is_saved() {
            self.saved = false;
            self.settling = None;
        } else if !self.saved && self.settling.is_none() {
            self.settling = Some(cx.spawn(async move |screen, cx| {
                cx.background_executor().timer(SETTLED).await;
                screen
                    .update(cx, |screen, cx| {
                        screen.settling = None;
                        screen.saved = screen.book.is_saved();
                        cx.notify();
                    })
                    .ok();
            }));
        }
    }

    fn on_editor_event(
        &mut self,
        _: &Entity<EditorView>,
        event: &EditorEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditorEvent::Edited => {
                self.settle(cx);
                cx.notify();
            }
            EditorEvent::CopyFailed => self.toast(
                "コピーできませんでした。本文はそのままです。もう一度お試しください。",
                cx,
            ),
            EditorEvent::PasteFailed { finger: true } => self.toast(
                "貼り付けできませんでした。ブラウザの確認で「ペースト」か「許可」を押してください。",
                cx,
            ),
            EditorEvent::PasteFailed { finger: false } => self.toast(
                "貼り付けできませんでした。Ctrl+V なら貼り付けられます。",
                cx,
            ),
            EditorEvent::NothingToPaste => self.toast("貼り付けられる文字がありません。", cx),
        }
    }

    pub(crate) fn toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let hide = cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(TOAST).await;
            screen
                .update(cx, |screen, cx| {
                    screen.toast = None;
                    cx.notify();
                })
                .ok();
        });
        self.toast = Some((text.into(), hide));
        cx.notify();
    }

    // --- 操作 ---

    /// 画面を、キーボードに隠れていない所に収める。
    ///
    /// キーボードが動いている間は高さが続けて変わる。そのたびに行を折り直さないよう、間を空ける。
    fn follow_keyboard(&mut self, window: &Window, cx: &mut Context<Self>) {
        let room = Room::now(window);
        if room == self.room || self.resting.is_some() {
            return;
        }
        self.room = room;
        self.resting = Some(cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(KEYBOARD_STEP).await;
            let _ = screen.update(cx, |screen, cx| {
                screen.resting = None;
                cx.notify();
            });
        }));
    }

    /// 本文の焦点。
    pub(crate) fn editor_focus(&self, cx: &App) -> gpui::FocusHandle {
        gpui::Focusable::focus_handle(self.editor.read(cx), cx)
    }

    /// 設定の窓を閉じたあと、本文に焦点を戻す。スマホで目次の面が開いているときは、面のままにする。
    pub(crate) fn focus_after_settings(&self, window: &mut Window, cx: &mut App) {
        if self.side.is_some() && ui::is_narrow(window) {
            return;
        }
        self.focus_editor(window, cx);
    }

    pub(crate) fn focus_editor(&self, window: &mut Window, cx: &mut App) {
        let focus = gpui::Focusable::focus_handle(self.editor.read(cx), cx);
        window.focus(&focus, cx);
    }

    fn change_settings(
        &mut self,
        change: impl FnOnce(&mut Settings),
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 本文と見た目への反映は、`observe_global_in` が受ける
        settings::change(cx, change);
    }

    /// 向きと、キーボードに隠れた高さを、本文の部品に伝える。画面が横長になったときも、ここで替わる。
    fn sync_layout(&self, window: &Window, cx: &mut Context<Self>) {
        let whole = window.viewport_size();
        let settings = settings::get(cx);
        let style = settings.style(whole.width > whole.height);
        // スマホで縦書きのときだけ、キーボードに隠れたぶんを、左の引きと右の拡大に分ける
        let split = settings.phone && settings.vertical;
        let hidden = self.room.map(|room| room.hidden).filter(|_| split);
        self.editor.update(cx, |editor, cx| {
            editor.set_style(style, cx);
            editor.set_split(hidden, cx);
            editor.set_keyboard(self.room.is_some(), cx);
        });
    }

    /// 上の帯に出している名前を直す欄を開く。直す相手は、開いたときの帯の節（場面か、場面1つの話）。
    fn edit_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.book.access() != Access::Writing
            || self.editor.read(cx).mode() == Mode::Waiting
            || self.title.is_some()
        {
            return;
        }
        let Some(banner) = self.bar_banner(window) else {
            return;
        };
        let target = banner.target;
        let before = self.book.node_title(target).unwrap_or_default();
        let placeholder = SharedString::from(banner.name);
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder(placeholder);
            input.set_value(before.clone(), window, cx);
            input
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(
            &input,
            window,
            |screen, input, event, window, cx| match event {
                // 変換を確定する Enter では終えない
                InputEvent::PressEnter { .. } if input.read(cx).is_composing() => {}
                InputEvent::PressEnter { .. } => {
                    if screen.finish_title(cx) {
                        screen.focus_editor(window, cx);
                    }
                }
                InputEvent::Blur => {
                    screen.finish_title(cx);
                }
                InputEvent::Change | InputEvent::Focus => {}
            },
        );
        self.title = Some(TitleField {
            input,
            target,
            before,
            confirmed: false,
            _events: events,
        });
        cx.notify();
    }

    /// 帯の名前の欄にある、まだ節に入れていない名前。
    fn unsaved_title(&self, cx: &App) -> Option<String> {
        let field = self.title.as_ref()?;
        let value = field.input.read(cx).value();
        let title = value.trim();
        let now = self.book.node_title(field.target)?;
        (title != now).then(|| title.to_owned())
    }

    /// 帯の名前と、目次の上の作品の題名の窓の、まだ入れていない字があるか。
    pub(crate) fn unsaved_any_title(&self, cx: &App) -> bool {
        self.unsaved_title(cx).is_some() || self.unsaved_work_title(cx).is_some()
    }

    /// 帯の名前を、欄の節に入れる。
    fn write_title(&mut self, title: &str) -> bool {
        let Some(target) = self.title.as_ref().map(|field| field.target) else {
            return true;
        };
        let written = self.book.set_node_title(target, title);
        if written {
            self.refresh_toc();
        }
        written
    }

    /// 欄は閉じずに、打ちかけの名前と作品の題名を入れる。何か入れたら真。
    fn flush_titles(&mut self, cx: &App) -> bool {
        let mut wrote = false;
        if let Some(title) = self.unsaved_title(cx) {
            wrote |= self.write_title(&title);
        }
        wrote | self.flush_work_title(cx)
    }

    /// 欄を閉じて確定する（帯の名前と、作品の題名の窓）。今は書けなければ、残して偽を返す。
    pub(crate) fn finish_titles(&mut self, cx: &mut Context<Self>) -> bool {
        let named = self.finish_title(cx);
        self.finish_work_title(cx) && named
    }

    /// 帯の名前を確定して、欄を閉じる。今は書けなければ、欄を残して偽を返す。
    fn finish_title(&mut self, cx: &mut Context<Self>) -> bool {
        let title = self.unsaved_title(cx);
        let written = title.is_none_or(|title| self.write_title(&title));
        if written {
            self.title = None;
            self.settle(cx);
        } else if let Some(field) = &mut self.title {
            field.confirmed = true;
        }
        cx.notify();
        written
    }

    fn cancel_title(&mut self, cx: &mut Context<Self>) {
        // 途中で入れた名前があれば戻す。書けない間なら、入れた名前のまま残る
        if let Some(field) = self.title.take()
            && self
                .book
                .node_title(field.target)
                .is_some_and(|now| now != field.before)
            && self.book.set_node_title(field.target, &field.before)
        {
            self.refresh_toc();
            self.settle(cx);
        }
        cx.notify();
    }

    /// 書けるかどうかが変わったので、開いたままの題名の欄を片付ける。
    fn sort_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sort_work_title(cx);
        let Some(field) = &self.title else {
            return;
        };
        let done = match self.editor.read(cx).mode() {
            Mode::Writable => field.confirmed,
            Mode::Waiting => false,
            Mode::ReadOnly if self.book.access() == Access::Writing => field.confirmed,
            Mode::ReadOnly => self.unsaved_title(cx).is_none(),
        };
        let focus = gpui::Focusable::focus_handle(field.input.read(cx), cx);
        let focused = focus.is_focused(window);
        if done && self.finish_title(cx) && focused {
            self.focus_editor(window, cx);
        }
    }

    fn copy_all(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text();
        let written = cx.write_to_clipboard_async(ClipboardItem::new_string(text));
        cx.spawn(async move |screen, cx| {
            let copied = written.await.is_ok();
            screen
                .update(cx, |screen, cx| {
                    screen.rescue = if copied {
                        Rescue::Copied
                    } else {
                        Rescue::CopyFailed
                    };
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    /// 新しい版を開くと決めていれば、書いたものを保存し、済んだら開き直す。
    ///
    /// 保存できないなど、ほかに知らせることができたら、開き直すのをやめる。
    fn renew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.renewing {
            return;
        }
        if self.book.access() == Access::Stopped || self.urgent_notice(cx).is_some() {
            self.renewing = false;
            return cx.notify();
        }
        // 編集を移す途中の文字は、移るか戻るかが決まるまで保存できない
        if self.editor.read(cx).mode() == Mode::Waiting {
            return;
        }
        self.editor
            .update(cx, |editor, cx| editor.take_in(window, cx));
        if self.finish_titles(cx) && self.book.is_saved() {
            self.renewing = false;
            Self::reload(cx);
        } else {
            self.book.save_now();
        }
    }

    /// 本棚へ戻るために、作品を手放す前の始末を始める。
    ///
    /// 変換の途中の文字と題名を入れ、保存が済むまで待つ。待つ間も画面は残り、打った字は受ける。
    /// 済んだら [`ScreenEvent::Left`]、保存できないなど、残ったほうがよいときは [`ScreenEvent::Stayed`] を渡す。
    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 「開き直す」と続けて押したときは、あとに押したほうだけが動く
        self.renewing = false;
        self.departing = true;
        self.left = false;
        self.depart(window, cx);
        cx.notify();
    }

    /// 閉じる流れをやめる。最後に頼まれた場所が、この作品だったとき。
    pub fn stay(&mut self, cx: &mut Context<Self>) {
        self.departing = false;
        self.left = false;
        cx.notify();
    }

    /// 手放してよいか。渡した後に打った字や、変換の途中の字があれば偽。
    pub fn can_release(&self, cx: &App) -> bool {
        if self.book.access() == Access::Stopped {
            return true;
        }
        let composing = self.editor.read(cx).is_composing();
        !composing && self.book.is_saved() && !self.unsaved_any_title(cx)
    }

    /// 閉じる流れを進める。`renew` と同じ順で、変換の途中の字を入れ、題名を確定し、保存し、済むのを待つ。
    fn depart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.departing {
            return;
        }
        let stopped = self.book.access() == Access::Stopped;
        let failed = matches!(self.book.problem(), Some(Problem::Save(_)));
        let reading = self.reading_other(cx) && !stopped;
        // 書けない題名を抱えたまま手放さない。止まって文を失いかけているときも、窓で知らせる
        let held = reading && self.unsaved_any_title(cx);
        if (stopped && self.opened && self.is_at_risk()) || failed || held {
            self.departing = false;
            cx.emit(ScreenEvent::Stayed);
            return cx.notify();
        }
        if !stopped {
            // 編集を移す途中の文字は、移るか戻るかが決まるまで保存できない
            if self.editor.read(cx).mode() == Mode::Waiting {
                return;
            }
            self.editor
                .update(cx, |editor, cx| editor.take_in(window, cx));
            if !self.finish_titles(cx) {
                return;
            }
            if !self.book.is_saved() {
                return self.book.save_now();
            }
        }
        self.departing = false;
        self.left = true;
        self.book.mirror_now();
        cx.emit(ScreenEvent::Left);
    }

    fn reload(cx: &mut Context<Self>) {
        // 離れる前の確認がこの中で呼ばれても画面を見られるよう、gpui から出てから開き直す
        cx.spawn(async move |_, _| {
            if let Some(window) = web_sys::window() {
                let _ = window.location().reload();
            }
        })
        .detach();
    }

    // --- 描く ---

    fn render_title(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(TitleField { input, .. }) = &self.title {
            return div()
                .id("title-field")
                .flex_1()
                .max_w(px(360.))
                .on_key_down(cx.listener(|screen, event: &KeyDownEvent, window, cx| {
                    match event.keystroke.key.as_str() {
                        // 確定の Enter を、そのまま本文の改行にしない
                        "enter" => cx.stop_propagation(),
                        "escape" => {
                            cx.stop_propagation();
                            screen.cancel_title(cx);
                            screen.focus_editor(window, cx);
                        }
                        _ => {}
                    }
                }))
                .child(ui::field(input, window, cx).text_size(ui::TITLE))
                .into_any_element();
        }
        let banner = self.bar_banner(window);
        *self.bar.borrow_mut() = banner.clone();
        let (text, lead) =
            banner.map_or((String::new(), None), |banner| (banner.name, banner.lead));
        let button = ui::button("title", window, cx)
            .flex_shrink(1.)
            // 題名が短くても、7字ぶんの幅は空ける。帯のほかの部品に押されて、押せない細さにならない
            .min_w(ui::TITLE * 7. + px(16.))
            .justify_start()
            .px(px(8.));
        let button = button.child(
            gpui::canvas(
                |bounds, _, _| {
                    TITLE_BOUNDS.set([
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                    ]);
                },
                |_, (), _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
        ui::hinted(button, "題名を直す", fingers(window))
            .on_click(cx.listener(|screen, _, window, cx| screen.edit_title(window, cx)))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .font_family(ui::title_font(ui::look(cx).kind, &text))
                    .text_size(ui::TITLE)
                    // 狭くなったら、話の名前から先に切る
                    .when_some(lead, |this, lead| {
                        this.child(
                            div()
                                .min_w_0()
                                .flex_shrink(3.)
                                .truncate()
                                .text_color(ui::palette(cx).muted)
                                .child(format!("{lead}　")),
                        )
                    })
                    .child(div().min_w_0().flex_shrink(1.).truncate().child(text)),
            )
            .into_any_element()
    }

    /// 上の帯に出す名前。今の場面の目次の行から決める。
    fn bar_banner(&self, window: &Window) -> Option<app::Banner> {
        let scene = self.book.scene_node()?;
        app::banner(&self.toc.lines, scene, !ui::is_narrow(window))
    }

    fn status(&self, cx: &App) -> Option<(&'static str, bool)> {
        if !self.opened {
            return None;
        }
        Some(match (self.editor.read(cx).mode(), self.book.problem()) {
            (_, Some(Problem::Save(_) | Problem::Stopped(_))) => ("保存できていません", true),
            (Mode::ReadOnly, _) => ("読むだけ", false),
            _ if self.saved => ("保存済み", false),
            _ => ("保存しています", false),
        })
    }

    fn render_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = ui::palette(cx).clone();
        let wide = !ui::is_narrow(window);
        let editor = self.editor.read(cx);
        let count = format!("{}字", with_commas(editor.character_count()));
        let (can_undo, can_redo) = (editor.can_undo(), editor.can_redo());
        // 狭い画面で題名を直す間は、欄に場所をゆずる
        let roomy = wide || self.title.is_none();
        let status = self.status(cx).filter(|_| roomy);
        let undo = ui::hinted(
            ui::button("undo", window, cx)
                .disabled(!can_undo)
                .when(!wide, |this| this.px(px(12.))),
            "元に戻す（Ctrl+Z）",
            fingers(window),
        )
        .on_click(cx.listener(|screen, _, window, cx| {
            screen
                .editor
                .update(cx, |editor, cx| editor.undo(window, cx));
            screen.focus_editor(window, cx);
        }))
        .child(Icon::Undo.shown(ui::ink(false, cx), 16., cx))
        .when(wide, |this| this.child("元に戻す"));
        let redo = ui::hinted(
            ui::button("redo", window, cx)
                .disabled(!can_redo)
                .when(!wide, |this| this.px(px(12.))),
            "やり直す（Ctrl+Y）",
            fingers(window),
        )
        .on_click(cx.listener(|screen, _, window, cx| {
            screen
                .editor
                .update(cx, |editor, cx| editor.redo(window, cx));
            screen.focus_editor(window, cx);
        }))
        .child(Icon::Redo.shown(ui::ink(false, cx), 16., cx))
        .when(wide, |this| this.child("やり直す"));
        // 狭い画面には左の帯が無いので、題名の左に「目次」を置く（広い画面は、根元が帯に置く）
        let shelf = (!wide).then(|| self.render_toc_button(window, cx));
        if wide {
            self.toc.opener.set(Bounds::default());
        }
        div()
            .flex_none()
            .h(px(48.))
            .flex()
            .items_center()
            .when(wide, |this| this.gap(px(4.)))
            .pl(px(8.))
            .pr(px(12.))
            .border_b_1()
            .border_color(colors.line)
            .children(shelf)
            .child(self.render_title(window, cx))
            .when(roomy, |this| this.child(div().flex_1()))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(12.))
                    .mx(px(if wide { 10. } else { 4. }))
                    .text_color(colors.muted)
                    .when(wide, |this| this.child(count))
                    .when_some(status, |this, (text, bad)| {
                        let state = match (bad, text) {
                            (true, _) => ui::State::Bad,
                            (false, "保存しています") => ui::State::Busy,
                            _ => ui::State::Idle,
                        };
                        if !wide {
                            // 狭い画面は、題名に場所をゆずり、札は印だけにする
                            return this.child(ui::lamp("saved", state, cx));
                        }
                        // 保存のたびに題名と字数が動かないよう、「保存しています」の幅を空けておく
                        this.child(
                            div()
                                .min_w(ui::TEXT * 7.)
                                .child(ui::status("saved", text, state, cx)),
                        )
                    }),
            )
            .when(roomy, |this| this.child(undo).child(redo))
            .child(self.render_view_menu(window, cx))
    }

    /// 狭い画面の、目次を開くボタン。
    fn render_toc_button(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let bounds = self.toc.opener.clone();
        ui::button("to-toc", window, cx)
            // 題名の左に、決まった幅で置く（試験が、題名の押す所をここから数える）
            .w(px(56.))
            .justify_center()
            .px(px(8.))
            // 押しても、本文から焦点を取らない。保存を待つ間も、打った字を受けられる
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|screen, _, window, cx| screen.toggle_toc(window, cx)))
            .child(
                canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child("目次")
            .into_any_element()
    }

    fn render_view_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let trigger = ui::button("view", window, cx)
            .when(ui::is_narrow(window), |this| this.px(px(12.)))
            // 開いているときに押すと、メニューが閉じて本文に焦点が戻る。そのあとで、このボタンが焦点を取り返さないようにする
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(Icon::View.shown(ui::ink(false, cx), 16., cx))
            .child("表示");
        let screen = cx.weak_entity();
        let opened = screen.clone();
        let settings = settings::get(cx);
        let more_spot = self.more_spot.clone();
        let view_spots = self.view_spots.clone();
        if !self.menu_open {
            more_spot.set(Bounds::default());
            view_spots
                .borrow()
                .values()
                .for_each(|at| at.set(Bounds::default()));
        }
        ui::Popover::new("view-menu")
            .anchor(gpui::Anchor::TopRight)
            .offset(px(4.))
            .open(self.menu_open)
            .on_open_change(move |open, window, cx| {
                let open = *open;
                let changed = opened.update(cx, |screen, cx| {
                    screen.menu_open = open;
                    cx.notify();
                    if !open {
                        screen.focus_editor(window, cx);
                    }
                });
                let _ = changed;
            })
            .trigger(trigger)
            .content(move |_, window, cx| {
                let choose = |change: fn(&mut Settings, u8)| {
                    let screen = screen.clone();
                    move |value: u8, window: &mut Window, cx: &mut App| {
                        let _ = screen.update(cx, |screen, cx| {
                            screen.change_settings(|settings| change(settings, value), window, cx);
                        });
                    }
                };
                let spots = |id: &'static str, values: Vec<u8>| {
                    let cells = view_spots.clone();
                    move |index: usize| {
                        let key = format!("view:{id}:{}", values[index]);
                        let cell = cells.borrow_mut().entry(key).or_default().clone();
                        Some(crate::sheet::measured(cell))
                    }
                };
                let direction = ui::segments_spotted(
                    "direction",
                    &[(1, "縦書き"), (0, "横書き")],
                    u8::from(settings.vertical),
                    choose(|settings, value| settings.vertical = value == 1),
                    spots("direction", vec![1, 0]),
                    window,
                    cx,
                );
                let size = ui::segments_spotted(
                    "size",
                    &SIZES,
                    settings.size,
                    choose(|settings, value| settings.size = value),
                    spots("size", SIZES.iter().map(|(size, _)| *size).collect()),
                    window,
                    cx,
                );
                let theme = ui::segments_spotted(
                    "theme",
                    &settings::THEMES,
                    settings::theme_value(settings.theme),
                    choose(|settings, value| settings.theme = settings::theme_of(value)),
                    spots(
                        "theme",
                        settings::THEMES.iter().map(|(value, _)| *value).collect(),
                    ),
                    window,
                    cx,
                );
                let muted = ui::palette(cx).muted;
                let group = |label: &'static str, choices: AnyElement| {
                    div()
                        .child(div().mb(px(4.)).text_color(muted).child(label))
                        .child(choices)
                };
                ui::menu(cx)
                    .w(px(270.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(group("書き方", direction.into_any_element()))
                    .child(group("文字の大きさ", size.into_any_element()))
                    .child(group("明るさ", theme.into_any_element()))
                    .child({
                        let screen = screen.clone();
                        ui::button("view-more", window, cx)
                            .on_click(move |_, _, cx| {
                                let _ = screen.update(cx, |screen, cx| {
                                    screen.menu_open = false;
                                    cx.emit(ScreenEvent::OpenSettings);
                                    cx.notify();
                                });
                            })
                            .child(crate::sheet::measured(more_spot.clone()))
                            .child("ほかの設定 ›")
                    })
            })
    }

    /// 保存と編集の移動の知らせ。新しい版の案内より先に出す。
    fn urgent_notice(&self, cx: &App) -> Option<&'static str> {
        if !self.opened || self.book.access() == Access::Stopped {
            return None;
        }
        let problem = self.book.problem();
        let message = problem.as_ref().and_then(messages::notice);
        let reading = self.reading_other(cx);
        let locked = self.editor.read(cx).mode() == Mode::ReadOnly && !reading;
        message
            .or(reading.then(|| {
                if self.unsaved_any_title(cx) {
                    "別のタブで開いているので、題名を保存できていません。「このタブで書く」を押すと保存します。"
                } else {
                    "別のタブで開いているので、ここでは読むだけです。"
                }
            }))
            .or(locked.then_some(messages::LOCKED))
    }

    fn notice(&self, cx: &App) -> Option<&'static str> {
        let working = self.opened && self.book.access() != Access::Stopped;
        let outdated = working && self.fonts.is_outdated();
        let renewal = outdated.then_some(messages::NEW_VERSION);
        self.urgent_notice(cx).or(renewal)
    }

    fn render_notice(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let text = self.notice(cx)?;
        let renew = self.urgent_notice(cx).is_none().then(|| {
            ui::outlined("renew", window, cx)
                .disabled(self.renewing)
                .on_click(cx.listener(|screen, _, window, cx| {
                    // 「本棚へ」と続けて押したときは、あとに押したほうだけが動く
                    if std::mem::take(&mut screen.departing) {
                        cx.emit(ScreenEvent::Stayed);
                    }
                    screen.renewing = true;
                    screen.renew(window, cx);
                    cx.notify();
                }))
                .child("開き直す")
        });
        let reading = self.reading_other(cx);
        let moving = self.book.access() == Access::TakingOver;
        let take = reading.then(|| {
            ui::outlined("take-over", window, cx)
                .disabled(moving)
                .on_click(cx.listener(|screen, _, window, cx| {
                    screen.book.take_over();
                    screen.finish_titles(cx);
                    screen.focus_editor(window, cx);
                    cx.notify();
                }))
                .child("このタブで書く")
        });
        let notice = ui::notice(text, cx).children(take).children(renew);
        Some(notice.into_any_element())
    }

    /// 今出す窓。作品を開いたことがなければ、開けない理由を出す。
    fn dialog(&self) -> Option<Dialog> {
        let Some(Problem::Stopped(error)) = self.book.problem() else {
            return None;
        };
        // 開けなかった作品は、閉じても失うものが無いので、本棚へ戻れる
        let plain = |(title, text)| Dialog {
            title,
            text,
            note: None,
            buttons: if self.opened {
                &[Answer::Reopen]
            } else {
                &[Answer::Reopen, Answer::Shelf]
            },
        };
        Some(if !self.opened {
            plain(messages::cannot_open(&error))
        } else if !self.is_at_risk() {
            plain((
                "画面が止まりました",
                "開き直すと、最後に保存した所から続けられます。止まる直前の数秒に書いた文章は、残っていないことがあります。",
            ))
        } else if self.rescue == Rescue::Confirming {
            Dialog {
                title: "コピーせずに開き直しますか",
                text: "まだ保存できていない文章は消えます。元に戻せません。",
                note: None,
                // 続けて Enter を押しても文を捨てないよう、「開き直す」のあった所に「戻る」を置く
                buttons: &[Answer::Discard, Answer::Back],
            }
        } else {
            Dialog {
                title: "保存できなくなりました",
                text: match self.rescue {
                    Rescue::Copied => {
                        "全文をコピーしました。メモ帳などに貼り付けてから、開き直してください。"
                    }
                    _ => {
                        "最後のほうに書いた文章が、まだ保存できていません。文章をコピーしてから、開き直してください。"
                    }
                },
                note: (self.rescue == Rescue::CopyFailed)
                    .then_some("コピーできませんでした。もう一度お試しください。"),
                buttons: match self.rescue {
                    Rescue::Copied => &[Answer::Copy, Answer::Reopen],
                    _ => &[Answer::Copy, Answer::Ask],
                },
            }
        })
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        match answer {
            Answer::Copy => return self.copy_all(cx),
            Answer::Shelf => return cx.emit(ScreenEvent::ToShelf),
            Answer::Back => self.rescue = Rescue::Asking,
            Answer::Ask => self.rescue = Rescue::Confirming,
            Answer::Reopen | Answer::Discard => {
                self.leaving = true;
                Self::reload(cx);
            }
        }
        cx.notify();
    }

    fn render_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.dialog()?;
        // 中身が替わっても、キーで選んでいる所が外れないよう、場所で名前を付ける
        let ids = ["dialog-first", "dialog-second"];
        self.dialog_buttons
            .borrow_mut()
            .resize(dialog.buttons.len(), Bounds::default());
        let buttons =
            ids.into_iter()
                .zip(dialog.buttons)
                .enumerate()
                .map(|(index, (id, &answer))| {
                    let (label, main) = match answer {
                        Answer::Copy => ("全文をコピー", false),
                        Answer::Discard => ("コピーせずに開き直す", false),
                        Answer::Ask | Answer::Reopen => ("開き直す", true),
                        Answer::Back => ("戻る", true),
                        Answer::Shelf => ("本棚へ", false),
                    };
                    let button = if main {
                        ui::filled(id, window, cx)
                    } else {
                        ui::outlined(id, window, cx)
                    };
                    let spots = self.dialog_buttons.clone();
                    button
                        .on_click(cx.listener(move |screen, _, _, cx| screen.answer(answer, cx)))
                        .child(
                            canvas(
                                move |at, _, _| {
                                    if let Some(spot) = spots.borrow_mut().get_mut(index) {
                                        *spot = at;
                                    }
                                },
                                |_, (), _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        )
                        .child(label)
                        .into_any_element()
                });
        let buttons = buttons.collect();
        let note = dialog.note.map(SharedString::from);
        Some(ui::dialog(dialog.title, dialog.text, note, buttons, cx).into_any_element())
    }

    // --- 試験のための口 ---

    pub fn font(&self) -> &'static [u8] {
        self.fonts.core()
    }

    pub fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text()
    }

    pub fn probe(&self, cx: &App, set: &dyn Fn(&str, JsValue)) {
        let editor = self.editor.read(cx);
        let probe = editor.probe();
        set("access", format!("{:?}", self.book.access()).into());
        set("mode", format!("{:?}", editor.mode()).into());
        set("saved", self.book.is_saved().into());
        set("canUndo", editor.can_undo().into());
        set("status", self.status(cx).map(|(text, _)| text).into());
        set("title", self.book.title().into());
        let bar = self.bar.borrow();
        set("barName", bar.as_ref().map(|bar| bar.name.as_str()).into());
        set(
            "barLead",
            bar.as_ref()
                .and_then(|bar| bar.lead.as_deref())
                .map_or(JsValue::NULL, JsValue::from),
        );
        let field = self.title.as_ref();
        let field = field.map(|field| field.input.read(cx).value().to_string());
        set("titleField", field.into());
        // 目次の「題名を変える」の窓に、打ってある題名
        let work = (self.toc.work.as_ref())
            .map(|work| work.rename.value(cx))
            .or_else(|| self.toc.pending_work());
        set("workField", work.into());
        let [x, y, width, height] = TITLE_BOUNDS.get();
        set("titleX", f64::from(x).into());
        set("titleY", f64::from(y).into());
        set("titleW", f64::from(width).into());
        set("titleH", f64::from(height).into());
        set("count", (editor.character_count() as f64).into());
        set("vertical", editor.style().vertical.into());
        set("phone", settings::get(cx).phone.into());
        let spots = js_sys::Object::new();
        for (key, cell) in self.view_spots.borrow().iter() {
            let at = cell.get();
            if at.size.width > px(0.) {
                let part = js_sys::Object::new();
                let _ = js_sys::Reflect::set(&part, &"x".into(), &f32::from(at.center().x).into());
                let _ = js_sys::Reflect::set(&part, &"y".into(), &f32::from(at.center().y).into());
                let _ = js_sys::Reflect::set(&spots, &key.as_str().into(), &part);
            }
        }
        set("viewSpots", spots.into());
        let more = self.more_spot.get();
        if more.size.width > px(0.) {
            set("viewMoreX", f32::from(more.center().x).into());
            set("viewMoreY", f32::from(more.center().y).into());
        }
        set("size", settings::get(cx).size.into());
        if let Some(room) = self.room {
            set("roomTop", f32::from(room.top).into());
            set("roomHeight", f32::from(room.height).into());
        }
        set("dark", ui::palette(cx).dark.into());
        set("theme", settings::get(cx).theme.id().into());
        set("departing", self.departing.into());
        set("name", self.book.name().into());
        self.probe_side(set);
        let spots = js_sys::Array::new();
        if self.dialog().is_some() {
            for at in self.dialog_buttons.borrow().iter() {
                let spot = js_sys::Array::of2(
                    &f32::from(at.center().x).into(),
                    &f32::from(at.center().y).into(),
                );
                spots.push(&spot);
            }
        }
        set("dialogButtons", spots.into());
        let toast = self.toast.as_ref().map(|(text, _)| text.to_string());
        set("toast", toast.into());
        set("notice", self.notice(cx).into());
        let dialog = self.dialog();
        set("dialog", dialog.as_ref().map(|dialog| dialog.title).into());
        set("note", dialog.and_then(|dialog| dialog.note).into());
        set("marks", editor.probe_marks().join("、").into());
        set("handleMs", probe.handle.into());
        set("editMs", probe.edit.into());
        set("paintMs", probe.paint.into());
        set("scrollMs", probe.scroll.into());
        set("fitMs", probe.fit.into());
        set("paints", probe.paints.into());
        set("glyphs", (probe.glyphs as f64).into());
        set("notdef", (probe.notdef as f64).into());
        set("layout", format!("{:016x}", probe.layout).into());
        editor.probe_positions(&mut |key, value| set(key, value.into()));
    }
}

/// 指で使う画面か。画面の幅では決めない（iPad があるため）。
///
/// gpui が覚えている「最後の入力」は、指で押したあとにブラウザが送るマウスの出来事で、すぐ書き換わる。
/// 描き直しが間に合わないうちに長押しが始まると、説明が出て、押したことにならない（#180）。
/// ブラウザの `(hover: none)`（マウスを乗せられない端末）なら、入力の順に関わらず決まる。
fn fingers(window: &Window) -> bool {
    let hoverless = web_sys::window()
        .and_then(|window| window.match_media("(hover: none)").ok().flatten())
        .is_some_and(|query| query.matches());
    hoverless || window.last_input_was_touch()
}

pub(crate) fn with_commas(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

impl Render for Screen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = ui::palette(cx).clone();
        let toast = self.toast.as_ref().map(|(text, _)| text.clone());
        self.follow_keyboard(window, cx);
        self.sync_layout(window, cx);
        self.open_side_when_wide(window);
        let side = self.render_side(window, cx);
        let (wide_side, narrow_side) = if ui::is_narrow(window) {
            (None, side)
        } else {
            (side, None)
        };
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(self.render_bar(window, cx))
            .children(self.render_notice(window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(self.editor.clone()),
            );
        let screen = div()
            .absolute()
            .top(self.room.map_or(px(0.), |room| room.top))
            .w_full()
            .map(|this| match self.room {
                Some(room) => this.h(room.height),
                None => this.h_full(),
            })
            .flex()
            .text_color(colors.text)
            .font_family(ui::font(cx))
            .font_weight(FontWeight::NORMAL)
            .text_size(ui::TEXT)
            .on_action(cx.listener(|screen, _: &Save, _, _| screen.book.save_now()))
            // 目次の行をつかんでいる間の Esc は、フォーカスのある本文より先に取る
            .capture_key_down(cx.listener(|screen, event: &KeyDownEvent, _, cx| {
                if screen.grab_key(event, cx) {
                    cx.stop_propagation();
                }
            }))
            // 面を閉じる前から続く連打の押しは、本文に届けない
            .capture_any_mouse_down(cx.listener(|screen, event: &MouseDownEvent, _, cx| {
                if !screen.carry.accepts(event.click_count) {
                    cx.stop_propagation();
                }
            }))
            .children(wide_side)
            .child(main)
            .children(narrow_side)
            .when_some(toast, |this, text| {
                this.child(
                    div()
                        .absolute()
                        // 狭い画面で面が開いている間は、下の「＋話」などの欄を隠さない
                        .bottom(px(if self.side.is_some() && ui::is_narrow(window) {
                            72.
                        } else {
                            20.
                        }))
                        .left_0()
                        .w_full()
                        .px(px(16.))
                        .flex()
                        .justify_center()
                        .child(ui::toast(text, cx)),
                )
            })
            .children(self.render_row_sheets(window, cx))
            .children(self.render_dialog(window, cx));
        div().size_full().bg(colors.background).child(screen)
    }
}
