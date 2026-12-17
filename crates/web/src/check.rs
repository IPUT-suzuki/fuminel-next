//! 自動の試験と計測のための口。`www/main.js` は、アドレスに `?check` があるときだけ、これを外から呼べるようにする。

use js_sys::{JSON, Object, Reflect};
use tategaki::{Metrics, Typesetter, parse};
use wasm_bindgen::prelude::*;
use web_time::Instant;

use crate::{with_desk, with_screen};

/// 画面の今の状態（JSON）。
#[wasm_bindgen]
pub fn probe() -> String {
    let value = Object::new();
    let set = |key: &str, item: JsValue| {
        let _ = Reflect::set(&value, &key.into(), &item);
    };
    with_desk(|desk, cx| desk.probe(cx, &set));
    JSON::stringify(&value).map_or_else(|_| String::new(), String::from)
}

#[wasm_bindgen]
pub fn text() -> Option<String> {
    with_screen(|screen, cx| screen.text(cx))
}

/// 段落を `count` 回組み、1回ごとの時間（ミリ秒）を返す。`source` はルビなどの記法で書いた1段落。
#[wasm_bindgen]
pub fn layout_times(source: &str, vertical: bool, count: usize) -> Vec<f64> {
    let font = with_screen(|screen, _| screen.font().to_vec()).expect("画面を開いている");
    let metrics = Metrics {
        font_size: 22.,
        line_pitch: 40.,
        line_extent: 572.,
        vertical,
    };
    let mut typesetter = Typesetter::new(font, metrics).expect("フォントを読める");
    let content = &parse(source)[0];
    let measure = |_| {
        let start = Instant::now();
        typesetter.layout(content).expect("本文を組める");
        start.elapsed().as_secs_f64() * 1000.
    };
    (0..count).map(measure).collect()
}

/// わざと内部のエラーで止める。
#[wasm_bindgen]
pub fn crash() {
    panic!("試験のために止める");
}
