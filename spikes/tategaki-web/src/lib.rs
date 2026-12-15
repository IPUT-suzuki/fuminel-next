//! gpui の Web 版で縦書きの入力が成り立つかを確かめる試作。
#![cfg(target_family = "wasm")]

mod view;
mod words;

use std::{borrow::Cow, cell::RefCell};

use gpui::{App, AppContext as _, KeyBinding, WindowOptions};
use tategaki::{Metrics, Typesetter, parse};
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

/// 段落を `count` 回組み、1回ごとの時間（ミリ秒）を返す。`source` はルビなどの記法で書いた1段落
#[wasm_bindgen]
pub fn layout_times(font: Vec<u8>, source: &str, vertical: bool, count: usize) -> Vec<f64> {
    let metrics = Metrics {
        font_size: 22.,
        line_pitch: 40.,
        line_extent: 572.,
        vertical,
    };
    let mut typesetter = Typesetter::new(font, metrics).expect("フォントを読める");
    let document = parse(source);
    (0..count)
        .map(|_| {
            let start = view::now();
            typesetter
                .layout(&document.paragraphs()[0])
                .expect("段落を組める");
            view::now() - start
        })
        .collect()
}

/// ブラウザの単語区切りを、「|」でつないで返す。対応していないブラウザでは `undefined`
#[wasm_bindgen]
pub fn browser_words(text: &str) -> Option<String> {
    let mut start = 0;
    let words: Vec<&str> = words::boundaries(text)?
        .into_iter()
        .map(|end| &text[std::mem::replace(&mut start, end)..end])
        .collect();
    Some(words.join("|"))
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
