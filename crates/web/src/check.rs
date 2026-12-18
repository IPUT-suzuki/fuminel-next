//! 自動の試験と計測のための口。`www/main.js` は、アドレスに `?check` があるときだけ、これを外から呼べるようにする。

use app::{Seed, TreeSeed};
use js_sys::{Array, JSON, Object, Reflect};
use model::Kind;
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

/// 本棚に、作品のフォルダが無い作品を足す。試験と写真のため。
///
/// `rows` は `{ title, count, changed, excerpt, place, horizontal }` の配列（`changed` は1970年からのマイクロ秒）。
/// 名前は `seed0`・`seed1`…で、前に足した分の続きから付ける。本棚を開けていなければ何もしない。
#[wasm_bindgen]
pub fn seed_shelf(rows: JsValue) {
    let get = |row: &JsValue, key: &str| Reflect::get(row, &key.into()).unwrap_or(JsValue::NULL);
    let text = |row: &JsValue, key: &str| get(row, key).as_string().unwrap_or_default();
    let number = |row: &JsValue, key: &str| get(row, key).as_f64().unwrap_or(0.).max(0.);
    with_desk(|desk, _| {
        let Some(session) = desk.library().session() else {
            return;
        };
        // 前に足した分と名前が重ならないよう、いちばん大きい番号の次から付ける
        let used = session.read(|shelf| {
            let rows = shelf.rows().into_iter().chain(shelf.trash_rows());
            let numbers =
                rows.filter_map(|row| row.name.strip_prefix("seed")?.parse::<usize>().ok());
            numbers.map(|n| n + 1).max().unwrap_or(0)
        });
        let seeds = Array::from(&rows)
            .iter()
            .enumerate()
            .map(|(at, row)| Seed {
                name: format!("seed{}", used + at),
                title: text(&row, "title"),
                count: number(&row, "count") as usize,
                changed: number(&row, "changed") as u64,
                excerpt: text(&row, "excerpt"),
                place: text(&row, "place"),
                horizontal: get(&row, "horizontal").as_bool().unwrap_or(false),
            })
            .collect();
        session.update(|shelf, now| shelf.seed(seeds, now));
    });
}

/// 開いている作品の最後に、章・話・場面の木を足す。試験と写真のため。書けなければ偽。
///
/// `tree` は `{ kind, title, chars, children }` の配列。`kind` は `"chapter"`・`"episode"`・`"scene"`、`chars` は本文の字数。
/// 話に場面が無ければ、一緒に作った場面に `chars` 字を書く。
#[wasm_bindgen]
pub fn seed_tree(tree: JsValue) -> bool {
    fn parse(items: &JsValue) -> Vec<TreeSeed> {
        let get =
            |item: &JsValue, key: &str| Reflect::get(item, &key.into()).unwrap_or(JsValue::NULL);
        if !Array::is_array(items) {
            return Vec::new();
        }
        Array::from(items)
            .iter()
            .map(|item| TreeSeed {
                kind: match get(&item, "kind").as_string().as_deref() {
                    Some("chapter") => Kind::Chapter,
                    Some("scene") => Kind::Scene,
                    _ => Kind::Episode,
                },
                title: get(&item, "title").as_string().unwrap_or_default(),
                chars: get(&item, "chars").as_f64().unwrap_or(0.) as usize,
                children: parse(&get(&item, "children")),
            })
            .collect()
    }
    let seeds = parse(&tree);
    with_screen(|screen, _| screen.book.seed_tree(&seeds)).unwrap_or(false)
}

/// 開いている作品の今の場面の最後に、ルビ・傍点付きの段落を足す。試験と写真のため。書けなければ偽。
///
/// `marks` は `{ from, to, ruby? }` の配列（`ruby` が無ければ傍点）。`from`・`to` は、`text` の何字目から何字目まで
/// （`to` は含まない）。書き方に表せないルビ（読みに「》」が入るなど）も作れる。
#[wasm_bindgen]
pub fn seed_marked(text: &str, marks: JsValue) -> bool {
    let get = |item: &JsValue, key: &str| Reflect::get(item, &key.into()).unwrap_or(JsValue::NULL);
    // 字の番号を、バイトの位置にする
    let byte = |at: f64| {
        let at = at as usize;
        let found = text.char_indices().nth(at);
        found.map_or(text.len(), |(byte, _)| byte)
    };
    let marks = if Array::is_array(&marks) {
        Array::from(&marks)
            .iter()
            .map(|item| {
                let from = byte(get(&item, "from").as_f64().unwrap_or(0.));
                let to = byte(get(&item, "to").as_f64().unwrap_or(0.));
                let kind = match get(&item, "ruby").as_string() {
                    Some(reading) => model::MarkKind::Ruby(reading),
                    None => model::MarkKind::Emphasis,
                };
                model::Mark {
                    range: from..to,
                    kind,
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    let content = model::Content {
        text: text.to_owned(),
        marks,
    };
    with_screen(|screen, _| screen.book.seed_paragraph(content)).unwrap_or(false)
}

/// わざと内部のエラーで止める。
#[wasm_bindgen]
pub fn crash() {
    panic!("試験のために止める");
}

/// 設定の窓に、試験のための仮の項目を足す。名前は「仮の項目 n」、分類は「仮の分類 k」で、部品は効かないスイッチ。
/// 窓の外には何も変えない。
#[wasm_bindgen]
pub fn seed_settings(items: usize, categories: usize) {
    let Some(window) = with_desk(|desk, _| desk.settings_window()) else {
        return;
    };
    if let Some((app, _)) = crate::OPENED.with_borrow(Clone::clone) {
        app.update(|cx| window.update(cx, |window, cx| window.seed(items, categories, cx)));
    }
}
