//! 自動の試験と計測のための口。`www/main.js` は、アドレスに `?check` があるときだけ、これを外から呼べるようにする。

use js_sys::{JSON, Object, Reflect};
use wasm_bindgen::prelude::*;

use crate::with_screen;

/// 画面の今の状態（JSON）。
#[wasm_bindgen]
pub fn probe() -> String {
    let value = Object::new();
    let set = |key: &str, item: JsValue| {
        let _ = Reflect::set(&value, &key.into(), &item);
    };
    with_screen(|screen, cx| screen.probe(cx, &set));
    JSON::stringify(&value).map_or_else(|_| String::new(), String::from)
}

#[wasm_bindgen]
pub fn text() -> Option<String> {
    with_screen(|screen, cx| screen.text(cx))
}

/// わざと内部のエラーで止める。
#[wasm_bindgen]
pub fn crash() {
    panic!("試験のために止める");
}
