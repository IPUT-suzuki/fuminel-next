//! gpui の Web 版で縦書きの入力が成り立つかを確かめる試作。
#![cfg(target_family = "wasm")]

mod view;

use std::{borrow::Cow, cell::RefCell};

use gpui::{App, AppContext as _, KeyBinding, WindowOptions};
use wasm_bindgen::prelude::*;

use view::EditorView;

thread_local! {
    /// 自動の試験が読む、直前に描いたときの状態（JSON）
    static PROBE: RefCell<String> = const { RefCell::new(String::new()) };
}

#[wasm_bindgen]
pub fn probe() -> String {
    PROBE.with_borrow(Clone::clone)
}

#[wasm_bindgen]
pub fn start_app(font: Vec<u8>) {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web().run(move |cx: &mut App| {
        cx.text_system()
            .add_fonts(vec![Cow::Owned(font.clone())])
            .expect("フォントを登録できる");
        cx.bind_keys(view::key_bindings());
        let opening = cx.open_window(WindowOptions::default(), move |window, cx| {
            let view = cx.new(|cx| EditorView::new(font, cx));
            view.update(cx, |view, cx| view.focus(window, cx));
            view
        });
        cx.spawn(async move |_| {
            opening.await.expect("画面を開ける");
        })
        .detach();
    });
}

fn binding<A: gpui::Action>(keys: &'static str, action: A) -> KeyBinding {
    KeyBinding::new(keys, action, Some("Tategaki"))
}
