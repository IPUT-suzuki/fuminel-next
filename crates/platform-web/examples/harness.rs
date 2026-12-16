//! ブラウザの試験（check/）が使う入口。1つのタブで1つの作品を開く。
#![cfg(target_family = "wasm")]

use std::cell::RefCell;

use app::{Access, WriteError};
use js_sys::{Array, Function};
use model::{Content, Home, Kind, NodeId, Op, Order, Part, Place, State};
use platform_web::Session;
use sync::Pos;
use wasm_bindgen::prelude::*;

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

fn with<T>(run: impl FnOnce(&Session) -> T) -> T {
    SESSION.with_borrow(|session| run(session.as_ref().expect("先に open を呼ぶ")))
}

#[wasm_bindgen]
pub fn open(worker_url: &str, work: &str, changed: Function) -> Result<(), String> {
    let changed = move || {
        let _ = changed.call0(&JsValue::NULL);
    };
    let session = Session::open(worker_url, work, 1, changed, |_| {});
    let session = session.map_err(|error| format!("{error:?}"))?;
    SESSION.set(Some(session));
    Ok(())
}

#[wasm_bindgen]
pub fn close() {
    SESSION.take();
}

/// `[書けるか, 保存済みか, 知らせること]`
#[wasm_bindgen]
pub fn state() -> Array {
    with(|session| {
        session.read(|work| {
            let access = match work.access() {
                Access::Opening => "opening",
                Access::Writing => "writing",
                Access::HandingOver => "handing-over",
                Access::ReadOnly => "read-only",
                Access::TakingOver => "taking-over",
                Access::Stopped => "stopped",
            };
            let problem = work.problem().map(|problem| format!("{problem:?}"));
            Array::of3(&access.into(), &work.is_saved().into(), &problem.into())
        })
    })
}

#[wasm_bindgen]
pub fn text() -> String {
    with(|session| session.read(|work| work.view().map(whole).unwrap_or_default()))
}

fn whole(state: &State) -> String {
    let bodies = state.bodies().flat_map(|(_, body)| body);
    let lines = bodies.map(|p| p.main.as_ref().unwrap().content.text.as_str());
    lines.collect::<Vec<_>>().join("\n")
}

/// 最後の段落の終わりに打つ。書けなければ `false`。
#[wasm_bindgen]
pub fn type_text(text: &str) -> bool {
    let result = with(|session| {
        session.update(|work, now| {
            let last = work.view().and_then(|state| {
                let (home, body) = state.bodies().last()?;
                let last = body.last()?;
                let byte = last.main.as_ref()?.content.text.len();
                let para = last.id;
                Some((home, Pos { para, byte }))
            });
            let (home, at) = match last {
                Some(last) => last,
                None => {
                    let home = scene(work.push(create(0), now)?);
                    let para = work.append_paragraph(home, Content::default(), now)?;
                    (home, Pos { para, byte: 0 })
                }
            };
            work.replace(home, at, at, text, now)
        })
    });
    match result {
        Ok(_) => true,
        Err(WriteError::NotWriting) => false,
        Err(error) => panic!("{error:?}"),
    }
}

fn create(index: usize) -> Op {
    let mut order = None;
    for _ in 0..=index {
        order = Some(Order::between(order.as_ref(), None, 1));
    }
    let place = Place {
        parent: None,
        order: order.unwrap(),
    };
    let (kind, title) = (Kind::Scene, format!("場面{index}"));
    Op::CreateNode { kind, place, title }
}

fn scene(id: model::OpId) -> Home {
    Home {
        node: NodeId(id),
        part: Part::Body,
    }
}

/// 100場面・1段落50字の作品を、`step` 字ずつ打って作る。
#[wasm_bindgen]
pub fn fill(letters: usize, step: usize) {
    let source: Vec<char> = include_str!("../../../docs/design.md")
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    let mut source = source.iter().cycle();
    with(|session| {
        session.update(|work, now| {
            for index in 0..100 {
                let home = scene(work.push(create(index), now).unwrap());
                for _ in 0..letters / 100 / 50 {
                    let para = work.append_paragraph(home, Content::default(), now);
                    let para = para.unwrap();
                    let mut at = Pos { para, byte: 0 };
                    let mut left = 50;
                    while left > 0 {
                        let word: String = source.by_ref().take(step.min(left)).collect();
                        left -= step.min(left);
                        at = work.replace(home, at, at, &word, now).unwrap();
                    }
                }
            }
        });
    });
}

#[wasm_bindgen]
pub fn save_now() {
    with(|session| session.update(|work, now| work.save_now(now)));
}

#[wasm_bindgen]
pub fn take_over() {
    with(|session| session.update(|work, now| work.take_over(now)));
}

/// バイト列を文字にする。読めなければ `undefined`。
#[wasm_bindgen]
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    platform_web::decode::decode(bytes).ok()
}
