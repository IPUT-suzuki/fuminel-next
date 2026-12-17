//! ブラウザのアドレスと履歴。読み書きの決まりは `app::work_in`・`app::with_work`。
//!
//! 行き来はページを読み直さず、`history.pushState` で `work` だけを替える。ほかの指定（`?check` など）と、
//! アドレスの `#` 以降は残す。

use app::{with_work, work_in};
use wasm_bindgen::{JsCast, closure::Closure};

/// 履歴の足し方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 「戻る」で今の所に戻れるよう、新しく足す
    Push,
    /// 今の項目を書き換える。アドレスを、画面に合わせ直すとき
    Replace,
}

/// 今のアドレスが指す作品。無いか、使えない名前なら `None`（本棚）。
pub fn current() -> Option<String> {
    let window = web_sys::window()?;
    work_in(&window.location().search().ok()?)
}

/// アドレスの `work` を替える。同じなら何もしない。
pub fn go(work: Option<&str>, mode: Mode) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let location = window.location();
    let search = location.search().unwrap_or_default();
    // 使えない名前が書いてあるときも、本棚として同じとみなす（書き換えない）
    if current().as_deref() == work && (work.is_some() || work_in(&search).is_none()) {
        return;
    }
    let path = location.pathname().unwrap_or_default();
    let hash = location.hash().unwrap_or_default();
    let url = format!("{path}{}{hash}", with_work(&search, work));
    let Ok(history) = window.history() else {
        return;
    };
    let _ = match mode {
        Mode::Push => history.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url)),
        Mode::Replace => {
            history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url))
        }
    };
}

/// 「戻る」「進む」を聞く。手放すと聞くのをやめる。
pub struct Listener(Closure<dyn FnMut()>);

impl Drop for Listener {
    fn drop(&mut self) {
        if let Some(window) = web_sys::window() {
            let function = self.0.as_ref().unchecked_ref();
            let _ = window.remove_event_listener_with_callback("popstate", function);
        }
    }
}

/// 「戻る」「進む」でアドレスが替わったときに、新しいアドレスが指す作品を渡す。
pub fn listen(run: impl Fn(Option<String>) + 'static) -> Listener {
    let closure = Closure::<dyn FnMut()>::new(move || run(current()));
    if let Some(window) = web_sys::window() {
        let added =
            window.add_event_listener_with_callback("popstate", closure.as_ref().unchecked_ref());
        added.expect("リスナーは、いつも足せる");
    }
    Listener(closure)
}
