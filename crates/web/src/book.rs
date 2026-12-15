//! 開いている作品。本文の部品と画面の両方から使う。

use std::{cell::Cell, rc::Rc, sync::Arc};

use app::{Access, Problem, StorageError};
use editor_view::Manuscript;
use model::{Edit, Home, Op, Pos, WorkField};
use platform_web::Session;

/// 今は作品が1つだけなので、名前も端末の番号も決めておく。
const WORK: &str = "work";
const DEVICE: model::DeviceId = 1;

#[derive(Clone)]
pub struct Book(Rc<Inner>);

struct Inner {
    session: Result<Session, StorageError>,
    home: Cell<Option<Home>>,
}

impl Book {
    /// `changed` と `asked` の決まりは [`Session::open`] と同じ。
    pub fn open(changed: impl Fn() + 'static, asked: impl Fn() + 'static) -> Self {
        Self(Rc::new(Inner {
            session: Session::open("./worker.js", WORK, DEVICE, changed, asked),
            home: Cell::new(None),
        }))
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

    pub fn set_title(&self, title: String) {
        if let Ok(session) = &self.0.session {
            let op = Op::Work(WorkField::Title(title));
            // 書けなくなった直後なら、題名は前のまま残る
            let _ = session.update(|work, now| work.push(op, now));
        }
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

impl Manuscript for Book {
    fn write(&self, edit: &Edit) -> Option<Pos> {
        let (session, home) = (self.0.session.as_ref().ok()?, self.0.home.get()?);
        session.update(|work, now| work.edit(home, edit, now)).ok()
    }

    fn read(&self, read: &mut dyn FnMut(&[Arc<model::Paragraph>])) {
        let (Ok(session), Some(home)) = (&self.0.session, self.0.home.get()) else {
            return read(&[]);
        };
        session.read(|work| read(work.view().map_or(&[], |view| view.body(home))));
    }
}
