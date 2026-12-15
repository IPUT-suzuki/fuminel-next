//! Web 版の入口。`www/main.js` から呼ぶ。
#![cfg(target_family = "wasm")]

mod book;
mod check;
mod messages;
mod screen;
mod settings;

use std::{borrow::Cow, cell::RefCell};

use gpui::{App, AppContext as _, WeakEntity, WindowOptions};
use js_sys::Function;
use wasm_bindgen::prelude::*;

use screen::Screen;

thread_local! {
    /// JavaScript から見る、開いている画面
    static OPENED: RefCell<Option<(gpui::AsyncApp, WeakEntity<Screen>)>> = const { RefCell::new(None) };
}

fn with_screen<T>(read: impl FnOnce(&Screen, &App) -> T) -> Option<T> {
    let (app, screen) = OPENED.with_borrow(Clone::clone)?;
    let screen = screen.upgrade()?;
    Some(app.update(|cx| read(screen.read(cx), cx)))
}

/// 画面を作る。`font` は本文のフォント。`ready` は、作品か、開けない理由を描けるようになったときに呼ぶ。
#[wasm_bindgen]
pub fn start(font: Vec<u8>, ready: Function) {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web().run(move |cx: &mut App| {
        let mut fonts = ui::fonts();
        fonts.push(Cow::Owned(font.clone()));
        cx.text_system()
            .add_fonts(fonts)
            .expect("同梱のフォントを登録できる");
        ui::init(cx);
        cx.bind_keys(editor_view::key_bindings());
        cx.bind_keys(screen::key_bindings());
        let app = cx.to_async();
        let opening = cx.open_window(WindowOptions::default(), move |window, cx| {
            let screen = cx.new(|cx| Screen::new(font, ready, window, cx));
            OPENED.set(Some((app, screen.downgrade())));
            cx.new(|cx| ui::Root::new(screen, window, cx))
        });
        cx.spawn(async move |_| {
            opening.await.expect("画面を開ける");
        })
        .detach();
    });
}

/// 閉じると失う文があるか。
#[wasm_bindgen]
pub fn has_unsaved() -> bool {
    with_screen(|screen, cx| screen.has_unsaved(cx)).unwrap_or(false)
}
