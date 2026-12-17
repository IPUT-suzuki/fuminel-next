use gpui::{Context, Div, InteractiveElement as _, KeyBinding, Stateful, Window, actions};
use tategaki::Movement;

use crate::view::EditorView;

pub(crate) const CONTEXT: &str = "Manuscript";
/// 変換の途中。Mac のブラウザは、変換を確定する Enter なども打鍵として届けるので、操作を割り当てない。
pub(crate) const CONVERTING: &str = "ManuscriptConverting";

actions!(
    manuscript,
    [
        Up,
        Down,
        Left,
        Right,
        SelectUp,
        SelectDown,
        SelectLeft,
        SelectRight,
        LineStart,
        LineEnd,
        SelectLineStart,
        SelectLineEnd,
        PageUp,
        PageDown,
        SelectPageUp,
        SelectPageDown,
        DocumentStart,
        DocumentEnd,
        SelectDocumentStart,
        SelectDocumentEnd,
        SelectAll,
        Backspace,
        Delete,
        Enter,
        Copy,
        Cut,
        Undo,
        Redo,
        Escape,
        OpenMenu,
    ]
);

pub fn key_bindings() -> Vec<KeyBinding> {
    fn bind<A: gpui::Action>(keys: &'static str, action: A) -> KeyBinding {
        KeyBinding::new(keys, action, Some(CONTEXT))
    }
    vec![
        bind("up", Up),
        bind("down", Down),
        bind("left", Left),
        bind("right", Right),
        bind("shift-up", SelectUp),
        bind("shift-down", SelectDown),
        bind("shift-left", SelectLeft),
        bind("shift-right", SelectRight),
        bind("home", LineStart),
        bind("end", LineEnd),
        bind("shift-home", SelectLineStart),
        bind("shift-end", SelectLineEnd),
        bind("pageup", PageUp),
        bind("pagedown", PageDown),
        bind("shift-pageup", SelectPageUp),
        bind("shift-pagedown", SelectPageDown),
        bind("backspace", Backspace),
        bind("shift-backspace", Backspace),
        bind("delete", Delete),
        bind("enter", Enter),
        bind("shift-enter", Enter),
        bind("escape", Escape),
        bind("contextmenu", OpenMenu),
        bind("shift-f10", OpenMenu),
        bind("ctrl-y", Redo),
        // Web 版は組むときに OS が決まらないので、Mac のキーも一緒に登録する
        bind("ctrl-home", DocumentStart),
        bind("ctrl-end", DocumentEnd),
        bind("ctrl-shift-home", SelectDocumentStart),
        bind("ctrl-shift-end", SelectDocumentEnd),
        bind("ctrl-a", SelectAll),
        bind("ctrl-c", Copy),
        bind("ctrl-x", Cut),
        bind("ctrl-z", Undo),
        bind("ctrl-shift-z", Redo),
        bind("cmd-home", DocumentStart),
        bind("cmd-end", DocumentEnd),
        bind("cmd-shift-home", SelectDocumentStart),
        bind("cmd-shift-end", SelectDocumentEnd),
        bind("cmd-a", SelectAll),
        bind("cmd-c", Copy),
        bind("cmd-x", Cut),
        bind("cmd-z", Undo),
        bind("cmd-shift-z", Redo),
    ]
}

#[derive(Clone, Copy)]
enum Arrow {
    Up,
    Down,
    Left,
    Right,
}

impl EditorView {
    fn arrow(&mut self, key: Arrow, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let movement = match (key, self.style().vertical) {
            (Arrow::Down, true) | (Arrow::Right, false) => Movement::NextCharacter,
            (Arrow::Up, true) | (Arrow::Left, false) => Movement::PreviousCharacter,
            (Arrow::Left, true) | (Arrow::Down, false) => Movement::NextLine,
            (Arrow::Right, true) | (Arrow::Up, false) => Movement::PreviousLine,
        };
        self.go(movement, extend, window, cx);
    }

    pub(crate) fn with_keys(element: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let element = element
            .on_action(cx.listener(|v, _: &Up, w, cx| v.arrow(Arrow::Up, false, w, cx)))
            .on_action(cx.listener(|v, _: &Down, w, cx| v.arrow(Arrow::Down, false, w, cx)))
            .on_action(cx.listener(|v, _: &Left, w, cx| v.arrow(Arrow::Left, false, w, cx)))
            .on_action(cx.listener(|v, _: &Right, w, cx| v.arrow(Arrow::Right, false, w, cx)))
            .on_action(cx.listener(|v, _: &SelectUp, w, cx| v.arrow(Arrow::Up, true, w, cx)))
            .on_action(cx.listener(|v, _: &SelectDown, w, cx| v.arrow(Arrow::Down, true, w, cx)))
            .on_action(cx.listener(|v, _: &SelectLeft, w, cx| v.arrow(Arrow::Left, true, w, cx)))
            .on_action(cx.listener(|v, _: &SelectRight, w, cx| v.arrow(Arrow::Right, true, w, cx)));
        macro_rules! moves {
            ($element:expr, $($action:ident => $movement:ident, $extend:literal;)*) => {
                $element$(.on_action(cx.listener(move |view, _: &$action, window, cx| {
                    view.go(Movement::$movement, $extend, window, cx);
                })))*
            };
        }
        let element = moves!(element,
            LineStart => LineStart, false;
            LineEnd => LineEnd, false;
            SelectLineStart => LineStart, true;
            SelectLineEnd => LineEnd, true;
            DocumentStart => DocumentStart, false;
            DocumentEnd => DocumentEnd, false;
            SelectDocumentStart => DocumentStart, true;
            SelectDocumentEnd => DocumentEnd, true;
        );
        element
            .on_action(cx.listener(|v, _: &PageUp, w, cx| v.turn_page(false, false, w, cx)))
            .on_action(cx.listener(|v, _: &PageDown, w, cx| v.turn_page(true, false, w, cx)))
            .on_action(cx.listener(|v, _: &SelectPageUp, w, cx| v.turn_page(false, true, w, cx)))
            .on_action(cx.listener(|v, _: &SelectPageDown, w, cx| v.turn_page(true, true, w, cx)))
            .on_action(cx.listener(|v, _: &SelectAll, w, cx| v.select_all(w, cx)))
            .on_action(cx.listener(|v, _: &Backspace, w, cx| v.delete(false, w, cx)))
            .on_action(cx.listener(|v, _: &Delete, w, cx| v.delete(true, w, cx)))
            .on_action(cx.listener(|v, _: &Enter, w, cx| v.insert(None, "\n", w, cx)))
            .on_action(cx.listener(|v, _: &Copy, _, cx| v.copy(cx)))
            .on_action(cx.listener(|v, _: &Cut, w, cx| v.cut(w, cx)))
            .on_action(cx.listener(|v, _: &Undo, w, cx| v.undo(w, cx)))
            .on_action(cx.listener(|v, _: &Redo, w, cx| v.redo(w, cx)))
            .on_action(cx.listener(|v, _: &Escape, w, cx| v.unselect(w, cx)))
            .on_action(cx.listener(|v, _: &OpenMenu, w, cx| v.open_menu_at_caret(w, cx)))
    }
}
