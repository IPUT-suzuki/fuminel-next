//! 決めた場面を1つずつ確かめる。

mod support;

use std::sync::Arc;

use model::{Change, Content, Home, NodeId, Op, OpId, ParaId, Paragraph, Part, Why};
use support::world::World;
use sync::{
    Author, Error, Head, PartKind, Pos, Record, Replica, Sealed, Snapshot, Stamp, Stored, ToServer,
    replace, sealed_size,
};

fn id(index: u32) -> OpId {
    OpId {
        device: 1,
        seq: 1,
        index,
    }
}

/// `World::plant` が作る、1つ目の場面と段落。
fn scene() -> NodeId {
    NodeId(id(1))
}

fn body() -> Home {
    Home {
        node: scene(),
        part: Part::Body,
    }
}

fn para(index: u32) -> ParaId {
    ParaId(id(2 + index))
}

/// 全員が同じ中身を開いている所から始める。
fn world(count: usize) -> World {
    let mut world = World::new(count);
    world.settle();
    world
}

fn type_at(world: &mut World, device: usize, para: ParaId, text: &str) {
    let at = Pos { para, byte: 0 };
    let mut pen = world.devices[device].pen(&mut world.ledger);
    replace(&mut pen, body(), at, at, text).unwrap();
}

fn push(world: &mut World, device: usize, op: Op) -> OpId {
    let mut pen = world.devices[device].pen(&mut world.ledger);
    pen.push(op).unwrap()
}

fn paragraph(world: &World, device: usize, para: ParaId) -> Paragraph {
    let view = world.devices[device].replica.view();
    view.paragraph(para).expect("段落がある").clone()
}

fn texts(paragraph: &Paragraph) -> (Option<&str>, Vec<&str>) {
    let main = paragraph.main.as_ref();
    let others = paragraph.others.iter();
    (
        main.map(|main| &*main.content.text),
        others.map(|other| &*other.content.text).collect(),
    )
}

/// `device` の分だけを閉じて送り、確定させる。先に届いたことにする。
fn send(world: &mut World, device: usize) {
    world.connect(device);
    world.devices[device].replica.seal();
    for _ in 0..3 {
        world.flush(device);
        while !world.server.links[&device].up.is_empty() {
            world.up(device);
        }
        world.server.write(true);
        while !world.server.links[&device].down.is_empty() {
            world.down(device);
        }
    }
    assert!(world.devices[device].replica.is_settled());
}

#[test]
fn different_paragraphs_are_both_taken() {
    let mut world = world(3);
    type_at(&mut world, 0, para(0), "甲");
    type_at(&mut world, 1, para(1), "乙");
    world.check();
    assert_eq!(
        texts(&paragraph(&world, 2, para(0))),
        (Some("甲場面0の段落0"), vec![])
    );
    assert_eq!(
        texts(&paragraph(&world, 2, para(1))),
        (Some("乙場面0の段落1"), vec![])
    );
}

#[test]
fn same_paragraph_keeps_both_and_the_unchosen_goes_to_trash() {
    let mut world = world(3);
    type_at(&mut world, 0, para(0), "甲");
    type_at(&mut world, 1, para(0), "乙");
    send(&mut world, 0);
    world.settle();
    let both = paragraph(&world, 2, para(0));
    assert_eq!(
        texts(&both),
        (Some("甲場面0の段落0"), vec!["乙場面0の段落0"])
    );

    let keep = Some(both.others[0].version);
    let drop = vec![both.main.unwrap().version];
    let para = para(0);
    push(&mut world, 2, Op::Resolve { para, keep, drop });
    world.check();
    assert_eq!(
        texts(&paragraph(&world, 0, para)),
        (Some("乙場面0の段落0"), vec![])
    );
    let loose: Vec<_> = world.devices[0].replica.view().loose.values().collect();
    assert_eq!(loose.len(), 1);
    assert_eq!(loose[0].content.text, "甲場面0の段落0");
    assert_eq!(loose[0].why, Why::Dropped);
}

#[test]
fn opposite_choices_still_leave_one_in_the_text() {
    let mut world = world(2);
    type_at(&mut world, 0, para(0), "甲");
    type_at(&mut world, 1, para(0), "乙");
    world.settle();
    let both = paragraph(&world, 0, para(0));
    let (a, b) = (both.main.unwrap().version, both.others[0].version);
    for (device, keep, drop) in [(0, a, b), (1, b, a)] {
        let op = Op::Resolve {
            para: para(0),
            keep: Some(keep),
            drop: vec![drop],
        };
        push(&mut world, device, op);
    }
    world.check();
    let (main, others) = (paragraph(&world, 0, para(0)), 0);
    assert!(main.main.is_some() && main.others.len() == others);
}

#[test]
fn deleting_a_scene_wins_and_the_edit_is_in_the_trash() {
    for editor_first in [false, true] {
        let mut world = world(3);
        push(&mut world, 0, Op::Trash { node: scene() });
        type_at(&mut world, 1, para(0), "直した");
        send(&mut world, usize::from(editor_first));
        world.check();
        let view = world.devices[2].replica.view();
        assert!(view.is_trashed(scene()));
        let inside = paragraph(&world, 2, para(0));
        assert_eq!(texts(&inside), (Some("直した場面0の段落0"), vec![]));

        let restore = Op::Restore {
            node: scene(),
            place: None,
        };
        push(&mut world, 2, restore);
        world.settle();
        assert!(!world.devices[0].replica.view().is_trashed(scene()));
    }
}

#[test]
fn editing_a_purged_scene_puts_the_text_in_the_trash() {
    for editor_first in [false, true] {
        let mut world = world(3);
        push(&mut world, 0, Op::Trash { node: scene() });
        let purge = world.devices[0].replica.view().purge(scene());
        push(&mut world, 0, purge);
        type_at(&mut world, 1, para(0), "直した");
        send(&mut world, usize::from(editor_first));
        world.check();
        let view = world.devices[2].replica.view();
        if editor_first {
            // 消した人が見ていない段落だけが、節ごとゴミ箱に残る
            assert!(view.is_trashed(scene()));
            assert_eq!(view.body(body()).len(), 1);
        } else {
            assert!(!view.nodes.contains_key(&scene()));
            let loose: Vec<_> = view.loose.values().collect();
            assert_eq!(loose.len(), 1);
            assert_eq!(loose[0].content.text, "直した場面0の段落0");
        }
    }
}

#[test]
fn a_locked_text_is_not_mixed() {
    let mut world = world(3);
    let lock = Op::Lock {
        node: scene(),
        locked: true,
    };
    push(&mut world, 0, lock);
    type_at(&mut world, 1, para(0), "手元\n二つ目");
    send(&mut world, 0);
    world.check();
    let view = world.devices[2].replica.view();
    let shown: Vec<_> = view.body(body()).iter().map(|p| texts(p)).collect();
    assert_eq!(
        shown,
        [
            (Some("場面0の段落0"), vec!["手元"]),
            (None, vec!["二つ目場面0の段落0"]),
            (Some("場面0の段落1"), vec![]),
            (Some("場面0の段落2"), vec![]),
        ]
    );
}

/// 送った端末が二度とつながらなくても、受け取ったほかの端末が送り直す。
#[test]
fn a_record_survives_the_crash_and_its_author() {
    let mut world = world(3);
    type_at(&mut world, 0, para(0), "消えないで");
    world.devices[0].replica.seal();
    world.flush(0);
    world.up(0);
    world.down(1);
    // 受け取った端末が、その上に続きを書く
    type_at(&mut world, 1, para(0), "続き");
    world.crash(false);
    world.devices.remove(0);
    world.server.links.clear();
    for _ in 0..3 {
        for device in 0..2 {
            world.connect(device);
            world.devices[device].replica.seal();
            world.flush(device);
            while !world.server.links[&device].up.is_empty() {
                world.up(device);
            }
        }
        world.server.write(true);
        for device in 0..2 {
            while !world.server.links[&device].down.is_empty() {
                world.down(device);
            }
        }
    }
    let found = paragraph(&world, 1, para(0));
    assert_eq!(texts(&found), (Some("続き消えないで場面0の段落0"), vec![]));
}

/// 離れている間に元の版も記録も捨てられても、送っていない変更は残る。
#[test]
fn a_device_away_for_long_comes_back() {
    let mut world = world(3);
    world.cut(0);
    for text in ["い", "ろ", "は"] {
        type_at(&mut world, 0, para(0), text);
        world.devices[0].replica.seal();
        world.flush(0);
    }
    type_at(&mut world, 1, para(0), "別");
    push(
        &mut world,
        1,
        Op::Remove {
            para: para(1),
            from: id(3),
        },
    );
    send(&mut world, 1);
    type_at(&mut world, 0, para(1), "消された段落に");
    world.compact(1, u64::MAX, false);
    send(&mut world, 1);
    assert_eq!(world.server.counts.compacted, 1);
    assert!(world.server.records.is_empty());

    world.check();
    let found = paragraph(&world, 2, para(0));
    assert_eq!(
        texts(&found),
        (Some("別場面0の段落0"), vec!["はろい場面0の段落0"])
    );
    let found = paragraph(&world, 2, para(1));
    assert_eq!(texts(&found), (None, vec!["消された段落に場面0の段落1"]));
}

/// 完全に消したら、まとめにも、サーバーにも、端末のファイルにも残さない。
#[test]
fn purged_text_is_gone_from_everywhere() {
    let mut world = world(2);
    type_at(&mut world, 0, para(0), "秘密の一節");
    push(&mut world, 0, Op::Trash { node: scene() });
    world.settle();
    let purge = world.devices[0].replica.view().purge(scene());
    push(&mut world, 0, purge);
    world.settle();
    world.compact(0, u64::MAX, true);
    world.settle();
    assert_eq!(world.server.counts.compacted, 1);
    assert!(world.server.older.is_empty() && world.server.records.is_empty());

    let saved = world.server.snapshot.clone().unwrap();
    let snapshot = Snapshot::read(saved.head, saved.parts.into_iter().collect()).unwrap();
    let left = format!("{:?}", snapshot.state().unwrap());
    assert!(!left.contains("秘密") && left.contains("場面1の段落0"));
    world.devices[0].save(&mut world.ledger);
    let file = &world.devices[0].disk.file;
    assert!(!file.windows(6).any(|bytes| bytes == "秘密".as_bytes()));
}

/// 保存の途中のどこで切れても、その前までが開く。
#[test]
fn a_torn_tail_is_dropped_at_any_byte() {
    let mut world = world(1);
    let before = world.devices[0].disk.file.len();
    type_at(&mut world, 0, para(0), "最後の保存");
    world.flush(0);
    let stored = world.devices[0].disk.stored().unwrap();
    let open = |file: Vec<u8>| {
        let parts = stored.parts.clone();
        Replica::open(Stored { file, parts }, 0)
    };
    let text = |replica: &Replica| {
        let paragraph = replica.view().paragraph(para(0)).unwrap();
        paragraph.main.as_ref().unwrap().content.text.clone()
    };
    for size in before..stored.file.len() {
        for hole in [0, 1, 40] {
            let mut file = stored.file[..size].to_vec();
            file.extend(std::iter::repeat_n(0, hole));
            let (replica, valid) = open(file).unwrap();
            assert_eq!((valid, &*text(&replica)), (before, "場面0の段落0"));
        }
    }
    let (replica, valid) = open(stored.file.clone()).unwrap();
    assert_eq!(valid, stored.file.len());
    assert_eq!(text(&replica), "最後の保存場面0の段落0");
}

/// 途中が壊れていたら、後ろを黙って捨てずに知らせる。
#[test]
fn damage_in_the_middle_is_reported() {
    let mut world = world(1);
    let before = world.devices[0].disk.file.len();
    for text in ["一", "二"] {
        type_at(&mut world, 0, para(0), text);
        world.flush(0);
    }
    let mut stored = world.devices[0].disk.stored().unwrap();
    stored.file[before + 12] ^= 1;
    let Err(Error::Damaged(damaged)) = Replica::open(stored, 0) else {
        panic!("壊れているのに開けた");
    };
    assert!(damaged.at == before && damaged.resumes > before);
}

/// 保存したはずの記録が端末から消え、同じ番号で別の記録を書いたら、同期を止める。
#[test]
fn a_reused_identity_stops_instead_of_losing_text() {
    let mut world = world(2);
    let (file, parts) = {
        let stored = world.devices[0].disk.stored().unwrap();
        (stored.file, stored.parts)
    };
    type_at(&mut world, 0, para(0), "送った分");
    send(&mut world, 0);
    world.cut(0);

    let (mut old, _) = Replica::open(Stored { file, parts }, 0).unwrap();
    let at = Pos {
        para: para(0),
        byte: 0,
    };
    replace(&mut old, body(), at, at, "戻ってから書いた分").unwrap();
    old.seal();
    world.devices[0].replica = old;
    world.connect(0);
    world.up(0);
    let message = world.server.links.get_mut(&0).unwrap().down.pop_front();
    let replica = &mut world.devices[0].replica;
    assert_eq!(
        replica.receive(message.unwrap()),
        Err(Error::IdentityReused)
    );
    let kept = replica.view().paragraph(para(0)).unwrap();
    assert!(
        kept.variants()
            .any(|v| v.content.text.starts_with("戻って"))
    );
}

#[test]
fn titles_take_the_later_one() {
    let mut world = world(2);
    for (device, title) in [(0, "先"), (1, "後")] {
        let title = title.to_owned();
        push(
            &mut world,
            device,
            Op::Title {
                node: scene(),
                title,
            },
        );
    }
    send(&mut world, 0);
    world.check();
    assert_eq!(world.devices[0].replica.view().nodes[&scene()].title, "後");
}

/// 5秒ぶん（変換の確定が5回、15字）は1つの変更になり、詰め物を入れて1KB に収まる。
#[test]
fn five_seconds_of_typing_is_small() {
    let mut world = world(1);
    let mut at = Pos {
        para: para(0),
        byte: 0,
    };
    for text in ["吾輩は", "猫で", "ある。名前", "はまだ", "無い"] {
        let mut pen = world.devices[0].pen(&mut world.ledger);
        at = replace(&mut pen, body(), at, at, text).unwrap();
    }
    world.devices[0].replica.seal();
    world.flush(0);
    let Some(ToServer::Send(sealed)) = world.server.links[&0].up.back() else {
        panic!("送っていない");
    };
    assert_eq!(Record::open(sealed).unwrap().batch.ops.len(), 1);
    assert!(sealed_size(sealed.body.len()) <= 1024);
}

/// 長い作品で1か所を直しても、ほとんどの部分を使い回す。1場面は要る部分だけで読める。
#[test]
fn a_snapshot_reuses_unchanged_parts() {
    let mut world = World::new(1);
    let filler = "長い文章を書き続ける。".repeat(12);
    for index in 0..900 {
        let mut pen = world.devices[0].pen(&mut world.ledger);
        let content = Content::plain(format!("{index}{filler}"));
        sync::append_paragraph(&mut pen, body(), content).unwrap();
    }
    world.settle();
    let number = world.devices[0].replica.number();
    let state = world.devices[0].replica.confirmed();
    let mut last = 100;
    let mut stamp = || {
        last += 1;
        Stamp {
            device: 1,
            number: last,
        }
    };
    let first = Snapshot::make(state, number, number, None, &mut stamp).unwrap();
    assert!(first.parts().count() >= 5);

    type_at(&mut world, 0, para(1), "直した");
    world.settle();
    let replica = &world.devices[0].replica;
    let (state, next) = (replica.confirmed(), replica.number());
    let second = Snapshot::make(state, next, next, Some(&first), &mut stamp).unwrap();
    let old: Vec<_> = first.parts().map(|(id, _)| id).collect();
    let fresh = second.parts().filter(|(id, _)| !old.contains(id));
    assert_eq!(fresh.count(), 1);

    let head = Head::read(&second.head().1).unwrap();
    assert!(
        head.parts()
            .all(|(_, kind)| *kind == PartKind::Paragraphs(None))
    );
    let other = NodeId(id(5));
    let needed = head.parts_of(other);
    assert_eq!(needed.len(), 1);
    let parts = second.parts().filter(|(id, _)| needed.contains(id));
    let read: Vec<_> = parts
        .flat_map(|(_, p)| Head::paragraphs(p).unwrap())
        .collect();
    let read: Vec<_> = read.iter().filter(|(home, _)| home.node == other).collect();
    assert_eq!(read.len(), 3);
    assert_eq!(head.parts_of(scene()).len(), second.parts().count());
}

/// 続けて打った文字をまとめて書いても、保存して開き直すと同じ記録になる。
#[test]
fn a_draft_is_the_same_after_reopening() {
    let mut world = world(1);
    for (para_index, text) in [(0, "あ"), (0, "い"), (1, "う\nえ"), (0, "お")] {
        type_at(&mut world, 0, para(para_index), text);
        world.flush(0);
    }
    let stored = world.devices[0].disk.stored().unwrap();
    let (mut reopened, _) = Replica::open(stored, 0).unwrap();
    let original = &mut world.devices[0].replica;
    assert!(reopened.view() == original.view());
    for replica in [&mut reopened, original] {
        replica.seal();
    }
    assert!(reopened.view() == world.devices[0].replica.view());
}

/// 壊れたバイト列を読んでも、止まらずにエラーを返す。
#[test]
fn malformed_bytes_do_not_panic() {
    let change = Change::Splice {
        at: 0,
        delete: 0,
        insert: "壊れる前の文".to_owned(),
    };
    let mut replica = Replica::new(1, 0);
    let home = body();
    let order = model::Order::between(None, None, 1);
    let content = Content::plain("元");
    let insert = Op::Insert {
        home,
        order,
        content,
    };
    let para = ParaId(replica.push(insert).unwrap());
    let edit = Op::Edit {
        para,
        from: para.0,
        changes: vec![change],
    };
    replica.push(edit).unwrap();
    let batch = model::Batch {
        device: 1,
        seq: 1,
        digest: 0,
        attached: vec![model::Attached {
            para,
            version: para.0,
            home,
            order: model::Order::between(None, None, 1),
            content: Arc::new(Content::plain("添えた文")),
        }],
        ops: vec![replica.view().purge(scene()), Op::Trash { node: scene() }],
    };
    let sealed = Record { base: 0, batch }.seal(Stamp {
        device: 1,
        number: 1,
    });
    let mut random = support::Random::new(5);
    for _ in 0..50_000 {
        let mut broken: Sealed = sealed.clone();
        for _ in 0..1 + random.below(3) {
            let at = random.below(broken.body.len());
            broken.body[at] = random.next() as u8;
        }
        broken
            .body
            .truncate(1 + random.below(broken.body.len() * 2));
        let _ = Record::open(&broken);
        let _ = Head::read(&broken.body);
        let _ = Head::paragraphs(&broken.body);
    }
}

fn sent(world: &World, device: usize) -> Vec<Sealed> {
    let up = world.server.links[&device].up.iter();
    up.filter_map(|message| match message {
        ToServer::Send(sealed) => Some(sealed.clone()),
        _ => None,
    })
    .collect()
}

/// 電源が落ちたあとも同じものをそのまま送り直し、元の中身を添え直すときだけ新しい番号で封じる。
#[test]
fn a_stamp_is_never_used_for_two_contents() {
    let mut world = world(2);
    type_at(&mut world, 0, para(0), "送り直す");
    world.devices[0].replica.seal();
    world.flush(0);
    let first = sent(&world, 0);
    assert_eq!(first.len(), 1);

    // 届く前に電源が落ちる。保存していない変更は消える
    type_at(&mut world, 0, para(1), "消える");
    world.cut(0);
    let stored = world.devices[0].disk.stored().unwrap();
    let (reopened, _) = Replica::open(stored, 0).unwrap();
    world.devices[0].replica = reopened;
    world.ledger.lost(1);
    world.connect(0);
    world.up(0);
    world.down(0);
    world.flush(0);
    assert_eq!(sent(&world, 0), first);

    // 届かないうちに、元の版が捨てられる
    world.cut(0);
    type_at(&mut world, 1, para(0), "別");
    send(&mut world, 1);
    world.compact(1, u64::MAX, false);
    send(&mut world, 1);
    world.connect(0);
    world.up(0);
    world.down(0);
    world.flush(0);
    let again = sent(&world, 0);
    assert_eq!(
        (again[0].device, again[0].seq),
        (first[0].device, first[0].seq)
    );
    assert!(again[0].stamp.number > first[0].stamp.number);
    assert_ne!(again[0].body, first[0].body);
    world.check();
}

/// 段落を分けた・つないだ所がぶつかっても、同じ文が本文に二重に出ない。
#[test]
fn conflicting_split_and_join_do_not_double_the_text() {
    let mut world = world(2);
    let at = |index, byte| Pos {
        para: para(index),
        byte,
    };
    type_at(&mut world, 0, para(0), "甲");
    type_at(&mut world, 0, para(1), "乙");
    let mut pen = world.devices[1].pen(&mut world.ledger);
    let middle = "場面0の".len();
    // 片方が直した段落を、もう片方は分け、その次の2つはつなぐ
    replace(&mut pen, body(), at(0, middle), at(0, middle), "\n").unwrap();
    let end = "場面0の段落1".len();
    replace(&mut pen, body(), at(1, end), at(2, 0), "").unwrap();
    send(&mut world, 0);
    world.check();
    let view = world.devices[0].replica.view();
    let shown: Vec<_> = view.body(body()).iter().map(|p| texts(p)).collect();
    assert_eq!(
        shown,
        [
            (Some("甲場面0の段落0"), vec!["場面0の"]),
            (None, vec!["段落0"]),
            (Some("乙場面0の段落1"), vec!["場面0の段落1場面0の段落2"]),
            (Some("場面0の段落2"), vec![]),
        ]
    );
}
