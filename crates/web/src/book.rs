//! 開いている作品。本文の部品と画面の両方から使う。
//!
//! 開いた作品は、題名と字数を本棚（端末にある作品の一覧）に写す。本棚の記録（[`Library`]）は、
//! 作品の画面より長く生きて、作品を替えても同じものを使う。

use std::{
    cell::{Cell, OnceCell},
    rc::{Rc, Weak},
    sync::Arc,
};

use app::{Access, Problem, Spot, StorageError};
use editor_view::Manuscript;
use model::{Edit, Home, Op, Pos, WorkField};
use platform_web::{Closing, Session, ShelfSession};

pub(crate) const DEVICE: model::DeviceId = 1;

/// 端末にある作品の一覧（本棚の記録）。画面の根元が1つだけ持ち、開いた作品が写しに使う。
///
/// 書けるようになってから開く（[`Library::open`]）。開けなくても、作品は書ける。
/// 本棚は作品の写しなので、失うものは無い。
#[derive(Clone)]
pub struct Library(Rc<Shelved>);

struct Shelved {
    /// 裏の処理（`worker.js`）のアドレス。同じ版のものを使う
    worker: String,
    session: OnceCell<Result<ShelfSession, StorageError>>,
    /// 記録か、作品のフォルダの様子が変わったときに呼ぶ
    changed: Rc<dyn Fn()>,
}

impl Library {
    pub fn new(worker: String, changed: impl Fn() + 'static) -> Self {
        Self(Rc::new(Shelved {
            worker,
            session: OnceCell::new(),
            changed: Rc::new(changed),
        }))
    }

    pub fn worker(&self) -> &str {
        &self.0.worker
    }

    /// 開く。開いてあれば何もしない。
    pub fn open(&self) {
        let changed = self.0.changed.clone();
        let open = || ShelfSession::open_shelf(&self.0.worker, DEVICE, move || changed());
        self.0.session.get_or_init(open);
    }

    /// 開けているときの窓口。
    pub fn session(&self) -> Option<&ShelfSession> {
        self.0.session.get()?.as_ref().ok()
    }

    /// 本棚に書いたものが、全部端末に残っているか。開けていなければ、残すものは無い。
    pub fn is_saved(&self) -> bool {
        self.session()
            .is_none_or(|session| session.read(|shelf| shelf.is_saved()))
    }

    /// 開けなかったか、開いたあとで止まったか。
    pub fn is_stopped(&self) -> bool {
        match self.0.session.get() {
            Some(Ok(session)) => session.read(|shelf| shelf.access() == Access::Stopped),
            Some(Err(_)) => true,
            None => false,
        }
    }
}

#[derive(Clone)]
pub struct Book(Rc<Inner>);

struct Inner {
    name: String,
    session: Result<Session, StorageError>,
    library: Library,
    home: Cell<Option<Home>>,
    /// 最後に書いた所。本棚に、文の続きを写すときに使う
    last: Cell<Option<Spot>>,
    /// 最後に書いた所を作品に残した時刻（1970年からのマイクロ秒）
    remembered: Cell<u64>,
    /// 利用者がここで何かを書いた
    written: Cell<bool>,
    /// 本棚に、開いた時刻を残した
    noted: Cell<bool>,
    /// ページを離れるか隠すので、本棚に写し直したい
    leaving: Cell<bool>,
}

/// 1970年からのマイクロ秒。
fn wall() -> u64 {
    (js_sys::Date::now() * 1000.) as u64
}

impl Book {
    /// `name` は作品の名前（端末のフォルダの名前）。`changed` と `closing` の決まりは [`Session::open`] と同じ。
    pub fn open(
        worker: &str,
        name: String,
        library: Library,
        changed: impl Fn() + 'static,
        closing: impl Fn(Closing) + 'static,
    ) -> Self {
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
                session: Session::open(worker, &name, DEVICE, changed, closing),
                library,
                name,
                home: Cell::new(None),
                last: Cell::new(None),
                remembered: Cell::new(0),
                written: Cell::new(false),
                noted: Cell::new(false),
                leaving: Cell::new(false),
            }
        }))
    }

    /// 本棚を開き、この作品を写す。作品と同時に開くと、書けるようになるまでが延びるので、あとで呼ぶ。
    pub fn open_shelf(&self) {
        self.0.library.open();
        self.0.note();
    }

    /// 作品の名前。
    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// 本棚に、今の題名と字数を、時間にかかわらず写す。保存が済んでいるときに呼ぶ。
    pub fn mirror_now(&self) {
        self.0.leaving.set(true);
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

/// 開き直したとき用に、最後に書いた所を作品に残す間隔（マイクロ秒）。
const REMEMBER_EVERY: u64 = 5_000_000;

impl Inner {
    /// 最後に書いた所を作品に残す。書き続けている間は [`REMEMBER_EVERY`] おき、ページを離れるときはすぐ。
    fn remember(&self, session: &Session, at: u64, force: bool) {
        let Some(spot) = self.last.get().filter(|_| self.written.get()) else {
            return;
        };
        let due = force || at.saturating_sub(self.remembered.get()) >= REMEMBER_EVERY;
        if due && session.read(|work| work.is_saved()) {
            let _ = session.update(|work, now| work.remember(spot.home, spot.pos, now));
            self.remembered.set(at);
        }
    }

    /// 作品が変わったとき。本棚に、開いた時刻と、題名・字数を写す。写すかどうかは本棚が決める。
    fn note(&self) {
        let (Ok(session), Some(shelf)) = (&self.session, self.library.session()) else {
            return;
        };
        let at = wall();
        let opened = session.read(|work| work.view().is_some());
        if opened && !self.noted.replace(true) {
            shelf.update(|shelf, now| shelf.opened(&self.name, at, now));
        }
        let (wrote, force) = (self.written.get(), self.leaving.take());
        self.remember(session, at, force);
        let mirrored = session.read(|work| {
            shelf.update(|shelf, now| {
                shelf.mirror(&self.name, work, self.last.get(), wrote, force, now, at)
            })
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
        self.0.last.set(Some(Spot { home, pos: end }));
        Some(end)
    }

    fn resume(&self) -> Option<Pos> {
        let (session, home) = (self.0.session.as_ref().ok()?, self.0.home.get()?);
        session.read(|work| work.resume(home))
    }

    fn read(&self, read: &mut dyn FnMut(&[Arc<model::Paragraph>])) {
        let (Ok(session), Some(home)) = (&self.0.session, self.0.home.get()) else {
            return read(&[]);
        };
        session.read(|work| read(work.view().map_or(&[], |view| view.body(home))));
    }
}
