//! 開いている作品。本文の部品と画面の両方から使う。
//!
//! 開いた作品は、題名と字数を本棚（端末にある作品の一覧）に写す。本棚の画面はまだ無い。

use std::{
    cell::{Cell, OnceCell},
    rc::{Rc, Weak},
    sync::Arc,
};

use app::{Access, Problem, StorageError, is_name};
use editor_view::Manuscript;
use model::{Edit, Home, Op, Pos, WorkField};
use platform_web::{Closing, Session, ShelfSession};

/// アドレスに `?work=` が無いか、使えない名前のときに開く作品。本棚が無かった頃に書いた作品の名前。
const WORK: &str = "work";
pub(crate) const DEVICE: model::DeviceId = 1;

#[derive(Clone)]
pub struct Book(Rc<Inner>);

struct Inner {
    /// 裏の処理（`worker.js`）のアドレス。同じ版のものを使う
    worker: String,
    name: String,
    session: Result<Session, StorageError>,
    /// 書けるようになってから開く（[`Book::open_shelf`]）。開けなくても、作品は書ける。
    /// 本棚は作品の写しなので、失うものは無い
    shelf: OnceCell<Result<ShelfSession, StorageError>>,
    home: Cell<Option<Home>>,
    /// 利用者がここで何かを書いた
    written: Cell<bool>,
    /// 本棚に、開いた時刻を残した
    noted: Cell<bool>,
    /// ページを離れるか隠すので、本棚に写し直したい
    leaving: Cell<bool>,
}

/// アドレスの `?work=<名前>` で開く作品を決める。英小文字と数字だけの64字までを受け、
/// ほかは無いものとして、今までの `work` を開く。端末のフォルダの名前に使うため。
fn work_in(search: &str) -> String {
    let asked = search
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| pair.strip_prefix("work="));
    asked
        .filter(|name| is_name(name))
        .unwrap_or(WORK)
        .to_owned()
}

pub(crate) fn work_in_address() -> String {
    let window = web_sys::window();
    let search = window.and_then(|window| window.location().search().ok());
    work_in(&search.unwrap_or_default())
}

/// 1970年からのマイクロ秒。
fn wall() -> u64 {
    (js_sys::Date::now() * 1000.) as u64
}

impl Book {
    /// `changed` と `closing` の決まりは [`Session::open`] と同じ。
    pub fn open(
        worker: String,
        changed: impl Fn() + 'static,
        closing: impl Fn(Closing) + 'static,
    ) -> Self {
        let name = work_in_address();
        Self(Rc::new_cyclic(|weak: &Weak<Inner>| {
            let target = weak.clone();
            let changed = move || {
                if let Some(inner) = target.upgrade() {
                    inner.note();
                }
                changed();
            };
            let target = weak.clone();
            let closing = move |reason| {
                if let Some(inner) = target.upgrade().filter(|_| reason == Closing::Leaving) {
                    inner.leaving.set(true);
                }
                closing(reason);
            };
            Inner {
                session: Session::open(&worker, &name, DEVICE, changed, closing),
                worker,
                shelf: OnceCell::new(),
                name,
                home: Cell::new(None),
                written: Cell::new(false),
                noted: Cell::new(false),
                leaving: Cell::new(false),
            }
        }))
    }

    /// 本棚を開き、この作品を写す。作品と同時に開くと、書けるようになるまでが延びるので、あとで呼ぶ。
    pub fn open_shelf(&self) {
        let open = || ShelfSession::open_shelf(&self.0.worker, DEVICE, || {});
        self.0.shelf.get_or_init(open);
        self.0.note();
    }

    pub fn access(&self) -> Access {
        let session = self.0.session.as_ref();
        session.map_or(Access::Stopped, |session| {
            session.read(|work| work.access())
        })
    }

    pub fn problem(&self) -> Option<Problem> {
        match &self.0.session {
            Ok(session) => session.read(|work| work.problem().cloned()),
            Err(error) => Some(Problem::Stopped(error.clone())),
        }
    }

    /// 作品を開けたことがあるか。止まったあとも、開いていた文は読める。
    pub fn is_opened(&self) -> bool {
        let session = self.0.session.as_ref();
        session.is_ok_and(|session| session.read(|work| work.view().is_some()))
    }

    pub fn is_saved(&self) -> bool {
        let session = self.0.session.as_ref();
        session.map_or(true, |session| session.read(|work| work.is_saved()))
    }

    /// 書く場面を決める。無ければ、書けるときだけ作る。
    pub fn find_scene(&self) {
        let Ok(session) = &self.0.session else {
            return;
        };
        let found = session.read(|work| work.scene());
        let home = found.or_else(|| session.update(|work, now| work.create_scene(now).ok()));
        self.0.home.set(home);
    }

    pub fn title(&self) -> String {
        let title = |session: &Session| {
            session.read(|work| work.view().map(|view| view.work.title.clone()))
        };
        let session = self.0.session.as_ref();
        session.ok().and_then(title).unwrap_or_default()
    }

    /// 題名を変える。今は書けなければ偽。
    #[must_use]
    pub fn set_title(&self, title: String) -> bool {
        let Ok(session) = &self.0.session else {
            return false;
        };
        let op = Op::Work(WorkField::Title(title));
        let set = session.update(|work, now| work.push(op, now)).is_ok();
        self.0.written.set(self.0.written.get() || set);
        set
    }

    /// 利用者が書いたことがあるか。はじめの場面を作っただけなら偽。
    pub fn has_written(&self) -> bool {
        self.0.written.get()
    }

    pub fn take_over(&self) {
        if let Ok(session) = &self.0.session {
            session.update(|work, now| work.take_over(now));
        }
    }

    pub fn save_now(&self) {
        if let Ok(session) = &self.0.session {
            session.update(|work, now| work.save_now(now));
        }
    }
}

impl Inner {
    /// 作品が変わったとき。本棚に、開いた時刻と、題名・字数を写す。写すかどうかは本棚が決める。
    fn note(&self) {
        let (Ok(session), Some(Ok(shelf))) = (&self.session, self.shelf.get()) else {
            return;
        };
        let at = wall();
        let opened = session.read(|work| work.view().is_some());
        if opened && !self.noted.replace(true) {
            shelf.update(|shelf, now| shelf.opened(&self.name, at, now));
        }
        let (wrote, force) = (self.written.get(), self.leaving.take());
        let mirrored = session.read(|work| {
            shelf.update(|shelf, now| shelf.mirror(&self.name, work, wrote, force, now, at))
        });
        // 保存が済んでいなければ、済んだときに写す
        self.leaving.set(force && !mirrored);
    }
}

impl Manuscript for Book {
    fn write(&self, edit: &Edit) -> Option<Pos> {
        let (session, home) = (self.0.session.as_ref().ok()?, self.0.home.get()?);
        let end = session
            .update(|work, now| work.edit(home, edit, now))
            .ok()?;
        self.0.written.set(true);
        Some(end)
    }

    fn read(&self, read: &mut dyn FnMut(&[Arc<model::Paragraph>])) {
        let (Ok(session), Some(home)) = (&self.0.session, self.0.home.get()) else {
            return read(&[]);
        };
        session.read(|work| read(work.view().map_or(&[], |view| view.body(home))));
    }
}
