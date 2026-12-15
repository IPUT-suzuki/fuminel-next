//! 書く画面。上の帯、知らせ、本文、窓を並べ、作品の状態の変化を映す。

use std::time::Duration;

use app::{Access, Problem, StorageError};
use editor_view::{EditorEvent, EditorView, Mode};
use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    actions, div, prelude::FluentBuilder as _, px,
};
use js_sys::Function;
use ui::{Icon, InputEvent, InputState};
use wasm_bindgen::JsValue;

use crate::{
    book::Book,
    messages,
    settings::{SIZES, Settings},
};

actions!(screen, [Save]);

pub fn key_bindings() -> Vec<KeyBinding> {
    // ブラウザの「ページを保存」を出さずに、すぐ保存する
    vec![
        KeyBinding::new("ctrl-s", Save, None),
        KeyBinding::new("cmd-s", Save, None),
    ]
}

const UNTITLED: &str = "無題の作品";

/// 打ち続けている間は「保存しています」のままにして、ちらつかせない。
const SETTLED: Duration = Duration::from_millis(400);
/// 編集を渡した相手がすぐ閉じると、書く権利が戻ってくる。それを待つ時間。
const RETURNING: Duration = Duration::from_millis(800);
const TOAST: Duration = Duration::from_secs(6);

/// 保存できなくなったときの窓で、押したこと。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rescue {
    Asking,
    CopyFailed,
    Copied,
    /// コピーする前に「開き直す」を押した
    Confirming,
}

pub struct Screen {
    book: Book,
    editor: Entity<EditorView>,
    settings: Settings,
    /// 作品を開けるか、開けないと分かったら1度だけ呼ぶ
    ready: Option<Function>,
    opened: bool,
    menu_open: bool,
    title: Option<(Entity<InputState>, Subscription)>,
    /// 画面に「保存済み」と出しているか
    saved: bool,
    settling: Option<Task<()>>,
    returning: Option<Task<()>>,
    toast: Option<(SharedString, Task<()>)>,
    rescue: Rescue,
    /// ここで書いたことがある
    written: bool,
    /// ブラウザに、データを消さないよう頼んだ
    kept: bool,
    _edited: Subscription,
}

impl Screen {
    pub fn new(
        font: Vec<u8>,
        ready: Function,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = Settings::load();
        ui::set_dark(settings.dark, cx);
        let callback =
            |window: &mut Window,
             cx: &mut Context<Self>,
             run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                let (app, window, screen) =
                    (cx.to_async(), window.window_handle(), cx.weak_entity());
                // 作品の知らせは gpui の外から届く
                move || {
                    let ran = app.update(|cx| {
                        window.update(cx, |_, window, cx| {
                            screen.update(cx, |screen, cx| run(screen, window, cx))
                        })
                    });
                    let _ = ran;
                }
            };
        let changed = callback(window, cx, Self::on_work_changed);
        let asked = callback(window, cx, |screen, window, cx| {
            screen
                .editor
                .update(cx, |editor, cx| editor.confirm(window, cx));
        });
        let book = Book::open(changed, asked);
        let manuscript = book.clone();
        let editor = cx.new(|cx| EditorView::new(font, manuscript, settings.style(), cx));
        let edited = cx.subscribe_in(&editor, window, Self::on_editor_event);
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        // 保存の機能が無いブラウザでは、開く前に分かる
        cx.on_next_frame(window, Self::on_work_changed);
        Self {
            book,
            editor,
            settings,
            ready: Some(ready),
            opened: false,
            menu_open: false,
            title: None,
            saved: true,
            settling: None,
            returning: None,
            toast: None,
            rescue: Rescue::Asking,
            written: false,
            kept: false,
            _edited: edited,
        }
    }

    pub fn has_unsaved(&self) -> bool {
        !self.book.is_saved() && self.rescue == Rescue::Asking
    }

    // --- 作品の変化 ---

    fn on_work_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let access = self.book.access();
        if self.book.is_opened() {
            let mode = self.editor.read(cx).mode();
            let next = match access {
                Access::Writing => Mode::Writable,
                Access::HandingOver => Mode::Waiting,
                Access::ReadOnly if mode != Mode::ReadOnly => Mode::Waiting,
                _ => Mode::ReadOnly,
            };
            if !self.opened || (mode != Mode::Writable && next == Mode::Writable) {
                self.book.find_scene();
            }
            let first = !std::mem::replace(&mut self.opened, true);
            self.editor.update(cx, |editor, cx| {
                if first {
                    editor.open(cx);
                } else if mode != next && next == Mode::Writable {
                    editor.refresh(cx);
                }
                editor.set_mode(next, window, cx);
            });
            self.returning = (next == Mode::Waiting).then(|| self.give_up_later(window, cx));
        }
        if let Some(ready) = self
            .ready
            .take_if(|_| self.opened || access == Access::Stopped)
        {
            // 描いた画面を見せてから、読み込み中の画面を外す
            cx.on_next_frame(window, move |_, window, cx| {
                cx.on_next_frame(window, move |_, _, _| {
                    let _ = ready.call0(&JsValue::NULL);
                });
                cx.notify();
            });
        }
        if self.written && !self.kept && self.book.is_saved() {
            self.kept = true;
            platform_web::keep_data();
        }
        self.settle(cx);
        cx.notify();
    }

    /// 書く権利が戻ってこなければ、読むだけにする。
    fn give_up_later(&self, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |screen, cx| {
            cx.background_executor().timer(RETURNING).await;
            screen
                .update_in(cx, |screen, window, cx| {
                    if screen.book.access() == Access::ReadOnly {
                        screen.editor.update(cx, |editor, cx| {
                            editor.set_mode(Mode::ReadOnly, window, cx);
                        });
                        cx.notify();
                    }
                })
                .ok();
        })
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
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
                self.written |= !self.book.is_saved();
                self.settle(cx);
                cx.notify();
            }
            EditorEvent::CopyFailed => self.toast(
                "コピーできませんでした。本文はそのままです。もう一度お試しください。",
                cx,
            ),
        }
    }

    fn toast(&mut self, text: &'static str, cx: &mut Context<Self>) {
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

    fn focus_editor(&self, window: &mut Window, cx: &mut App) {
        let focus = gpui::Focusable::focus_handle(self.editor.read(cx), cx);
        window.focus(&focus, cx);
    }

    fn change_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        change(&mut self.settings);
        self.settings.save();
        if ui::palette(cx).dark != self.settings.dark {
            ui::set_dark(self.settings.dark, cx);
        }
        let style = self.settings.style();
        self.editor
            .update(cx, |editor, cx| editor.set_style(style, cx));
        cx.notify();
    }

    fn edit_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.read(cx).mode() != Mode::Writable || self.title.is_some() {
            return;
        }
        let title = self.book.title();
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder(UNTITLED);
            input.set_value(title, window, cx);
            input
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(&input, window, |screen, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => {
                screen.finish_title(true, cx);
                screen.focus_editor(window, cx);
            }
            InputEvent::Blur => screen.finish_title(true, cx),
            InputEvent::Change | InputEvent::Focus => {}
        });
        self.title = Some((input, events));
        cx.notify();
    }

    fn finish_title(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some((input, _)) = self.title.take() else {
            return;
        };
        let title = input.read(cx).value().trim().to_owned();
        if keep && title != self.book.title() {
            self.book.set_title(title);
            self.written = true;
            self.settle(cx);
        }
        cx.notify();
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

    fn reopen(&mut self, cx: &mut Context<Self>) {
        let loses = !self.book.is_saved();
        if loses && !matches!(self.rescue, Rescue::Copied | Rescue::Confirming) {
            self.rescue = Rescue::Confirming;
            cx.notify();
            return;
        }
        self.rescue = Rescue::Copied;
        if let Some(window) = web_sys::window() {
            let _ = window.location().reload();
        }
    }

    // --- 描く ---

    fn render_title(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some((input, _)) = &self.title {
            return div()
                .id("title-field")
                .flex_1()
                .min_w(px(80.))
                .max_w(px(360.))
                .on_key_down(cx.listener(|screen, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        screen.finish_title(false, cx);
                        screen.focus_editor(window, cx);
                    }
                }))
                .child(ui::field(input, window, cx))
                .into_any_element();
        }
        let title = self.book.title();
        let text = if title.is_empty() {
            UNTITLED.to_owned()
        } else {
            title
        };
        ui::button("title", window, cx)
            .flex_shrink(1.)
            .min_w_0()
            .px(px(8.))
            .tooltip(ui::hint("題名を直す"))
            .on_click(cx.listener(|screen, _, window, cx| screen.edit_title(window, cx)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(ui::BODY)
                    .text_size(ui::TITLE)
                    .child(text),
            )
            .into_any_element()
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
        let status = self.status(cx);
        let undo = ui::button("undo", window, cx)
            .disabled(!can_undo)
            .tooltip(ui::hint("元に戻す（Ctrl+Z）"))
            .on_click(cx.listener(|screen, _, window, cx| {
                screen
                    .editor
                    .update(cx, |editor, cx| editor.undo(window, cx));
                screen.focus_editor(window, cx);
            }))
            .child(Icon::Undo.draw(colors.text))
            .when(wide, |this| this.child("元に戻す"));
        let redo = ui::button("redo", window, cx)
            .disabled(!can_redo)
            .tooltip(ui::hint("やり直す（Ctrl+Y）"))
            .on_click(cx.listener(|screen, _, window, cx| {
                screen
                    .editor
                    .update(cx, |editor, cx| editor.redo(window, cx));
                screen.focus_editor(window, cx);
            }))
            .child(Icon::Redo.draw(colors.text))
            .when(wide, |this| this.child("やり直す"));
        div()
            .flex_none()
            .h(px(48.))
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(8.))
            .pr(px(12.))
            .border_b_1()
            .border_color(colors.line)
            .child(self.render_title(window, cx))
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(12.))
                    .mx(px(10.))
                    .text_color(colors.muted)
                    .when(wide, |this| this.child(count))
                    .when_some(status, |this, (text, bad)| {
                        this.child(
                            div()
                                .when(bad, |this| this.text_color(colors.danger))
                                .child(text),
                        )
                    }),
            )
            .child(undo)
            .child(redo)
            .child(self.render_view_menu(window, cx))
    }

    fn render_view_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let color = ui::palette(cx).text;
        let trigger = ui::button("view", window, cx)
            .child(Icon::View.draw(color))
            .child("表示");
        let screen = cx.weak_entity();
        let opened = screen.clone();
        let settings = self.settings;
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
                    move |value: u8, _: &mut Window, cx: &mut App| {
                        let _ = screen.update(cx, |screen, cx| {
                            screen.change_settings(|settings| change(settings, value), cx);
                        });
                    }
                };
                let direction = ui::segments(
                    "direction",
                    &[(1, "縦書き"), (0, "横書き")],
                    u8::from(settings.vertical),
                    choose(|settings, value| settings.vertical = value == 1),
                    window,
                    cx,
                );
                let size = ui::segments(
                    "size",
                    &SIZES,
                    settings.size,
                    choose(|settings, value| settings.size = value),
                    window,
                    cx,
                );
                let theme = ui::segments(
                    "theme",
                    &[(0, "明るい"), (1, "暗い")],
                    u8::from(settings.dark),
                    choose(|settings, value| settings.dark = value == 1),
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
                    .w(px(248.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(group("書く向き", direction.into_any_element()))
                    .child(group("文字の大きさ", size.into_any_element()))
                    .child(group("明るさ", theme.into_any_element()))
            })
    }

    fn render_notice(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.opened || self.book.access() == Access::Stopped {
            return None;
        }
        let problem = self.book.problem();
        let message = problem.as_ref().and_then(messages::notice);
        let reading = self.editor.read(cx).mode() == Mode::ReadOnly;
        let text =
            message.or(reading.then_some("別のタブで開いているので、ここでは読むだけです。"))?;
        let moving = self.book.access() == Access::TakingOver;
        let take = reading.then(|| {
            ui::outlined("take-over", window, cx)
                .disabled(moving)
                .on_click(cx.listener(|screen, _, window, cx| {
                    screen.book.take_over();
                    screen.focus_editor(window, cx);
                    cx.notify();
                }))
                .child("このタブで書く")
        });
        Some(ui::notice(text, cx).children(take).into_any_element())
    }

    fn render_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(Problem::Stopped(error)) = self.book.problem() else {
            return None;
        };
        let kept = matches!(error, StorageError::Gone | StorageError::Data(_));
        let reopen = |label: &'static str, window: &Window, cx: &mut Context<Self>| {
            ui::filled("reopen", window, cx)
                .on_click(cx.listener(|screen, _, _, cx| screen.reopen(cx)))
                .child(label)
                .into_any_element()
        };
        let copy = |window: &Window, cx: &mut Context<Self>| {
            ui::outlined("copy-all", window, cx)
                .on_click(cx.listener(|screen, _, _, cx| screen.copy_all(cx)))
                .child("全文をコピー")
                .into_any_element()
        };
        let dialog = if !self.opened {
            let (title, text) = messages::cannot_open(&error);
            let buttons = vec![reopen("開き直す", window, cx)];
            ui::dialog(title, text, None, buttons, cx).into_any_element()
        } else if self.book.is_saved() && !kept {
            ui::dialog(
                "画面が止まりました",
                "文章はこの端末に保存してあります。開き直すと、最後に保存した所から続けられます。",
                None,
                vec![reopen("開き直す", window, cx)],
                cx,
            )
            .into_any_element()
        } else if self.rescue == Rescue::Confirming {
            let back = ui::outlined("back", window, cx)
                .on_click(cx.listener(|screen, _, _, cx| {
                    screen.rescue = Rescue::Asking;
                    cx.notify();
                }))
                .child("戻る")
                .into_any_element();
            ui::dialog(
                "コピーせずに開き直しますか",
                "まだ保存できていない文章は消えます。元に戻せません。",
                None,
                vec![back, reopen("コピーせずに開き直す", window, cx)],
                cx,
            )
            .into_any_element()
        } else {
            let note = match self.rescue {
                Rescue::CopyFailed => {
                    Some("コピーできませんでした。もう一度お試しください。".into())
                }
                _ => None,
            };
            let text = if self.rescue == Rescue::Copied {
                "全文をコピーしました。メモ帳などに貼り付けてから、開き直してください。"
            } else {
                "最後のほうに書いた文章が、まだ保存できていません。文章をコピーしてから、開き直してください。"
            };
            let buttons = vec![copy(window, cx), reopen("開き直す", window, cx)];
            ui::dialog("保存できなくなりました", text, note, buttons, cx).into_any_element()
        };
        Some(dialog)
    }

    // --- 試験のための口 ---

    pub fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text()
    }

    pub fn probe(&self, cx: &App, set: &dyn Fn(&str, JsValue)) {
        let editor = self.editor.read(cx);
        let probe = editor.probe();
        set("access", format!("{:?}", self.book.access()).into());
        set("mode", format!("{:?}", editor.mode()).into());
        set("saved", self.book.is_saved().into());
        set("status", self.status(cx).map(|(text, _)| text).into());
        set("title", self.book.title().into());
        set("count", (editor.character_count() as f64).into());
        set("vertical", self.settings.vertical.into());
        set("size", self.settings.size.into());
        set("dark", self.settings.dark.into());
        set("toast", self.toast.is_some().into());
        set("handleMs", probe.handle.into());
        set("editMs", probe.edit.into());
        set("paintMs", probe.paint.into());
        set("paints", probe.paints.into());
        set("glyphs", (probe.glyphs as f64).into());
        editor.probe_positions(&mut |key, value| set(key, value.into()));
    }
}

fn with_commas(number: usize) -> String {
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
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.background)
            .text_color(colors.text)
            .font_family(ui::FONT)
            .font_weight(FontWeight::NORMAL)
            .text_size(ui::TEXT)
            .on_action(cx.listener(|screen, _: &Save, _, _| screen.book.save_now()))
            .child(self.render_bar(window, cx))
            .children(self.render_notice(window, cx))
            .child(div().flex_1().min_h_0().child(self.editor.clone()))
            .when_some(toast, |this, text| {
                this.child(
                    div()
                        .absolute()
                        .bottom(px(20.))
                        .left_0()
                        .w_full()
                        .px(px(16.))
                        .flex()
                        .justify_center()
                        .child(ui::toast(text, cx)),
                )
            })
            .children(self.render_dialog(window, cx))
    }
}
