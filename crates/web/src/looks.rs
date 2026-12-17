//! 見た目のフォントを読む。選んだ見た目の分だけ読み、替えたときも、その見た目の分だけ読む。
//!
//! 文言用は、画面を出す前に `www/main.js` が先に読んで渡す。ここでは、まだ無い分（題名用・数字用、
//! 替えた見た目の文言用）を、画面が出たあとに読む。届くまでは、ほかの書体で出る。

use std::time::Duration;

use gpui::App;
use ui::{Kind, Role};
use wasm_bindgen::JsCast as _;

fn roles(kind: Kind) -> &'static [Role] {
    match kind {
        // 余白は、画面に同梱した書体で出す
        Kind::Margin => &[],
        Kind::Machine => &[Role::Ui, Role::Title, Role::Mono],
        _ => &[Role::Ui, Role::Title],
    }
}

/// サーバーに無いという失敗か。
fn is_gone(error: &wasm_bindgen::JsValue) -> bool {
    error
        .dyn_ref::<js_sys::Error>()
        .is_some_and(|error| error.name() == "NotFoundError")
}

/// `kind` の書体のうち、まだ読んでいないものを読み始める。
pub fn load(kind: Kind, cx: &mut App) {
    for &role in roles(kind) {
        if ui::is_loaded(kind, role) {
            continue;
        }
        let Some(name) = fonts::look_file(kind.id(), role.id()) else {
            continue;
        };
        let clock = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            let loaded = fonts::load(
                || fonts::read_file(name),
                is_gone,
                async |wait: Duration, error| {
                    note(&format!(
                        "見た目のフォントを読めません。やり直します：{error:?}"
                    ));
                    clock.timer(wait).await;
                },
            )
            .await;
            cx.update(|cx| match loaded {
                // 読んでいる間に、もう届いていたら何もしない
                Ok(bytes) if !ui::is_loaded(kind, role) => {
                    if let Err(error) = ui::register_font(kind, role, bytes, cx) {
                        note(&format!("{name} を登録できません：{error}"));
                    }
                }
                Ok(_) => {}
                Err(error) => note(&format!(
                    "見た目のフォントがサーバーにありません：{error:?}"
                )),
            });
        })
        .detach();
    }
}

/// 開発者向けの記録に残す。画面には出さない。
pub fn note(text: &str) {
    web_sys::console::warn_1(&text.into());
}
