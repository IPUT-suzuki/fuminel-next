//! 開いている作品（と、本棚）に、時計とタブの出来事をつなぐ。

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use app::{Event, Machine, Shelf, StorageError, Work};
use model::DeviceId;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{EventTarget, VisibilityState};

use crate::{browser, client::WebStorage, store::Store, works::WebWorks};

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
///
/// 本棚の記録も、同じ形で開く（[`Self::open_shelf`]）。
pub struct Session<M = Work<WebStorage>>(Rc<Inner<M>>);

/// 窓口を作り直して開き直す。壊れた本棚を、別の名前で残して作り直すとき
type Restart<M> = Box<dyn Fn(&Rc<Inner<M>>)>;

struct Inner<M> {
    work: RefCell<M>,
    /// 起きる約束をしている時刻のうち、一番早いもの
    waking: Cell<Option<Duration>>,
    changed: Box<dyn Fn()>,
    closing: Box<dyn Fn(Closing)>,
    restart: Option<Restart<M>>,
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
        let storage = WebStorage::start(worker_url, &Store::Work(work.to_owned()))?;
        let make =
            move |storage, now, _: &Weak<Inner<Work<WebStorage>>>| Work::new(storage, device, now);
        Ok(Self::start(storage, make, changed, closing, None))
    }
}

/// 本棚の記録。作品の一覧を、端末のほかの作品と同じ形で持つ。
type Opened = Shelf<WebStorage, WebWorks>;
pub type ShelfSession = Session<Opened>;

impl ShelfSession {
    /// `changed` は、本棚の記録か、作品のフォルダの様子が変わったときに呼ぶ。
    ///
    /// 作品のフォルダの名前をすぐ聞き、本棚に無い作品を足す。記録が壊れていたら、別の名前で残して
    /// 作り直す。
    pub fn open_shelf(
        worker_url: &str,
        device: DeviceId,
        changed: impl Fn() + 'static,
    ) -> Result<Self, StorageError> {
        let storage = WebStorage::start(worker_url, &Store::Shelf)?;
        let make = move |storage, now, weak: &Weak<Inner<Opened>>| {
            let works = WebWorks::default();
            let target = weak.clone();
            works.listen(move |event| {
                if let Some(inner) = target.upgrade() {
                    let now = browser::clock();
                    inner.work.borrow_mut().handle_works(event, now);
                    inner.settled();
                }
            });
            Shelf::new(storage, works, device, now)
        };
        let url = worker_url.to_owned();
        let restart = move |inner: &Rc<Inner<Opened>>| {
            // 作り直せなければ、今の窓口のまま止まっている
            if let Ok(mut storage) = WebStorage::start(&url, &Store::Shelf) {
                inner.listen(&mut storage);
                let now = browser::clock();
                inner.work.borrow_mut().restart(storage, now);
                inner.settled();
            }
        };
        let restart: Restart<Opened> = Box::new(restart);
        Ok(Self::start(storage, make, changed, |_| {}, Some(restart)))
    }
}

impl<M: Machine + 'static> Session<M> {
    fn start(
        storage: WebStorage,
        make: impl FnOnce(WebStorage, Duration, &Weak<Inner<M>>) -> M,
        changed: impl Fn() + 'static,
        closing: impl Fn(Closing) + 'static,
        restart: Option<Restart<M>>,
    ) -> Self {
        let inner = Rc::new_cyclic(|weak: &Weak<Inner<M>>| {
            let mut storage = storage;
            Inner::<M>::attach(&mut storage, weak);
            Inner {
                work: RefCell::new(make(storage, browser::clock(), weak)),
                waking: Cell::new(None),
                changed: Box::new(changed),
                closing: Box::new(closing),
                restart,
                missed: Cell::new(false),
                leaving: save_when_leaving(weak),
            }
        });
        inner.wake();
        Self(inner)
    }

    pub fn read<T>(&self, run: impl FnOnce(&M) -> T) -> T {
        run(&self.0.work.borrow())
    }

    /// 書き換える。今の時刻を渡すので、そのまま [`Work`] か [`Shelf`] の操作に渡す。
    pub fn update<T>(&self, run: impl FnOnce(&mut M, Duration) -> T) -> T {
        let result = run(&mut self.0.work.borrow_mut(), browser::clock());
        self.0.wake();
        result
    }
}

impl<M: Machine + 'static> Inner<M> {
    /// 窓口の出来事を、`weak` の先へ渡す。
    fn attach(storage: &mut WebStorage, weak: &Weak<Self>) {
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
                inner.settled();
            }
        });
    }

    fn listen(self: &Rc<Self>, storage: &mut WebStorage) {
        Self::attach(storage, &Rc::downgrade(self));
    }

    /// 出来事を渡したあと。窓口の作り直しを頼み、次に起きる時刻を決め、知らせる。
    fn settled(self: &Rc<Self>) {
        if self.restart.is_some() && self.work.borrow().wants_restart() {
            // 窓口の出来事を受けている最中に、その窓口を手放さない
            let target = Rc::downgrade(self);
            browser::after(Duration::ZERO, move || {
                let Some(inner) = target.upgrade() else {
                    return;
                };
                if let Some(restart) = inner
                    .restart
                    .as_ref()
                    .filter(|_| inner.work.borrow().wants_restart())
                {
                    restart(&inner);
                }
            });
        }
        self.wake();
        (self.changed)();
    }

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
            let before = inner.work.borrow().shown();
            inner.work.borrow_mut().tick(browser::clock());
            inner.wake();
            if before != inner.work.borrow().shown() {
                inner.settled();
            }
        });
    }
}

impl<M> Drop for Inner<M> {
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
fn save_when_leaving<M: Machine + 'static>(inner: &Weak<Inner<M>>) -> Vec<Listener> {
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
        (document.into(), "visibilitychange", hidden),
        (window.into(), "beforeunload", left),
    ];
    for (target, name, listener) in &listeners {
        let added =
            target.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref());
        added.expect("聞き手は、いつも足せる");
    }
    listeners
}

fn save_now<M: Machine>(target: &Weak<Inner<M>>) {
    if let Some(inner) = target.upgrade() {
        (inner.closing)(Closing::Leaving);
        inner.work.borrow_mut().save_now(browser::clock());
    }
}
