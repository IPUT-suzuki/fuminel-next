//! Web 版の入口。`www/main.js` から呼ぶ。
#![cfg(target_family = "wasm")]

mod address;
mod book;
mod check;
mod desk;
mod messages;
mod rescue;
mod screen;
mod settings;
mod shelf_view;

use std::cell::RefCell;

use gpui::{App, AppContext as _, WeakEntity, WindowOptions};
use js_sys::Function;
use wasm_bindgen::prelude::*;

use desk::Desk;

thread_local! {
    /// JavaScript から見る、画面の根元
    static OPENED: RefCell<Option<(gpui::AsyncApp, WeakEntity<Desk>)>> = const { RefCell::new(None) };
}

fn with_desk<T>(read: impl FnOnce(&Desk, &App) -> T) -> Option<T> {
    let (app, desk) = OPENED.with_borrow(Clone::clone)?;
    let desk = desk.upgrade()?;
    Some(app.update(|cx| read(desk.read(cx), cx)))
}

/// 開いている作品の画面。本棚にいるときは `None`。
fn with_screen<T>(read: impl FnOnce(&screen::Screen, &App) -> T) -> Option<T> {
    with_desk(|desk, cx| Some(read(desk.screen()?.read(cx), cx)))?
}

/// 画面を作る。`font` は本文のフォントの核。`worker` は、この版の裏の処理（`worker.js`）のアドレス。
/// `ready` は、本棚か作品か、開けない理由を描けるようになったときに1度だけ呼ぶ。
#[wasm_bindgen]
pub fn start(font: Vec<u8>, worker: String, ready: Function) {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web().run(move |cx: &mut App| {
        let fonts = fonts::install(font, cx).expect("本文のフォントを登録できる");
        cx.text_system()
            .add_fonts(ui::fonts())
            .expect("画面のフォントを登録できる");
        ui::init(cx);
        cx.bind_keys(editor_view::key_bindings());
        cx.bind_keys(screen::key_bindings());
        let app = cx.to_async();
        let opening = cx.open_window(WindowOptions::default(), move |window, cx| {
            let desk = cx.new(|cx| Desk::new(fonts, worker, ready, window, cx));
            OPENED.set(Some((app, desk.downgrade())));
            cx.new(|cx| ui::Root::new(desk, window, cx))
        });
        cx.spawn(async move |_| {
            opening.await.expect("画面を開ける");
        })
        .detach();
    });
}

/// 起動の時間の印を付ける（`?times` の表用）。
pub(crate) fn mark(name: &str) {
    if let Some(performance) = web_sys::window().and_then(|window| window.performance()) {
        let _ = performance.mark(&format!("fuminel:{name}"));
    }
}

/// 本文の字数（`?times` の表用）。
#[wasm_bindgen]
pub fn text_length() -> usize {
    with_desk(|desk, cx| desk.text_length(cx)).unwrap_or(0)
}

/// 閉じると失う文があるか。
#[wasm_bindgen]
pub fn has_unsaved() -> bool {
    with_desk(|desk, cx| desk.has_unsaved(cx)).unwrap_or(false)
}

/// 画面が使っている位置と高さ（`?viewport` の表示用）。「上端 高さ」の形で、全面を使っているときは空。
#[wasm_bindgen]
pub fn room() -> String {
    with_desk(|desk, cx| desk.room_text(cx))
        .flatten()
        .unwrap_or_default()
}
