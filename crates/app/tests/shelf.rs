//! 本棚：操作、列、書く権利が移らないとき、同じ名前の節、読めない値、照らし合わせ、完全に消す、壊れた本棚。

use std::{cell::RefCell, mem, rc::Rc, time::Duration};

use app::{
    ANSWER, Access, Erase, EraseError, Event, Look, MIRROR_EVERY, Machine, Problem, Row, Shelf,
    ShelfError, Storage, StorageError, TAKE_OVER, Work, Works, WorksEvent, is_name,
};
use model::{Content, Home, Kind, NodeId, Op, Order, Part, Place, WorkField};
use sync::{Pos, Replica, Save, Stored};

#[derive(Default)]
struct Calls {
    saves: Vec<Save>,
    released: usize,
    refused: usize,
    taken: usize,
    read: usize,
    closed: usize,
}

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

#[derive(Default)]
struct WorkCalls {
    listed: usize,
    looked: Vec<String>,
    erased: Vec<String>,
    named: usize,
}

#[derive(Clone, Default)]
struct FakeWorks(Rc<RefCell<WorkCalls>>);

impl Works for FakeWorks {
    fn new_name(&mut self) -> String {
        let mut calls = self.0.borrow_mut();
        calls.named += 1;
        format!("new{}", calls.named)
    }
    fn list(&mut self) {
        self.0.borrow_mut().listed += 1;
    }
    fn look(&mut self, name: &str) {
        self.0.borrow_mut().looked.push(name.to_owned());
    }
    fn erase(&mut self, name: &str) {
        self.0.borrow_mut().erased.push(name.to_owned());
    }
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn secs(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

/// 本棚と、その窓口。保存し終えた中身を `file` に持つ。
struct Rig {
    shelf: Shelf<Fake, FakeWorks>,
    calls: Rc<RefCell<Calls>>,
    works: Rc<RefCell<WorkCalls>>,
    file: Vec<u8>,
}

fn stored(file: &[u8]) -> Stored {
    Stored {
        file: file.to_vec(),
        parts: Vec::new(),
    }
}

impl Rig {
    /// 空の本棚を、書ける状態で開いたところ。時刻は0。
    fn new() -> Self {
        let mut rig = Self::start();
        rig.opened(true, None);
        rig
    }

    fn start() -> Self {
        let (fake, works) = (Fake::default(), FakeWorks::default());
        let (calls, work_calls) = (fake.0.clone(), works.0.clone());
        Self {
            shelf: Shelf::new(fake, works, 1, ms(0)),
            calls,
            works: work_calls,
            file: Vec::new(),
        }
    }

    /// `file` を保存してある本棚を開く。
    fn from(file: &[u8], writable: bool) -> Self {
        let mut rig = Self::start();
        rig.file = file.to_vec();
        rig.opened(writable, Some(file));
        rig
    }

    fn opened(&mut self, writable: bool, file: Option<&[u8]>) {
        if let Some(file) = file {
            self.file = file.to_vec();
        }
        let stored = file.map(stored);
        let event = Event::Opened {
            writable,
            stored,
            at: 0,
        };
        self.shelf.handle(event, ms(0));
    }

    fn names(&mut self, names: &[&str]) {
        let names = names.iter().map(|name| (*name).to_owned()).collect();
        self.shelf
            .handle_works(WorksEvent::Listed(Ok(names)), ms(0));
    }

    fn looked(&mut self, name: &str, look: Look) {
        let name = name.to_owned();
        let look = Ok(look);
        self.shelf
            .handle_works(WorksEvent::Looked { name, look }, ms(0));
    }

    fn found(&mut self, name: &str, title: &str, count: Option<usize>, changed: u64) {
        let title = title.to_owned();
        self.looked(
            name,
            Look::Found {
                title,
                count,
                changed,
            },
        );
    }

    /// 始めた保存を書き終える。始めていなければ何もしない。
    fn finish(&mut self) -> usize {
        let mut count = 0;
        // 書いている間に足した分は、続けて保存する
        loop {
            let saves = mem::take(&mut self.calls.borrow_mut().saves);
            if saves.is_empty() {
                return count;
            }
            count += saves.len();
            for save in saves {
                match save {
                    Save::Append(bytes) => self.file.extend(bytes),
                    Save::Rewrite { file, .. } => self.file = file,
                }
                self.shelf.handle(Event::Saved, ms(0));
            }
        }
    }

    fn saving(&self) -> usize {
        self.calls.borrow().saves.len()
    }

    fn taken(&self) -> usize {
        self.calls.borrow().taken
    }

    fn rows(&self) -> Vec<(String, String, Option<usize>)> {
        let rows = self.shelf.rows();
        rows.into_iter()
            .map(|row| (row.name, row.title, row.count))
            .collect()
    }

    fn names_of(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.name.as_str()).collect()
    }
}

/// 題名と本文を書いて、保存し終えた作品。
fn saved_work(title: &str, text: &str) -> Work<Fake> {
    let mut work = Work::new(Fake::default(), 1, ms(0));
    work.handle(
        Event::Opened {
            writable: true,
            stored: None,
            at: 0,
        },
        ms(0),
    );
    work.push(Op::Work(WorkField::Title(title.to_owned())), ms(0))
        .unwrap();
    let place = Place {
        parent: None,
        order: Order::between(None, None, 1),
    };
    let (kind, title) = (Kind::Scene, String::new());
    let node = work
        .push(Op::CreateNode { kind, place, title }, ms(0))
        .unwrap();
    let home = Home {
        node: NodeId(node),
        part: Part::Body,
    };
    let para = work
        .append_paragraph(home, Content::default(), ms(0))
        .unwrap();
    let at = Pos { para, byte: 0 };
    work.replace(home, at, at, text, ms(0)).unwrap();
    finish(&mut work);
    work
}

/// 作品が始めた保存を、書き終えたことにする。
fn finish(work: &mut Work<Fake>) {
    work.save_now(ms(0));
    work.handle(Event::Saved, ms(0));
    assert!(work.is_saved());
}

/// 作品に、題名と文字を足して、保存し終える。
fn write(work: &mut Work<Fake>, title: Option<&str>, text: &str, now: Duration) {
    if let Some(title) = title {
        let op = Op::Work(WorkField::Title(title.to_owned()));
        work.push(op, now).unwrap();
    }
    let home = work.scene().unwrap();
    let state = work.view().unwrap();
    let last = state.body(home).last().unwrap();
    let byte = last.main.as_ref().unwrap().content.text.len();
    let at = Pos {
        para: last.id,
        byte,
    };
    work.replace(home, at, at, text, now).unwrap();
    work.save_now(now);
    work.handle(Event::Saved, now);
    assert!(work.is_saved());
}

/// `file` を作る。節ごとに `(名前の値, 題名, 字数の値, 時刻の値)` を渡す。値は書き込む生のバイト列。
/// 節1つ分。`(名前, 題名, 字数, 時刻)`
type Crafted<'a> = (
    Option<&'a [u8]>,
    &'a str,
    Option<&'a [u8]>,
    Option<&'a [u8]>,
);

fn crafted(items: &[Crafted]) -> Vec<u8> {
    let mut replica = Replica::new(1, 0);
    for (name, title, count, changed) in items {
        let place = Place {
            parent: None,
            order: Order::between(None, None, 1),
        };
        let kind = Kind::Item("work".to_owned());
        let title = (*title).to_owned();
        let node = replica.push(Op::CreateNode { kind, place, title }).unwrap();
        let node = NodeId(node);
        for (key, value) in [("name", name), ("count", count), ("changed", changed)] {
            let value = value.map(<[u8]>::to_vec);
            let key = key.to_owned();
            replica.push(Op::Field { node, key, value }).unwrap();
        }
    }
    let Some(Save::Rewrite { file, .. }) = replica.to_save() else {
        panic!("始めの保存は全部を書く");
    };
    file
}

fn number(value: u64) -> Vec<u8> {
    value.to_le_bytes().to_vec()
}

// --- 名前 ---

#[test]
fn names_are_lowercase_letters_and_digits_up_to_64() {
    assert!(is_name("work"));
    assert!(is_name("0123456789abcdef0123456789abcdef"));
    assert!(is_name(&"a".repeat(64)));
    assert!(!is_name(""));
    assert!(!is_name(&"a".repeat(65)));
    for bad in [
        "Work", "a-b", "a_b", "../x", "a/b", "a b", "あ", "a.b", "%20", "a\0",
    ] {
        assert!(!is_name(bad), "{bad:?}");
    }
}

// --- 操作 ---

#[test]
fn mirror_adds_the_work_after_its_first_save() {
    let mut rig = Rig::new();
    let name = rig.shelf.create();
    assert!(is_name(&name));
    // 作っただけでは、本棚に足さない
    assert!(rig.rows().is_empty());

    // 保存が済んでいない作品は写さない
    let mut work = Work::new(Fake::default(), 1, ms(0));
    work.handle(
        Event::Opened {
            writable: true,
            stored: None,
            at: 0,
        },
        ms(0),
    );
    assert!(!work.is_saved());
    assert!(!rig.shelf.mirror(&name, &work, false, false, ms(0), 7));
    assert!(rig.rows().is_empty());
    assert_eq!(rig.saving(), 0);

    finish(&mut work);
    assert!(rig.shelf.mirror(&name, &work, false, false, ms(0), 7));
    assert_eq!(rig.rows(), [(name.clone(), String::new(), Some(0))]);
    // 書ける本棚には、すぐ書いて保存する
    assert_eq!(rig.saving(), 1);
    assert!(!rig.shelf.is_saved());
    rig.finish();
    assert!(rig.shelf.is_saved());

    // 開き直しても残る
    let again = Rig::from(&rig.file, true);
    assert_eq!(again.rows(), [(name, String::new(), Some(0))]);
}

#[test]
fn mirror_copies_title_count_and_times() {
    let mut rig = Rig::new();
    let work = saved_work("吾輩は猫である", "名前は まだ\n無い。");
    assert!(rig.shelf.mirror("cat", &work, true, false, ms(0), 1234));
    rig.finish();
    let rows = rig.shelf.rows();
    assert_eq!(
        rows,
        [Row {
            name: "cat".to_owned(),
            title: "吾輩は猫である".to_owned(),
            // 空白と改行は数えない
            count: Some(8),
            changed: 1234,
            opened: Some(1234),
            missing: false,
        }]
    );
}

#[test]
fn mirror_writes_only_what_changed() {
    let mut rig = Rig::new();
    let mut work = saved_work("題", "あ");
    assert!(rig.shelf.mirror("cat", &work, true, false, ms(0), 10));
    rig.finish();
    let size = rig.file.len();

    // 何も変わっていなければ、書かない
    assert!(rig.shelf.mirror("cat", &work, false, false, ms(1000), 20));
    assert!(rig.shelf.mirror("cat", &work, true, false, ms(1000), 20));
    assert_eq!(rig.saving(), 0);

    // 題名を変えたら、すぐ写す。時刻は書いたとき
    write(&mut work, Some("新しい題"), "", ms(2000));
    assert!(rig.shelf.mirror("cat", &work, true, false, ms(2000), 30));
    assert_eq!(rig.saving(), 1);
    rig.finish();
    assert!(rig.file.len() > size);
    assert_eq!(rig.rows()[0].1, "新しい題");
    assert_eq!(rig.shelf.rows()[0].changed, 30);
}

#[test]
fn mirror_after_five_minutes_while_writing_and_when_leaving() {
    let mut rig = Rig::new();
    let mut work = saved_work("題", "あ");
    assert!(rig.shelf.mirror("cat", &work, true, false, ms(0), 10));
    rig.finish();

    write(&mut work, None, "いう", ms(1000));
    // 前に写してから5分たっていないうちは、写さない
    let before = MIRROR_EVERY - ms(1);
    assert!(rig.shelf.mirror("cat", &work, true, false, before, 20));
    assert_eq!(rig.saving(), 0);
    assert_eq!(rig.shelf.rows()[0].count, Some(1));

    assert!(
        rig.shelf
            .mirror("cat", &work, true, false, MIRROR_EVERY, 30)
    );
    assert_eq!(rig.saving(), 1);
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_eq!((row.count, row.changed), (Some(3), 30));

    // 本棚に戻るときは、時間が足りなくても写す。書いていなければ写さない
    write(&mut work, None, "え", MIRROR_EVERY + ms(10));
    assert!(
        rig.shelf
            .mirror("cat", &work, false, true, MIRROR_EVERY + ms(20), 40)
    );
    assert_eq!(rig.saving(), 0);
    assert!(
        rig.shelf
            .mirror("cat", &work, true, true, MIRROR_EVERY + ms(20), 40)
    );
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_eq!((row.count, row.changed), (Some(4), 40));
}

#[test]
fn mirror_needs_a_writable_saved_work() {
    let mut rig = Rig::new();
    let work = saved_work("題", "あ");
    assert!(!rig.shelf.mirror("Bad Name", &work, true, false, ms(0), 1));
    assert!(!rig.shelf.mirror("../x", &work, true, false, ms(0), 1));
    // 読むだけの作品は、書いているタブが写す
    let mut reader = Work::new(Fake::default(), 1, ms(0));
    let file = {
        let Some(Save::Rewrite { file, .. }) = Replica::new(1, 0).to_save() else {
            unreachable!();
        };
        file
    };
    reader.handle(
        Event::Opened {
            writable: false,
            stored: Some(stored(&file)),
            at: 0,
        },
        ms(0),
    );
    assert!(!rig.shelf.mirror("cat", &reader, true, false, ms(0), 1));
    // 書いたものが残っていない作品も写さない
    let mut unsaved = saved_work("題", "あ");
    let home = unsaved.scene().unwrap();
    let para = unsaved.view().unwrap().body(home)[0].id;
    let at = Pos { para, byte: 3 };
    unsaved.replace(home, at, at, "い", ms(0)).unwrap();
    assert!(!unsaved.is_saved());
    assert!(!rig.shelf.mirror("cat", &unsaved, true, false, ms(0), 1));
    assert!(rig.rows().is_empty());
}

#[test]
fn rows_are_newest_first_and_trash_is_separate() {
    let mut rig = Rig::new();
    for (name, title, at) in [
        ("old", "古い", 10),
        ("new", "新しい", 30),
        ("mid", "中", 20),
    ] {
        let work = saved_work(title, "字");
        assert!(rig.shelf.mirror(name, &work, true, false, ms(0), at));
        rig.finish();
    }
    assert_eq!(Rig::names_of(&rig.shelf.rows()), ["new", "mid", "old"]);
    assert!(rig.shelf.trash_rows().is_empty());

    rig.shelf.trash("mid", ms(1)).unwrap();
    rig.finish();
    rig.shelf.trash("new", ms(2)).unwrap();
    rig.finish();
    assert_eq!(Rig::names_of(&rig.shelf.rows()), ["old"]);
    // 入れた順の新しいものから
    assert_eq!(Rig::names_of(&rig.shelf.trash_rows()), ["new", "mid"]);

    rig.shelf.restore("mid", ms(3)).unwrap();
    rig.finish();
    assert_eq!(Rig::names_of(&rig.shelf.rows()), ["mid", "old"]);
    assert_eq!(Rig::names_of(&rig.shelf.trash_rows()), ["new"]);

    // 題名と字数は、ゴミ箱を経ても変わらない
    let again = Rig::from(&rig.file, true);
    assert_eq!(Rig::names_of(&again.shelf.rows()), ["mid", "old"]);
    let trash = again.shelf.trash_rows();
    assert_eq!(
        (trash[0].title.as_str(), trash[0].count),
        ("新しい", Some(1))
    );
}

#[test]
fn trash_and_restore_check_the_state() {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, true, false, ms(0), 1);
    rig.finish();
    assert_eq!(rig.shelf.trash("dog", ms(0)), Err(ShelfError::Missing));
    assert_eq!(rig.shelf.trash("DOG", ms(0)), Err(ShelfError::Name));
    assert_eq!(rig.shelf.restore("cat", ms(0)), Err(ShelfError::NotTrashed));
    rig.shelf.trash("cat", ms(0)).unwrap();
    assert_eq!(rig.shelf.trash("cat", ms(0)), Err(ShelfError::Trashed));
    assert_eq!(rig.shelf.erase("dog", ms(0)), Err(ShelfError::Missing));
}

#[test]
fn trash_does_not_touch_the_work() {
    // 本棚の操作は、作品の側に何も頼まない
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, true, false, ms(0), 1);
    rig.finish();
    rig.shelf.trash("cat", ms(1)).unwrap();
    rig.finish();
    rig.shelf.restore("cat", ms(2)).unwrap();
    rig.finish();
    assert!(rig.works.borrow().erased.is_empty());
}

#[test]
fn opened_time_is_kept() {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, true, false, ms(0), 5);
    rig.finish();
    rig.shelf.opened("cat", 99, ms(1));
    rig.finish();
    assert_eq!(rig.shelf.rows()[0].opened, Some(99));
    // 本棚に無い作品には残さない
    rig.shelf.opened("dog", 99, ms(2));
    rig.finish();
    assert_eq!(rig.shelf.rows().len(), 1);
}

#[test]
fn the_same_name_is_mirrored_into_one_node() {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    // 保存を待たずに、続けて写す
    rig.shelf.mirror("cat", &work, true, true, ms(0), 1);
    rig.shelf.mirror("cat", &work, true, true, ms(1), 2);
    rig.finish();
    let again = Rig::from(&rig.file, true);
    assert_eq!(again.rows().len(), 1);
}

// --- 書く権利 ---

#[test]
fn changes_wait_in_the_queue_until_the_shelf_can_be_written() {
    let mut rig = Rig::start();
    let work = saved_work("題", "字");
    // 開く前
    assert!(rig.shelf.mirror("cat", &work, true, false, ms(0), 1));
    assert_eq!(rig.taken(), 0);
    assert!(!rig.shelf.is_saved());
    // 一覧には、ためた変更も映す
    assert_eq!(rig.rows(), [("cat".to_owned(), "題".to_owned(), Some(1))]);
    rig.opened(false, Some(&crafted(&[])));
    // 読むだけで開いたので、権利を頼む。まだ書かない
    assert_eq!(rig.taken(), 1);
    assert_eq!(rig.saving(), 0);
    assert_eq!(rig.shelf.access(), Access::TakingOver);
    assert_eq!(rig.rows(), [("cat".to_owned(), "題".to_owned(), Some(1))]);
    assert!(!rig.shelf.is_saved());

    // 移ってきたら、全部を読み直して、ためたものを当てて保存する
    let file = crafted(&[(Some(b"dog"), "犬", Some(&number(3)), Some(&number(9)))]);
    rig.opened(true, Some(&file));
    assert_eq!(rig.shelf.access(), Access::Writing);
    assert_eq!(rig.saving(), 1);
    rig.finish();
    assert!(rig.shelf.is_saved());
    let rows = Rig::from(&rig.file, true).shelf.rows();
    let mut names = Rig::names_of(&rows);
    names.sort_unstable();
    assert_eq!(names, ["cat", "dog"]);
}

#[test]
fn a_change_made_in_a_read_only_tab_is_kept_when_the_right_does_not_move() {
    let mut rig = Rig::from(&crafted(&[]), false);
    let work = saved_work("題", "字");
    assert!(rig.shelf.mirror("cat", &work, true, false, ms(0), 1));
    assert_eq!(rig.taken(), 1);

    // 移らないまま待つ
    rig.shelf.tick(TAKE_OVER + ANSWER + ms(1));
    assert_eq!(rig.shelf.access(), Access::ReadOnly);
    // 利用者には知らせない
    assert_eq!(rig.shelf.problem(), None);
    assert_eq!(rig.shelf.shown(), (Access::ReadOnly, None));
    // 列に残っていて、一覧にも映る
    assert!(!rig.shelf.is_saved());
    assert_eq!(rig.rows().len(), 1);
    // 自分で頼み直さない
    rig.shelf.tick(secs(100));
    assert_eq!(rig.taken(), 1);

    // 次に用事ができたとき、頼み直す。前の分も一緒に書く
    let other = saved_work("別", "字字");
    assert!(rig.shelf.mirror("bird", &other, true, false, secs(100), 2));
    assert_eq!(rig.taken(), 2);
    assert_eq!(rig.shelf.access(), Access::TakingOver);
    rig.opened(true, Some(&crafted(&[])));
    assert_eq!(rig.saving(), 1);
    rig.finish();
    let names = Rig::from(&rig.file, true).shelf.rows();
    assert_eq!(names.len(), 2);
}

#[test]
fn the_right_is_asked_again_after_a_refusal_only_when_there_is_something_to_write() {
    let mut rig = Rig::from(&crafted(&[]), false);
    let work = saved_work("題", "字");
    assert!(rig.shelf.mirror("cat", &work, true, false, ms(0), 1));
    assert_eq!(rig.taken(), 1);
    rig.shelf
        .handle(Event::TakeOverFailed(StorageError::Refused), ms(5));
    assert_eq!(rig.shelf.access(), Access::ReadOnly);
    assert_eq!(rig.shelf.problem(), None);
    assert_eq!(rig.taken(), 1);
    // 読み直しの知らせなどでは、頼み直さない
    rig.shelf.handle(Event::Changed, ms(6));
    assert_eq!(rig.taken(), 1);
}

#[test]
fn the_right_is_handed_over_as_soon_as_everything_is_saved() {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, true, false, ms(0), 1);
    // 保存の途中で頼まれたら、保存し終えてから渡す
    rig.shelf.handle(Event::Asked, ms(1));
    assert_eq!(rig.shelf.access(), Access::HandingOver);
    assert_eq!(rig.calls.borrow().released, 0);
    rig.finish();
    assert_eq!(rig.calls.borrow().released, 1);
    assert_eq!(rig.shelf.access(), Access::ReadOnly);
    // 渡したあとの用事は、頼み直す
    let other = saved_work("別", "字字");
    rig.shelf.mirror("bird", &other, true, false, ms(2), 2);
    assert_eq!(rig.taken(), 1);
}

#[test]
fn another_tabs_changes_show_in_the_list() {
    let mut rig = Rig::from(&crafted(&[]), false);
    assert!(rig.rows().is_empty());
    rig.shelf.handle(Event::Changed, ms(1));
    assert_eq!(rig.calls.borrow().read, 1);
    let file = crafted(&[(Some(b"cat"), "猫", Some(&number(3)), Some(&number(9)))]);
    let Event::Opened { stored, at, .. } = (Event::Opened {
        writable: false,
        stored: Some(stored(&file)),
        at: 0,
    }) else {
        unreachable!();
    };
    rig.shelf.handle(Event::Read { stored, at }, ms(2));
    assert_eq!(rig.rows(), [("cat".to_owned(), "猫".to_owned(), Some(3))]);
}

// --- 読めない値、同じ名前 ---

#[test]
fn unreadable_values_are_treated_as_missing() {
    let file = crafted(&[
        // 字数が8バイトでない
        (Some(b"cat"), "猫", Some(b"abc"), Some(&number(7))),
        // 時刻が無い
        (Some(b"dog"), "犬", Some(&number(4)), None),
        // 名前が無い、使えない
        (None, "名無し", Some(&number(1)), Some(&number(1))),
        (Some(b"Bad Name"), "悪い名前", None, None),
        (Some(&[0xff, 0xfe]), "壊れた名前", None, None),
        (Some(b"../x"), "パス", None, None),
        (Some(b""), "空", None, None),
    ]);
    let rig = Rig::from(&file, true);
    let rows = rig.shelf.rows();
    assert_eq!(Rig::names_of(&rows), ["cat", "dog"]);
    let cat = rows.iter().find(|row| row.name == "cat").unwrap();
    assert_eq!((cat.count, cat.changed), (None, 7));
    let dog = rows.iter().find(|row| row.name == "dog").unwrap();
    assert_eq!((dog.count, dog.changed), (Some(4), 0));
    assert_eq!(dog.opened, None);
}

#[test]
fn only_the_earlier_node_of_the_same_name_is_used() {
    let file = crafted(&[
        (Some(b"cat"), "早い", Some(&number(1)), Some(&number(1))),
        (Some(b"dog"), "犬", Some(&number(1)), Some(&number(2))),
        (Some(b"cat"), "遅い", Some(&number(9)), Some(&number(9))),
    ]);
    let mut rig = Rig::from(&file, true);
    let rows = rig.shelf.rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.iter().find(|r| r.name == "cat").unwrap().title, "早い");
    // 題名の更新も、使うほうに当てる
    let work = saved_work("更新", "字");
    rig.shelf.mirror("cat", &work, true, false, ms(0), 5);
    rig.finish();
    let again = Rig::from(&rig.file, true).shelf.rows();
    assert_eq!(again.len(), 2);
    assert_eq!(
        again.iter().find(|r| r.name == "cat").unwrap().title,
        "更新"
    );
    // ゴミ箱に入れても、出さないほうは出てこない
    rig.shelf.trash("cat", ms(1)).unwrap();
    rig.finish();
    let again = Rig::from(&rig.file, true);
    assert_eq!(Rig::names_of(&again.shelf.rows()), ["dog"]);
    assert_eq!(Rig::names_of(&again.shelf.trash_rows()), ["cat"]);
    assert_eq!(again.shelf.trash_rows()[0].title, "更新");
}

// --- 照らし合わせ ---

#[test]
fn works_missing_from_the_shelf_are_looked_at_and_added() {
    let file = crafted(&[(
        Some(b"known"),
        "知っている",
        Some(&number(1)),
        Some(&number(1)),
    )]);
    let mut rig = Rig::from(&file, true);
    // フォルダの名前を聞いている
    assert_eq!(rig.works.borrow().listed, 1);
    assert!(rig.works.borrow().looked.is_empty());
    // 使えない名前は無いものとする
    rig.names(&["known", "work", "0ab", "Bad", "has-dash", "empty"]);
    let looked = mem::take(&mut rig.works.borrow_mut().looked);
    assert_eq!(looked, ["0ab", "empty", "work"]);

    rig.found("work", "今の dev で書いた作品", Some(120), 555);
    rig.looked("empty", Look::Empty);
    rig.looked(
        "0ab",
        Look::Found {
            title: String::new(),
            count: None,
            changed: 1,
        },
    );
    // 書いている間に足した分は、その保存のあとに続けて保存する
    assert_eq!(rig.saving(), 1);
    assert_eq!(rig.finish(), 2);
    let again = Rig::from(&rig.file, true).shelf.rows();
    let mut names = Rig::names_of(&again);
    names.sort_unstable();
    // 中身の無いフォルダは足さない。読めない作品は、題名と字数なしで足す
    assert_eq!(names, ["0ab", "known", "work"]);
    let work = again.iter().find(|r| r.name == "work").unwrap();
    assert_eq!(
        (work.title.as_str(), work.count, work.changed, work.opened),
        ("今の dev で書いた作品", Some(120), 555, None)
    );
}

#[test]
fn reconcile_waits_until_both_the_record_and_the_names_are_known() {
    let mut rig = Rig::start();
    rig.names(&["work"]);
    assert!(rig.works.borrow().looked.is_empty());
    rig.opened(true, None);
    assert_eq!(rig.works.borrow().looked, ["work"]);

    // 1度だけ。聞き直したときは、もう一度
    rig.names(&["work"]);
    assert_eq!(rig.works.borrow().looked, ["work"]);
    rig.shelf.reconcile(ms(1));
    assert_eq!(rig.works.borrow().listed, 2);
    rig.names(&["work"]);
    assert_eq!(rig.works.borrow().looked, ["work", "work"]);
}

#[test]
fn an_entry_without_a_folder_is_marked_and_never_removed() {
    let file = crafted(&[
        (Some(b"here"), "あり", Some(&number(1)), Some(&number(2))),
        (Some(b"gone"), "なし", Some(&number(1)), Some(&number(1))),
    ]);
    let mut rig = Rig::from(&file, true);
    // 聞く前は、印を付けない
    assert!(rig.shelf.rows().iter().all(|row| !row.missing));
    rig.names(&["here"]);
    let rows = rig.shelf.rows();
    assert_eq!(Rig::names_of(&rows), ["here", "gone"]);
    assert!(!rows[0].missing);
    assert!(rows[1].missing);
    // 消さない。記録も書かない
    assert_eq!(rig.saving(), 0);
    assert!(rig.works.borrow().erased.is_empty());
}

#[test]
fn a_work_in_the_trash_is_not_looked_at_again() {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, true, false, ms(0), 1);
    rig.finish();
    rig.shelf.trash("cat", ms(1)).unwrap();
    rig.finish();
    rig.names(&["cat"]);
    assert!(rig.works.borrow().looked.is_empty());
}

#[test]
fn a_looked_work_that_got_into_the_shelf_meanwhile_is_not_added_twice() {
    let mut rig = Rig::new();
    rig.names(&["cat"]);
    assert_eq!(rig.works.borrow().looked, ["cat"]);
    let work = saved_work("本物", "字");
    rig.shelf.mirror("cat", &work, true, false, ms(0), 9);
    rig.finish();
    rig.found("cat", "読んだ", Some(1), 1);
    rig.finish();
    let rows = Rig::from(&rig.file, true).shelf.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "本物");
}

// --- 完全に消す ---

fn with_trashed(names: &[&str]) -> Rig {
    let mut rig = Rig::new();
    for (index, name) in names.iter().enumerate() {
        let work = saved_work("題", "字");
        rig.shelf
            .mirror(name, &work, true, false, ms(0), index as u64);
        rig.finish();
        rig.shelf.trash(name, ms(1)).unwrap();
        rig.finish();
    }
    rig.names(names);
    rig
}

#[test]
fn only_a_trashed_work_can_be_erased() {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, true, false, ms(0), 1);
    rig.finish();
    assert_eq!(rig.shelf.erase("cat", ms(1)), Err(ShelfError::NotTrashed));
    assert!(rig.works.borrow().erased.is_empty());

    // 頼んだあとで戻されていたら、消さない
    let mut rig = with_trashed(&["cat"]);
    rig.shelf.erase("cat", ms(1)).unwrap();
    assert_eq!(rig.works.borrow().erased, ["cat"]);
    let mut other = Rig::from(&rig.file, true);
    other.names(&["cat"]);
    other.shelf.restore("cat", ms(2)).unwrap();
    other.finish();
    // 本棚が、頼む前に戻されていた
    let mut rig = Rig::from(&other.file, true);
    rig.names(&["cat"]);
    assert_eq!(rig.shelf.erase("cat", ms(3)), Err(ShelfError::NotTrashed));
    assert!(rig.works.borrow().erased.is_empty());
}

#[test]
fn erase_removes_the_folder_first_and_the_node_after() {
    let mut rig = with_trashed(&["cat", "dog"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    // フォルダを消すよう頼んだだけで、節はまだある
    assert_eq!(rig.works.borrow().erased, ["cat"]);
    assert_eq!(Rig::names_of(&rig.shelf.trash_rows()).len(), 2);
    assert_eq!(rig.saving(), 0);
    assert!(rig.shelf.take_outcomes().is_empty());

    // 消せたあとで、節を消す
    rig.shelf.handle_works(
        WorksEvent::Erased {
            name: "cat".to_owned(),
            result: Ok(()),
        },
        ms(11),
    );
    assert_eq!(rig.shelf.take_outcomes(), [("cat".to_owned(), Erase::Done)]);
    assert_eq!(rig.saving(), 1);
    rig.finish();
    assert_eq!(Rig::names_of(&rig.shelf.trash_rows()), ["dog"]);
    let again = Rig::from(&rig.file, true);
    assert_eq!(Rig::names_of(&again.shelf.trash_rows()), ["dog"]);
    assert!(again.shelf.rows().is_empty());
}

#[test]
fn erase_does_nothing_when_the_work_is_open_elsewhere() {
    let mut rig = with_trashed(&["cat"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    rig.shelf.handle_works(
        WorksEvent::Erased {
            name: "cat".to_owned(),
            result: Err(EraseError::Busy),
        },
        ms(11),
    );
    assert_eq!(rig.shelf.take_outcomes(), [("cat".to_owned(), Erase::Busy)]);
    // 節は残り、ゴミ箱にある。本棚も書かない
    assert_eq!(rig.saving(), 0);
    assert_eq!(Rig::names_of(&rig.shelf.trash_rows()), ["cat"]);
    assert!(!rig.shelf.trash_rows()[0].missing);
    // もう1度、頼める
    rig.shelf.erase("cat", ms(12)).unwrap();
    assert_eq!(rig.works.borrow().erased, ["cat", "cat"]);
}

#[test]
fn a_failed_erase_keeps_the_node_so_it_can_be_erased_again() {
    let mut rig = with_trashed(&["cat"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    let error = StorageError::Other("途中で落ちた".to_owned());
    rig.shelf.handle_works(
        WorksEvent::Erased {
            name: "cat".to_owned(),
            result: Err(EraseError::Failed(error.clone())),
        },
        ms(11),
    );
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("cat".to_owned(), Erase::Failed(error))]
    );
    assert_eq!(rig.saving(), 0);
    assert_eq!(Rig::names_of(&rig.shelf.trash_rows()), ["cat"]);

    // フォルダが無くなっていても、もう1度消せる。節が消える
    rig.names(&[]);
    assert!(rig.shelf.trash_rows()[0].missing);
    rig.shelf.erase("cat", ms(12)).unwrap();
    rig.shelf.handle_works(
        WorksEvent::Erased {
            name: "cat".to_owned(),
            result: Ok(()),
        },
        ms(13),
    );
    rig.finish();
    assert!(rig.shelf.trash_rows().is_empty());
}

#[test]
fn erase_waits_for_the_right_to_write_the_shelf() {
    let file = {
        let mut rig = with_trashed(&["cat"]);
        rig.finish();
        rig.file.clone()
    };
    let mut rig = Rig::from(&file, false);
    rig.names(&["cat"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    // 本棚に書けるようになるまで、フォルダには触らない
    assert_eq!(rig.taken(), 1);
    assert!(rig.works.borrow().erased.is_empty());
    rig.opened(true, Some(&file));
    assert_eq!(rig.works.borrow().erased, ["cat"]);
}

#[test]
fn erase_checks_the_trash_again_after_the_right_moved() {
    let file = {
        let mut rig = with_trashed(&["cat"]);
        rig.finish();
        rig.file.clone()
    };
    // 読むだけの本棚の目には、ゴミ箱にある。権利が移るまでの間に、別のタブが戻した
    let mut rig = Rig::from(&file, false);
    rig.names(&["cat"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    let mut other = Rig::from(&file, true);
    other.shelf.restore("cat", ms(11)).unwrap();
    other.finish();
    rig.opened(true, Some(&other.file));
    assert!(rig.works.borrow().erased.is_empty());
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("cat".to_owned(), Erase::NotTrashed)]
    );
    assert_eq!(Rig::names_of(&rig.shelf.rows()), ["cat"]);
}

#[test]
fn erase_reports_when_the_shelf_cannot_be_written() {
    let file = {
        let mut rig = with_trashed(&["cat"]);
        rig.finish();
        rig.file.clone()
    };
    let mut rig = Rig::from(&file, false);
    rig.names(&["cat"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    rig.shelf.tick(TAKE_OVER + ANSWER + ms(11));
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("cat".to_owned(), Erase::Failed(StorageError::NoAnswer))]
    );
    assert!(rig.works.borrow().erased.is_empty());
    assert_eq!(Rig::names_of(&rig.shelf.trash_rows()), ["cat"]);
}

#[test]
fn erasing_only_removes_the_asked_work() {
    let mut rig = with_trashed(&["cat", "dog", "bird"]);
    rig.shelf.erase("dog", ms(10)).unwrap();
    rig.shelf.handle_works(
        WorksEvent::Erased {
            name: "dog".to_owned(),
            result: Ok(()),
        },
        ms(11),
    );
    rig.finish();
    let rows = rig.shelf.trash_rows();
    let mut left = Rig::names_of(&rows);
    left.sort_unstable();
    assert_eq!(left, ["bird", "cat"]);
}

// --- 壊れた本棚 ---

#[test]
fn a_damaged_shelf_is_rebuilt_from_the_folders() {
    let mut rig = Rig::start();
    // ためた変更は、作り直したあとに当てる
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, true, false, ms(0), 1);
    assert!(!rig.shelf.damaged());
    let error = StorageError::Data(sync::Error::Malformed);
    rig.shelf.handle(Event::Stopped(error), ms(1));
    assert_eq!(rig.shelf.access(), Access::Stopped);
    assert!(rig.shelf.damaged());
    assert_eq!(rig.calls.borrow().closed, 1);
    assert_eq!(rig.works.borrow().listed, 1);

    // 新しい窓口で開き直す。フォルダの名前を聞き直す
    let fresh = Fake::default();
    let calls = fresh.0.clone();
    rig.shelf.restart(fresh, ms(2));
    assert!(!rig.shelf.damaged());
    assert_eq!(rig.works.borrow().listed, 2);
    rig.names(&["cat", "work"]);
    rig.shelf.handle(
        Event::Opened {
            writable: true,
            stored: None,
            at: 0,
        },
        ms(3),
    );
    // 本棚に無い作品は、読んで足す。ためてあった変更も当たる
    assert_eq!(rig.works.borrow().looked, ["work"]);
    rig.found("work", "古い作品", Some(5), 77);
    // 新しい本棚は、全部を書く。書いている間に足した分は、そのあとに続く
    let mut file = Vec::new();
    loop {
        let saves = mem::take(&mut calls.borrow_mut().saves);
        if saves.is_empty() {
            break;
        }
        for save in saves {
            match save {
                Save::Append(bytes) => file.extend(bytes),
                Save::Rewrite { file: whole, .. } => file = whole,
            }
            rig.shelf.handle(Event::Saved, ms(4));
        }
    }
    let again = Rig::from(&file, true).shelf.rows();
    let mut names = Rig::names_of(&again);
    names.sort_unstable();
    assert_eq!(names, ["cat", "work"]);
}

#[test]
fn a_shelf_that_cannot_be_rebuilt_does_not_loop() {
    let mut rig = Rig::start();
    for round in 0..4 {
        let error = StorageError::Data(sync::Error::Malformed);
        rig.shelf.handle(Event::Stopped(error), ms(round));
        if !rig.shelf.damaged() {
            assert!(round >= 2, "{round} 回で諦めた");
            return;
        }
        rig.shelf.restart(Fake::default(), ms(round));
    }
    panic!("作り直しをやめない");
}

#[test]
fn other_failures_are_not_treated_as_damage() {
    for error in [
        StorageError::Data(sync::Error::Format),
        StorageError::Unsupported("無い".to_owned()),
        StorageError::Full,
        StorageError::Other("x".to_owned()),
    ] {
        let mut rig = Rig::start();
        rig.shelf.handle(Event::Stopped(error.clone()), ms(1));
        assert!(!rig.shelf.damaged(), "{error:?}");
        assert!(matches!(rig.shelf.problem(), Some(Problem::Stopped(_))));
    }
}

#[test]
fn a_stopped_shelf_does_not_queue_or_look() {
    let mut rig = Rig::start();
    rig.names(&["work"]);
    rig.shelf.handle(Event::Stopped(StorageError::Full), ms(1));
    assert!(rig.works.borrow().looked.is_empty());
    let work = saved_work("題", "字");
    assert!(!rig.shelf.mirror("cat", &work, true, false, ms(2), 1));
    assert!(rig.shelf.rows().is_empty());
}
