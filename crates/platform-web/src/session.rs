//! 開いている作品に、時計とタブの出来事をつなぐ。

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use app::{Event, StorageError, Work};
use model::DeviceId;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{EventTarget, VisibilityState};

use crate::{browser, client::WebStorage};

/// もうすぐ書けなくなる理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    /// 別のタブに編集を移す
    HandingOver,
    /// ページが隠れるか、離れる。戻ってくることもある
    Leaving,
}

/// 画面が持つ、開いている1つの作品。手放すと、裏の処理も終わる。
///
/// 手放す前に、`Work::is_saved` を見て、保存し終えるのを待つ。
pub struct Session(Rc<Inner>);

struct Inner {
    work: RefCell<Work<WebStorage>>,
    /// 起きる約束をしている時刻のうち、一番早いもの
    waking: Cell<Option<Duration>>,
    changed: Box<dyn Fn()>,
    closing: Box<dyn Fn(Closing)>,
    /// 隠れている間に、別のタブが保存した。見えるようになったら読み直す
    missed: Cell<bool>,
    leaving: Vec<Listener>,
}

impl Session {
    /// `worker_url` は `web/worker.js` を置いた場所。`work` は作品の名前で、置き場のフォルダになる。
    ///
    /// 開き終わったとき、保存が済んだとき、別のタブが保存したものを読み直したとき、書けるかどうかや
    /// 知らせることが変わったときに `changed` を呼ぶ。
    ///
    /// 別のタブに編集を移すときと、ページが隠れるか離れるときは、残りを保存する前に `closing` を
    /// 呼ぶ。この中ではまだ [`Self::update`] で書けるので、打ちかけの文字を入れる。
    pub fn open(
        worker_url: &str,
        work: &str,
        device: DeviceId,
        changed: impl Fn() + 'static,
        closing: impl Fn(Closing) + 'static,
    ) -> Result<Self, StorageError> {
        let storage = WebStorage::start(worker_url, work)?;
        let inner = Rc::new_cyclic(|weak: &Weak<Inner>| {
            let mut storage = storage;
            let target = weak.clone();
            storage.listen(move |event| {
                if let Some(inner) = target.upgrade() {
                    if matches!(event, Event::Changed) && is_hidden() {
                        return inner.missed.set(true);
                    }
                    if matches!(event, Event::Asked) {
                        (inner.closing)(Closing::HandingOver);
                    }
                    let now = browser::clock();
                    inner.work.borrow_mut().handle(event, now);
                    inner.wake();
                    (inner.changed)();
                }
            });
            Inner {
                work: RefCell::new(Work::new(storage, device, browser::clock())),
                waking: Cell::new(None),
                changed: Box::new(changed),
                closing: Box::new(closing),
                missed: Cell::new(false),
                leaving: save_when_leaving(weak),
            }
        });
        inner.wake();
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
            let shown = |work: &Work<WebStorage>| (work.access(), work.problem().cloned());
            let before = shown(&inner.work.borrow());
            inner.work.borrow_mut().tick(browser::clock());
            inner.wake();
            if before != shown(&inner.work.borrow()) {
                (inner.changed)();
            }
        });
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        for (target, name, listener) in &self.leaving {
            let listener = listener.as_ref().unchecked_ref();
            let _ = target.remove_event_listener_with_callback(name, listener);
        }
    }
}

fn is_hidden() -> bool {
    let document = web_sys::window().and_then(|window| window.document());
    document.is_some_and(|document| document.visibility_state() == VisibilityState::Hidden)
}

type Listener = (EventTarget, &'static str, Closure<dyn FnMut()>);

/// 隠れたタブは、時計が遅れるうえ、そのまま閉じられたり捨てられたりする。
///
/// ページを離れるときは、Firefox では隠れた合図が遅く、裏の処理が先に終わってしまうので、
/// その前の `beforeunload` でも保存する。
fn save_when_leaving(inner: &Weak<Inner>) -> Vec<Listener> {
    let Some(window) = web_sys::window() else {
        return Vec::new();
    };
    let Some(document) = window.document() else {
        return Vec::new();
    };
    let page = document.clone();
    let target = inner.clone();
    let hidden = Closure::<dyn FnMut()>::new(move || {
        if page.visibility_state() == VisibilityState::Hidden {
            save_now(&target);
        } else if let Some(inner) = target.upgrade().filter(|inner| inner.missed.take()) {
            let mut work = inner.work.borrow_mut();
            work.handle(Event::Changed, browser::clock());
        }
    });
    let target = inner.clone();
    let left = Closure::<dyn FnMut()>::new(move || save_now(&target));
    let listeners: Vec<Listener> = vec![
        (document.into(), "visibilitychanged", hidden),
        (window.into(), "beforeunload", left),
    ];
    for (target, name, listener) in &listeners {
        let added =
            target.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref());
        added.expect("聞き手は、いつも足せる");
    }
    listeners
}

fn save_now(target: &Weak<Inner>) {
    if let Some(inner) = target.upgrade() {
        (inner.closing)(Closing::Leaving);
        inner.work.borrow_mut().save_now(browser::clock());
    }
}
