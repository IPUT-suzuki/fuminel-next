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

#[derive(Default)]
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
}

const NOW: Duration = Duration::ZERO;

/// 題名を 1, 2, 3… と変えながら保存し、でたらめな所で落とす。開き直すと、
/// 保存済みと知らせた数か、それより後に書いた数になる。
fn crash_many_times(seed: u64, power: bool) {
    let mut random = Random(seed);
    let machine = Rc::new(RefCell::new(Machine::default()));
    let (mut written, mut saved) = (0, 0);
    for round in 0..300 {
        machine.borrow_mut().left = Some(random.below(25));
        if random.below(2) == 0 {
            machine.borrow_mut().fail_after = Some(random.below(15));
        }
        if let Ok((slots, body)) = Slots::open(files(&machine)) {
            let answer = Rc::new(RefCell::new(None));
            let mut work = Work::new(
                Direct {
                    slots,
                    answer: answer.clone(),
                },
                1,
            );
            let opened = Event::Opened {
                writable: true,
                stored: body.map(|body| unpack(&body).unwrap()),
                at: 0,
            };
            work.handle(opened, NOW);
            let title = &work.view().expect("開ける").work.title;
            let found = title.parse().unwrap_or(0);
            assert!(
                (saved..=written).contains(&found),
                "{round}回目：{saved} まで保存済み、{written} まで書いて、{found} が残った"
            );
            while machine.borrow().left != Some(0) {
                written += 1;
                let title = WorkField::Title(written.to_string());
                work.push(Op::Work(title), NOW).unwrap();
                work.save_now();
                let event = answer.borrow_mut().take().unwrap();
                work.handle(event, NOW);
                if work.is_saved() {
                    saved = written;
                }
            }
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
