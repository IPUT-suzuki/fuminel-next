//! 保存の時機、書けなかったとき、別の所へ編集を移すとき。

use std::{cell::RefCell, mem, rc::Rc, time::Duration};

use app::{ANSWER, Access, Event, Problem, Storage, StorageError, TAKE_OVER, Work, WriteError};
use model::{Content, Edit, Home, Kind, NodeId, Op, OpId, Order, ParaId, Part, Place};
use sync::{Pos, Save, Stored};

#[derive(Default)]
struct Calls {
    saves: Vec<Save>,
    released: usize,
    refused: usize,
    taken: usize,
    read: usize,
    closed: usize,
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
    fn read(&mut self) {
        self.0.borrow_mut().read += 1;
    }
    fn close(&mut self) {
        self.0.borrow_mut().closed += 1;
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

fn read(file: &[u8]) -> Event {
    let Event::Opened { stored, at, .. } = opened(false, Some(file)) else {
        unreachable!();
    };
    Event::Read { stored, at }
}

impl Desk {
    /// 段落が1つある作品を、保存し終えたところ。時刻は0。
    fn new() -> Self {
        let fake = Fake::default();
        let calls = fake.0.clone();
        let mut work = Work::new(fake, 1, ms(0));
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
        desk.work.save_now(ms(0));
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
        let mut work = Work::new(Fake::default(), 9, ms(0));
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
    desk.finish(1810);
    assert!(desk.work.is_saved());
    assert_eq!(desk.work.wake_at(), None);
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
    let mut reader = Work::new(fake, 1, ms(0));
    reader.handle(opened(false, Some(&before)), ms(0));
    assert_eq!(reader.access(), Access::ReadOnly);
    let start = Pos {
        para: desk.para,
        byte: 0,
    };
    let refused = reader.replace(desk.home, start, start, "×", ms(0));
    assert_eq!(refused, Err(WriteError::NotWriting));
    reader.save_now(ms(0));
    assert!(calls.borrow().saves.is_empty(), "読むだけなら保存しない");

    reader.take_over(ms(0));
    reader.handle(Event::TakeOverFailed(StorageError::NoAnswer), ms(1));
    assert_eq!(reader.access(), Access::ReadOnly);
    let problem = Problem::TakeOver(StorageError::NoAnswer);
    assert_eq!(reader.problem(), Some(&problem));

    desk.type_in("後から", 1000);
    desk.work.handle(Event::Asked, ms(1100));
    desk.finish(1200);
    reader.take_over(ms(0));
    assert_eq!(reader.problem(), None);
    assert_eq!(calls.borrow().taken, 2);
    reader.handle(opened(true, Some(&desk.file)), ms(2));
    assert_eq!(reader.access(), Access::Writing);
    assert_eq!(shown(&reader, desk.para), "後から");
}

#[test]
fn a_reader_follows_what_is_saved_elsewhere() {
    let mut desk = Desk::new();
    let fake = Fake::default();
    let calls = fake.0.clone();
    let mut reader = Work::new(fake, 1, ms(0));
    // 開いている途中に保存されても、忘れない
    reader.handle(Event::Changed, ms(0));
    assert_eq!(calls.borrow().read, 0);
    reader.handle(opened(false, Some(&desk.file)), ms(0));
    assert_eq!(calls.borrow().read, 1);

    let mut save = |text: &str, at: u64| {
        desk.type_in(text, at);
        desk.work.save_now(ms(at));
        desk.finish(at);
        (desk.file.clone(), desk.para)
    };
    let (first, para) = save("一", 1000);
    let (second, _) = save("二", 2000);
    // 読んでいる間に何度保存されても、読み直すのはあと1度だけ
    reader.handle(Event::Changed, ms(1));
    reader.handle(Event::Changed, ms(2));
    assert_eq!(calls.borrow().read, 1);
    reader.handle(read(&first), ms(3));
    assert_eq!(shown(&reader, para), "一");
    assert_eq!(calls.borrow().read, 2);
    reader.handle(read(&second), ms(4));
    assert_eq!(shown(&reader, para), "一二");
    assert_eq!(calls.borrow().read, 2);
    assert_eq!(reader.access(), Access::ReadOnly);

    // 読めなければ、今の文を残して次を待つ
    reader.handle(Event::Changed, ms(5));
    let (stored, at) = (None, 0);
    reader.handle(Event::Read { stored, at }, ms(6));
    assert_eq!(shown(&reader, para), "一二");
    assert_eq!(
        (reader.access(), reader.problem()),
        (Access::ReadOnly, None)
    );

    // 編集を待つ間は読み直さず、移せなかったら読み直す
    reader.take_over(ms(7));
    reader.handle(Event::Changed, ms(8));
    assert_eq!(calls.borrow().read, 3);
    reader.handle(Event::TakeOverFailed(StorageError::NoAnswer), ms(9));
    assert_eq!(calls.borrow().read, 4);
    // 書けるようになったあとに届いた古い中身は、使わない
    reader.take_over(ms(10));
    reader.handle(opened(true, Some(&second)), ms(11));
    reader.handle(read(&first), ms(12));
    reader.handle(Event::Changed, ms(13));
    assert_eq!(shown(&reader, para), "一二");
    assert_eq!(calls.borrow().read, 4);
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
    desk.work.take_over(ms(0));
    desk.work.handle(opened(true, None), ms(1300));
    let problem = Problem::Stopped(StorageError::Gone);
    assert_eq!(desk.work.problem(), Some(&problem));
    assert_eq!(desk.shown(), "手元");
    assert!(!desk.work.is_saved(), "もう画面にしか無い");
}

#[test]
fn a_broken_file_is_reported_and_left_alone() {
    let fake = Fake::default();
    let calls = fake.0.clone();
    let mut work = Work::new(fake, 1, ms(0));
    work.handle(opened(true, Some(b"broken")), ms(0));
    let error = StorageError::Data(sync::Error::Malformed);
    assert_eq!(work.problem(), Some(&Problem::Stopped(error)));
    assert!(work.view().is_none());
    work.save_now(ms(0));
    let calls = calls.borrow();
    assert_eq!((calls.saves.len(), calls.closed), (0, 1));
    assert!(!work.is_saved());
}

/// 隠れたタブは次の時刻に起きられないことがあるので、書き終えてすぐに続ける。
#[test]
fn a_save_asked_for_during_a_save_follows_at_once() {
    let mut desk = Desk::new();
    desk.type_in("前", 1000);
    desk.work.tick(ms(1500));
    desk.type_in("後", 1600);
    desk.work.save_now(ms(1610));
    desk.type_in("末", 1620);
    assert_eq!(desk.started(), 1, "2つを同時に始めない");
    desk.finish(1700);
    assert_eq!(desk.started(), 1);
    desk.finish(1710);
    assert_eq!(desk.on_disk(), "前後末");
    assert!(desk.work.is_saved());

    // 頼みは1回で使いきる
    desk.type_in("次", 2000);
    desk.work.tick(ms(2500));
    desk.type_in("々", 2510);
    desk.finish(2520);
    assert_eq!(desk.started(), 0);
    assert_eq!(desk.work.wake_at(), Some(ms(3010)));
}

#[test]
fn an_answer_that_does_not_come_is_reported_until_it_comes() {
    // 開く
    let fake = Fake::default();
    let mut work = Work::new(fake, 1, ms(5000));
    assert_eq!(work.wake_at(), Some(ms(5000) + ANSWER));
    work.tick(ms(4999) + ANSWER);
    assert_eq!(work.problem(), None);
    work.tick(ms(5000) + ANSWER);
    assert_eq!(work.problem(), Some(&Problem::NoAnswer));
    assert_eq!(work.wake_at(), None);
    work.handle(opened(true, None), ms(30_000));
    assert_eq!(work.problem(), None);
    assert_eq!(work.access(), Access::Writing);

    // 保存する。待つ間も書ける
    let mut desk = Desk::new();
    desk.type_in("一", 1000);
    desk.work.tick(ms(1500));
    desk.type_in("二", 1600);
    desk.work.tick(ms(1500) + ANSWER);
    assert_eq!(desk.work.problem(), Some(&Problem::NoAnswer));
    desk.type_in("三", 20_000);
    assert!(!desk.work.is_saved());
    desk.finish(30_000);
    assert_eq!(desk.work.problem(), None);
    desk.finish(30_010);
    assert_eq!(desk.on_disk(), "一二三");
    assert!(desk.work.is_saved());

    // 編集を移してもらう
    desk.work.handle(Event::Asked, ms(30_020));
    desk.work.take_over(ms(40_000));
    let by = ms(40_000) + TAKE_OVER + ANSWER;
    assert_eq!(desk.work.wake_at(), Some(by));
    desk.work.tick(by);
    let problem = Problem::TakeOver(StorageError::NoAnswer);
    assert_eq!(desk.work.problem(), Some(&problem));
    assert_eq!(desk.work.access(), Access::ReadOnly, "もう一度頼める");
    desk.work.take_over(by);
    assert_eq!(desk.work.access(), Access::TakingOver);
    assert_eq!(desk.work.problem(), None);
    desk.work.tick(by + TAKE_OVER + ANSWER);
    // 諦めたあとで移ってきても、書ける
    desk.work.handle(opened(true, Some(&desk.file)), by);
    assert_eq!(desk.work.problem(), None);
    assert_eq!(desk.work.access(), Access::Writing);
}

/// 保存の答えが来ないまま、書けなくなったタブだけが残らないようにする。
#[test]
fn editing_comes_back_when_the_last_save_gets_no_answer() {
    let mut desk = Desk::new();
    desk.type_in("一", 1000);
    desk.work.handle(Event::Asked, ms(1100));
    desk.work.tick(ms(1100) + ANSWER);
    assert_eq!(desk.calls.borrow().refused, 1);
    assert_eq!(desk.work.access(), Access::Writing);
    desk.type_in("二", 12_000);
    desk.finish(13_000);
    desk.finish(13_010);
    assert_eq!(desk.calls.borrow().released, 0);
    assert_eq!(desk.on_disk(), "一二");
}

/// 手放した権利を誰も受け取らなければ、元の所が書き続ける。
#[test]
fn editing_comes_back_when_nobody_takes_it() {
    let mut desk = Desk::new();
    desk.type_in("一", 1000);
    desk.work.handle(Event::Asked, ms(1100));
    desk.finish(1200);
    assert_eq!(desk.work.access(), Access::ReadOnly);
    desk.work.handle(opened(true, Some(&desk.file)), ms(1300));
    desk.type_in("二", 1400);
    desk.work.tick(ms(1900));
    desk.finish(1910);
    assert_eq!(desk.on_disk(), "一二");
}

/// 止まったときに「保存済み」と言えるのは、端末に残ったと分かっているときだけ。
#[test]
fn saved_is_claimed_after_a_stop_only_when_known() {
    let stopped = |event: Event| {
        let mut desk = Desk::new();
        desk.type_in("手元", 1000);
        desk.work.handle(Event::Asked, ms(1100));
        desk.finish(1200);
        desk.work.take_over(ms(1300));
        desk.work.handle(event, ms(1400));
        assert_eq!(desk.work.access(), Access::Stopped);
        assert_eq!(desk.calls.borrow().closed, 1);
        // 遅れて届いたものでは動かない
        desk.work.handle(opened(true, Some(&desk.file)), ms(1500));
        assert_eq!(desk.work.access(), Access::Stopped);
        assert_eq!(desk.shown(), "手元");
        desk.work.is_saved()
    };
    let damaged = || StorageError::Data(sync::Error::Malformed);
    assert!(!stopped(opened(true, None)), "無くなっている");
    assert!(!stopped(opened(true, Some(b"broken"))), "壊れている");
    assert!(!stopped(Event::Stopped(damaged())), "壊れている");
    let other = StorageError::Other("止まった".to_owned());
    assert!(stopped(Event::Stopped(other.clone())), "残ったと聞いている");

    // 一度も開けていない
    let mut work = Work::new(Fake::default(), 1, ms(0));
    work.handle(Event::Stopped(other), ms(1));
    assert!(!work.is_saved());
}

/// でたらめな順で出来事が起きても、保存済みと言ったもの・手放したものは端末に残っている。
#[test]
fn random_events_never_lose_text() {
    for seed in 1..=300u64 {
        let mut random = seed * 7919 + 1;
        let mut below = |limit: u64| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            (random >> 11) % limit
        };
        let mut desk = Desk::new();
        let (mut now, mut released) = (10, 0);
        for step in 0..400 {
            now += if below(40) == 0 { 11_000 } else { below(900) };
            let busy = desk.started() > 0;
            match below(9) {
                0 | 1 => {
                    let written = desk.try_type("字", now);
                    let writing = desk.work.access() == Access::Writing;
                    assert_eq!(written.is_ok(), writing);
                }
                2 | 3 => desk.work.tick(ms(now)),
                4 if busy => desk.finish(now),
                5 if busy => desk.fail(now),
                6 => desk.work.handle(Event::Asked, ms(now)),
                7 => desk.work.save_now(ms(now)),
                8 if desk.work.access() == Access::ReadOnly => {
                    desk.work.take_over(ms(now));
                    desk.work.handle(opened(true, Some(&desk.file)), ms(now));
                }
                _ => {}
            }
            let place = format!("{seed}の{step}回目");
            let (access, busy) = (desk.work.access(), desk.started() > 0);
            let now_released = desk.calls.borrow().released;
            if desk.work.is_saved() || now_released > released {
                assert_eq!(desk.on_disk(), desk.shown(), "{place}");
            }
            released = now_released;
            assert!(desk.started() <= 1, "{place}：2つを同時に保存している");
            if access == Access::Writing && !busy && !desk.work.is_saved() {
                assert!(desk.work.wake_at().is_some(), "{place}：保存を忘れている");
            }
            assert!(
                access != Access::HandingOver || busy,
                "{place}：移し終わらない"
            );
        }
    }
}

#[test]
fn the_first_scene_is_made_once_and_written_by_edits() {
    let mut work = Work::new(Fake::default(), 1, ms(0));
    assert_eq!(work.scene(), None);
    assert_eq!(work.create_first(ms(0)), Err(WriteError::NotWriting));
    work.handle(opened(true, None), ms(0));
    assert_eq!(work.scene(), None);
    let home = work.create_first(ms(0)).unwrap();
    assert_eq!(work.scene(), Some(home));

    // 段落がまだ無い場面にも書ける。エディタは、無い段落の id で指してくる
    let nowhere = Pos {
        para: ParaId(OpId::default()),
        byte: 0,
    };
    let edit = |start, end, text: &str| Edit {
        start,
        end,
        text: text.to_owned(),
        marks: None,
    };
    let end = work.edit(home, &edit(nowhere, nowhere, "一\n二"), ms(10));
    let end = end.unwrap();
    let end = work.edit(home, &edit(end, end, "三"), ms(20)).unwrap();
    let body = work.view().unwrap().body(home).to_vec();
    let texts = body
        .iter()
        .map(|p| p.main.as_ref().unwrap().content.text.as_str());
    assert_eq!(texts.collect::<Vec<_>>(), ["一", "二三"]);
    assert_eq!(end.para, body[1].id);

    let episode = app::tree_rows(work.view().unwrap())[0].node;
    let later = Kind::Scene;
    work.create(later, None, Some(episode), "", ms(30)).unwrap();
    assert_eq!(work.scene(), Some(home), "後ろに足した場面に替わらない");
}

/// 保存したファイルだけを見て開き直した作品。
fn reopened(desk: &Desk) -> Work<Fake> {
    let mut work = Work::new(Fake::default(), 9, ms(0));
    work.handle(opened(true, Some(&desk.file)), ms(0));
    work
}

#[test]
fn reopening_puts_the_cursor_at_the_end_of_the_scene_when_nothing_was_remembered() {
    let mut desk = Desk::new();
    desk.type_in("一二三", 10);
    let second = desk
        .work
        .append_paragraph(desk.home, Content::default(), ms(11))
        .unwrap();
    desk.work
        .replace(
            desk.home,
            Pos {
                para: second,
                byte: 0,
            },
            Pos {
                para: second,
                byte: 0,
            },
            "終わり",
            ms(12),
        )
        .unwrap();
    desk.work.save_now(ms(20));
    desk.finish(20);
    let work = reopened(&desk);
    let at = work.resume(desk.home).unwrap();
    assert_eq!(
        at,
        Pos {
            para: second,
            byte: "終わり".len()
        }
    );
}

#[test]
fn reopening_puts_the_cursor_at_the_last_written_place() {
    let mut desk = Desk::new();
    desk.type_in("一二三四", 10);
    let here = Pos {
        para: desk.para,
        byte: "一二".len(),
    };
    desk.work.remember(desk.home, here, ms(20)).unwrap();
    desk.work.save_now(ms(30));
    desk.finish(30);
    assert_eq!(reopened(&desk).resume(desk.home), Some(here));
}

#[test]
fn remembering_the_same_place_writes_nothing() {
    let mut desk = Desk::new();
    desk.type_in("一二三", 10);
    let here = Pos {
        para: desk.para,
        byte: 3,
    };
    desk.work.remember(desk.home, here, ms(20)).unwrap();
    desk.work.save_now(ms(30));
    desk.finish(30);
    desk.work.remember(desk.home, here, ms(40)).unwrap();
    assert!(desk.work.is_saved(), "同じ所なら、保存するものが増えない");
}

#[test]
fn reopening_falls_back_to_the_end_when_the_remembered_paragraph_is_gone() {
    let mut desk = Desk::new();
    desk.type_in("一二三", 10);
    let gone = Pos {
        para: ParaId(OpId {
            device: 7,
            seq: 99,
            index: 0,
        }),
        byte: 3,
    };
    desk.work.remember(desk.home, gone, ms(20)).unwrap();
    desk.work.save_now(ms(30));
    desk.finish(30);
    let end = Pos {
        para: desk.para,
        byte: "一二三".len(),
    };
    assert_eq!(reopened(&desk).resume(desk.home), Some(end));
}

#[test]
fn a_remembered_byte_inside_a_character_or_past_the_end_is_pulled_back() {
    let mut desk = Desk::new();
    desk.type_in("一二", 10);
    let at = |byte| Pos {
        para: desk.para,
        byte,
    };
    desk.work.remember(desk.home, at(4), ms(20)).unwrap();
    assert_eq!(desk.work.resume(desk.home), Some(at(3)));
    desk.work.remember(desk.home, at(100), ms(30)).unwrap();
    assert_eq!(desk.work.resume(desk.home), Some(at(6)));
}

#[test]
fn a_scene_without_paragraphs_has_no_place_to_resume() {
    let mut work = Work::new(Fake::default(), 1, ms(0));
    work.handle(opened(true, None), ms(0));
    let home = work.create_first(ms(0)).unwrap();
    assert_eq!(work.resume(home), None);
}
