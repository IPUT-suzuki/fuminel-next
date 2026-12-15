//! 壊れたバイト列と、合わない変更。止まらずにエラーを返し、何も変えない。

mod support;

use std::{ops::Range, sync::Arc};

use model::{
    Attached, Batch, Change, Content, Home, Kind, Mark, MarkKind, Node, NodeId, Op, OpId, Order,
    ParaId, Part, Place, State,
};
use support::Random;
use sync::{
    Blob, Error, Head, Pos, Record, Replica, Save, Sealed, Snapshot, Stamp, Stored, ToDevice,
    append_paragraph, replace,
};

fn id(seq: u32, index: u32) -> OpId {
    OpId {
        device: 1,
        seq,
        index,
    }
}

fn order() -> Order {
    Order::between(None, None, 1)
}

const HOME: Home = Home {
    node: NodeId(OpId {
        device: 1,
        seq: 1,
        index: 0,
    }),
    part: Part::Body,
};

/// 場面に段落を2つ書き、保存し終えたところ。
fn replica() -> (Replica, [ParaId; 2]) {
    let mut replica = Replica::new(1, 0);
    let create = Op::CreateNode {
        kind: Kind::Scene,
        place: Place {
            parent: None,
            order: order(),
        },
        title: String::new(),
    };
    replica.push(create).unwrap();
    let paras = ["一つ目の段落", "二つ目の段落"]
        .map(|text| append_paragraph(&mut replica, HOME, Content::plain(text)).unwrap());
    replica.to_save().unwrap();
    replica.saved();
    (replica, paras)
}

/// 断ったあと、何も書かれていないか。
fn assert_untouched(replica: &mut Replica, before: &State) {
    assert!(replica.view() == before, "変更が残っている");
    assert!(replica.to_save().is_none(), "保存するものが残っている");
}

// --- 変更の範囲 ---

#[allow(clippy::reversed_empty_ranges)]
const BAD_RANGES: [Range<usize>; 4] = [6..3, 0..1, 0..99, usize::MAX - 1..usize::MAX];

#[test]
fn a_change_out_of_range_is_refused() {
    let (mut replica, [para, _]) = replica();
    let before = replica.view().clone();
    let emphasis = |range| Mark {
        range,
        kind: MarkKind::Emphasis,
    };
    for range in BAD_RANGES {
        for change in [
            Change::Unmark(range.clone()),
            Change::Mark(emphasis(range.clone())),
        ] {
            let op = Op::Edit {
                para,
                from: para.0,
                changes: vec![change],
            };
            assert_eq!(replica.push(op), Err(Error::Malformed));
            assert_untouched(&mut replica, &before);
        }
    }
}

#[test]
fn a_paragraph_with_misplaced_marks_is_refused() {
    let (mut replica, _) = replica();
    let before = replica.view().clone();
    let emphasis = |range| Mark {
        range,
        kind: MarkKind::Emphasis,
    };
    let bad = BAD_RANGES.map(|range| vec![emphasis(range)]);
    let swapped = vec![emphasis(3..6), emphasis(0..3)];
    for marks in bad.into_iter().chain([swapped]) {
        let content = Content {
            text: "吾輩は".to_owned(),
            marks,
        };
        let op = Op::Insert {
            home: HOME,
            order: order(),
            content,
        };
        assert_eq!(replica.push(op.clone()), Err(Error::Malformed));
        assert_untouched(&mut replica, &before);
        // ほかの端末から届いても受け取らない。逆順の範囲は、長さで書くので形に無い
        if matches!(&op, Op::Insert { content, .. }
            if content.marks.iter().any(|mark| mark.range.start > mark.range.end))
        {
            continue;
        }
        let batch = Batch {
            device: 2,
            seq: 1,
            digest: 0,
            attached: Vec::new(),
            ops: vec![op],
        };
        let sealed = Record { base: 0, batch }.seal(Stamp {
            device: 2,
            number: 1,
        });
        assert_eq!(Record::open(&sealed), Err(Error::Malformed));
    }
}

#[test]
fn replace_changes_nothing_when_refused() {
    let (mut replica, [first, second]) = replica();
    let before = replica.view().clone();
    let at = |para, byte| Pos { para, byte };
    let nowhere = ParaId(id(9, 9));
    let size = "一つ目の段落".len();
    for (start, end) in [
        (at(second, 3), at(first, 3)),
        (at(first, 6), at(first, 3)),
        (at(first, 0), at(second, 1)),
        (at(first, 1), at(second, 3)),
        (at(first, 0), at(second, size + 3)),
        (at(first, 0), at(nowhere, 0)),
        (at(nowhere, 0), at(second, 0)),
    ] {
        let result = replace(&mut replica, HOME, start, end, "新しい\n文");
        assert_eq!(result, Err(Error::Malformed), "{start:?} {end:?}");
        assert_untouched(&mut replica, &before);
    }
    let synopsis = Home {
        part: Part::Synopsis,
        ..HOME
    };
    let result = replace(&mut replica, synopsis, at(first, 0), at(second, 0), "");
    assert_eq!(result, Err(Error::Malformed));
    assert_untouched(&mut replica, &before);

    let lock = Op::Lock {
        node: HOME.node,
        locked: true,
    };
    replica.push(lock).unwrap();
    replica.to_save().unwrap();
    replica.saved();
    let before = replica.view().clone();
    let result = replace(&mut replica, HOME, at(first, 0), at(second, 0), "");
    assert_eq!(result, Err(Error::Locked));
    assert_untouched(&mut replica, &before);
}

// --- 読み込み ---

/// 圧縮しない形で包む。
fn wrap(raw: &[u8]) -> Vec<u8> {
    [&[0], raw].concat()
}

fn unwrap(packed: &[u8]) -> Vec<u8> {
    match packed.split_first() {
        Some((0, raw)) => raw.to_vec(),
        Some((_, body)) => miniz_oxide::inflate::decompress_to_vec(body).unwrap(),
        None => panic!("空の部分"),
    }
}

fn number(mut value: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value >= 0x80 {
        bytes.push(value as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

#[test]
fn a_huge_count_is_refused() {
    for count in [1 << 24, u64::from(u32::MAX), u64::MAX] {
        for zeros in [0, 1 << 24] {
            // 形の版（2）、添えた中身が0件、変更が `count` 件
            let raw = [&[2, 0][..], &number(count), &vec![0; zeros]].concat();
            let sealed = Sealed {
                stamp: Stamp {
                    device: 1,
                    number: 1,
                },
                device: 1,
                seq: 1,
                base: 0,
                body: wrap(&raw),
            };
            assert_eq!(Record::open(&sealed), Err(Error::Malformed));
        }
    }
}

fn stamps() -> impl FnMut() -> Stamp {
    let mut number = 0;
    move || {
        number += 1;
        Stamp { device: 1, number }
    }
}

#[test]
fn a_tree_with_a_loop_is_refused() {
    let item = || Kind::Item("notes".to_owned());
    // (節の種類, 親)。どれも、親をたどると元に戻る
    let trees = [
        vec![(Kind::Scene, 0)],
        vec![(Kind::Chapter, 1), (Kind::Scene, 0)],
        vec![(item(), 1), (item(), 0)],
        vec![(Kind::Scene, 1), (item(), 0)],
        vec![(Kind::Chapter, 2), (Kind::Episode, 0), (Kind::Scene, 1)],
    ];
    for tree in trees {
        let mut state = State::default();
        for (index, (kind, parent)) in tree.iter().enumerate() {
            let node = Node {
                kind: kind.clone(),
                parent: Some(NodeId(id(1, *parent))),
                order: order(),
                placed: id(1, index as u32),
                title: String::new(),
                locked: false,
                trashed: None,
                fields: Default::default(),
            };
            let key = NodeId(id(1, index as u32));
            state.nodes.insert(key, Arc::new(node));
        }
        // 作るときに開き直すので、読み込みで断れば作れない
        let made = Snapshot::make(&state, 1, 0, None, &mut stamps());
        assert_eq!(made.err(), Some(Error::Malformed), "{tree:?}");
    }
}

/// 木だけを先に読むときも、輪のある木は渡さない。
#[test]
fn a_head_never_gives_a_tree_with_a_loop() {
    let kinds = [Kind::Chapter, Kind::Episode, Kind::Scene];
    let mut state = State::default();
    for (index, kind) in (0..).zip(kinds) {
        let parent = (index > 0).then(|| NodeId(id(1, index - 1)));
        let title = "題".to_owned();
        let place = Place {
            parent,
            order: order(),
        };
        let op = Op::CreateNode { kind, place, title };
        state.apply_op(id(1, index), &op, 1, &mut Vec::new());
    }
    assert_eq!(state.nodes.len(), 3);
    let snapshot = Snapshot::make(&state, 1, 0, None, &mut stamps()).unwrap();
    let raw = unwrap(&snapshot.head().1);
    let mut read = 0;
    for at in 0..raw.len() {
        for value in 0..=255 {
            let mut broken = raw.clone();
            broken[at] = value;
            if let Ok(head) = Head::read(&wrap(&broken)) {
                assert!(!State::has_cycle(&head.nodes), "{at} を {value} に変えた");
                read += 1;
            }
        }
    }
    assert!(read > 0);
}

// --- でたらめな変更と、でたらめに壊したもの ---

fn some_id(random: &mut Random) -> OpId {
    OpId {
        device: 1 + random.below(2) as u16,
        seq: 1 + random.below(4) as u32,
        index: random.below(3) as u32,
    }
}

fn some_order(random: &mut Random) -> Order {
    let digits = (0..random.below(4)).map(|_| random.below(3) as u16 * 20_000);
    Order::from_digits(digits.collect())
}

fn some_home(random: &mut Random) -> Home {
    Home {
        node: NodeId(some_id(random)),
        part: if random.chance(50) {
            Part::Body
        } else {
            Part::Synopsis
        },
    }
}

fn some_text(random: &mut Random) -> String {
    ["", "a", "猫", "abc猫d"][random.below(4)].to_owned()
}

fn some_mark(random: &mut Random) -> Mark {
    Mark {
        range: random.below(8)..random.below(8),
        kind: match random.below(4) {
            0 => MarkKind::Emphasis,
            1 => MarkKind::Upright,
            2 => MarkKind::Anchor(some_id(random)),
            _ => MarkKind::Ruby("る".to_owned()),
        },
    }
}

fn some_content(random: &mut Random) -> Content {
    Content {
        text: some_text(random),
        marks: (0..random.below(3)).map(|_| some_mark(random)).collect(),
    }
}

fn some_change(random: &mut Random) -> Change {
    match random.below(3) {
        0 => Change::Splice {
            at: random.below(6),
            delete: random.below(6),
            insert: some_text(random),
        },
        1 => Change::Mark(some_mark(random)),
        _ => Change::Unmark(some_mark(random).range),
    }
}

fn some_place(random: &mut Random) -> Place {
    Place {
        parent: random.chance(50).then(|| NodeId(some_id(random))),
        order: some_order(random),
    }
}

/// ありえない id や範囲も混ざった変更。
fn some_op(random: &mut Random) -> Op {
    let node = NodeId(some_id(random));
    let para = ParaId(some_id(random));
    let from = some_id(random);
    let (home, order) = (some_home(random), some_order(random));
    let ids = |random: &mut Random| -> Vec<OpId> {
        (0..random.below(3)).map(|_| some_id(random)).collect()
    };
    match random.below(21) {
        0 | 1 => Op::CreateNode {
            kind: match random.below(4) {
                0 => Kind::Chapter,
                1 => Kind::Episode,
                2 => Kind::Scene,
                _ => Kind::Item("notes".to_owned()),
            },
            place: some_place(random),
            title: some_text(random),
        },
        2 => Op::MoveNode {
            node,
            place: some_place(random),
        },
        3 => Op::Lock {
            node,
            locked: random.chance(50),
        },
        4 => Op::Trash { node },
        5 => Op::Restore {
            node,
            place: random.chance(50).then(|| some_place(random)),
        },
        6 => Op::Purge {
            nodes: ids(random).into_iter().map(NodeId).collect(),
            texts: vec![(para, from)],
        },
        7 | 8 => Op::Insert {
            home,
            order,
            content: some_content(random),
        },
        9..12 => Op::Edit {
            para,
            from,
            changes: (0..1 + random.below(2))
                .map(|_| some_change(random))
                .collect(),
        },
        12 => Op::Split {
            para,
            from,
            at: random.below(6),
            order,
        },
        13 => Op::Join {
            para,
            from,
            next: ParaId(some_id(random)),
            next_from: some_id(random),
        },
        14 => Op::Remove { para, from },
        15 => Op::MovePara { para, home, order },
        16 => Op::Resolve {
            para,
            keep: random.chance(60).then_some(from),
            drop: ids(random),
        },
        17 => Op::RestoreText {
            para,
            version: from,
            home,
            order,
        },
        18 => Op::PurgeText {
            para,
            version: from,
        },
        19 => Op::Anchor {
            places: (0..random.below(3))
                .map(|_| (para, from, some_mark(random).range))
                .collect(),
        },
        _ => Op::Title {
            node,
            title: some_text(random),
        },
    }
}

fn some_state(random: &mut Random) -> State {
    let mut state = State::default();
    for seq in 1..=8 {
        let attached = (0..random.below(2)).map(|_| Attached {
            para: ParaId(some_id(random)),
            version: some_id(random),
            home: some_home(random),
            order: some_order(random),
            content: Arc::new(some_content(random)),
        });
        let attached = attached.collect();
        let batch = Batch {
            device: 1 + (seq % 2) as u16,
            seq,
            digest: random.next(),
            attached,
            ops: Vec::new(),
        };
        let batch = Batch {
            ops: (0..1 + random.below(8)).map(|_| some_op(random)).collect(),
            ..batch
        };
        state.apply(&batch, u64::from(seq), &mut Vec::new());
        if random.chance(20) {
            state.prune(u64::from(seq) / 2);
        }
    }
    state
}

/// どんな変更が届いても、当てたあとの状態はまとめにでき、同じ中身に戻る。
#[test]
fn any_changes_leave_a_state_that_can_be_stored() {
    for seed in 0..5_000 {
        let state = some_state(&mut Random::new(seed));
        let made = Snapshot::make(&state, 20, 0, None, &mut stamps());
        made.unwrap_or_else(|error| panic!("種 {seed}：{error:?}"));
    }
}

fn damage(random: &mut Random, bytes: &mut Vec<u8>) {
    for _ in 0..1 + random.below(3) {
        if bytes.is_empty() {
            return;
        }
        let at = random.below(bytes.len());
        match random.below(6) {
            0 => bytes.truncate(at),
            1 | 2 => bytes[at] = 0xff,
            _ => bytes[at] = random.next() as u8,
        }
    }
}

/// 開けたら、画面に出し、続きを書いて保存する所まで動かす。
fn use_it(mut replica: Replica) {
    let view = replica.view().clone();
    for node in view.nodes.keys() {
        view.is_trashed(*node);
        let _ = replica.push(view.purge(*node));
    }
    let homes: Vec<_> = view.bodies().map(|(home, _)| home).collect();
    for home in homes {
        let _ = append_paragraph(&mut replica, home, Content::plain("続き"));
    }
    replica.seal();
    replica.to_save();
}

/// 検査の値が合う枠に入れる。
fn frame(payload: &[u8]) -> Vec<u8> {
    let size = (payload.len() as u32).to_le_bytes();
    let sum = crc32fast::hash(&[&size, payload].concat()).to_le_bytes();
    [&[0xf5, 0xa7], &size[..], &sum, payload].concat()
}

#[test]
fn a_damaged_snapshot_or_file_does_not_panic() {
    let (mut read, mut opened) = (0, 0);
    for seed in 0..250 {
        let mut random = Random::new(seed);
        let state = some_state(&mut random);
        let snapshot = Snapshot::make(&state, 20, 0, None, &mut stamps()).unwrap();
        let mut blobs = vec![snapshot.head().clone()];
        blobs.extend(snapshot.parts().map(|(id, bytes)| (id, bytes.to_vec())));
        let welcome = |blobs: &[Blob]| ToDevice::Welcome {
            snapshot: Some((blobs[0].clone(), blobs[1..].to_vec())),
            latest: Some(20),
            floor: 0,
            records: Vec::new(),
            confirmed: 20,
            stamped: 0,
        };
        let raw: Vec<_> = blobs.iter().map(|(id, b)| (*id, unwrap(b))).collect();
        for _ in 0..200 {
            let mut broken = raw.clone();
            let target = random.below(broken.len());
            damage(&mut random, &mut broken[target].1);
            let broken: Vec<_> = broken.iter().map(|(id, b)| (*id, wrap(b))).collect();
            let mut replica = Replica::new(3, 0);
            if replica.receive(welcome(&broken)).is_ok() {
                read += 1;
                use_it(replica);
            }
        }

        // 端末のファイル。まとめの上に、封じた記録と書きかけがある
        let mut replica = Replica::new(3, 0);
        replica.receive(welcome(&blobs)).unwrap();
        for _ in 0..4 {
            for _ in 0..6 {
                let _ = replica.push(some_op(&mut random));
            }
            if random.chance(60) {
                replica.seal();
            }
        }
        let Some(Save::Rewrite { file, parts }) = replica.to_save() else {
            panic!("始めは全部を書く");
        };
        let payload = &file[10..];
        assert_eq!(frame(payload), file);
        for _ in 0..200 {
            let mut payload = payload.to_vec();
            damage(&mut random, &mut payload);
            let stored = Stored {
                file: frame(&payload),
                parts: parts.clone(),
            };
            let _ = Replica::parts_needed(&stored.file);
            if let Ok((replica, _)) = Replica::open(stored, 0) {
                opened += 1;
                use_it(replica);
            }
        }
    }
    // 読める程度に壊したものも、十分に試している
    assert!(read > 1_000 && opened > 1_000, "{read} {opened}");
}
