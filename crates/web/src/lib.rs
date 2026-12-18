//! Web 版の入口。`www/main.js` から呼ぶ。
#![cfg(target_family = "wasm")]

mod address;
mod book;
mod check;
mod desk;
mod export_window;
mod grab;
mod import_window;
mod looks;
mod messages;
mod parts;
mod rescue;
mod screen;
mod settings;
mod settings_window;
mod sheet;
mod shelf_cover;
mod shelf_display;
mod shelf_ops;
mod shelf_view;
mod side;
mod spots;
mod typefaces;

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

/// 画面と書体の用意。本文のフォントの核と、選んだ見た目の文言用の書体を登録する。
fn prepare(font: Vec<u8>, look_font: Vec<u8>, cx: &mut App) -> fonts::Fonts {
    let fonts = fonts::install(font, cx).expect("本文のフォントを登録できる");
    // 本棚の縦書きの題名と文の続きを、本文と同じ核で組む
    ui::set_body_font(fonts.core());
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
    fonts
}

/// 画面を作る。`font` は本文のフォントの核。`worker` は、この版の裏の処理（`worker.js`）のアドレス。
/// `look_font` は、選んだ見た目の文言用の書体（無ければ空）。
/// `ready` は、本棚か作品か、開けない理由を描けるようになったときに1度だけ呼ぶ。
#[wasm_bindgen]
pub fn start(font: Vec<u8>, look_font: Vec<u8>, worker: String, ready: Function) {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web().run(move |cx: &mut App| {
        let fonts = prepare(font, look_font, cx);
        cx.bind_keys(screen::key_bindings());
        let app = cx.to_async();
        let opening = cx.open_window(WindowOptions::default(), move |window, cx| {
            let desk = cx.new(|cx| Desk::new(fonts, worker, ready, window, cx));
            OPENED.set(Some((app, desk.downgrade())));
            cx.new(|cx| ui::Root::new(desk, window, cx))
        });
        // 開けなかった理由は、描く側が window の `gpuigraphicslost` で知らせる。ここでは記録だけ残す（#357）
        cx.spawn(async move |_| {
            if let Err(error) = opening.await {
                web_sys::console::error_1(&format!("画面を開けません：{error:#}").into());
            }
        })
        .detach();
    });
}

/// 部品の見本ページ（`?parts`）を開く。作品も保存も開かない。`ready` は、描けるようになったときに呼ぶ。
#[wasm_bindgen]
pub fn start_parts(font: Vec<u8>, look_font: Vec<u8>, ready: Function) {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web().run(move |cx: &mut App| {
        let _fonts = prepare(font, look_font, cx);
        // 端末に残した見た目と明暗で始める。調整は、いつも既定から
        let settings = settings::Settings::load();
        ui::set_look(settings.look, ui::Tuning::default(), settings.dark(), cx);
        let app = cx.to_async();
        let opening = cx.open_window(WindowOptions::default(), move |window, cx| {
            let page = cx.new(|cx| parts::PartsPage::new(window, cx));
            parts::remember(app, page.downgrade());
            window.on_next_frame(move |_, _| {
                let _ = ready.call0(&JsValue::NULL);
            });
            cx.new(|cx| ui::Root::new(page, window, cx))
        });
        cx.spawn(async move |_| {
            if let Err(error) = opening.await {
                web_sys::console::error_1(&format!("画面を開けません：{error:#}").into());
            }
        })
        .detach();
    });
}

/// 見本ページを描いた回数。試験で使う。
#[wasm_bindgen]
pub fn parts_paints() -> u32 {
    parts::paints()
}

/// ページの中で読んでいる見た目の書体の数。試験で使う。
#[wasm_bindgen]
pub fn look_fonts_loading() -> u32 {
    looks::loading()
}

/// 動きの目標が替わった回数。「動いて着く」と「すぐ着く」を、空白でつないで返す。試験で使う。
/// 描く速さに関わらず、「動きを減らす」ときは「動いて着く」が増えない。
#[wasm_bindgen]
pub fn parts_motions() -> String {
    let (moved, jumped) = ui::starts();
    format!("{moved} {jumped}")
}

/// 見本ページの今の状態（「見た目 明暗 調整」）。試験で使う。
#[wasm_bindgen]
pub fn parts_state() -> String {
    parts::state()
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

/// 描けなくなったとき、開いている作品を、保存の間隔を待たずに保存へ回す（#357）。
/// 本棚では何もしない。終わったかは `has_unsaved` で見る。
#[wasm_bindgen]
pub fn save_now() {
    let Some((app, desk)) = OPENED.with_borrow(Clone::clone) else {
        return;
    };
    let Some(desk) = desk.upgrade() else {
        return;
    };
    app.update(|cx| {
        if let Some(screen) = desk.read(cx).screen().cloned() {
            screen.update(cx, |screen, cx| screen.save_now(cx));
        }
    });
}

/// 画面が使っている位置と高さ（`?viewport` の表示用）。「上端 高さ」の形で、全面を使っているときは空。
#[wasm_bindgen]
pub fn room() -> String {
    with_desk(|desk, cx| desk.room_text(cx))
        .flatten()
        .unwrap_or_default()
}
