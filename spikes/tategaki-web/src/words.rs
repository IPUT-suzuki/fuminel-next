//! ブラウザの単語区切り（`Intl.Segmenter`）を、本文のバイトの位置で受け取る。
use std::ops::Range;

use js_sys::{Array, Intl, Object, Reflect};
use wasm_bindgen::{JsCast as _, JsValue};

/// 単語の切れ目。`Intl.Segmenter` が無いブラウザでは `None`。
pub fn boundaries(text: &str) -> Option<Vec<usize>> {
    // 無いブラウザで作ろうとすると例外になり、プログラムごと止まるので、先に確かめる
    let intl = Reflect::get(&js_sys::global(), &"Intl".into()).ok()?;
    Reflect::get(&intl, &"Segmenter".into())
        .ok()
        .filter(JsValue::is_function)?;

    let options = Object::new();
    Reflect::set(&options, &"granularity".into(), &"word".into()).ok()?;
    let segments = Intl::Segmenter::new(&Array::of1(&"ja".into()), &options).segment(text);
    let mut end = 0;
    js_sys::try_iter(&segments)
        .ok()??
        .map(|segment| {
            let segment: Intl::SegmentData = segment.ok()?.unchecked_into();
            // 位置は UTF-16 で届くので、切り出した文字列の長さを足して UTF-8 の位置にする
            end += String::from(segment.segment()).len();
            Some(end)
        })
        .collect()
}

/// `byte` の文字を含む単語の範囲。
pub fn range_at(text: &str, byte: usize) -> Option<Range<usize>> {
    let boundaries = boundaries(text)?;
    let next = boundaries.partition_point(|end| *end <= byte);
    let start = next.checked_sub(1).map_or(0, |index| boundaries[index]);
    Some(start..*boundaries.get(next)?)
}
