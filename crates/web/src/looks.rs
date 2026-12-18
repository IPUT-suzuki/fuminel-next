//! 見た目のフォントを読む。選んだ見た目の分だけ読み、替えたときも、その見た目の分だけ読む。
//!
//! 文言用は、画面を出す前に `www/main.js` が先に読んで渡す。ここでは、まだ無い分（題名用・数字用、
//! 替えた見た目の文言用）を、画面が出たあとに読む。届くまでは、ほかの書体で出る。

use std::cell::RefCell;
use std::collections::HashSet;
use std::time::Duration;

use gpui::App;
use ui::{Kind, Role};
use wasm_bindgen::JsCast as _;

thread_local! {
    /// 読んでいる最中の書体。同じ書体を重ねて読まないために持つ。
    static LOADING: RefCell<HashSet<(Kind, Role)>> = RefCell::new(HashSet::new());
}

/// ページの中で読んでいる見た目の書体の数。試験で使う。
pub fn loading() -> u32 {
    LOADING.with(|loading| loading.borrow().len() as u32)
}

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

/// 画面で使っている見た目（全体と、部品ごとの差し替え）の書体を、すべて読み始める。
pub fn load_used(cx: &mut App) {
    let look = ui::look(cx);
    let tuning = look.tuning;
    for kind in std::iter::once(look.kind).chain(tuning.parts.into_iter().flatten()) {
        load(kind, cx);
    }
}

/// `kind` の書体のうち、まだ読んでいないものを読み始める。
fn load(kind: Kind, cx: &mut App) {
    for &role in roles(kind) {
        // 読み終えたか、もう読んでいる最中なら、重ねて読まない
        if ui::is_loaded(kind, role)
            || !LOADING.with(|loading| loading.borrow_mut().insert((kind, role)))
        {
            continue;
        }
        let Some(name) = fonts::look_file(kind.id(), role.id()) else {
            LOADING.with(|loading| loading.borrow_mut().remove(&(kind, role)));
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
                // 読んでいる間に、もう届いていたか、その見た目を画面で使わなくなっていたら、登録しない
                // （登録すると画面全体を描き直す）。使うかは、届いたときに確かめる
                Ok(bytes) if !ui::is_loaded(kind, role) && ui::look(cx).uses(kind) => {
                    if let Err(error) = ui::register_font(kind, role, bytes, cx) {
                        note(&format!("{name} を登録できません：{error}"));
                    }
                }
                Ok(_) => {}
                Err(error) => note(&format!(
                    "見た目のフォントがサーバーにありません：{error:?}"
                )),
            });
            // どの枝でも消す。登録の後なので、数が0になったときには、描き直すことが決まっている
            LOADING.with(|loading| loading.borrow_mut().remove(&(kind, role)));
        })
        .detach();
    }
}

/// 開発者向けの記録に残す。画面には出さない。
pub fn note(text: &str) {
    web_sys::console::warn_1(&text.into());
}
