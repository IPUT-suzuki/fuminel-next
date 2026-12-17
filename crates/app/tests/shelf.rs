//! 本棚：操作、列、書く権利が移らないとき、同じ名前の節、読めない値、照らし合わせ、完全に消す、壊れた本棚。

use std::{cell::RefCell, collections::BTreeSet, mem, rc::Rc, time::Duration};

use app::{
    ANSWER, Access, EXCERPT_CHARS, Erase, EraseError, Event, Glimpse, Look, MIRROR_EVERY, Machine,
    PLACE_CHARS, Problem, Row, Seed, Shelf, ShelfError, Spot, Storage, StorageError, TAKE_OVER,
    Work, Works, WorksEvent, glimpse, is_name,
};
use model::{Content, Home, Kind, NodeId, Op, Order, ParaId, Part, Place, WorkField};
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
                excerpt: None,
                place: None,
                horizontal: None,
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
    assert!(!rig.shelf.mirror(&name, &work, None, false, false, ms(0), 7));
    assert!(rig.rows().is_empty());
    assert_eq!(rig.saving(), 0);

    finish(&mut work);
    assert!(rig.shelf.mirror(&name, &work, None, false, false, ms(0), 7));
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
    assert!(
        rig.shelf
            .mirror("cat", &work, None, true, false, ms(0), 1234)
    );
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
            // 段落の区切りは入れず、そのままつなぐ
            excerpt: Some("名前は まだ無い。".to_owned()),
            place: Some(String::new()),
            horizontal: Some(false),
            trashed_at: None,
        }]
    );
}

#[test]
fn mirror_writes_only_what_changed() {
    let mut rig = Rig::new();
    let mut work = saved_work("題", "あ");
    assert!(rig.shelf.mirror("cat", &work, None, true, false, ms(0), 10));
    rig.finish();
    let size = rig.file.len();

    // 何も変わっていなければ、書かない
    assert!(
        rig.shelf
            .mirror("cat", &work, None, false, false, ms(1000), 20)
    );
    assert!(
        rig.shelf
            .mirror("cat", &work, None, true, false, ms(1000), 20)
    );
    assert_eq!(rig.saving(), 0);

    // 題名を変えたら、すぐ写す。時刻は書いたとき
    write(&mut work, Some("新しい題"), "", ms(2000));
    assert!(
        rig.shelf
            .mirror("cat", &work, None, true, false, ms(2000), 30)
    );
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
    assert!(rig.shelf.mirror("cat", &work, None, true, false, ms(0), 10));
    rig.finish();

    write(&mut work, None, "いう", ms(1000));
    // 前に写してから5分たっていないうちは、写さない
    let before = MIRROR_EVERY - ms(1);
    assert!(
        rig.shelf
            .mirror("cat", &work, None, true, false, before, 20)
    );
    assert_eq!(rig.saving(), 0);
    assert_eq!(rig.shelf.rows()[0].count, Some(1));

    assert!(
        rig.shelf
            .mirror("cat", &work, None, true, false, MIRROR_EVERY, 30)
    );
    assert_eq!(rig.saving(), 1);
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_eq!((row.count, row.changed), (Some(3), 30));

    // 本棚に戻るときは、時間が足りなくても写す。書いていなければ写さない
    write(&mut work, None, "え", MIRROR_EVERY + ms(10));
    assert!(
        rig.shelf
            .mirror("cat", &work, None, false, true, MIRROR_EVERY + ms(20), 40)
    );
    assert_eq!(rig.saving(), 0);
    assert!(
        rig.shelf
            .mirror("cat", &work, None, true, true, MIRROR_EVERY + ms(20), 40)
    );
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_eq!((row.count, row.changed), (Some(4), 40));
}

#[test]
fn mirror_needs_a_writable_saved_work() {
    let mut rig = Rig::new();
    let work = saved_work("題", "あ");
    assert!(
        !rig.shelf
            .mirror("Bad Name", &work, None, true, false, ms(0), 1)
    );
    assert!(!rig.shelf.mirror("../x", &work, None, true, false, ms(0), 1));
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
    assert!(
        !rig.shelf
            .mirror("cat", &reader, None, true, false, ms(0), 1)
    );
    // 書いたものが残っていない作品も写さない
    let mut unsaved = saved_work("題", "あ");
    let home = unsaved.scene().unwrap();
    let para = unsaved.view().unwrap().body(home)[0].id;
    let at = Pos { para, byte: 3 };
    unsaved.replace(home, at, at, "い", ms(0)).unwrap();
    assert!(!unsaved.is_saved());
    assert!(
        !rig.shelf
            .mirror("cat", &unsaved, None, true, false, ms(0), 1)
    );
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
        assert!(rig.shelf.mirror(name, &work, None, true, false, ms(0), at));
        rig.finish();
    }
    assert_eq!(Rig::names_of(&rig.shelf.rows()), ["new", "mid", "old"]);
    assert!(rig.shelf.trash_rows().is_empty());

    rig.shelf.trash("mid", ms(1), 0).unwrap();
    rig.finish();
    rig.shelf.trash("new", ms(2), 0).unwrap();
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
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1);
    rig.finish();
    assert_eq!(rig.shelf.trash("dog", ms(0), 0), Err(ShelfError::Missing));
    assert_eq!(rig.shelf.trash("DOG", ms(0), 0), Err(ShelfError::Name));
    assert_eq!(rig.shelf.restore("cat", ms(0)), Err(ShelfError::NotTrashed));
    rig.shelf.trash("cat", ms(0), 0).unwrap();
    assert_eq!(rig.shelf.trash("cat", ms(0), 0), Err(ShelfError::Trashed));
    assert_eq!(rig.shelf.erase("dog", ms(0)), Err(ShelfError::Missing));
}

#[test]
fn trash_does_not_touch_the_work() {
    // 本棚の操作は、作品の側に何も頼まない
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1);
    rig.finish();
    rig.shelf.trash("cat", ms(1), 0).unwrap();
    rig.finish();
    rig.shelf.restore("cat", ms(2)).unwrap();
    rig.finish();
    assert!(rig.works.borrow().erased.is_empty());
}

#[test]
fn opened_time_is_kept() {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 5);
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
    rig.shelf.mirror("cat", &work, None, true, true, ms(0), 1);
    rig.shelf.mirror("cat", &work, None, true, true, ms(1), 2);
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
    assert!(rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1));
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
    assert!(rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1));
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
    assert!(
        rig.shelf
            .mirror("bird", &other, None, true, false, secs(100), 2)
    );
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
    assert!(rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1));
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
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1);
    // 保存の途中で頼まれたら、保存し終えてから渡す
    rig.shelf.handle(Event::Asked, ms(1));
    assert_eq!(rig.shelf.access(), Access::HandingOver);
    assert_eq!(rig.calls.borrow().released, 0);
    rig.finish();
    assert_eq!(rig.calls.borrow().released, 1);
    assert_eq!(rig.shelf.access(), Access::ReadOnly);
    // 渡したあとの用事は、頼み直す
    let other = saved_work("別", "字字");
    rig.shelf
        .mirror("bird", &other, None, true, false, ms(2), 2);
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
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 5);
    rig.finish();
    let again = Rig::from(&rig.file, true).shelf.rows();
    assert_eq!(again.len(), 2);
    assert_eq!(
        again.iter().find(|r| r.name == "cat").unwrap().title,
        "更新"
    );
    // ゴミ箱に入れても、出さないほうは出てこない
    rig.shelf.trash("cat", ms(1), 0).unwrap();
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
            excerpt: None,
            place: None,
            horizontal: None,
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
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1);
    rig.finish();
    rig.shelf.trash("cat", ms(1), 0).unwrap();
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
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 9);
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
            .mirror(name, &work, None, true, false, ms(0), index as u64);
        rig.finish();
        rig.shelf.trash(name, ms(1), 0).unwrap();
        rig.finish();
    }
    rig.names(names);
    rig
}

#[test]
fn only_a_trashed_work_can_be_erased() {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1);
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

// --- 保存し終えるまで、フォルダを消し始めない ---

/// `cat` だけがゴミ箱にある本棚。ゴミ箱に入れた保存は、まだ終えていない。
fn trashing(name: &str) -> Rig {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror(name, &work, None, true, false, ms(0), 1);
    rig.finish();
    rig.names(&[name]);
    rig.shelf.trash(name, ms(1), 0).unwrap();
    assert_eq!(rig.saving(), 1);
    rig
}

#[test]
fn the_folder_is_not_erased_until_the_trash_is_saved() {
    let mut rig = trashing("cat");
    rig.shelf.erase("cat", ms(2)).unwrap();
    assert!(rig.works.borrow().erased.is_empty());
    assert!(rig.shelf.take_outcomes().is_empty());

    // 保存し終えたら、1回だけ頼む
    assert_eq!(rig.finish(), 1);
    assert_eq!(rig.works.borrow().erased, ["cat"]);
    assert!(rig.shelf.take_outcomes().is_empty());
    rig.shelf.tick(ms(3));
    assert_eq!(rig.works.borrow().erased, ["cat"]);

    // 答えが届いたら、結果は1つ
    rig.shelf.handle_works(erased("cat", Ok(())), ms(4));
    assert_eq!(rig.shelf.take_outcomes(), [("cat".to_owned(), Erase::Done)]);
    rig.finish();
    assert!(rig.shelf.trash_rows().is_empty());
}

#[test]
fn the_erase_waits_for_every_save_that_is_still_running() {
    // 保存している間に、さらに変更が入った。全部が残ってから頼む
    let mut rig = trashing("cat");
    let work = saved_work("新しい題", "字");
    rig.shelf.mirror("dog", &work, None, true, false, ms(2), 2);
    rig.shelf.erase("cat", ms(3)).unwrap();
    let first = mem::take(&mut rig.calls.borrow_mut().saves);
    assert_eq!(first.len(), 1);
    for save in first {
        match save {
            Save::Append(bytes) => rig.file.extend(bytes),
            Save::Rewrite { file, .. } => rig.file = file,
        }
        rig.shelf.handle(Event::Saved, ms(4));
    }
    // 1つ目が済んだだけで、次の保存が始まっている
    assert_eq!(rig.saving(), 1);
    assert!(rig.works.borrow().erased.is_empty());
    rig.finish();
    assert_eq!(rig.works.borrow().erased, ["cat"]);
}

#[test]
fn a_restore_while_waiting_ends_the_erase_at_once() {
    let mut rig = trashing("cat");
    rig.shelf.erase("cat", ms(2)).unwrap();
    rig.shelf.restore("cat", ms(3)).unwrap();
    // 保存を待たずに、結果が1つ出る
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("cat".to_owned(), Erase::NotTrashed)]
    );
    rig.finish();
    assert!(rig.works.borrow().erased.is_empty());
    assert!(rig.shelf.take_outcomes().is_empty());
    assert_eq!(Rig::names_of(&rig.shelf.rows()), ["cat"]);
}

#[test]
fn a_failed_save_ends_the_erase_and_the_next_one_goes_after_the_retry() {
    let mut rig = trashing("cat");
    rig.shelf.erase("cat", ms(2)).unwrap();
    let error = StorageError::Other("書けない".to_owned());
    rig.calls.borrow_mut().saves.clear();
    rig.shelf.handle(Event::SaveFailed(error.clone()), ms(3));
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("cat".to_owned(), Erase::Failed(error))]
    );
    assert!(rig.works.borrow().erased.is_empty());
    // ゴミ箱に入れた変更は残っていて、保存はやり直される
    assert_eq!(Rig::names_of(&rig.shelf.trash_rows()), ["cat"]);
    rig.shelf.tick(secs(10));
    assert_eq!(rig.finish(), 1);
    assert!(rig.works.borrow().erased.is_empty());
    assert!(rig.shelf.take_outcomes().is_empty());

    // もう1度頼めば、消せる
    rig.shelf.erase("cat", ms(20_000)).unwrap();
    assert_eq!(rig.works.borrow().erased, ["cat"]);
}

#[test]
fn a_save_without_an_answer_ends_the_erase() {
    let mut rig = trashing("cat");
    rig.shelf.erase("cat", ms(2)).unwrap();
    rig.shelf.tick(ANSWER + ms(3));
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("cat".to_owned(), Erase::Failed(StorageError::NoAnswer))]
    );
    // 遅れて保存し終えても、頼んでいない削除は始まらない
    rig.finish();
    assert!(rig.works.borrow().erased.is_empty());
    assert!(rig.shelf.take_outcomes().is_empty());
}

#[test]
fn a_shelf_that_never_opens_ends_the_erase() {
    let mut rig = Rig::start();
    rig.shelf.erase("cat", ms(1)).unwrap();
    assert!(rig.shelf.take_outcomes().is_empty());
    rig.shelf.tick(ANSWER + ms(1));
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("cat".to_owned(), Erase::Failed(StorageError::NoAnswer))]
    );
    assert!(rig.works.borrow().erased.is_empty());
}

#[test]
fn a_stopped_shelf_ends_the_erase_waiting_for_the_save() {
    let mut rig = trashing("cat");
    rig.shelf.erase("cat", ms(2)).unwrap();
    let error = StorageError::Other("止まった".to_owned());
    rig.shelf.handle(Event::Stopped(error.clone()), ms(3));
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("cat".to_owned(), Erase::Failed(error))]
    );
    assert!(rig.works.borrow().erased.is_empty());
}

#[test]
fn the_right_is_handed_over_without_waiting_and_taken_again_before_erasing() {
    let mut rig = trashing("cat");
    rig.shelf.erase("cat", ms(2)).unwrap();
    // 保存を待つ削除は、権利を渡すのを待たせない
    rig.shelf.handle(Event::Asked, ms(3));
    assert_eq!(rig.shelf.access(), Access::HandingOver);
    assert!(rig.shelf.take_outcomes().is_empty());
    rig.finish();
    assert_eq!(rig.calls.borrow().released, 1);
    assert_eq!(rig.shelf.access(), Access::TakingOver);
    assert_eq!(rig.taken(), 1);
    assert!(rig.works.borrow().erased.is_empty());

    // 取り直したあと、ゴミ箱にあると見直して、頼む
    let file = rig.file.clone();
    rig.opened(true, Some(&file));
    assert_eq!(rig.works.borrow().erased, ["cat"]);
    rig.shelf.handle_works(erased("cat", Ok(())), ms(4));
    assert_eq!(rig.shelf.take_outcomes(), [("cat".to_owned(), Erase::Done)]);
}

#[test]
fn a_work_restored_while_the_right_was_away_is_not_erased() {
    let mut rig = trashing("cat");
    rig.shelf.erase("cat", ms(2)).unwrap();
    rig.shelf.handle(Event::Asked, ms(3));
    rig.finish();
    let mut other = Rig::from(&rig.file, true);
    other.shelf.restore("cat", ms(4)).unwrap();
    other.finish();
    rig.opened(true, Some(&other.file));
    assert!(rig.works.borrow().erased.is_empty());
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("cat".to_owned(), Erase::NotTrashed)]
    );
}

#[test]
fn an_erase_ends_when_the_right_cannot_be_taken_again() {
    let error = StorageError::Other("渡したまま".to_owned());
    for refused in [true, false] {
        let mut rig = trashing("cat");
        rig.shelf.erase("cat", ms(2)).unwrap();
        rig.shelf.handle(Event::Asked, ms(3));
        rig.finish();
        assert_eq!(rig.taken(), 1);
        if refused {
            rig.shelf
                .handle(Event::TakeOverFailed(error.clone()), ms(4));
        } else {
            rig.shelf.tick(TAKE_OVER + ANSWER + ms(4));
        }
        let failed = if refused {
            error.clone()
        } else {
            StorageError::NoAnswer
        };
        assert_eq!(
            rig.shelf.take_outcomes(),
            [("cat".to_owned(), Erase::Failed(failed))]
        );
        assert!(rig.works.borrow().erased.is_empty());
        assert_eq!(Rig::names_of(&rig.shelf.trash_rows()), ["cat"]);
    }
}

#[test]
fn a_save_that_fails_while_the_right_is_leaving_ends_the_erase() {
    let mut rig = trashing("cat");
    rig.shelf.erase("cat", ms(2)).unwrap();
    rig.shelf.handle(Event::Asked, ms(3));
    let error = StorageError::Other("書けない".to_owned());
    rig.calls.borrow_mut().saves.clear();
    rig.shelf.handle(Event::SaveFailed(error.clone()), ms(4));
    // 渡せなかったので、書けるままで、結果は1つ
    assert_eq!(rig.shelf.access(), Access::Writing);
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("cat".to_owned(), Erase::Failed(error))]
    );
    assert!(rig.works.borrow().erased.is_empty());
}

// --- 消している途中に、書く権利を頼まれる ---

fn erased(name: &str, result: Result<(), EraseError>) -> WorksEvent {
    let name = name.to_owned();
    WorksEvent::Erased { name, result }
}

#[test]
fn the_right_is_kept_until_the_erase_is_answered_and_the_node_is_saved() {
    let mut rig = with_trashed(&["cat"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    // フォルダを消している間は、頼まれても渡さない
    rig.shelf.handle(Event::Asked, ms(11));
    assert_eq!(rig.calls.borrow().released, 0);
    assert_eq!(rig.shelf.access(), Access::Writing);
    assert_eq!(rig.saving(), 0);

    // 答えが届いたら、節を消す記録を保存し始める。保存し終えるまで渡さない
    rig.shelf.handle_works(erased("cat", Ok(())), ms(12));
    assert_eq!(rig.shelf.take_outcomes(), [("cat".to_owned(), Erase::Done)]);
    assert_eq!(rig.saving(), 1);
    assert_eq!(rig.calls.borrow().released, 0);
    assert_eq!(rig.shelf.access(), Access::HandingOver);
    rig.finish();
    assert_eq!(rig.calls.borrow().released, 1);
    assert_eq!(rig.shelf.access(), Access::ReadOnly);
    // 渡した記録に、節は無い。用事は残っていないので、取り直さない
    assert!(Rig::from(&rig.file, true).shelf.trash_rows().is_empty());
    assert_eq!(rig.taken(), 0);
}

#[test]
fn the_right_is_handed_over_when_the_erase_ends_without_removing_anything() {
    let failed = StorageError::Other("落ちた".to_owned());
    for result in [Err(EraseError::Busy), Err(EraseError::Failed(failed))] {
        let mut rig = with_trashed(&["cat"]);
        rig.shelf.erase("cat", ms(10)).unwrap();
        rig.shelf.handle(Event::Asked, ms(11));
        assert_eq!(rig.calls.borrow().released, 0);
        rig.shelf.handle_works(erased("cat", result), ms(12));
        // 保存するものは無いので、すぐ渡す。節は残る
        assert_eq!(rig.calls.borrow().released, 1);
        assert_eq!(rig.shelf.access(), Access::ReadOnly);
        assert_eq!(Rig::names_of(&rig.shelf.trash_rows()), ["cat"]);
        assert_eq!(rig.taken(), 0);
    }
}

#[test]
fn an_erase_not_yet_sent_waits_until_the_right_is_taken_again() {
    let mut rig = with_trashed(&["cat", "dog"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    rig.shelf.handle(Event::Asked, ms(11));
    assert_eq!(rig.calls.borrow().released, 0);
    // 頼まれている間は、新しく始めない
    rig.shelf.erase("dog", ms(12)).unwrap();
    assert_eq!(rig.works.borrow().erased, ["cat"]);
    assert!(rig.shelf.take_outcomes().is_empty());

    rig.shelf.handle_works(erased("cat", Ok(())), ms(13));
    rig.finish();
    assert_eq!(rig.calls.borrow().released, 1);
    // 渡したあと、権利を取り直す。取り直すまで、2つ目には触らない
    assert_eq!(rig.taken(), 1);
    assert_eq!(rig.works.borrow().erased, ["cat"]);
    let file = rig.file.clone();
    rig.opened(true, Some(&file));
    assert_eq!(rig.works.borrow().erased, ["cat", "dog"]);
    rig.shelf.handle_works(erased("dog", Ok(())), ms(14));
    rig.finish();
    assert!(rig.shelf.trash_rows().is_empty());
}

#[test]
fn an_erase_not_yet_sent_is_dropped_when_the_work_was_restored_meanwhile() {
    let mut rig = with_trashed(&["cat", "dog"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    rig.shelf.handle(Event::Asked, ms(11));
    assert_eq!(rig.calls.borrow().released, 0);
    rig.shelf.erase("dog", ms(12)).unwrap();
    rig.shelf.handle_works(erased("cat", Ok(())), ms(13));
    rig.finish();
    let _ = rig.shelf.take_outcomes();
    // 渡している間に、別のタブが2つ目を戻した
    let mut other = Rig::from(&rig.file, true);
    other.shelf.restore("dog", ms(14)).unwrap();
    other.finish();
    rig.opened(true, Some(&other.file));
    assert_eq!(rig.works.borrow().erased, ["cat"]);
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("dog".to_owned(), Erase::NotTrashed)]
    );
    assert_eq!(Rig::names_of(&rig.shelf.rows()), ["dog"]);
}

#[test]
fn the_flag_is_dropped_when_the_shelf_is_opened_again() {
    let mut rig = with_trashed(&["cat"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    rig.shelf.handle(Event::Asked, ms(11));
    rig.shelf.restart(Fake::default(), ms(12));
    // 新しい窓口には、頼みが届いていない。古い頼みで、次の頼みを渡さないままにしない
    let file = rig.file.clone();
    rig.opened(true, Some(&file));
    rig.shelf.handle(Event::Asked, ms(13));
    assert_eq!(rig.shelf.access(), Access::Writing);
    rig.shelf.handle_works(erased("cat", Ok(())), ms(14));
    assert_ne!(rig.shelf.access(), Access::Writing);
}

#[test]
fn restore_after_the_erase_was_sent_is_refused_and_before_it_is_not() {
    let mut rig = with_trashed(&["cat"]);
    rig.shelf.erase("cat", ms(10)).unwrap();
    assert_eq!(rig.shelf.restore("cat", ms(11)), Err(ShelfError::Erasing));
    // 戻せていないので、消すほうは続く
    assert_eq!(Rig::names_of(&rig.shelf.trash_rows()), ["cat"]);
    rig.shelf.handle_works(erased("cat", Ok(())), ms(12));
    rig.finish();
    assert_eq!(rig.shelf.restore("cat", ms(13)), Err(ShelfError::Missing));

    // 消すよう頼む前（権利を待っている間）なら戻せて、消すほうは何もしない
    let file = {
        let mut rig = with_trashed(&["dog"]);
        rig.finish();
        rig.file.clone()
    };
    let mut rig = Rig::from(&file, false);
    rig.names(&["dog"]);
    rig.shelf.erase("dog", ms(20)).unwrap();
    assert!(rig.works.borrow().erased.is_empty());
    rig.shelf.restore("dog", ms(21)).unwrap();
    rig.opened(true, Some(&file));
    assert!(rig.works.borrow().erased.is_empty());
    assert_eq!(
        rig.shelf.take_outcomes(),
        [("dog".to_owned(), Erase::NotTrashed)]
    );
    assert_eq!(Rig::names_of(&rig.shelf.rows()), ["dog"]);
}

/// 2つのタブが1つの本棚を取り合う。入れる・戻す・消す・譲る・答えが届くをでたらめな順で起こし、
/// 一覧にある作品のフォルダが、いつでも端末にあることを確かめる。
struct Tab {
    shelf: Shelf<Fake, FakeWorks>,
    calls: Rc<RefCell<Calls>>,
    works: Rc<RefCell<WorkCalls>>,
    taken: usize,
    released: usize,
    erased: usize,
}

struct Sim {
    tabs: Vec<Tab>,
    /// 本棚の、保存し終えた中身
    file: Vec<u8>,
    holder: Option<usize>,
    /// 書く権利を頼んで、待っているタブ
    waiting: Vec<usize>,
    /// 持っているタブに、頼みを伝えた
    told: bool,
    folders: BTreeSet<String>,
    /// 消すよう頼まれて、まだ答えていないもの
    pending: Vec<(usize, String)>,
    /// フォルダを消した作品
    removed: BTreeSet<String>,
    /// 消せたと知らせた作品
    done: BTreeSet<String>,
    known: Vec<String>,
    log: Vec<String>,
    now: u64,
}

impl Sim {
    fn new() -> Self {
        let file = crafted(&[]);
        let mut tabs = Vec::new();
        for device in [1, 2] {
            let (fake, works) = (Fake::default(), FakeWorks::default());
            let (calls, work_calls) = (fake.0.clone(), works.0.clone());
            tabs.push(Tab {
                shelf: Shelf::new(fake, works, device, ms(0)),
                calls,
                works: work_calls,
                taken: 0,
                released: 0,
                erased: 0,
            });
        }
        for (tab, writable) in tabs.iter_mut().zip([true, false]) {
            let stored = Some(stored(&file));
            tab.shelf.handle(
                Event::Opened {
                    writable,
                    stored,
                    at: 0,
                },
                ms(0),
            );
        }
        Self {
            tabs,
            file,
            holder: Some(0),
            waiting: Vec::new(),
            told: false,
            folders: BTreeSet::new(),
            pending: Vec::new(),
            removed: BTreeSet::new(),
            done: BTreeSet::new(),
            known: Vec::new(),
            log: Vec::new(),
            now: 0,
        }
    }

    /// 各タブがした頼みを、取り込む。
    fn collect(&mut self) {
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let calls = tab.calls.borrow();
            while tab.released < calls.released {
                tab.released += 1;
                assert_eq!(self.holder, Some(index), "持っていないのに渡している");
                self.holder = None;
                self.told = false;
            }
            while tab.taken < calls.taken {
                tab.taken += 1;
                assert_ne!(self.holder, Some(index), "持っているのに頼んでいる");
                if !self.waiting.contains(&index) {
                    self.waiting.push(index);
                }
            }
            let works = tab.works.borrow();
            for name in &works.erased[tab.erased..] {
                self.pending.push((index, name.clone()));
            }
            tab.erased = works.erased.len();
            drop(works);
            drop(calls);
            for (name, outcome) in tab.shelf.take_outcomes() {
                if outcome == Erase::Done {
                    self.done.insert(name);
                }
            }
        }
    }

    fn act(&mut self, kind: u64, pick: u64) {
        let now = ms(self.now);
        let tab = (pick % 2) as usize;
        let name = self
            .known
            .get(pick as usize / 2 % self.known.len().max(1))
            .cloned();
        match (kind, name) {
            (0, Some(name)) => {
                self.log.push(format!("タブ{tab}で{name}を戻す"));
                let _ = self.tabs[tab].shelf.restore(&name, now);
            }
            (1, Some(name)) => {
                self.log.push(format!("タブ{tab}で{name}をゴミ箱へ"));
                let _ = self.tabs[tab].shelf.trash(&name, now, 0);
            }
            (2 | 3, Some(name)) => {
                self.log.push(format!("タブ{tab}で{name}を消す"));
                let _ = self.tabs[tab].shelf.erase(&name, now);
            }
            (4, _) | (0..=3, None) => {
                let name = format!("w{}", self.known.len());
                self.log.push(format!("タブ{tab}で{name}を入れる"));
                self.folders.insert(name.clone());
                self.known.push(name.clone());
                let work = saved_work("題", "字");
                let shelf = &mut self.tabs[tab].shelf;
                shelf.mirror(&name, &work, None, true, false, now, self.now);
            }
            (5 | 6, _) => self.ask(),
            (7, _) => self.grant(),
            (8, _) => self.save(tab),
            (10, _) => self.fail_save(tab),
            (11, _) => {
                self.log.push(format!("タブ{tab}の時計が3秒進む"));
                self.now += 3000;
                self.tabs[tab].shelf.tick(ms(self.now));
            }
            _ => self.answer(pick),
        }
        self.collect();
    }

    fn ask(&mut self) {
        let Some(holder) = self.holder else { return };
        if self.waiting.is_empty() || self.told {
            return;
        }
        self.told = true;
        self.log.push(format!("タブ{holder}に権利を頼む"));
        self.tabs[holder].shelf.handle(Event::Asked, ms(self.now));
    }

    fn grant(&mut self) {
        if self.holder.is_some() || self.waiting.is_empty() {
            return;
        }
        let next = self.waiting.remove(0);
        self.log.push(format!("タブ{next}へ権利を渡す"));
        self.holder = Some(next);
        self.told = false;
        let stored = Some(stored(&self.file));
        let event = Event::Opened {
            writable: true,
            stored,
            at: 0,
        };
        self.tabs[next].shelf.handle(event, ms(self.now));
    }

    fn save(&mut self, tab: usize) {
        let Some(save) = ({
            let mut calls = self.tabs[tab].calls.borrow_mut();
            (!calls.saves.is_empty()).then(|| calls.saves.remove(0))
        }) else {
            return;
        };
        self.log.push(format!("タブ{tab}の保存が終わる"));
        assert_eq!(self.holder, Some(tab), "権利が無いタブが保存している");
        match save {
            Save::Append(bytes) => self.file.extend(bytes),
            Save::Rewrite { file, .. } => self.file = file,
        }
        self.tabs[tab].shelf.handle(Event::Saved, ms(self.now));
    }

    /// 始めた保存が、失敗で終わる。
    fn fail_save(&mut self, tab: usize) {
        let Some(_) = ({
            let mut calls = self.tabs[tab].calls.borrow_mut();
            (!calls.saves.is_empty()).then(|| calls.saves.remove(0))
        }) else {
            return;
        };
        self.log.push(format!("タブ{tab}の保存が失敗する"));
        let error = StorageError::Other("書けない".to_owned());
        self.tabs[tab]
            .shelf
            .handle(Event::SaveFailed(error), ms(self.now));
    }

    /// 消す頼みに答える。`pick` で、消せた・鍵を取れない・落ちたを分ける。
    fn answer(&mut self, pick: u64) {
        if self.pending.is_empty() {
            return;
        }
        let (tab, name) = self.pending.remove(pick as usize / 3 % self.pending.len());
        let result = match pick % 8 {
            0 => Err(EraseError::Busy),
            1 => Err(EraseError::Failed(StorageError::Other("落ちた".to_owned()))),
            _ => Ok(()),
        };
        self.log
            .push(format!("タブ{tab}の{name}を消す頼みへの答え：{result:?}"));
        if result.is_ok() {
            self.folders.remove(&name);
            self.removed.insert(name.clone());
        }
        let event = erased(&name, result);
        self.tabs[tab].shelf.handle_works(event, ms(self.now));
    }

    /// 本棚の、保存し終えた中身で、ゴミ箱に無い作品のフォルダが端末に無いことは無い。
    fn check(&self, seed: u64, last: bool) {
        // 保存の途中も見る。端末に残っているのは、保存し終えた分だけ
        let shelf = Rig::from(&self.file, true).shelf;
        let mut shown = shelf.rows();
        if last {
            shown.extend(shelf.trash_rows());
        }
        for row in shown {
            assert!(
                self.folders.contains(&row.name),
                "seed {seed}: {}のフォルダが無い\n{:#?}",
                row.name,
                self.log
            );
        }
        for name in &self.removed {
            assert!(
                self.done.contains(name),
                "seed {seed}: {name}は、消せたと知らせていない\n{:#?}",
                self.log
            );
        }
    }

    /// 頼みと答えを、全部届ける。
    fn settle(&mut self) {
        for _ in 0..200 {
            let before = (self.log.len(), self.pending.len());
            // 失敗した保存は、時間がたてばやり直される
            self.now += 3000;
            for tab in 0..2 {
                self.tabs[tab].shelf.tick(ms(self.now));
                self.collect();
            }
            for tab in 0..2 {
                self.save(tab);
                self.collect();
            }
            self.ask();
            self.collect();
            self.grant();
            self.collect();
            while !self.pending.is_empty() {
                self.answer(2);
                self.collect();
            }
            if before == (self.log.len(), self.pending.len()) {
                return;
            }
        }
        panic!("落ち着かない\n{:#?}", self.log);
    }
}

#[test]
fn random_tabs_never_erase_the_folder_of_a_restored_work() {
    for seed in 1..=120u64 {
        let mut random = seed * 7919 + 1;
        let mut below = |limit: u64| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            (random >> 11) % limit
        };
        let mut sim = Sim::new();
        for _ in 0..300 {
            sim.now += below(50);
            let (kind, pick) = (below(12), below(1000));
            sim.act(kind, pick);
            sim.check(seed, false);
        }
        sim.settle();
        sim.check(seed, true);
    }
}

// --- 壊れた本棚 ---

#[test]
fn a_damaged_shelf_is_rebuilt_from_the_folders() {
    let mut rig = Rig::start();
    // ためた変更は、作り直したあとに当てる
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1);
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
    assert!(!rig.shelf.mirror("cat", &work, None, true, false, ms(2), 1));
    assert!(rig.shelf.rows().is_empty());
}

// --- 文の続きと場面の名前（#219） ---

/// 書ける状態で開いた、空の作品。
fn opened_work() -> Work<Fake> {
    let mut work = Work::new(Fake::default(), 1, ms(0));
    let opened = Event::Opened {
        writable: true,
        stored: None,
        at: 0,
    };
    work.handle(opened, ms(0));
    work
}

/// 場面1つの作品。段落ごとの文字を、場面の本文に足す。場面の題名は `scene`。
fn scened(scene: &str, paras: &[&str]) -> (Work<Fake>, Home, Vec<ParaId>) {
    let mut work = Work::new(Fake::default(), 1, ms(0));
    let opened = Event::Opened {
        writable: true,
        stored: None,
        at: 0,
    };
    work.handle(opened, ms(0));
    let created = work.create(Kind::Scene, None, None, scene, ms(0)).unwrap();
    let home = Home {
        node: created.node,
        part: Part::Body,
    };
    let ids = paras
        .iter()
        .map(|text| {
            let content = Content::plain(*text);
            work.append_paragraph(home, content, ms(0)).unwrap()
        })
        .collect();
    (work, home, ids)
}

fn spot(home: Home, para: ParaId, byte: usize) -> Option<Spot> {
    Some(Spot {
        home,
        pos: Pos { para, byte },
    })
}

fn chars(c: char, n: usize) -> String {
    c.to_string().repeat(n)
}

#[test]
fn glimpse_takes_the_120_chars_before_the_spot_across_paragraphs() {
    let (a, b, c) = (chars('あ', 100), chars('い', 100), chars('う', 100));
    let (work, home, ids) = scened("", &[&a, &b, &c]);
    // 3つ目の段落の、50字目の後ろまで。区切りは入れずにつなぐ
    let at = spot(home, ids[2], "う".len() * 50);
    let got = glimpse(work.view().unwrap(), at);
    assert_eq!(
        got.excerpt,
        format!("{}{}", chars('い', 70), chars('う', 50))
    );
    assert_eq!(got.excerpt.chars().count(), EXCERPT_CHARS);
    // 2つ目の段落の途中なら、3つ目は入らず、120字に満たないので前から全部
    let at = spot(home, ids[1], "い".len() * 10);
    let got = glimpse(work.view().unwrap(), at);
    assert_eq!(
        got.excerpt,
        format!("{}{}", chars('あ', 100), chars('い', 10))
    );
}

#[test]
fn glimpse_takes_everything_when_it_is_short() {
    let (work, home, ids) = scened("", &["夜が明けた。", "", "鳥が鳴く。"]);
    let state = work.view().unwrap();
    let got = glimpse(state, spot(home, ids[2], "鳥が鳴く。".len()));
    assert_eq!(got.excerpt, "夜が明けた。鳥が鳴く。");
    // spot が無ければ、場面の終わりまで
    assert_eq!(glimpse(state, None).excerpt, "夜が明けた。鳥が鳴く。");
}

#[test]
fn glimpse_ends_the_scene_when_the_spot_paragraph_is_gone() {
    let (mut work, home, ids) = scened("", &["一つ目。", "二つ目。", "三つ目。"]);
    let state = work.view().unwrap();
    let version = state
        .paragraph(ids[1])
        .unwrap()
        .main
        .as_ref()
        .unwrap()
        .version;
    let at = spot(home, ids[1], 3);
    assert_eq!(glimpse(state, at).excerpt, "一つ目。二");
    let op = Op::Remove {
        para: ids[1],
        from: version,
    };
    work.push(op, ms(0)).unwrap();
    // 消えた段落を指していたら、場面の最後の段落の終わり
    let got = glimpse(work.view().unwrap(), at);
    assert_eq!(got.excerpt, "一つ目。三つ目。");
}

#[test]
fn glimpse_stops_inside_the_paragraph_at_a_char_boundary() {
    let (work, home, ids) = scened("", &["あいうえお"]);
    let state = work.view().unwrap();
    // 文字の途中のバイトは、その前の文字まで
    assert_eq!(glimpse(state, spot(home, ids[0], 7)).excerpt, "あい");
    // 長さを超えていたら、段落の終わり
    assert_eq!(
        glimpse(state, spot(home, ids[0], 1000)).excerpt,
        "あいうえお"
    );
    assert_eq!(glimpse(state, spot(home, ids[0], 0)).excerpt, "");
}

#[test]
fn glimpse_uses_the_first_scene_when_the_spot_scene_is_in_the_trash() {
    let (mut work, home, _) = scened("先", &["先の場面。"]);
    let second = work
        .create(Kind::Scene, None, Some(home.node), "後", ms(0))
        .unwrap();
    let second = Home {
        node: second.node,
        part: Part::Body,
    };
    let para = work
        .append_paragraph(second, Content::plain("後の場面。"), ms(0))
        .unwrap();
    let at = spot(second, para, "後の場面。".len());
    let got = glimpse(work.view().unwrap(), at);
    assert_eq!(
        (got.excerpt.as_str(), got.place.as_str()),
        ("後の場面。", "後")
    );

    work.trash(second.node, ms(0)).unwrap();
    let got = glimpse(work.view().unwrap(), at);
    assert_eq!(
        (got.excerpt.as_str(), got.place.as_str()),
        ("先の場面。", "先")
    );

    // 場面が上の節ごとゴミ箱にあるときも同じ
    let chapter = work.create(Kind::Chapter, None, None, "章", ms(0)).unwrap();
    let episode = work
        .create(Kind::Episode, Some(chapter.node), None, "話", ms(0))
        .unwrap();
    let inner = Home {
        node: episode.scene.unwrap(),
        part: Part::Body,
    };
    let para = work
        .append_paragraph(inner, Content::plain("章の中。"), ms(0))
        .unwrap();
    work.trash(chapter.node, ms(0)).unwrap();
    let got = glimpse(work.view().unwrap(), spot(inner, para, 3));
    assert_eq!(got.excerpt, "先の場面。");
}

#[test]
fn glimpse_of_an_empty_work_is_empty() {
    let mut work = Work::new(Fake::default(), 1, ms(0));
    let opened = Event::Opened {
        writable: true,
        stored: None,
        at: 0,
    };
    work.handle(opened, ms(0));
    assert_eq!(glimpse(work.view().unwrap(), None), Glimpse::default());

    // 場面だけがあって、文字が無い
    let (work, home, _) = scened("", &[]);
    let got = glimpse(
        work.view().unwrap(),
        spot(home, ParaId(model::OpId::default()), 0),
    );
    assert_eq!(got, Glimpse::default());
}

#[test]
fn glimpse_trims_whitespace_including_ideographic_space() {
    let (work, _, _) = scened("", &["　　あ", "い　\u{3000} "]);
    assert_eq!(glimpse(work.view().unwrap(), None).excerpt, "あい");
    // 空白だけなら空
    let (work, _, _) = scened("", &["　 ", "　"]);
    assert_eq!(glimpse(work.view().unwrap(), None).excerpt, "");
    // 120字に入る空白は、数に入れてから落とす
    let text = format!("う{}{}", chars('　', 10), chars('あ', 110));
    let (work, _, _) = scened("", &[&text]);
    assert_eq!(
        glimpse(work.view().unwrap(), None).excerpt,
        chars('あ', 110)
    );
}

#[test]
fn glimpse_place_is_the_scene_title_or_else_the_episode_title() {
    // 場面が1つで題名も無い話は、話の題名
    let mut work = Work::new(Fake::default(), 1, ms(0));
    let opened = Event::Opened {
        writable: true,
        stored: None,
        at: 0,
    };
    work.handle(opened, ms(0));
    let episode = work
        .create(Kind::Episode, None, None, "第一話", ms(0))
        .unwrap();
    assert_eq!(glimpse(work.view().unwrap(), None).place, "第一話");

    // 場面を足して、題名を付ける。場面の題名が先
    let second = work
        .create(
            Kind::Scene,
            Some(episode.node),
            episode.scene,
            "雨の駅",
            ms(0),
        )
        .unwrap();
    // 初めの場面（題名が空）は話の題名
    assert_eq!(glimpse(work.view().unwrap(), None).place, "第一話");
    let home = Home {
        node: second.node,
        part: Part::Body,
    };
    let para = work
        .append_paragraph(home, Content::plain("あ"), ms(0))
        .unwrap();
    let got = glimpse(work.view().unwrap(), spot(home, para, 3));
    assert_eq!(got.place, "雨の駅");

    // 話の題名も空なら空
    work.push(
        Op::Title {
            node: episode.node,
            title: String::new(),
        },
        ms(0),
    )
    .unwrap();
    assert_eq!(glimpse(work.view().unwrap(), None).place, "");
}

#[test]
fn glimpse_place_is_cut_at_40_chars() {
    let title = chars('場', PLACE_CHARS + 5);
    let (work, _, _) = scened(&title, &["あ"]);
    let got = glimpse(work.view().unwrap(), None);
    assert_eq!(got.place, chars('場', PLACE_CHARS));
    let title = chars('場', PLACE_CHARS);
    let (work, _, _) = scened(&title, &["あ"]);
    assert_eq!(glimpse(work.view().unwrap(), None).place, title);
}

#[test]
fn glimpse_leaves_out_ruby_and_emphasis() {
    use model::{Mark, MarkKind};
    let (mut work, home, ids) = scened("", &["漢字を書く"]);
    let version = work
        .view()
        .unwrap()
        .paragraph(ids[0])
        .unwrap()
        .main
        .as_ref()
        .unwrap()
        .version;
    let mark = Mark {
        range: 0..6,
        kind: MarkKind::Ruby("かんじ".to_owned()),
    };
    let change = model::Change::Mark(mark);
    work.push(
        Op::Edit {
            para: ids[0],
            from: version,
            changes: vec![change],
        },
        ms(0),
    )
    .unwrap();
    let got = glimpse(work.view().unwrap(), spot(home, ids[0], "漢字を書く".len()));
    assert_eq!(got.excerpt, "漢字を書く");
}

// --- 本棚の記録に写す ---

/// 話を1つ作り、場面に書いた作品。写す所は、2つ目の段落の2字目まで。
fn episode_work(title: &str, paras: &[&str]) -> (Work<Fake>, Home, Vec<ParaId>) {
    let mut work = opened_work();
    work.push(Op::Work(WorkField::Title(title.to_owned())), ms(0))
        .unwrap();
    let created = work
        .create(Kind::Episode, None, None, "第一話", ms(0))
        .unwrap();
    let home = Home {
        node: created.scene.unwrap(),
        part: Part::Body,
    };
    let ids = paras
        .iter()
        .map(|text| {
            work.append_paragraph(home, Content::plain(*text), ms(0))
                .unwrap()
        })
        .collect();
    finish(&mut work);
    (work, home, ids)
}

#[test]
fn mirror_copies_the_excerpt_and_the_place() {
    let mut rig = Rig::new();
    let (work, home, ids) = episode_work("題", &["春のはじめ。", "風が吹いた。さらに続く。"]);
    let at = spot(home, ids[1], "風が吹いた。".len());
    assert!(rig.shelf.mirror("cat", &work, at, true, false, ms(0), 5));
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_eq!(row.excerpt.as_deref(), Some("春のはじめ。風が吹いた。"));
    assert_eq!(row.place.as_deref(), Some("第一話"));

    // 開き直しても残る
    let again = Rig::from(&rig.file, true).shelf.rows();
    assert_eq!(
        again[0].excerpt.as_deref(),
        Some("春のはじめ。風が吹いた。")
    );
    assert_eq!(again[0].place.as_deref(), Some("第一話"));
}

#[test]
fn mirror_keeps_the_excerpt_when_only_the_title_changed() {
    let mut rig = Rig::new();
    let (mut work, home, ids) = episode_work("題", &["春のはじめ。", "風が吹いた。さらに続く。"]);
    let at = spot(home, ids[1], "風が吹いた。".len());
    rig.shelf.mirror("cat", &work, at, true, false, ms(0), 5);
    rig.finish();
    let before = rig.shelf.rows()[0].clone();

    // 書かずに題名だけ変える。spot が無くても、初めの場面の抜粋で上書きしない
    write(&mut work, Some("新しい題"), "", ms(10));
    assert!(rig.shelf.mirror("cat", &work, None, false, true, ms(10), 6));
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_eq!(row.title, "新しい題");
    assert_eq!(row.excerpt, before.excerpt);
    assert_eq!(row.place, before.place);
    assert_eq!(row.changed, before.changed);

    // 書いたら作り直す
    assert!(rig.shelf.mirror("cat", &work, None, true, true, ms(20), 7));
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_ne!(row.excerpt, before.excerpt);
}

#[test]
fn mirror_writes_the_excerpt_into_a_section_that_has_none_even_without_writing() {
    // 抜粋の欄が無い古い記録
    let file = crafted(&[(Some(b"cat"), "題", Some(&number(2)), Some(&number(9)))]);
    let mut rig = Rig::from(&file, true);
    assert_eq!(rig.shelf.rows()[0].excerpt, None);
    let (work, _, _) = episode_work("題", &["古い作品の文。"]);
    // 題名も同じで、書いてもいない。それでも抜粋が無いので写す
    assert!(
        rig.shelf
            .mirror("cat", &work, None, false, false, ms(1), 50)
    );
    assert_eq!(rig.saving(), 1);
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_eq!(row.excerpt.as_deref(), Some("古い作品の文。"));
    assert_eq!(row.place.as_deref(), Some("第一話"));
    // 書いていないので、時刻は動かない
    assert_eq!(row.changed, 9);

    // 写し終えたら、書かない限り何も書かない
    assert!(
        rig.shelf
            .mirror("cat", &work, None, false, false, ms(2), 60)
    );
    assert!(rig.shelf.mirror("cat", &work, None, false, true, ms(3), 70));
    assert_eq!(rig.saving(), 0);
}

#[test]
fn mirror_writes_only_when_the_excerpt_differs() {
    let mut rig = Rig::new();
    let (work, home, ids) = episode_work("題", &["春のはじめ。"]);
    let at = spot(home, ids[0], "春".len());
    rig.shelf.mirror("cat", &work, at, true, true, ms(0), 5);
    rig.finish();
    let size = rig.file.len();
    // 同じ抜粋なら、強制しても何も書かない
    assert!(rig.shelf.mirror("cat", &work, at, true, true, ms(10), 5));
    assert_eq!(rig.saving(), 0);
    assert_eq!(rig.file.len(), size);
}

#[test]
fn an_unreadable_excerpt_is_none_and_gets_mirrored_again() {
    let mut replica = Replica::new(1, 0);
    let place = Place {
        parent: None,
        order: Order::between(None, None, 1),
    };
    let kind = Kind::Item("work".to_owned());
    let title = "題".to_owned();
    let node = replica.push(Op::CreateNode { kind, place, title }).unwrap();
    let node = NodeId(node);
    for (key, value) in [
        ("name", &b"cat"[..]),
        ("excerpt", &[0xff, 0xfe][..]),
        ("place", &[0xc3][..]),
    ] {
        let (key, value) = (key.to_owned(), Some(value.to_vec()));
        replica.push(Op::Field { node, key, value }).unwrap();
    }
    let Some(Save::Rewrite { file, .. }) = replica.to_save() else {
        panic!();
    };
    let mut rig = Rig::from(&file, true);
    let row = &rig.shelf.rows()[0];
    assert_eq!((row.excerpt.clone(), row.place.clone()), (None, None));
    let (work, _, _) = episode_work("題", &["直った。"]);
    assert!(rig.shelf.mirror("cat", &work, None, false, false, ms(1), 5));
    rig.finish();
    assert_eq!(rig.shelf.rows()[0].excerpt.as_deref(), Some("直った。"));
}

#[test]
fn a_looked_work_brings_its_excerpt_into_the_shelf() {
    let mut rig = Rig::new();
    rig.names(&["old", "odd"]);
    rig.looked(
        "old",
        Look::Found {
            title: "題".to_owned(),
            count: Some(3),
            changed: 8,
            excerpt: Some("文の続き".to_owned()),
            place: Some("場面".to_owned()),
            horizontal: Some(true),
        },
    );
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_eq!(row.excerpt.as_deref(), Some("文の続き"));
    assert_eq!(row.place.as_deref(), Some("場面"));
    assert_eq!(row.horizontal, Some(true));
    // 読めなかった抜粋は、無いまま
    rig.found("odd", "別", Some(1), 1);
    rig.finish();
    let odd = rig.shelf.rows().into_iter().find(|row| row.name == "odd");
    assert_eq!(odd.unwrap().excerpt, None);
}

#[test]
fn trash_records_the_time_and_restore_clears_it() {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1);
    rig.shelf.mirror("dog", &work, None, true, false, ms(0), 2);
    rig.finish();
    assert_eq!(rig.shelf.rows()[0].trashed_at, None);

    rig.shelf.trash("cat", ms(1), 777).unwrap();
    // 保存を待たずに、画面は入れた時刻を読める
    assert_eq!(rig.shelf.trash_rows()[0].trashed_at, Some(777));
    assert_eq!(rig.shelf.rows().len(), 1);
    assert_eq!(rig.shelf.rows()[0].trashed_at, None);
    rig.finish();
    assert_eq!(rig.shelf.trash_rows()[0].trashed_at, Some(777));
    let again = Rig::from(&rig.file, true).shelf;
    assert_eq!(again.trash_rows()[0].trashed_at, Some(777));

    // ゴミ箱に入れ直しても、入っている間は時刻を変えない
    assert_eq!(rig.shelf.trash("cat", ms(2), 999), Err(ShelfError::Trashed));
    assert_eq!(rig.shelf.trash_rows()[0].trashed_at, Some(777));

    rig.shelf.restore("cat", ms(3)).unwrap();
    assert!(rig.shelf.trash_rows().is_empty());
    assert!(rig.shelf.rows().iter().all(|row| row.trashed_at.is_none()));
    rig.finish();
    let again = Rig::from(&rig.file, true).shelf;
    assert!(again.rows().iter().all(|row| row.trashed_at.is_none()));

    // もう1度入れると、新しい時刻
    rig.shelf.trash("cat", ms(4), 1234).unwrap();
    rig.finish();
    assert_eq!(rig.shelf.trash_rows()[0].trashed_at, Some(1234));
}

#[test]
fn a_trashed_section_without_a_time_has_none() {
    let mut rig = Rig::new();
    let work = saved_work("題", "字");
    rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1);
    rig.finish();
    rig.shelf.trash("cat", ms(1), 5).unwrap();
    rig.finish();
    // 時刻の欄が読めない値のとき
    let mut replica = Replica::new(1, 0);
    let place = Place {
        parent: None,
        order: Order::between(None, None, 1),
    };
    let kind = Kind::Item("work".to_owned());
    let node = NodeId(
        replica
            .push(Op::CreateNode {
                kind,
                place,
                title: "古い".to_owned(),
            })
            .unwrap(),
    );
    for (key, value) in [("name", &b"old"[..]), ("trashed_at", &[1, 2][..])] {
        let (key, value) = (key.to_owned(), Some(value.to_vec()));
        replica.push(Op::Field { node, key, value }).unwrap();
    }
    replica.push(Op::Trash { node }).unwrap();
    let Some(Save::Rewrite { file, .. }) = replica.to_save() else {
        panic!();
    };
    let rig = Rig::from(&file, true);
    let rows = rig.shelf.trash_rows();
    assert_eq!((rows.len(), rows[0].trashed_at), (1, None));
}

#[test]
fn is_erasing_is_true_from_the_request_until_the_answer() {
    let mut rig = trashing("cat");
    assert!(!rig.shelf.is_erasing("cat"));
    rig.shelf.erase("cat", ms(2)).unwrap();
    assert!(rig.shelf.is_erasing("cat"));
    assert!(!rig.shelf.is_erasing("dog"));
    rig.finish();
    assert!(rig.shelf.is_erasing("cat"));
    rig.shelf.handle_works(erased("cat", Ok(())), ms(4));
    assert!(!rig.shelf.is_erasing("cat"));
    rig.finish();
}

#[test]
fn seed_puts_works_without_folders_into_the_shelf() {
    let mut rig = Rig::new();
    rig.names(&[]);
    let seeds = vec![
        Seed {
            name: "seed0".to_owned(),
            title: "海辺の町".to_owned(),
            count: 84210,
            changed: 20,
            excerpt: "改札を抜けると。".to_owned(),
            place: "待合室".to_owned(),
            horizontal: true,
        },
        Seed {
            name: "seed1".to_owned(),
            title: "星の庭".to_owned(),
            count: 540,
            changed: 10,
            excerpt: String::new(),
            place: String::new(),
            horizontal: false,
        },
    ];
    rig.shelf.seed(seeds, ms(0));
    rig.finish();
    let rows = rig.shelf.rows();
    assert_eq!(Rig::names_of(&rows), ["seed0", "seed1"]);
    assert_eq!(rows[0].count, Some(84210));
    assert_eq!(rows[0].excerpt.as_deref(), Some("改札を抜けると。"));
    assert_eq!(rows[0].place.as_deref(), Some("待合室"));
    assert_eq!(
        (rows[0].horizontal, rows[1].horizontal),
        (Some(true), Some(false))
    );
    // 空の作品の抜粋は、「無い」ではなく「空」
    assert_eq!(rows[1].excerpt.as_deref(), Some(""));
    // フォルダは作らない
    assert!(rows.iter().all(|row| row.missing));
    // 同じ名前を入れ直しても、増えない
    rig.shelf.seed(
        vec![Seed {
            name: "seed0".to_owned(),
            title: "別".to_owned(),
            count: 1,
            changed: 1,
            excerpt: String::new(),
            place: String::new(),
            horizontal: false,
        }],
        ms(1),
    );
    rig.finish();
    assert_eq!(rig.shelf.rows().len(), 2);
    assert_eq!(rig.shelf.rows()[0].title, "海辺の町");
}

// --- 作品の書き方 ---

#[test]
fn mirror_copies_the_writing_direction() {
    let mut rig = Rig::new();
    let (work, _, _) = episode_work("題", &["縦の作品。"]);
    assert!(rig.shelf.mirror("cat", &work, None, true, false, ms(0), 1));
    rig.finish();
    assert_eq!(rig.shelf.rows()[0].horizontal, Some(false));

    let (mut horizontal, _, _) = episode_work("題", &["横の作品。"]);
    horizontal
        .push(Op::Work(WorkField::Horizontal(true)), ms(0))
        .unwrap();
    finish(&mut horizontal);
    assert!(
        rig.shelf
            .mirror("dog", &horizontal, None, true, false, ms(0), 2)
    );
    rig.finish();
    let again = Rig::from(&rig.file, true).shelf.rows();
    let dog = again.iter().find(|row| row.name == "dog").unwrap();
    let cat = again.iter().find(|row| row.name == "cat").unwrap();
    assert_eq!((dog.horizontal, cat.horizontal), (Some(true), Some(false)));
}

#[test]
fn changing_the_direction_alone_is_mirrored_at_once_and_keeps_the_excerpt() {
    let mut rig = Rig::new();
    let (mut work, home, ids) = episode_work("題", &["春のはじめ。", "風が吹いた。"]);
    let at = spot(home, ids[1], "風が吹いた。".len());
    rig.shelf.mirror("cat", &work, at, true, false, ms(0), 5);
    rig.finish();
    let before = rig.shelf.rows()[0].clone();
    assert_eq!(before.horizontal, Some(false));

    // 時間がたっていなくても、書いてもいなくても、書き方が替われば写す。文の続きと時刻は動かない
    work.push(Op::Work(WorkField::Horizontal(true)), ms(1))
        .unwrap();
    finish(&mut work);
    assert!(rig.shelf.mirror("cat", &work, None, false, false, ms(1), 6));
    assert_eq!(rig.saving(), 1);
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_eq!(row.horizontal, Some(true));
    assert_eq!((&row.excerpt, &row.place), (&before.excerpt, &before.place));
    assert_eq!(row.changed, before.changed);

    // 戻すのも同じ。そのあとは、何も書かない
    work.push(Op::Work(WorkField::Horizontal(false)), ms(2))
        .unwrap();
    finish(&mut work);
    assert!(rig.shelf.mirror("cat", &work, None, false, false, ms(2), 7));
    rig.finish();
    assert_eq!(rig.shelf.rows()[0].horizontal, Some(false));
    assert!(rig.shelf.mirror("cat", &work, None, false, false, ms(3), 8));
    assert_eq!(rig.saving(), 0);
}

#[test]
fn a_section_without_a_direction_gets_it_on_the_next_mirror() {
    // 書き方の欄が読めない値のとき
    let mut replica = Replica::new(1, 0);
    let place = Place {
        parent: None,
        order: Order::between(None, None, 1),
    };
    let kind = Kind::Item("work".to_owned());
    let node = NodeId(
        replica
            .push(Op::CreateNode {
                kind,
                place,
                title: "題".to_owned(),
            })
            .unwrap(),
    );
    for (key, value) in [
        ("name", &b"cat"[..]),
        ("excerpt", "すでにある".as_bytes()),
        ("place", &b""[..]),
        ("horizontal", &[7, 7][..]),
    ] {
        let (key, value) = (key.to_owned(), Some(value.to_vec()));
        replica.push(Op::Field { node, key, value }).unwrap();
    }
    let Some(Save::Rewrite { file, .. }) = replica.to_save() else {
        panic!();
    };
    let mut rig = Rig::from(&file, true);
    assert_eq!(rig.shelf.rows()[0].horizontal, None);
    let (work, _, _) = episode_work("題", &["別の文。"]);
    assert!(rig.shelf.mirror("cat", &work, None, false, false, ms(1), 9));
    rig.finish();
    let row = &rig.shelf.rows()[0];
    assert_eq!(row.horizontal, Some(false));
    // 書いていないので、文の続きは残す
    assert_eq!(row.excerpt.as_deref(), Some("すでにある"));
}
