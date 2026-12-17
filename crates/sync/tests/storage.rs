//! 端末への保存と、端末のデータが前に戻ったとき。

mod support;

use model::{Batch, Content, Home, Kind, NodeId, Op, OpId, Order, ParaId, Part, Place};
use support::{Random, world::World};
use sync::{
    Error, Pos, Record, Replica, Save, Sealed, Stamp, Stored, ToDevice, ToServer, append_paragraph,
    replace,
};

const NODE: NodeId = NodeId(OpId {
    device: 1,
    seq: 1,
    index: 0,
});

const HOME: Home = Home {
    node: NODE,
    part: Part::Body,
};

/// 場面と段落を1つずつ書いたところ。
fn replica() -> (Replica, ParaId) {
    let mut replica = Replica::new(1, 0);
    let create = Op::CreateNode {
        kind: Kind::Scene,
        place: Place {
            parent: None,
            order: Order::between(None, None, 1),
        },
        title: String::new(),
    };
    assert_eq!(NodeId(replica.push(create).unwrap()), NODE);
    let para = append_paragraph(&mut replica, HOME, Content::plain("元の文")).unwrap();
    (replica, para)
}

fn write(replica: &mut Replica, para: ParaId, text: &str) {
    let at = Pos { para, byte: 0 };
    replace(replica, HOME, at, at, text).unwrap();
}

fn shown(replica: &Replica, para: ParaId) -> String {
    let paragraph = replica.view().paragraph(para).expect("段落がある");
    paragraph.main.as_ref().unwrap().content.text.clone()
}

fn welcome(records: Vec<(u64, Sealed)>) -> ToDevice {
    ToDevice::Welcome {
        snapshot: None,
        latest: None,
        floor: 0,
        records,
        confirmed: 0,
        stamped: 0,
    }
}

fn sent(replica: &mut Replica) -> Vec<Sealed> {
    let outgoing = replica.outgoing().into_iter();
    let sent = outgoing.filter_map(|message| match message {
        ToServer::Send(sealed) => Some(sealed),
        _ => None,
    });
    sent.collect()
}

/// 始めの保存。まとめはまだ無い。
fn first_file(replica: &mut Replica) -> Vec<u8> {
    match replica.to_save() {
        Some(Save::Rewrite { file, parts }) if parts.is_empty() => file,
        other => panic!("始めは全部を書く：{other:?}"),
    }
}

fn open(file: &[u8], now: u64) -> Replica {
    let stored = Stored {
        file: file.to_vec(),
        parts: Vec::new(),
    };
    Replica::open(stored, now).unwrap().0
}

#[test]
fn text_written_during_a_save_goes_into_the_next_one() {
    let (mut replica, para) = replica();
    replica.receive(welcome(Vec::new())).unwrap();
    replica.seal();
    let mut file = first_file(&mut replica);
    // 書いている間に、続きを打って閉じる
    write(&mut replica, para, "続き");
    replica.seal();
    assert!(replica.to_save().is_none(), "2つの保存を同時に渡さない");
    assert!(sent(&mut replica).is_empty());
    replica.saved();
    let seqs: Vec<_> = sent(&mut replica).iter().map(|s| s.seq).collect();
    assert_eq!(seqs, [1], "保存していない記録は送らない");

    let Some(Save::Append(bytes)) = replica.to_save() else {
        panic!("続きが保存に入っていない");
    };
    file.extend(bytes);
    replica.saved();
    assert_eq!(sent(&mut replica)[0].seq, 2);
    assert!(replica.to_save().is_none());
    assert_eq!(shown(&open(&file, 0), para), "続き元の文");
}

/// 時計が止まっていても、書き込みの途中で電源が落ちたときに同じ番号を使い回さない。
#[test]
fn a_stamp_is_not_reused_after_power_loss_during_a_save() {
    let (mut replica, para) = replica();
    replica.receive(welcome(Vec::new())).unwrap();
    replica.seal();
    let file = first_file(&mut replica);
    write(&mut replica, para, "落ちる前");
    replica.seal();
    replica.saved();
    let mut all = sent(&mut replica);

    let mut again = open(&file, 0);
    again.receive(welcome(Vec::new())).unwrap();
    write(&mut again, para, "落ちた後");
    again.seal();
    again.to_save().unwrap();
    again.saved();
    all.extend(sent(&mut again));
    assert_eq!(all.len(), 3);
    for a in &all {
        let same = all.iter().filter(|b| a.stamp == b.stamp);
        assert!(same.clone().all(|b| a == b), "番号 {:?}", a.stamp);
    }
}

#[test]
fn a_failed_save_writes_everything_again() {
    let (mut replica, para) = replica();
    replica.receive(welcome(Vec::new())).unwrap();
    first_file(&mut replica);
    replica.saved();
    write(&mut replica, para, "書けない");
    replica.seal();
    assert!(matches!(replica.to_save(), Some(Save::Append(_))));
    replica.save_failed();
    assert!(sent(&mut replica).is_empty());
    let file = first_file(&mut replica);
    replica.saved();
    assert_eq!(sent(&mut replica).len(), 1);
    assert_eq!(shown(&open(&file, 0), para), "書けない元の文");
}

/// 手元に無い自分の記録が届いたら、同じ番号を使い始める前に止める。
#[test]
fn an_unknown_own_record_stops_the_sync() {
    let empty = first_file(&mut Replica::new(1, 0));
    let (mut lost, _) = replica();
    lost.receive(welcome(Vec::new())).unwrap();
    lost.seal();
    lost.to_save().unwrap();
    lost.saved();
    let record = sent(&mut lost).remove(0);

    for at_once in [true, false] {
        let mut replica = open(&empty, 0);
        let records = if at_once {
            vec![(1, record.clone())]
        } else {
            Vec::new()
        };
        let mut result = replica.receive(welcome(records));
        if !at_once {
            result.unwrap();
            result = replica.receive(ToDevice::Record(1, record.clone()));
        }
        assert_eq!(result, Err(Error::IdentityReused));
        assert_eq!(replica.stopped(), Some(&Error::IdentityReused));

        // 止まっても書き続けられ、保存もできる。送りはしない
        let title = Op::Work(model::WorkField::Title("止まった後".to_owned()));
        replica.push(title).unwrap();
        replica.seal();
        replica.to_save().unwrap();
        replica.saved();
        assert!(replica.outgoing().is_empty());
        assert_eq!(replica.view().work.title, "止まった後");
        let again = replica.receive(welcome(Vec::new()));
        assert_eq!(again, Err(Error::IdentityReused));
    }
}

/// ファイルが戻っていても、開いた時刻まで番号を進めるので、前に使った番号を使わない。
#[test]
fn opening_moves_the_stamp_up_to_the_clock() {
    let (mut replica, para) = replica();
    let old = first_file(&mut replica);
    replica.saved();
    replica.receive(welcome(Vec::new())).unwrap();
    replica.seal();
    replica.to_save().unwrap();
    replica.saved();
    let used = sent(&mut replica)[0].stamp.number;

    let mut back = open(&old, 1_000);
    back.receive(welcome(Vec::new())).unwrap();
    write(&mut back, para, "戻った後");
    back.seal();
    back.to_save().unwrap();
    back.saved();
    let stamp = sent(&mut back)[0].stamp.number;
    assert!(used < 1_000 && stamp > 1_000);
}

// --- 戻っている間に、別の端末がまとめ直す（#25） ---

/// `World::plant` が作る、1つ目の場面の段落。
fn planted(index: u32) -> (Home, ParaId) {
    let id = |index| OpId {
        device: 1,
        seq: 1,
        index,
    };
    let home = Home {
        node: NodeId(id(1)),
        part: Part::Body,
    };
    (home, ParaId(id(2 + index)))
}

fn type_in(world: &mut World, device: usize, index: u32, text: &str) {
    let (home, para) = planted(index);
    let at = Pos { para, byte: 0 };
    let written = world.with(device, |device, ledger| {
        replace(&mut device.pen(ledger), home, at, at, text)
    });
    written.unwrap();
}

fn rename(world: &mut World, title: &str) {
    let op = Op::Work(model::WorkField::Title(title.to_owned()));
    world.devices[0].replica.push(op).unwrap();
}

/// 1台目のデータが戻り、`lost` で送った分を失う。2台目がまとめ直したあと、`again` を書いてつなぐ。
fn rewound(lost: &[&str], again: &[&str], close: bool) {
    // `題：` で始まるものは題名を変える。ほかは段落に書く
    let write = |world: &mut World, text: &str| match text.strip_prefix("題：") {
        Some(title) => rename(world, title),
        None => type_in(world, 0, 0, text),
    };
    let mut world = World::new(3);
    world.settle();
    world.flush(0);
    world.copy(0);
    for text in lost {
        write(&mut world, text);
        world.devices[0].replica.seal();
    }
    world.settle();
    world.now = 1_000_000;
    assert!(world.rewind(0));

    type_in(&mut world, 1, 1, "別の端末");
    world.devices[1].replica.seal();
    world.settle_only(&[1, 2]);
    world.compact(1, u64::MAX, false);
    world.settle_only(&[1, 2]);
    assert_eq!(world.server.counts.compacted, 1);
    assert!(world.server.records.is_empty(), "記録はまとめに入った");

    for text in again {
        write(&mut world, text);
        if close {
            world.devices[0].replica.seal();
        }
    }
    // 開き直しても、つなぐたびに止まり、書いた文は残る
    for _ in 0..2 {
        world.flush(0);
        world.connect(0);
        world.up(0);
        world.down(0);
        let replica = &world.devices[0].replica;
        assert_eq!(replica.stopped(), Some(&Error::IdentityReused));
        let text = shown(replica, planted(0).1);
        for written in again.iter().filter(|text| !text.starts_with("題：")) {
            assert!(text.contains(written), "{written} が無い：{text}");
        }
        let now = world.now + 1_000_000;
        world.devices[0].reopen(now);
    }
    // ほかの端末は、そのまま続けられる
    type_in(&mut world, 2, 2, "続ける");
    world.check();
}

#[test]
fn a_rewound_device_keeps_its_text_after_another_compacts() {
    // 同じ番号まで、少なく、多く書き直した
    rewound(&["送った"], &["書き直した"], true);
    rewound(&["送った", "二つ目"], &["書き直した"], true);
    rewound(&["送った"], &["書き直した", "さらに", "もっと"], true);
    // 書きかけのまま
    rewound(&["送った"], &["書きかけ"], false);
    rewound(&["送った", "二つ目"], &["書きかけ"], false);
    // 何も書き直していない
    rewound(&["送った"], &[], true);
}

/// 最後の記録が同じでも、その前が違えば見つける。
#[test]
fn the_digest_covers_the_records_before_the_last() {
    rewound(&["送った", "題：同じ"], &["書き直した", "題：同じ"], true);
}

// --- 断られたとき ---

/// 届く途中の記録の元が捨てられても、つないだまま、添え直して続きから送れる。
#[test]
fn a_rejected_record_is_sent_again_with_its_base() {
    let mut world = World::new(2);
    world.settle();
    for text in ["い", "ろ", "は"] {
        type_in(&mut world, 0, 0, text);
        world.devices[0].replica.seal();
    }
    world.flush(0);
    // サーバーが受け取る前に、もう1台が同じ段落を直してまとめ直す
    type_in(&mut world, 1, 0, "別");
    world.devices[1].replica.seal();
    world.settle_only(&[1]);
    world.compact(1, u64::MAX, false);
    world.settle_only(&[1]);
    assert_eq!(world.server.counts.compacted, 1);

    while !world.server.links[&0].up.is_empty() {
        world.up(0);
    }
    let counts = world.server.counts;
    assert_eq!((counts.rejected, counts.skipped), (1, 2));
    while !world.server.links[&0].down.is_empty() {
        world.down(0);
    }
    world.flush(0);
    let up: Vec<_> = world.server.links[&0].up.iter().collect();
    assert!(matches!(up[0], ToServer::Resume));
    let seqs = up[1..].iter().map(|message| match message {
        ToServer::Send(sealed) => sealed.seq,
        other => panic!("記録のはず：{other:?}"),
    });
    assert_eq!(seqs.collect::<Vec<_>>(), [2, 3, 4]);

    world.check();
    let (_, para) = planted(0);
    let found = world.devices[1].replica.view().paragraph(para).unwrap();
    let texts: Vec<_> = found.variants().map(|v| &*v.content.text).collect();
    assert_eq!(texts, ["別場面0の段落0", "はろい場面0の段落0"]);
    assert_eq!(world.server.counts.rejected, 1);
}

/// 送って確定したところまで進める。
fn confirm(replica: &mut Replica, number: u64) {
    replica.seal();
    replica.to_save().unwrap();
    replica.saved();
    let sealed = sent(replica).remove(0);
    let accepted = ToDevice::Accepted {
        number,
        device: sealed.device,
        seq: sealed.seq,
    };
    replica.receive(accepted).unwrap();
    replica.receive(ToDevice::Confirmed(number)).unwrap();
}

/// まとめ直しの知らせが無くても、断られた知らせだけで添え直せる。
#[test]
fn a_rejection_alone_is_enough_to_attach_the_base() {
    let (mut replica, para) = replica();
    replica.receive(welcome(Vec::new())).unwrap();
    confirm(&mut replica, 1);
    let version = replica.view().paragraph(para).unwrap().placed;
    write(&mut replica, para, "手元");
    replica.seal();
    replica.to_save().unwrap();
    replica.saved();
    let first = sent(&mut replica).remove(0);

    // 同じ段落が、ほかの端末で消されて確定する
    let batch = Batch {
        device: 2,
        seq: 1,
        digest: 0,
        attached: Vec::new(),
        ops: vec![Op::Remove {
            para,
            from: version,
        }],
    };
    let other = Record { base: 1, batch }.seal(Stamp {
        device: 2,
        number: 1,
    });
    replica.receive(ToDevice::Record(2, other)).unwrap();
    replica.receive(ToDevice::Confirmed(2)).unwrap();
    replica.receive(ToDevice::Rejected { floor: 2 }).unwrap();
    // 封じ直したので、保存するまでは「続ける」だけを送る
    assert!(matches!(replica.outgoing()[..], [ToServer::Resume]));
    replica.to_save().unwrap();
    replica.saved();
    let again = sent(&mut replica).remove(0);
    assert_eq!((again.seq, again.base), (first.seq, 2));
    assert!(again.stamp.number > first.stamp.number);
    let attached = Record::open(&again).unwrap().batch.attached;
    assert_eq!(attached[0].content.text, "元の文");
}

/// 途中まで取り込んで失敗したら、取り込む前に戻す。
#[test]
fn a_failed_welcome_leaves_nothing_behind() {
    let (mut other, _) = replica();
    other.receive(welcome(Vec::new())).unwrap();
    confirm(&mut other, 1);
    assert!(other.compact(1, false).unwrap());
    other.to_save().unwrap();
    other.saved();
    let Some(ToServer::Upload(upload)) = other.outgoing().pop() else {
        panic!("まとめを送っていない");
    };

    let mut replica = Replica::new(2, 0);
    let title = Op::Work(model::WorkField::Title("手元の題".to_owned()));
    replica.push(title).unwrap();
    let (view, confirmed) = (replica.view().clone(), replica.confirmed().clone());
    let failed = replica.receive(ToDevice::Welcome {
        snapshot: Some((upload.head, upload.new)),
        latest: Some(1),
        floor: 1,
        records: Vec::new(),
        confirmed: 5,
        stamped: 0,
    });
    assert_eq!(
        failed,
        Err(Error::Gap {
            expected: 2,
            got: 0
        })
    );
    assert_eq!((replica.number(), replica.floor()), (0, 0));
    assert!(*replica.view() == view && *replica.confirmed() == confirmed);
}

/// 戻ったあとに同じ文を書いたのでつながり直せても、それを保存する前に落ちると、また戻っている（#58）。
#[test]
fn a_rejoined_device_stops_if_it_loses_the_records_again() {
    let mut world = World::new(3);
    world.settle();
    world.flush(0);
    world.copy(0);
    type_in(&mut world, 0, 0, "送った");
    world.devices[0].replica.seal();
    world.settle();
    world.now = 1_000_000;
    assert!(world.rewind(0));

    // 同じ文を書いて、つながり直す。まだ保存しない
    type_in(&mut world, 0, 0, "送った");
    world.devices[0].replica.seal();
    world.connect(0);
    world.up(0);
    world.down(0);
    assert!(world.devices[0].forked.is_none());
    assert_eq!(world.devices[0].replica.stopped(), None);

    world.now += 1_000_000;
    // 保存を始めないまま落ちる種
    let seed = (0..).find(|seed| !Random::new(*seed).chance(50)).unwrap();
    world.power_off(0, &mut Random::new(seed));
    type_in(&mut world, 0, 0, "違う文");
    world.devices[0].replica.seal();
    world.check();
    let replica = &world.devices[0].replica;
    assert_eq!(replica.stopped(), Some(&Error::IdentityReused));
    assert!(shown(replica, planted(0).1).contains("違う文"));
}
