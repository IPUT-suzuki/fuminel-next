//! 開いている作品に、時計とタブの出来事をつなぐ。

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use app::{StorageError, Work};
use model::DeviceId;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{Document, VisibilityState};

use crate::{browser, client::WebStorage};

/// 画面が持つ、開いている1つの作品。手放すと、裏の処理も終わる。
///
/// 手放す前に、`Work::is_saved` を見て、保存し終えるのを待つ。
pub struct Session(Rc<Inner>);

struct Inner {
    work: RefCell<Work<WebStorage>>,
    /// 起きる約束をしている時刻のうち、一番早いもの
    waking: Cell<Option<Duration>>,
    changed: Box<dyn Fn()>,
    page: Option<(Document, Closure<dyn FnMut()>)>,
}

impl Session {
    /// `worker_url` は `web/worker.js` を置いた場所。`work` は作品の名前で、置き場のフォルダになる。
    ///
    /// 開き終わったとき、保存が済んだとき、書けるかどうかが変わったときに `changed` を呼ぶ。
    pub fn open(
        worker_url: &str,
        work: &str,
        device: DeviceId,
        changed: impl Fn() + 'static,
    ) -> Result<Self, StorageError> {
        let storage = WebStorage::start(worker_url, work)?;
        let inner = Rc::new_cyclic(|weak: &Weak<Inner>| {
            let mut storage = storage;
            let target = weak.clone();
            storage.listen(move |event| {
                if let Some(inner) = target.upgrade() {
                    let now = browser::clock();
                    inner.work.borrow_mut().handle(event, now);
                    inner.wake();
                    (inner.changed)();
                }
            });
            Inner {
                work: RefCell::new(Work::new(storage, device)),
                waking: Cell::new(None),
                changed: Box::new(changed),
                page: save_when_hidden(weak.clone()),
            }
        });
        Ok(Self(inner))
    }

    pub fn read<T>(&self, run: impl FnOnce(&Work<WebStorage>) -> T) -> T {
        run(&self.0.work.borrow())
    }

    /// 作品を書き換える。今の時刻を渡すので、そのまま [`Work`] の操作に渡す。
    pub fn update<T>(&self, run: impl FnOnce(&mut Work<WebStorage>, Duration) -> T) -> T {
        let result = run(&mut self.0.work.borrow_mut(), browser::clock());
        self.0.wake();
        result
    }
}

impl Inner {
    /// 次に保存する時刻に起きる。早まったら約束を足し、遅れたら起きたときに決め直す。
    fn wake(self: &Rc<Self>) {
        let Some(at) = self.work.borrow().wake_at() else {
            return;
        };
        if self.waking.get().is_some_and(|waking| waking <= at) {
            return;
        }
        self.waking.set(Some(at));
        let target = Rc::downgrade(self);
        browser::after(at.saturating_sub(browser::clock()), move || {
            let Some(inner) = target.upgrade() else {
                return;
            };
            if inner.waking.get() == Some(at) {
                inner.waking.set(None);
            }
            inner.work.borrow_mut().tick(browser::clock());
            inner.wake();
        });
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some((document, listener)) = &self.page {
            let listener = listener.as_ref().unchecked_ref();
            let _ = document.remove_event_listener_with_callback(HIDDEN, listener);
        }
    }
}

const HIDDEN: &str = "visibilitychange";

/// 隠れたタブは、時計が遅れるうえ、そのまま閉じられたり捨てられたりする。
fn save_when_hidden(target: Weak<Inner>) -> Option<(Document, Closure<dyn FnMut()>)> {
    let document = web_sys::window()?.document()?;
    let page = document.clone();
    let listener = Closure::<dyn FnMut()>::new(move || {
        let hidden = page.visibility_state() == VisibilityState::Hidden;
        if let Some(inner) = target.upgrade().filter(|_| hidden) {
            inner.work.borrow_mut().save_now();
        }
    });
    let added =
        document.add_event_listener_with_callback(HIDDEN, listener.as_ref().unchecked_ref());
    added.is_ok().then_some((document, listener))
}
