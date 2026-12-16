//! 2つのファイルへの書き込みを、でたらめな所で止める。
//!
//! 電源断のまねでは、`flush` が済んでいない書き込みを、でたらめに選んで一部だけ残す。

use std::{cell::RefCell, rc::Rc, time::Duration};

use app::{Event, Storage, StorageError, Work};
use model::{Op, WorkField};
use platform_web::slots::{Disk, Slots, pack, read, unpack};
use sync::{Replica, Save, Stamp};

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit
    }
}

#[derive(Clone)]
enum Change {
    Write(usize, Vec<u8>),
    Truncate(usize),
}

impl Change {
    fn apply(&self, bytes: &mut Vec<u8>) {
        match self {
            Self::Write(at, written) => {
                let end = at + written.len();
                bytes.resize(bytes.len().max(end), 0);
                bytes[*at..end].copy_from_slice(written);
            }
            Self::Truncate(size) => bytes.resize(*size, 0),
        }
    }
}

#[derive(Clone, Default)]
struct Machine {
    /// 電源が落ちても残るもの
    kept: [Vec<u8>; 2],
    /// まだ残るか分からない変更
    pending: [Vec<Change>; 2],
    /// あと何回の操作で止まるか
    left: Option<usize>,
    /// あと何回の操作で失敗するか
    fail_after: Option<usize>,
}

impl Machine {
    fn step(&mut self) -> Result<(), StorageError> {
        if let Some(left) = &mut self.left {
            *left = left.checked_sub(1).ok_or(StorageError::Gone)?;
        }
        match self.fail_after {
            Some(0) => {
                self.fail_after = None;
                Err(StorageError::Full)
            }
            Some(left) => {
                self.fail_after = Some(left - 1);
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// プロセスだけが落ちた。書いた分は OS が持っている。
    fn killed(&mut self) {
        for (kept, pending) in self.kept.iter_mut().zip(&mut self.pending) {
            for change in pending.drain(..) {
                change.apply(kept);
            }
        }
        self.left = None;
    }

    fn power_lost(&mut self, random: &mut Random) {
        for (kept, pending) in self.kept.iter_mut().zip(&mut self.pending) {
            for change in pending.drain(..) {
                match change {
                    _ if random.below(3) == 0 => {}
                    // 印は1つの区画に収まるので、途中では切れない
                    Change::Write(at, bytes) if at > 0 => {
                        // 長さだけが伸びて、中身は途中から 0 のまま残ることもある
                        let size = random.below(bytes.len() + 1);
                        let mut torn = bytes[..size].to_vec();
                        if random.below(2) == 0 {
                            torn.resize(bytes.len(), 0);
                        }
                        Change::Write(at, torn).apply(kept);
                    }
                    change => change.apply(kept),
                }
            }
        }
        self.left = None;
    }
}

struct File(Rc<RefCell<Machine>>, usize);

impl Disk for File {
    fn read(&self) -> Result<Vec<u8>, StorageError> {
        let machine = self.0.borrow();
        let mut bytes = machine.kept[self.1].clone();
        for change in &machine.pending[self.1] {
            change.apply(&mut bytes);
        }
        Ok(bytes)
    }

    fn write(&mut self, at: u64, bytes: &[u8]) -> Result<(), StorageError> {
        let mut machine = self.0.borrow_mut();
        let result = machine.step();
        // 失敗した書き込みも、半分は書かれている
        let size = if result.is_ok() {
            bytes.len()
        } else {
            bytes.len() / 2
        };
        if at > 0 || result.is_ok() {
            let written = Change::Write(at as usize, bytes[..size].to_vec());
            machine.pending[self.1].push(written);
        }
        result
    }

    fn truncate(&mut self, size: u64) -> Result<(), StorageError> {
        let mut machine = self.0.borrow_mut();
        machine.step()?;
        machine.pending[self.1].push(Change::Truncate(size as usize));
        Ok(())
    }

    fn flush(&mut self) -> Result<(), StorageError> {
        let mut machine = self.0.borrow_mut();
        machine.step()?;
        let pending = std::mem::take(&mut machine.pending[self.1]);
        for change in pending {
            change.apply(&mut machine.kept[self.1]);
        }
        Ok(())
    }
}

fn files(machine: &Rc<RefCell<Machine>>) -> [File; 2] {
    [0, 1].map(|index| File(machine.clone(), index))
}

/// すぐに書く窓口。結果は `answer` に残す。
struct Direct {
    slots: Slots<File>,
    answer: Rc<RefCell<Option<Event>>>,
}

impl Storage for Direct {
    fn save(&mut self, save: Save) {
        let result = match save {
            Save::Append(bytes) => self.slots.append(&bytes),
            Save::Rewrite { file, parts } => self.slots.rewrite(&pack(&file, &parts)),
        };
        let answer = result.map_or_else(Event::SaveFailed, |()| Event::Saved);
        *self.answer.borrow_mut() = Some(answer);
    }
    fn release(&mut self) {}
    fn refuse(&mut self) {}
    fn take_over(&mut self) {}
    fn read(&mut self) {}
    fn close(&mut self) {}
}

const NOW: Duration = Duration::ZERO;

fn title(body: Option<Vec<u8>>) -> usize {
    let Some(body) = body else { return 0 };
    let (replica, _) = Replica::open(unpack(&body).unwrap(), 0).expect("開ける");
    replica.view().work.title.parse().unwrap_or(0)
}

/// 題名を 1, 2, 3… と変えながら保存し、でたらめな所で落とす。開き直すと、
/// 保存済みと知らせた数か、それより後に書いた数になる。
fn crash_many_times(seed: u64, power: bool) {
    let mut random = Random(seed);
    let machine = Rc::new(RefCell::new(Machine::default()));
    let (mut written, mut saved) = (0, 0);
    for round in 0..300 {
        // 落ちたあとは、必ず開ける。続きの操作を変えないよう、写しで見る
        let copy = Rc::new(RefCell::new(machine.borrow().clone()));
        let opened = Slots::open(files(&copy));
        let (_, body) = opened.unwrap_or_else(|error| panic!("{round}回目：開けない：{error:?}"));
        let found = title(body);
        assert!(
            (saved..=written).contains(&found),
            "{round}回目：{saved} まで保存済み、{written} まで書いて、{found} が残った"
        );

        machine.borrow_mut().left = Some(random.below(25));
        if random.below(2) == 0 {
            machine.borrow_mut().fail_after = Some(random.below(15));
        }
        match Slots::open(files(&machine)) {
            Ok((slots, body)) => {
                let answer = Rc::new(RefCell::new(None));
                let storage = Direct {
                    slots,
                    answer: answer.clone(),
                };
                let mut work = Work::new(storage, 1, NOW);
                let opened = Event::Opened {
                    writable: true,
                    stored: body.map(|body| unpack(&body).unwrap()),
                    at: 0,
                };
                work.handle(opened, NOW);
                while machine.borrow().left != Some(0) {
                    written += 1;
                    let title = WorkField::Title(written.to_string());
                    work.push(Op::Work(title), NOW).unwrap();
                    work.save_now(NOW);
                    let event = answer.borrow_mut().take().unwrap();
                    work.handle(event, NOW);
                    if work.is_saved() {
                        saved = written;
                    }
                }
            }
            // 開いている途中で落ちたか、わざと失敗させた
            Err(StorageError::Gone | StorageError::Full) => {}
            Err(error) => panic!("{round}回目：開けない：{error:?}"),
        }
        let mut machine = machine.borrow_mut();
        machine.fail_after = None;
        if power {
            machine.power_lost(&mut random);
        } else {
            machine.killed();
        }
    }
    assert!(saved > 300, "落ちてばかりで書けていない：{saved}");
}

#[test]
fn saved_text_survives_a_killed_process() {
    for seed in 1..=40 {
        crash_many_times(seed, false);
    }
}

#[test]
fn saved_text_survives_power_loss() {
    for seed in 1..=40 {
        crash_many_times(seed, true);
    }
}

fn journal(replica: &mut Replica) -> Vec<u8> {
    let Some(Save::Rewrite { file, .. }) = replica.to_save() else {
        panic!("始めは全部を書く");
    };
    replica.saved();
    file
}

#[test]
fn parts_come_back_with_their_names() {
    let file = journal(&mut Replica::new(1, 0));
    let part = |number, size| {
        let stamp = Stamp { device: 3, number };
        (stamp, vec![number as u8; size])
    };
    let parts = vec![part(7, 70_000), part(8, 0), part(u64::MAX, 5)];
    let machine = Rc::new(RefCell::new(Machine::default()));
    let (mut slots, body) = Slots::open(files(&machine)).unwrap();
    assert!(body.is_none());
    slots.rewrite(&pack(&file, &parts)).unwrap();
    let (_, body) = Slots::open(files(&machine)).unwrap();
    let stored = unpack(&body.unwrap()).unwrap();
    assert_eq!((stored.file, stored.parts), (file, parts));
}

fn open(machine: &Rc<RefCell<Machine>>) -> (Slots<File>, Option<Vec<u8>>) {
    Slots::open(files(machine)).unwrap()
}

/// 今のファイルの中身。
fn bytes(machine: &Rc<RefCell<Machine>>, index: usize) -> Vec<u8> {
    File(machine.clone(), index).read().unwrap()
}

/// 題名を変える変更を、1回ぶんの保存にしたもの。
fn appended(replica: &mut Replica, title: &str) -> Vec<u8> {
    let title = WorkField::Title(title.to_owned());
    replica.push(Op::Work(title)).unwrap();
    let Some(Save::Append(bytes)) = replica.to_save() else {
        panic!("続きは後ろに足す");
    };
    replica.saved();
    bytes
}

/// 切れた長い末尾に短い分を足しても、末尾の残りと混ざらない。
#[test]
fn a_torn_tail_is_gone_after_a_shorter_append() {
    let mut replica = Replica::new(1, 0);
    let body = pack(&journal(&mut replica), &[]);
    let machine = Rc::new(RefCell::new(Machine::default()));
    open(&machine).0.rewrite(&body).unwrap();
    let whole = bytes(&machine, 0);
    let long = appended(&mut replica.clone(), &"9".repeat(500));
    let short = appended(&mut replica, "7");
    for size in [1, 9, 10, short.len(), long.len() - 1] {
        let machine = Rc::new(RefCell::new(Machine::default()));
        machine.borrow_mut().kept[0] = [&whole, &long[..size]].concat();
        let (mut slots, found) = open(&machine);
        assert_eq!(
            found.as_ref(),
            Some(&body),
            "{size}バイトで切れた分は捨てる"
        );
        slots.append(&short).unwrap();
        assert_eq!(title(open(&machine).1), 7);
        assert_eq!(bytes(&machine, 0), [&whole[..], &short].concat());
    }
}

/// 空にできずに古い中身が残ったファイルへ作り直しても、古い記録が続きとして読まれない。
#[test]
fn rewriting_over_leftovers_does_not_bring_them_back() {
    let mut replica = Replica::new(1, 0);
    let short = pack(&journal(&mut replica), &[]);
    let machine = Rc::new(RefCell::new(Machine::default()));
    let (mut slots, _) = open(&machine);
    slots.rewrite(&short).unwrap();
    for _ in 0..3 {
        slots.append(&appended(&mut replica, "8")).unwrap();
    }
    let old = bytes(&machine, 0);

    // 作り直しの操作は、空にする・中身・flush・印・flush・古いほうを空にする、の6つ
    machine.borrow_mut().fail_after = Some(5);
    slots.rewrite(&short).unwrap();
    assert_eq!(bytes(&machine, 0), old, "古いほうを空にできなかった");
    assert_eq!(
        title(read([&old, &bytes(&machine, 1)]).unwrap()),
        0,
        "新しいほうを開く"
    );

    slots.rewrite(&short).unwrap();
    assert_eq!(open(&machine).1, Some(short));
}

/// 使い終わった中身は残さない。消した文章が残り、場所もふさぐため。
#[test]
fn the_other_file_is_left_empty() {
    let body = pack(&journal(&mut Replica::new(1, 0)), &[]);
    let machine = Rc::new(RefCell::new(Machine::default()));
    let (mut slots, _) = open(&machine);
    slots.rewrite(&body).unwrap();
    slots.rewrite(&body).unwrap();
    assert!(bytes(&machine, 0).is_empty(), "作り直したあとの、古いほう");

    // 中身を書いたあとの flush で失敗する
    machine.borrow_mut().fail_after = Some(2);
    assert_eq!(slots.rewrite(&body), Err(StorageError::Full));
    assert!(bytes(&machine, 0).is_empty(), "失敗した書きかけ");
    assert_eq!(slots.rewrite(&body), Ok(()), "空いたら作り直せる");

    // 切り替える前に落ちて、書きかけが残っている
    machine.borrow_mut().killed();
    machine.borrow_mut().kept[1] = [vec![0; 16], body.clone()].concat();
    assert_eq!(open(&machine).1, Some(body));
    assert!(bytes(&machine, 1).is_empty(), "開いたあとの、書きかけ");
}

/// どのビットが壊れても、古いものや空の作品を黙って開かない。
#[test]
fn damage_is_reported() {
    let file = journal(&mut Replica::new(1, 0));
    let part = (
        Stamp {
            device: 1,
            number: 2,
        },
        b"part".to_vec(),
    );
    let machine = Rc::new(RefCell::new(Machine::default()));
    let (mut slots, _) = Slots::open(files(&machine)).unwrap();
    slots.rewrite(&pack(&file, &[part])).unwrap();
    let whole = machine.borrow().kept[0].clone();
    assert!(read([&whole, &[]]).unwrap().is_some());
    for at in 0..whole.len() {
        let mut broken = whole.clone();
        broken[at] ^= 0x10;
        let found = read([&broken, &[]]);
        assert!(matches!(found, Err(StorageError::Data(_))), "{at}バイト目");
    }
}
