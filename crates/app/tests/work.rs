//! 保存の時機、書けなかったとき、別の所へ編集を移すとき。

use std::{cell::RefCell, mem, rc::Rc, time::Duration};

use app::{Access, Event, Problem, Storage, StorageError, Work, WriteError};
use model::{Content, Home, Kind, NodeId, Op, Order, ParaId, Part, Place};
use sync::{Pos, Save, Stored};

#[derive(Default)]
struct Calls {
    saves: Vec<Save>,
    released: usize,
    refused: usize,
    taken: usize,
}

/// 呼ばれたことを覚えるだけの窓口。
#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Calls>>);

impl Storage for Fake {
    fn save(&mut self, save: Save) {
        self.0.borrow_mut().saves.push(save);
    }
    fn release(&mut self) {
        self.0.borrow_mut().released += 1;
    }
    fn refuse(&mut self) {
        self.0.borrow_mut().refused += 1;
    }
    fn take_over(&mut self) {
        self.0.borrow_mut().taken += 1;
    }
}

struct Desk {
    work: Work<Fake>,
    calls: Rc<RefCell<Calls>>,
    /// 保存し終えた中身
    file: Vec<u8>,
    home: Home,
    para: ParaId,
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn opened(writable: bool, file: Option<&[u8]>) -> Event {
    let stored = file.map(|file| Stored {
        file: file.to_vec(),
        parts: Vec::new(),
    });
    Event::Opened {
        writable,
        stored,
        at: 0,
    }
}

impl Desk {
    /// 段落が1つある作品を、保存し終えたところ。時刻は0。
    fn new() -> Self {
        let fake = Fake::default();
        let calls = fake.0.clone();
        let mut work = Work::new(fake, 1);
        work.handle(opened(true, None), ms(0));
        let place = Place {
            parent: None,
            order: Order::between(None, None, 1),
        };
        let (kind, title) = (Kind::Scene, String::new());
        let node = work.push(Op::CreateNode { kind, place, title }, ms(0));
        let home = Home {
            node: NodeId(node.unwrap()),
            part: Part::Body,
        };
        let para = work.append_paragraph(home, Content::default(), ms(0));
        let para = para.unwrap();
        let mut desk = Self {
            work,
            calls,
            file: Vec::new(),
            home,
            para,
        };
        desk.work.save_now();
        desk.finish(0);
        assert!(desk.work.is_saved());
        desk
    }

    fn try_type(&mut self, text: &str, at: u64) -> Result<Pos, WriteError> {
        let byte = self.shown().len();
        let end = Pos {
            para: self.para,
            byte,
        };
        self.work.replace(self.home, end, end, text, ms(at))
    }

    fn type_in(&mut self, text: &str, at: u64) {
        self.try_type(text, at).unwrap();
    }

    fn shown(&self) -> String {
        shown(&self.work, self.para)
    }

    /// 始めてから終わっていない保存の数。
    fn started(&self) -> usize {
        self.calls.borrow().saves.len()
    }

    /// 保存を書き終える。
    fn finish(&mut self, at: u64) {
        let saves = mem::take(&mut self.calls.borrow_mut().saves);
        assert_eq!(saves.len(), 1, "保存は一度に1つだけ");
        for save in saves {
            match save {
                Save::Append(bytes) => self.file.extend(bytes),
                Save::Rewrite { file, .. } => self.file = file,
            }
        }
        self.work.handle(Event::Saved, ms(at));
    }

    fn fail(&mut self, at: u64) {
        self.calls.borrow_mut().saves.clear();
        self.work
            .handle(Event::SaveFailed(StorageError::Full), ms(at));
    }

    /// 保存したファイルだけを見て開き直した中身。
    fn on_disk(&self) -> String {
        let mut work = Work::new(Fake::default(), 9);
        work.handle(opened(true, Some(&self.file)), ms(0));
        shown(&work, self.para)
    }
}

fn shown(work: &Work<Fake>, para: ParaId) -> String {
    let paragraph = work.view().unwrap().paragraph(para).unwrap();
    paragraph.main.as_ref().unwrap().content.text.clone()
}

#[test]
fn saves_half_a_second_after_the_last_key() {
    let mut desk = Desk::new();
    desk.type_in("あ", 1000);
    desk.type_in("い", 1300);
    assert_eq!(desk.work.wake_at(), Some(ms(1800)));
    desk.work.tick(ms(1799));
    assert_eq!(desk.started(), 0);
    assert!(!desk.work.is_saved());
    desk.work.tick(ms(1800));
    assert_eq!(desk.started(), 1);
    assert!(!desk.work.is_saved(), "書き終えるまでは保存済みにしない");
    assert_eq!(desk.work.wake_at(), None);
    desk.finish(1810);
    assert!(desk.work.is_saved());
    assert_eq!(desk.on_disk(), "あい");
}

#[test]
fn saves_every_two_seconds_while_typing() {
    let mut desk = Desk::new();
    let mut saved_at = Vec::new();
    for at in (1000..9000).step_by(100) {
        desk.work.tick(ms(at));
        if desk.started() > 0 {
            saved_at.push(at);
            desk.finish(at);
        }
        desk.type_in("字", at);
    }
    assert_eq!(saved_at, [3000, 5000, 7000]);
}

#[test]
fn text_typed_during_a_save_keeps_its_own_time() {
    let mut desk = Desk::new();
    desk.type_in("前", 1000);
    desk.work.tick(ms(1500));
    desk.type_in("後", 1600);
    // 画面が隠れても、書いている間は2つめを始めず、忘れもしない
    desk.work.save_now();
    assert_eq!(desk.started(), 1);
    desk.finish(1700);
    assert!(!desk.work.is_saved());
    assert_eq!(desk.on_disk(), "前");
    assert_eq!(desk.work.wake_at(), Some(ms(2100)));

    // 保存が長引いて時刻を過ぎていたら、すぐに始める
    desk.work.tick(ms(2100));
    desk.type_in("末", 2200);
    desk.finish(9000);
    assert_eq!(desk.started(), 1);
    desk.finish(9010);
    assert_eq!(desk.on_disk(), "前後末");
}

#[test]
fn a_failed_save_is_reported_and_tried_again() {
    let mut desk = Desk::new();
    desk.type_in("消さない", 1000);
    desk.work.tick(ms(1500));
    desk.fail(1600);
    let problem = Problem::Save(StorageError::Full);
    assert_eq!(desk.work.problem(), Some(&problem));
    assert!(!desk.work.is_saved());

    desk.work.tick(ms(3600));
    assert!(matches!(
        desk.calls.borrow().saves[..],
        [Save::Rewrite { .. }]
    ));
    assert_eq!(desk.work.problem(), Some(&problem), "書けるまでは消さない");
    desk.finish(3700);
    assert_eq!(desk.work.problem(), None);
    assert_eq!(desk.on_disk(), "消さない");
}

#[test]
fn editing_moves_only_after_everything_is_saved() {
    let mut desk = Desk::new();
    desk.type_in("一", 1000);
    desk.work.tick(ms(1500));
    desk.type_in("二", 1600);
    desk.work.handle(Event::Asked, ms(1700));
    assert_eq!(desk.work.access(), Access::HandingOver);
    assert_eq!(desk.try_type("三", 1710), Err(WriteError::NotWriting));
    // 頼みは、答えるまで何度も届く
    desk.work.handle(Event::Asked, ms(1720));
    desk.finish(1800);
    assert_eq!(desk.calls.borrow().released, 0, "まだ「二」が残っている");
    desk.finish(1900);
    assert_eq!(desk.calls.borrow().released, 1);
    assert_eq!(desk.work.access(), Access::ReadOnly);
    assert_eq!(desk.on_disk(), "一二");
    assert_eq!(desk.shown(), "一二");
    desk.work.handle(Event::Asked, ms(2000));
    assert_eq!(desk.calls.borrow().released, 1);
}

#[test]
fn editing_stays_when_the_rest_cannot_be_saved() {
    let mut desk = Desk::new();
    desk.type_in("残す", 1000);
    desk.work.handle(Event::Asked, ms(1100));
    desk.fail(1200);
    let calls = desk.calls.clone();
    assert_eq!((calls.borrow().released, calls.borrow().refused), (0, 1));
    assert_eq!(desk.work.access(), Access::Writing);
    desk.type_in("続き", 1300);
    desk.work.tick(ms(1800));
    desk.finish(1900);
    assert_eq!(desk.on_disk(), "残す続き");
}

#[test]
fn a_reader_takes_over_and_reads_again() {
    let mut desk = Desk::new();
    let before = desk.file.clone();
    let fake = Fake::default();
    let calls = fake.0.clone();
    let mut reader = Work::new(fake, 1);
    reader.handle(opened(false, Some(&before)), ms(0));
    assert_eq!(reader.access(), Access::ReadOnly);
    let start = Pos {
        para: desk.para,
        byte: 0,
    };
    let refused = reader.replace(desk.home, start, start, "×", ms(0));
    assert_eq!(refused, Err(WriteError::NotWriting));
    reader.save_now();
    assert!(calls.borrow().saves.is_empty(), "読むだけなら保存しない");

    reader.take_over();
    reader.handle(Event::TakeOverFailed(StorageError::NoAnswer), ms(1));
    assert_eq!(reader.access(), Access::ReadOnly);
    let problem = Problem::TakeOver(StorageError::NoAnswer);
    assert_eq!(reader.problem(), Some(&problem));

    desk.type_in("後から", 1000);
    desk.work.handle(Event::Asked, ms(1100));
    desk.finish(1200);
    reader.take_over();
    assert_eq!(reader.problem(), None);
    assert_eq!(calls.borrow().taken, 2);
    reader.handle(opened(true, Some(&desk.file)), ms(2));
    assert_eq!(reader.access(), Access::Writing);
    assert_eq!(shown(&reader, desk.para), "後から");
}

#[test]
fn text_on_screen_survives_a_storage_that_stops_or_loses_the_file() {
    let mut desk = Desk::new();
    desk.type_in("手元", 1000);
    desk.work.tick(ms(1500));
    let error = StorageError::Other("止まった".to_owned());
    desk.work.handle(Event::Stopped(error.clone()), ms(1600));
    assert_eq!(desk.work.access(), Access::Stopped);
    assert_eq!(desk.work.problem(), Some(&Problem::Stopped(error)));
    assert!(!desk.work.is_saved());
    assert_eq!(desk.work.wake_at(), None);
    assert_eq!(desk.shown(), "手元");

    let mut desk = Desk::new();
    desk.type_in("手元", 1000);
    desk.work.handle(Event::Asked, ms(1100));
    desk.finish(1200);
    desk.work.take_over();
    desk.work.handle(opened(true, None), ms(1300));
    let problem = Problem::Stopped(StorageError::Gone);
    assert_eq!(desk.work.problem(), Some(&problem));
    assert_eq!(desk.shown(), "手元");
}

#[test]
fn a_broken_file_is_reported_and_left_alone() {
    let fake = Fake::default();
    let calls = fake.0.clone();
    let mut work = Work::new(fake, 1);
    work.handle(opened(true, Some(b"broken")), ms(0));
    let error = StorageError::Data(sync::Error::Malformed);
    assert_eq!(work.problem(), Some(&Problem::Stopped(error)));
    assert!(work.view().is_none());
    work.save_now();
    let calls = calls.borrow();
    assert_eq!((calls.saves.len(), calls.released), (0, 1));
}
