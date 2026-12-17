//! 本文を右クリックしたときと、メニューキーか Shift+F10 を押したときのメニュー。

use gpui::{
    ClipboardReadError, Context, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseDownEvent, ParentElement as _, Pixels, Point, StatefulInteractiveElement as _,
    Styled as _, Window, anchored, deferred, px,
};

use crate::view::{EditorEvent, EditorView, report};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Cut,
    Copy,
    Paste,
    All,
}

const CHOICES: [(Choice, &str, &str); 4] = [
    (Choice::Cut, "切り取り", "Ctrl+X"),
    (Choice::Copy, "コピー", "Ctrl+C"),
    (Choice::Paste, "貼り付け", "Ctrl+V"),
    (Choice::All, "すべて選択", "Ctrl+A"),
];

pub(crate) struct Menu {
    pub at: Point<Pixels>,
    /// 矢印かマウスで指しているもの
    lit: Option<usize>,
    focus: FocusHandle,
}

impl EditorView {
    /// 選んだ文字の上ならそのまま、外ならカーソルをそこへ移して、メニューを開く。
    pub(crate) fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // この後で本文に焦点が戻ると、矢印と Enter でメニューを選べない
        window.prevent_default();
        self.finger = false;
        self.confirm(window, cx);
        self.release(cx);
        if !self.is_selected(event.position) {
            self.click(event.position, false);
            self.moved(window, cx);
        }
        self.open_menu(event.position, None, window, cx);
    }

    /// キーで開く。カーソルの所に出し、そのまま Enter で選べるよう、選べる初めのものを指しておく。
    pub(crate) fn open_menu_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.page else {
            return;
        };
        self.finger = false;
        self.confirm(window, cx);
        // カーソルが見えていなければ、本文の真ん中に出す
        let caret = self.caret_box(&page).map(|caret| caret.bottom_right());
        let at = caret.unwrap_or_else(|| page.bounds.center());
        let lit = CHOICES
            .iter()
            .position(|(choice, ..)| self.can_choose(*choice));
        self.open_menu(at, lit, window, cx);
    }

    fn open_menu(
        &mut self,
        at: Point<Pixels>,
        lit: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tools.close();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.menu = Some(Menu { at, lit, focus });
        cx.notify();
    }

    fn is_selected(&mut self, position: Point<Pixels>) -> bool {
        let Some(page) = self.page else {
            return false;
        };
        let spans = self.spans(self.editor.selection());
        let bands = spans.iter().map(|&(start, span)| page.band(start, span));
        if { bands }.any(|band| band.contains(&position)) {
            return true;
        }
        // 帯と帯の間や、行末の後ろも、選んだ範囲の中とみなす
        let (block, inline) = page.to_text(position);
        let hit = report(self.editor.hit(block, inline));
        hit.is_some_and(|(pos, _)| {
            let (document, selection) = (self.editor.document(), self.editor.selection());
            let at = document.locate(pos);
            document.locate(selection.start) < at && at < document.locate(selection.end)
        })
    }

    pub(crate) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            self.focus(window, cx);
            cx.notify();
        }
    }

    fn can_choose(&self, choice: Choice) -> bool {
        let selection = self.editor.selection();
        let selected = selection.start != selection.end;
        match choice {
            Choice::Cut => selected && self.can_type(),
            Choice::Copy => selected,
            Choice::Paste => self.can_type(),
            Choice::All => true,
        }
    }

    fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        // 閉じても、描き直すまでは押しが届く。続けて押しても、2回は選ばず、入力先を本文へ戻す
        if self.menu.is_none() {
            return self.focus(window, cx);
        }
        if !self.can_choose(choice) {
            return;
        }
        self.close_menu(window, cx);
        match choice {
            Choice::Cut => self.cut(window, cx),
            Choice::Copy => self.copy(cx),
            Choice::Paste => self.paste(window, cx),
            Choice::All => self.select_all(window, cx),
        }
    }

    /// ブラウザが、読んでよいかを利用者に尋ねることがある。答えが出るまで本文は変えない。
    ///
    /// 読む頼みは、押した処理の中ですぐに出す（ブラウザは、押したときの操作としてしか許さない）。
    /// 答えを待つ間にもう一度頼まれても、2回は貼らない。答えが3秒たっても来なければ、頼み直せる。
    pub(crate) fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.pasting.start() else {
            return;
        };
        let read = cx.read_from_clipboard_async();
        cx.spawn_in(window, async move |view, cx| {
            let read = read.await;
            view.update_in(cx, |view, window, cx| {
                // 頼み直したあとに、前の頼みの答えが来たら捨てる
                if !view.pasting.finish(id) {
                    return;
                }
                let text = read.map(|item| item.and_then(|item| item.text()));
                match text {
                    Ok(Some(text)) if !text.is_empty() => {
                        // 待つ間に変換を始めていたら、その文字は残す
                        view.confirm(window, cx);
                        view.insert(None, &text, window, cx);
                    }
                    Ok(_) | Err(ClipboardReadError::UnsupportedContent) => {
                        cx.emit(EditorEvent::NothingToPaste);
                    }
                    Err(error) => {
                        log::warn!("貼り付けできません：{error}");
                        cx.emit(EditorEvent::PasteFailed {
                            finger: view.finger,
                        });
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn on_menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let lit = self.menu.as_ref().and_then(|menu| menu.lit);
        let count = CHOICES.len();
        let step = match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                return self.close_menu(window, cx);
            }
            "enter" | "space" => {
                cx.stop_propagation();
                if let Some(lit) = lit {
                    self.choose(CHOICES[lit].0, window, cx);
                }
                return;
            }
            "down" => 1,
            "up" => count - 1,
            _ => return,
        };
        cx.stop_propagation();
        let from = lit.unwrap_or(if step == 1 { count - 1 } else { 0 });
        let next = (1..=count).map(|turn| (from + step * turn) % count);
        let next = { next }.find(|&at| self.can_choose(CHOICES[at].0));
        if let Some(menu) = &mut self.menu {
            menu.lit = next;
        }
        cx.notify();
    }

    pub(crate) fn render_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let menu = self.menu.as_ref()?;
        let items = CHOICES.iter().enumerate();
        let items = items.map(|(index, &(choice, label, keys))| {
            let enabled = self.can_choose(choice);
            let lit = enabled && menu.lit == Some(index);
            ui::menu_item(label, keys, lit, enabled, window, cx)
                .on_hover(cx.listener(move |view, over: &bool, _, cx| {
                    if let Some(menu) = &mut view.menu {
                        // 隣へ移ると、入った合図のあとに出た合図が届くことがある
                        if *over {
                            menu.lit = Some(index);
                        } else if menu.lit == Some(index) {
                            menu.lit = None;
                        }
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |view, _, window, cx| view.choose(choice, window, cx)))
        });
        let panel = ui::menu(cx)
            .id("manuscript-menu")
            .p(px(5.))
            .min_w(px(176.))
            .occlude()
            .track_focus(&menu.focus)
            .on_key_down(cx.listener(Self::on_menu_key))
            .on_mouse_down_out(cx.listener(|view, _, window, cx| view.close_menu(window, cx)))
            .children(items);
        let placed = anchored()
            .position(menu.at)
            .snap_to_window_with_margin(px(8.));
        Some(deferred(placed.child(panel)).with_priority(1))
    }
}
