//! ブラウザの機能のうち、`web-sys` に無いか、無いブラウザで止まってしまうもの。

use std::time::Duration;

use app::StorageError;
use js_sys::{Function, JsString, Promise, Reflect};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{AbortSignal, FileSystemDirectoryHandle, FileSystemFileHandle};

// 古いブラウザや https でないページでは、関数や `navigator.locks` そのものが無い。
// `catch` を付けて、無いときもエラーとして受け取る
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = ["navigator", "storage"], js_name = getDirectory)]
    fn get_directory() -> Result<Promise, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["navigator", "storage"])]
    fn persist() -> Result<Promise, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["navigator", "storage"])]
    fn persisted() -> Result<Promise, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["navigator", "storage"])]
    fn estimate() -> Result<Promise, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["navigator", "locks"], js_name = request)]
    fn request_lock(name: &str, options: &JsValue, run: &Function) -> Result<Promise, JsValue>;

    type AccessHandles;
    #[wasm_bindgen(catch, method, structural, js_name = createSyncAccessHandle)]
    fn create(this: &AccessHandles) -> Result<Promise, JsValue>;

    #[wasm_bindgen(js_name = setTimeout)]
    fn set_timeout(run: &Function, ms: f64) -> JsValue;

    #[wasm_bindgen(js_namespace = performance)]
    fn now() -> f64;
}

/// 空きが足りなくなっても、端末に保存したものを勝手に消さないよう、ブラウザに頼む。
///
/// Firefox は利用者に許可を求めるので、何かを書いて保存したあとに呼ぶ。断られても、保存は続けられる。
pub fn keep_data() {
    if let Ok(promise) = persist() {
        spawn_local(async move {
            let _ = JsFuture::from(promise).await;
        });
    }
}

/// この端末の保存で、いま使っている量（バイト）。読めないブラウザでは `None`。
pub async fn usage() -> Option<u64> {
    let found = JsFuture::from(estimate().ok()?).await.ok()?;
    let used = Reflect::get(&found, &"usage".into()).ok()?.as_f64()?;
    (used >= 0.).then_some(used as u64)
}

/// ブラウザが、空きが足りなくても保存したものを消さないと約束しているか。読めないブラウザでは `None`。
pub async fn is_kept() -> Option<bool> {
    JsFuture::from(persisted().ok()?).await.ok()?.as_bool()
}

/// 消さないよう、利用者が自分で頼んだとき（「頼む」を押したとき）に呼ぶ。答えは「約束した」か「断った」。
///
/// Firefox は許可を求めるので、押した指の続きで `persist()` を呼ぶ。呼び出しは、この関数を呼んだ時点で済ませ、
/// 返す先で答えを待つ。読めないブラウザでは `None`。
pub fn ask_keep() -> impl std::future::Future<Output = Option<bool>> {
    let promise = persist().ok();
    async move { JsFuture::from(promise?).await.ok()?.as_bool() }
}

/// 戻らない時計の時刻。
pub fn clock() -> Duration {
    Duration::from_secs_f64(now() / 1000.)
}

pub fn after(wait: Duration, run: impl FnOnce() + 'static) {
    // 切り捨てると、時刻の少し前に呼ばれて空振りする
    let ms = (wait.as_secs_f64() * 1000.).ceil();
    set_timeout(Closure::once_into_js(run).unchecked_ref(), ms);
}

pub async fn sleep(wait: Duration) {
    let promise = Promise::new(&mut |resolve, _| {
        after(wait, move || {
            let _ = resolve.call0(&JsValue::NULL);
        });
    });
    let _ = JsFuture::from(promise).await;
}

pub async fn root() -> Result<FileSystemDirectoryHandle, JsValue> {
    Ok(JsFuture::from(get_directory()?).await?.unchecked_into())
}

pub async fn access_handle(
    file: &FileSystemFileHandle,
) -> Result<web_sys::FileSystemSyncAccessHandle, JsValue> {
    let file: &AccessHandles = file.unchecked_ref();
    Ok(JsFuture::from(file.create()?).await?.unchecked_into())
}

/// 取った鍵。タブや裏の処理が終わったときも、ブラウザが返す。
pub struct Lock {
    release: Function,
}

impl Lock {
    /// 取れるまで待つ。`signal` でやめると、その理由をエラーで返す。
    pub async fn take(name: &str, signal: &AbortSignal) -> Result<Self, JsValue> {
        let options = js_sys::Object::new();
        Reflect::set(&options, &"signal".into(), signal)?;
        let mut release = None;
        let held = Promise::new(&mut |resolve, _| release = Some(resolve));
        let mut requested = Ok(());
        let taken = Promise::new(&mut |resolve, reject| {
            let held = held.clone();
            // 返した Promise が終わるまで、鍵を持ち続ける
            let run = Closure::once_into_js(move || {
                let _ = resolve.call0(&JsValue::NULL);
                held
            });
            match request_lock(name, &options, run.unchecked_ref()) {
                Ok(request) => spawn_local(async move {
                    if let Err(error) = JsFuture::from(request).await {
                        let _ = reject.call1(&JsValue::NULL, &error);
                    }
                }),
                Err(error) => requested = Err(error),
            }
        });
        requested?;
        JsFuture::from(taken).await?;
        let release = release.expect("Promise はすぐに作られる");
        Ok(Self { release })
    }

    /// 今すぐ取れなければ待たずに `None`。
    pub async fn try_take(name: &str) -> Result<Option<Self>, JsValue> {
        let options = js_sys::Object::new();
        Reflect::set(&options, &"ifAvailable".into(), &true.into())?;
        let mut release = None;
        let held = Promise::new(&mut |resolve, _| release = Some(resolve));
        let mut requested = Ok(());
        let answer = Promise::new(&mut |resolve, reject| {
            let held = held.clone();
            // 取れたときは、返した Promise が終わるまで鍵を持ち続ける。取れなければ、鍵は null
            let run = Closure::once_into_js(move |lock: JsValue| {
                let taken = !lock.is_null();
                let _ = resolve.call1(&JsValue::NULL, &taken.into());
                if taken {
                    held.into()
                } else {
                    JsValue::UNDEFINED
                }
            });
            match request_lock(name, &options, run.unchecked_ref()) {
                Ok(request) => spawn_local(async move {
                    if let Err(error) = JsFuture::from(request).await {
                        let _ = reject.call1(&JsValue::NULL, &error);
                    }
                }),
                Err(error) => requested = Err(error),
            }
        });
        requested?;
        let taken = JsFuture::from(answer).await?.is_truthy();
        let release = release.expect("Promise はすぐに作られる");
        Ok(taken.then_some(Self { release }))
    }

    pub fn release(self) {
        let _ = self.release.call0(&JsValue::NULL);
    }
}

/// 新しい作品の名前に使う、16バイトの乱数の16進。
pub fn random_name() -> Option<String> {
    let crypto = web_sys::window()?.crypto().ok()?;
    let mut bytes = [0u8; 16];
    crypto.get_random_values_with_u8_array(&mut bytes).ok()?;
    Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// 例外の `name`（`QuotaExceededError` など）。
fn name_of(error: &JsValue) -> String {
    let name = Reflect::get(error, &"name".into()).ok();
    name.and_then(|name| name.as_string()).unwrap_or_default()
}

fn describe(error: &JsValue) -> String {
    let text = error.dyn_ref::<js_sys::Object>().map(|e| e.to_string());
    text.or_else(|| error.dyn_ref::<JsString>().cloned())
        .map_or_else(|| format!("{error:?}"), String::from)
}

/// 読み書きの失敗。
pub fn failed(error: JsValue) -> StorageError {
    match &*name_of(&error) {
        "QuotaExceededError" => StorageError::Full,
        _ => StorageError::Other(describe(&error)),
    }
}

/// 置き場や鍵を使い始めるときの失敗。機能が無いか、許されていないものを分ける。
pub fn unavailable(error: JsValue) -> StorageError {
    match &*name_of(&error) {
        "TypeError" | "SecurityError" | "NotSupportedError" => {
            StorageError::Unsupported(describe(&error))
        }
        _ => failed(error),
    }
}
