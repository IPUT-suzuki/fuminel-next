//! ゴミ箱と少し前の版が、約64KB ずつの部分に分かれることを確かめる。

use std::{collections::BTreeSet, sync::Arc};

use model::{Content, Dead, Home, Loose, NodeId, OpId, Order, ParaId, Part, State, Why};
use sync::{Blob, Head, PartKind, Snapshot, Stamp};

fn id(index: u32) -> OpId {
    OpId {
        device: 1,
        seq: 1 + index / 1000,
        index: index % 1000,
    }
}

fn home() -> Home {
    Home {
        node: NodeId(id(0)),
        part: Part::Body,
    }
}

/// 1項目が約1KBになる文章。項目ごとに中身が違う。
fn text(index: u32) -> Content {
    let line = format!("{index}番の文章。長い夜が明けるまで、ただ書き続けた。");
    let mut text = String::new();
    while text.len() < 1000 {
        text.push_str(&line);
    }
    Content::plain(text)
}

fn order(index: u32) -> Order {
    Order::from_digits(vec![index as u16 + 1, 1])
}

/// ゴミ箱の文章、少し前の版、消えた段落が、それぞれ約 `count` KB ある状態。
fn state(count: u32) -> State {
    let mut state = State::default();
    for index in 0..count {
        let loose = Loose {
            home: home(),
            order: order(index),
            content: Arc::new(text(index)),
            why: if index % 7 == 0 {
                Why::Gone
            } else {
                Why::Dropped
            },
        };
        state
            .loose
            .insert((ParaId(id(index * 3)), id(index * 3 + 1)), loose);
        let key = (ParaId(id(10_000 + index * 3)), id(10_000 + index * 3 + 1));
        state
            .history
            .insert(key, (Arc::new(text(index + 5000)), 10 + u64::from(index)));
        let dead = Dead {
            home: home(),
            order: order(index),
            at: 10 + u64::from(index),
        };
        state.dead.insert(ParaId(id(20_000 + index * 3)), dead);
    }
    state
}

struct Maker(u64);

impl Maker {
    fn make(&mut self, state: &State, previous: Option<&Snapshot>) -> Snapshot {
        let mut stamp = || {
            self.0 += 1;
            Stamp {
                device: 1,
                number: self.0,
            }
        };
        Snapshot::make(state, 5, 0, previous, &mut stamp).unwrap()
    }
}

fn of_kind(snapshot: &Snapshot, kind: &PartKind) -> Vec<Stamp> {
    let head = Head::read(&snapshot.head().1).unwrap();
    head.parts()
        .filter(|(_, part)| *part == kind)
        .map(|(id, _)| id)
        .collect()
}

/// 前の部分にない部分の数と、全部の数。
fn changed(before: &Snapshot, after: &Snapshot, kind: &PartKind) -> (usize, usize) {
    let old: BTreeSet<_> = of_kind(before, kind).into_iter().collect();
    let now = of_kind(after, kind);
    (now.iter().filter(|id| !old.contains(id)).count(), now.len())
}

fn reopen(snapshot: &Snapshot) -> Snapshot {
    let parts = snapshot.parts().map(|(id, bytes)| (id, bytes.to_vec()));
    Snapshot::read(snapshot.head().clone(), parts.collect()).unwrap()
}

/// 大きなゴミ箱で、文章を1つ消してまとめ直しても、ほとんどの部分が前と同じ番号のまま残る。
#[test]
fn a_big_trash_keeps_most_parts_when_one_text_goes() {
    let mut maker = Maker(100);
    let mut state = state(400);
    let first = maker.make(&state, None);
    assert!(of_kind(&first, &PartKind::Trash).len() >= 5);

    let middle = *state.loose.keys().nth(200).unwrap();
    state.loose.remove(&middle);
    let second = maker.make(&state, Some(&first));
    let (fresh, all) = changed(&first, &second, &PartKind::Trash);
    assert!(all >= 5);
    assert!((1..=2).contains(&fresh), "変わった部分：{fresh} / {all}");

    // 先頭の1つを消しても、後ろの切れ目はずれない
    let head = *state.loose.keys().next().unwrap();
    state.loose.remove(&head);
    let third = maker.make(&state, Some(&second));
    let (fresh, all) = changed(&second, &third, &PartKind::Trash);
    assert!((1..=2).contains(&fresh), "変わった部分：{fresh} / {all}");
    assert_eq!(reopen(&third).state().unwrap(), state);
}

/// 少し前の版でも同じ。`history` を直しても、`dead` を直しても、変わる部分は少ない。
#[test]
fn a_big_recent_part_keeps_most_parts_when_one_text_goes() {
    let mut maker = Maker(100);
    let mut state = state(400);
    let first = maker.make(&state, None);
    assert!(of_kind(&first, &PartKind::Recent).len() >= 5);

    let middle = *state.history.keys().nth(200).unwrap();
    state.history.remove(&middle);
    let second = maker.make(&state, Some(&first));
    let (fresh, all) = changed(&first, &second, &PartKind::Recent);
    assert!(all >= 5);
    assert!((1..=2).contains(&fresh), "history：{fresh} / {all}");

    let middle = *state.dead.keys().nth(200).unwrap();
    state.dead.remove(&middle);
    let third = maker.make(&state, Some(&second));
    let (fresh, all) = changed(&second, &third, &PartKind::Recent);
    assert!((1..=2).contains(&fresh), "dead：{fresh} / {all}");
    assert_eq!(reopen(&third).state().unwrap(), state);
}

/// 複数の部分に分かれたまとめを、保存して開き直すと、同じ中身になる。
/// `history` と `dead` の境目をまたぐ部分も、片方だけの部分もある。
#[test]
fn split_parts_are_the_same_after_reopening() {
    let mut maker = Maker(100);
    for count in [0, 1, 60, 150, 400] {
        let state = state(count);
        let snapshot = maker.make(&state, None);
        assert_eq!(snapshot.state().unwrap(), state, "{count}");
        assert_eq!(reopen(&snapshot).state().unwrap(), state, "{count}");
    }
    // 片方が無い。`dead` は1項目が小さいので、多めに作る
    let mut only_dead = State::default();
    for index in 0..4000 {
        let dead = Dead {
            home: home(),
            order: order(index % 60_000),
            at: 10,
        };
        only_dead.dead.insert(ParaId(id(index)), dead);
    }
    let mut only_history = state(200);
    only_history.dead.clear();
    for state in [only_dead, only_history] {
        let snapshot = maker.make(&state, None);
        assert!(of_kind(&snapshot, &PartKind::Recent).len() >= 2);
        assert_eq!(reopen(&snapshot).state().unwrap(), state);
    }
}

/// 同じ中身なら、まとめ直しても新しい部分は要らない。
#[test]
fn nothing_changes_when_nothing_changed() {
    let mut maker = Maker(100);
    let state = state(300);
    let first = maker.make(&state, None);
    let second = maker.make(&state, Some(&first));
    for kind in [PartKind::Trash, PartKind::Recent] {
        assert_eq!(changed(&first, &second, &kind).0, 0);
    }
}

/// 1項目だけで64KB を超えても、途中では分けない。
#[test]
fn one_huge_item_stays_in_one_part() {
    let mut maker = Maker(100);
    let mut state = State::default();
    let huge = Content::plain("あ".repeat(100_000));
    for index in 0..3 {
        let loose = Loose {
            home: home(),
            order: order(index),
            content: Arc::new(huge.clone()),
            why: Why::Dropped,
        };
        state
            .loose
            .insert((ParaId(id(index * 2)), id(index * 2 + 1)), loose);
    }
    let snapshot = maker.make(&state, None);
    assert_eq!(of_kind(&snapshot, &PartKind::Trash).len(), 3);
    assert_eq!(reopen(&snapshot).state().unwrap(), state);
}

/// 分けるようになる前に作ったまとめ（ゴミ箱も少し前の版も1つの部分）を読める。
/// そこから作り直しても、同じ中身になる。
///
/// `fixtures/before_splitting.bin` は、分ける前の `snapshot.rs`（`41fdcf9`）で `Maker(100).make(&state(150), None)` を書き出したもの。
#[test]
fn a_snapshot_made_before_splitting_still_opens() {
    let bytes = include_bytes!("fixtures/before_splitting.bin");
    let old = read_fixture(bytes);
    assert_eq!(of_kind(&old, &PartKind::Trash).len(), 1);
    assert_eq!(of_kind(&old, &PartKind::Recent).len(), 1);
    let state = state(150);
    assert_eq!(old.state().unwrap(), state);

    let mut maker = Maker(1000);
    let again = maker.make(&state, Some(&old));
    assert_eq!(reopen(&again).state().unwrap(), state);
    assert!(of_kind(&again, &PartKind::Trash).len() >= 2);
}

/// 試験用の入れ物：（端末、番号、大きさ、中身）を並べたもの。1つ目が先頭の部分。
fn read_fixture(mut rest: &[u8]) -> Snapshot {
    fn take<'a>(rest: &mut &'a [u8], size: usize) -> &'a [u8] {
        let (found, after) = rest.split_at(size);
        *rest = after;
        found
    }
    let mut blobs: Vec<Blob> = Vec::new();
    while !rest.is_empty() {
        let device = u16::from_le_bytes(take(&mut rest, 2).try_into().unwrap());
        let number = u64::from_le_bytes(take(&mut rest, 8).try_into().unwrap());
        let size = u64::from_le_bytes(take(&mut rest, 8).try_into().unwrap()) as usize;
        let stamp = Stamp { device, number };
        blobs.push((stamp, take(&mut rest, size).to_vec()));
    }
    let head = blobs.remove(0);
    Snapshot::read(head, blobs).unwrap()
}
