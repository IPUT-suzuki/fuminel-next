//! 開き直しても止まるときに、保存した文章を取り出す入口。
//!
//! 止まる原因は、たいてい本文を描くことにある。だからここでは、画面の部品（gpui）を動かさず、
//! 保存した文章を読んで、1つの文字列にして渡すだけにする。作品には何も書かない。

use std::{cell::RefCell, rc::Rc};

use app::{Access, ExportOptions, Problem, SceneBreak, StorageError, export, summarize};
use js_sys::{Function, Object, Reflect};
use model::Style;
use platform_web::Session;
use wasm_bindgen::{JsCast, prelude::*};

use crate::{address, book::DEVICE, messages};

/// アドレスに `?work=` が無いときに取り出す作品。本棚が無かった頃に書いた作品の名前。
const LEGACY: &str = "work";

/// 取り出す文章の書き方。ルビは `｜親文字《よみ》`、傍点は `《《文字》》`
const OPTIONS: ExportOptions = ExportOptions {
    style: Style::Kakuyomu,
    titles: true,
    scene_break: SceneBreak::BlankLine,
};

/// 保存した文章を読み、`ready` に1度だけ結果を渡す。作品には何も書かない。
///
/// 読めたときは `{ title, count, text }`（`text` は題名つきの全文）、読めなかったときは
/// `{ heading, message }`（今の窓と同じ文）。
/// `worker` は、この版の裏の処理（`worker.js`）のアドレス。
#[wasm_bindgen]
pub fn rescue(worker: String, ready: Function) {
    let session: Rc<RefCell<Option<Session>>> = Rc::default();
    let reply = {
        let session = session.clone();
        move |result: Result<Reading, StorageError>| {
            // 裏の処理からの知らせの中で、その窓口を手放さない。保存の時刻が来る前に手放す
            let session = session.clone();
            after_now(move || drop(session.take()));
            let _ = ready.call1(&JsValue::NULL, &describe(result));
        }
    };
    let finish = Rc::new(RefCell::new(Some(reply)));
    let changed = {
        let (session, finish) = (session.clone(), finish.clone());
        move || {
            let Some(result) = session.borrow().as_ref().and_then(read) else {
                return;
            };
            if let Some(reply) = finish.take() {
                reply(result);
            }
        }
    };
    match Session::open(
        &worker,
        &address::current().unwrap_or_else(|| LEGACY.to_owned()),
        DEVICE,
        changed,
        |_| {},
    ) {
        Ok(opened) => *session.borrow_mut() = Some(opened),
        Err(error) => {
            if let Some(reply) = finish.take() {
                reply(Err(error));
            }
        }
    }
}

struct Reading {
    title: String,
    count: usize,
    text: String,
}

/// 読めるようになっていれば、その結果。まだなら `None`。
fn read(session: &Session) -> Option<Result<Reading, StorageError>> {
    session.read(|work| {
        if let Some(Problem::Stopped(error)) = work.problem() {
            return Some(Err(error.clone()));
        }
        match work.access() {
            Access::Opening => None,
            Access::Stopped => Some(Err(StorageError::Gone)),
            _ => Some(match work.view() {
                // まだ保存した形が無い作品。取り出せる文章は無い
                Some(_) if !work.is_saved() => Err(StorageError::Gone),
                Some(state) => {
                    let summary = summarize(state);
                    Ok(Reading {
                        title: summary.title,
                        count: summary.count,
                        text: export(state, None, &OPTIONS).text,
                    })
                }
                None => Err(StorageError::Gone),
            }),
        }
    })
}

fn describe(result: Result<Reading, StorageError>) -> JsValue {
    let object = Object::new();
    let set = |key: &str, value: JsValue| {
        let _ = Reflect::set(&object, &key.into(), &value);
    };
    match result {
        Ok(reading) => {
            set("title", reading.title.into());
            set("count", (reading.count as f64).into());
            set("text", reading.text.into());
        }
        Err(error) => {
            let (heading, message) = messages::cannot_open(&error);
            set("heading", heading.into());
            set("message", message.into());
        }
    }
    object.into()
}

fn after_now(run: impl FnOnce() + 'static) {
    if let Some(window) = web_sys::window() {
        let run = Closure::once_into_js(run);
        let _ =
            window.set_timeout_with_callback_and_timeout_and_arguments_0(run.unchecked_ref(), 0);
    }
}
