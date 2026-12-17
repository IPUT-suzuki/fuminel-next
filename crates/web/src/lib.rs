//! Web 版の入口。`www/main.js` から呼ぶ。
#![cfg(target_family = "wasm")]

mod book;
mod check;
mod looks;
mod messages;
mod rescue;
mod screen;
mod settings;

use std::cell::RefCell;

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

/// 画面を作る。`font` は本文のフォントの核。`worker` は、この版の裏の処理（`worker.js`）のアドレス。
/// `look_font` は、選んだ見た目の文言用の書体（無ければ空）。
/// `ready` は、作品か、開けない理由を描けるようになったときに呼ぶ。
#[wasm_bindgen]
pub fn start(font: Vec<u8>, look_font: Vec<u8>, worker: String, ready: Function) {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web().run(move |cx: &mut App| {
        let fonts = fonts::install(font, cx).expect("本文のフォントを登録できる");
        cx.text_system()
            .add_fonts(ui::fonts())
            .expect("画面のフォントを登録できる");
        ui::init(cx);
        let settings = settings::Settings::load();
        if !look_font.is_empty()
            && let Err(error) = ui::register_font(settings.look, ui::Role::Ui, look_font, cx)
        {
            looks::note(&format!("見た目のフォントを登録できません：{error}"));
        }
        cx.bind_keys(editor_view::key_bindings());
        cx.bind_keys(screen::key_bindings());
        let app = cx.to_async();
        let opening = cx.open_window(WindowOptions::default(), move |window, cx| {
            let screen = cx.new(|cx| Screen::new(fonts, worker, ready, window, cx));
            OPENED.set(Some((app, screen.downgrade())));
            cx.new(|cx| ui::Root::new(screen, window, cx))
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
    with_screen(|screen, cx| screen.text_length(cx)).unwrap_or(0)
}

/// 閉じると失う文があるか。
#[wasm_bindgen]
pub fn has_unsaved() -> bool {
    with_screen(|screen, cx| screen.has_unsaved(cx)).unwrap_or(false)
}

/// 画面が使っている位置と高さ（`?viewport` の表示用）。「上端 高さ」の形で、全面を使っているときは空。
#[wasm_bindgen]
pub fn room() -> String {
    with_screen(|screen, _| screen.room_text())
        .flatten()
        .unwrap_or_default()
}
