//! 開いている作品。本文の部品と画面の両方から使う。
//!
//! 開いた作品は、題名と字数を本棚（端末にある作品の一覧）に写す。本棚の記録（[`Library`]）は、
//! 作品の画面より長く生きて、作品を替えても同じものを使う。

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
    sync::Arc,
};

use app::{Access, Add, Problem, Seat, Spot, Spots, StorageError, WriteError, insert_place};
use editor_view::Manuscript;
use model::{Edit, Home, Kind, NodeId, Op, Part, Pos, State, WorkField};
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
    /// この端末で、場面ごとに書いていた位置と、最後に書いていた場面
    spots: RefCell<Spots>,
    /// 最後に書いた所。本棚に、文の続きを写すときに使う
    last: Cell<Option<Spot>>,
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
                spots: RefCell::new(crate::spots::load(&name)),
                session: Session::open(worker, &name, DEVICE, changed, closing),
                library,
                name,
                home: Cell::new(None),
                last: Cell::new(None),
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
        // 今の場面があればそれ、無ければ、この端末で最後に書いていた場面（使えなければ読む順で最初の場面）
        let remembered = self.0.home.get().map(|home| home.node);
        let remembered = remembered.or_else(|| self.0.spots.borrow().last());
        let found = session.read(|work| work.scene_from(remembered));
        let home = found.or_else(|| session.update(|work, now| work.create_first(now).ok()));
        self.0.home.set(home);
    }

    /// 今の場面の節。
    pub fn scene_node(&self) -> Option<NodeId> {
        self.0.home.get().map(|home| home.node)
    }

    /// 今の場面。決めていなければ、この端末で最後に書いていた場面。作品を書ける形にしないで読める。
    pub fn last_scene(&self) -> Option<NodeId> {
        self.scene_node().or_else(|| self.0.spots.borrow().last())
    }

    /// 試験と写真のために、今の場面の最後に段落を足す。書けなければ偽。
    pub fn seed_paragraph(&self, content: model::Content) -> bool {
        let (Ok(session), Some(home)) = (&self.0.session, self.0.home.get()) else {
            return false;
        };
        let added = session.update(|work, now| work.append_paragraph(home, content, now));
        added.is_ok()
    }

    /// 書く場面を替える。最後に書いていた場面として、端末に残す。
    pub fn set_scene(&self, node: NodeId) {
        self.0.home.set(Some(Home {
            node,
            part: Part::Body,
        }));
        self.0.spots.borrow_mut().set_last(node);
        self.save_spots();
    }

    /// この端末で覚えている、場面の位置。
    pub fn seat(&self, node: NodeId) -> Option<Seat> {
        self.0.spots.borrow().seat(node)
    }

    /// 場面の位置を覚える。端末に書くのは [`Self::save_spots`]。
    pub fn keep_seat(&self, node: NodeId, seat: Seat) {
        self.0.spots.borrow_mut().remember(node, seat);
    }

    /// 覚えた位置を端末に書く。場面を移るときと、ページを隠す・離れるときだけ呼ぶ。
    pub fn save_spots(&self) {
        crate::spots::save(&self.0.name, &self.0.spots.borrow());
    }

    /// 試験と写真のために、作品の最後に木を足す。書けなければ偽。
    pub fn seed_tree(&self, seeds: &[app::TreeSeed]) -> bool {
        let Ok(session) = &self.0.session else {
            return false;
        };
        session
            .update(|work, now| work.seed_tree(seeds, now))
            .is_ok()
    }

    /// 今の場面の近くに、章・話・場面を足す。足した所で書く場面を返す（章は、中の話の場面）。
    /// 書けなければ `None`。
    pub fn add(&self, add: Add) -> Option<NodeId> {
        let session = self.0.session.as_ref().ok()?;
        let current = self.scene_node();
        let made = session.update(|work, now| {
            let state = work.view().ok_or(WriteError::NotWriting)?;
            let place = insert_place(state, current, add);
            let made = work.create(place.kind, place.parent, place.after, "", now)?;
            if add == Add::Chapter {
                // 空の章だけでは、続けて話を足しても新しい章に入らない
                return work.create(Kind::Episode, Some(made.node), None, "", now);
            }
            Ok(made)
        });
        let made = made.ok()?;
        self.0.written.set(true);
        made.scene
    }

    /// 章・話・場面の題名を変える。書けなければ偽。
    #[must_use]
    pub fn set_node_title(&self, node: NodeId, title: &str) -> bool {
        let Ok(session) = &self.0.session else {
            return false;
        };
        let set = session
            .update(|work, now| work.set_title(node, title, now))
            .is_ok();
        self.0.written.set(self.0.written.get() || set);
        set
    }

    /// 節を、`parent` の下の `after` のすぐ後ろへ動かす。今の場面は替えない。動かせなければ偽。
    pub fn move_node(&self, node: NodeId, parent: Option<NodeId>, after: Option<NodeId>) -> bool {
        let Ok(session) = &self.0.session else {
            return false;
        };
        let moved = session
            .update(|work, now| work.move_node(node, parent, after, now))
            .is_ok();
        self.0.written.set(self.0.written.get() || moved);
        moved
    }

    /// 節をロックする・外す。話・章は下の場面の全部。今は書けなければ偽。
    pub fn set_node_locked(&self, node: NodeId, locked: bool) -> bool {
        let Ok(session) = &self.0.session else {
            return false;
        };
        let set = session
            .update(|work, now| work.set_locked(node, locked, now))
            .is_ok();
        self.0.written.set(self.0.written.get() || set);
        set
    }

    /// 今の場面がロックされているか。
    pub fn scene_locked(&self) -> bool {
        let Some(home) = self.0.home.get() else {
            return false;
        };
        self.with_state(|state| state.is_locked(home))
            .unwrap_or(false)
    }

    /// 作品の今の状態を読む。開けていなければ `None`。
    pub fn with_state<R>(&self, read: impl FnOnce(&State) -> R) -> Option<R> {
        let session = self.0.session.as_ref().ok()?;
        session.read(|work| work.view().map(read))
    }

    /// 節の題名。節が無ければ `None`。
    pub fn node_title(&self, node: NodeId) -> Option<String> {
        self.with_state(|state| state.nodes.get(&node).map(|found| found.title.clone()))
            .flatten()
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

    /// 読み込みのために、作品の最後に話と空の場面を作る。話の節と、場面の本文を返す。書けなければ `None`。
    pub fn begin_episode(&self, title: &str, scenes: usize) -> Option<(NodeId, Vec<Home>)> {
        let session = self.0.session.as_ref().ok()?;
        let made = session.update(|work, now| work.begin_episode(None, title, scenes, now));
        self.0.written.set(self.0.written.get() || made.is_ok());
        made.ok()
    }

    /// 読み込みのために、場面の終わりに段落をまとめて足す。書けなければ偽。
    pub fn append_paragraphs(&self, home: Home, paragraphs: Vec<model::Content>) -> bool {
        let Ok(session) = &self.0.session else {
            return false;
        };
        session
            .update(|work, now| work.append_paragraphs(home, paragraphs, now))
            .is_ok()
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
    /// 最後に書いた所を作品に残す。保存が済むたびに、前に残した所と違うときだけ書く（同じなら何も書かない）。
    /// 間隔を空けると、書き終えた所が古いまま残ることがある（最後の保存が間隔の内に済むと、次の保存まで書かれない）。
    fn remember(&self, session: &Session) {
        let Some(spot) = self.last.get().filter(|_| self.written.get()) else {
            return;
        };
        if session.read(|work| work.is_saved()) {
            let _ = session.update(|work, now| work.remember(spot.home, spot.pos, now));
            // この端末で最後に書いていた場面。違うときだけ端末に書く
            if self.spots.borrow().last() != Some(spot.home.node) {
                self.spots.borrow_mut().set_last(spot.home.node);
                crate::spots::save(&self.name, &self.spots.borrow());
            }
        }
    }

    /// 作品が変わったとき。本棚に、開いた時刻と、題名・字数を写す。写すかどうかは本棚が決める。
    fn note(&self) {
        let Ok(session) = &self.session else {
            return;
        };
        let Some(shelf) = self.library.session() else {
            // 本棚を開けていなくても、開き直したときの所は残す
            self.remember(session);
            return;
        };
        let at = wall();
        let opened = session.read(|work| work.view().is_some());
        if opened && !self.noted.replace(true) {
            shelf.update(|shelf, now| shelf.opened(&self.name, at, now));
        }
        let (wrote, force) = (self.written.get(), self.leaving.take());
        let mirrored = session.read(|work| {
            shelf.update(|shelf, now| {
                shelf.mirror(&self.name, work, self.last.get(), wrote, force, now, at)
            })
        });
        // 保存が済んでいなければ、済んだときに写す
        self.leaving.set(force && !mirrored);
        // 本棚への写しを先にする（作品に書くと、保存が済むまで写せない）
        self.remember(session);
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
