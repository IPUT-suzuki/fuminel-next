//! 決めた場面を1つずつ確かめる。

mod support;

use std::sync::Arc;

use model::{Change, Content, Event, Home, NodeId, Op, OpId, ParaId, Paragraph, Part, State, Why};
use support::world::World;
use sync::{
    Author, Error, Head, PartKind, Pos, Record, Replica, Sealed, Snapshot, Stamp, Stored, ToServer,
    anchor, replace, sealed_size,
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

/// 選んだ版が本文に入らなくても、選んだ人はその続きを書いている。まとめ直しのあとに届いても当てられる（#63）。
#[test]
fn typing_on_a_choice_that_lost_is_kept_after_compacting() {
    let mut world = world(3);
    let para = para(0);
    type_at(&mut world, 1, para, "甲");
    type_at(&mut world, 2, para, "乙");
    send(&mut world, 1);
    send(&mut world, 2);
    world.settle();
    let both = paragraph(&world, 0, para);
    let (first, second) = (both.main.unwrap().version, both.others[0].version);

    // 1台目は、つながらない間に乙を選ぶ。2台目は甲を選び、乙を完全に消す
    world.cut(0);
    let choose = |keep, drop| Op::Resolve {
        para,
        keep: Some(keep),
        drop: vec![drop],
    };
    push(&mut world, 0, choose(second, first));
    world.devices[0].replica.seal();
    push(&mut world, 1, choose(first, second));
    send(&mut world, 1);
    let version = second;
    push(&mut world, 1, Op::PurgeText { para, version });
    send(&mut world, 1);

    // 1台目に届くと、後から選んだ乙が本文に見えるので、その続きを書く
    world.connect(0);
    world.up(0);
    world.down(0);
    let seen = world.devices[0].replica.number();
    let shown = paragraph(&world, 0, para);
    assert_eq!(shown.main.map(|main| main.version), Some(second));
    type_at(&mut world, 0, para, "続き");

    // 3台目が甲を直すので、乙は本文に入らない。そこまでを捨てるまとめのあとに、続きが届く
    type_at(&mut world, 2, para, "丙");
    send(&mut world, 2);
    world.flush(0);
    world.up(0);
    world.settle_only(&[1, 2]);
    world.compact(1, seen, false);
    world.settle_only(&[1, 2]);
    assert_eq!(world.devices[1].replica.floor(), seen);
    world.settle();

    let merged = paragraph(&world, 1, para);
    let (main, others) = texts(&merged);
    let all: Vec<_> = others.into_iter().chain(main).collect();
    assert!(all.iter().any(|text| text.contains("続き乙")), "{all:?}");
    world.check();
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

/// 段落を分けた・つないだ所がぶつかっても、同じ文が本文に二重に出ない。直された段落はつながない。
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
            (Some("乙場面0の段落1"), vec![]),
            (Some("場面0の段落2"), vec![]),
        ]
    );
}

/// 段落をつなぐのと同時に、次の段落を分ける・直す・別の段落とつなぐ。どちらが先に確定しても、
/// 本文に出る文字は減りも増えもしない。
#[test]
fn a_join_does_not_double_the_next_paragraph() {
    let text = "場面0の段落0場面0の段落1場面0の段落2";
    let at = |index, byte| Pos {
        para: para(index),
        byte,
    };
    let end = "場面0の段落1".len();
    for join_first in [true, false] {
        for (start, stop, typed) in [
            (at(1, 10), at(1, 10), "\n"),
            (at(1, 10), at(1, 10), "直"),
            (at(1, end), at(2, 0), ""),
        ] {
            let mut world = world(2);
            let mut pen = world.devices[0].pen(&mut world.ledger);
            let joined = replace(&mut pen, body(), at(0, end), at(1, 0), "").unwrap();
            replace(&mut pen, body(), joined, joined, "続き").unwrap();
            let mut pen = world.devices[1].pen(&mut world.ledger);
            replace(&mut pen, body(), start, stop, typed).unwrap();
            send(&mut world, usize::from(!join_first));
            world.settle();
            world.check();
            let view = world.devices[1].replica.view();
            let shown = view.body(body()).iter().filter_map(|p| texts(p).0);
            let shown = shown.collect::<String>().replace("続き", "");
            assert_eq!(shown.replace('直', ""), text, "{join_first} {typed:?}");
            let mut all = view.body(body()).iter().flat_map(|p| p.variants());
            assert!(all.any(|v| v.content.text.contains("続き")));
        }
    }
}

/// 消えた段落につないだ変更は当てないが、それに続けて打った文字は、古い控えを捨てたあとでも残る。
#[test]
fn typing_after_a_join_to_a_removed_paragraph_is_kept() {
    let world = world(1);
    let mut state = world.devices[0].replica.view().clone();
    let (first, next) = (para(0), para(1));
    let version = |state: &State, para| {
        state
            .paragraph(para)
            .unwrap()
            .main
            .as_ref()
            .unwrap()
            .version
    };
    let (from, next_from) = (version(&state, first), version(&state, next));
    let op = |seq| OpId {
        device: 2,
        seq,
        index: 0,
    };
    let mut events = Vec::new();
    let remove = Op::Remove { para: first, from };
    state.apply_op(op(1), &remove, 100, &mut events);
    let join = Op::Join {
        para: first,
        from,
        next,
        next_from,
    };
    state.apply_op(op(2), &join, 110, &mut events);
    state.prune(105);
    let changes = vec![Change::Splice {
        at: 0,
        delete: 0,
        insert: "続き".into(),
    }];
    let edit = Op::Edit {
        para: first,
        from: op(2),
        changes,
    };
    state.apply_op(op(3), &edit, 120, &mut events);
    assert_eq!(events, [Event::Conflict(first)]);
    let found = texts(state.paragraph(first).unwrap());
    assert_eq!(found, (None, vec!["続き場面0の段落0場面0の段落1"]));
    let next = texts(state.paragraph(next).unwrap());
    assert_eq!(next, (Some("場面0の段落1"), vec![]));
}

/// 同じ鍵の段落が並んでいても、分けた段落は、すぐ後ろに入る。
#[test]
fn a_split_lands_right_after_the_paragraph() {
    let mut world = world(1);
    let order = paragraph(&world, 0, para(0)).order;
    for index in 1..3 {
        let order = order.clone();
        let (para, home) = (para(index), body());
        push(&mut world, 0, Op::MovePara { para, home, order });
    }
    let at = Pos {
        para: para(0),
        byte: "場面0の".len(),
    };
    let mut pen = world.devices[0].pen(&mut world.ledger);
    replace(&mut pen, body(), at, at, "一\n二\n三").unwrap();
    let view = world.devices[0].replica.view().body(body()).iter();
    let shown: Vec<_> = view.filter_map(|p| texts(p).0).collect();
    let expected = ["場面0の一", "二", "三段落0", "場面0の段落1", "場面0の段落2"];
    assert_eq!(shown, expected);
    world.settle();
    world.check();
}

/// 消した段落と同じ所に段落を作っても、同じ鍵にはならない。
#[test]
fn a_new_paragraph_does_not_take_the_key_of_a_removed_one() {
    let mut world = world(1);
    let at = |index, byte| Pos {
        para: para(index),
        byte,
    };
    let mut orders = std::collections::BTreeSet::new();
    for _ in 0..40 {
        let mut pen = world.devices[0].pen(&mut world.ledger);
        let end = replace(&mut pen, body(), at(0, 10), at(0, 10), "\n").unwrap();
        assert!(orders.insert(paragraph(&world, 0, end.para).order));
        let mut pen = world.devices[0].pen(&mut world.ledger);
        replace(&mut pen, body(), at(0, 10), end, "").unwrap();
    }
}

// --- 本文の場所の目印 ---

/// 段落の `range` に目印を付ける。
fn point(world: &mut World, device: usize, para: ParaId, range: std::ops::Range<usize>) -> OpId {
    let at = |byte| Pos { para, byte };
    let mut pen = world.devices[device].pen(&mut world.ledger);
    anchor(&mut pen, body(), at(range.start), at(range.end)).unwrap()
}

/// 目印が指す文字。
fn pointed(world: &World, device: usize, id: OpId) -> Vec<String> {
    let view = world.devices[device].replica.view();
    let places = view.anchored(id).into_iter();
    let text = |para| &view.paragraph(para).unwrap().main.as_ref().unwrap().content;
    places
        .map(|(para, range)| text(para).text[range].to_owned())
        .collect()
}

/// 目印を付けただけで、利用者に選ばせない。どちらが先に届いても同じ。
#[test]
fn an_anchor_does_not_conflict_with_an_edit() {
    for anchor_first in [true, false] {
        let mut world = world(3);
        // 「場面0の段落0」の「段落」
        let id = point(&mut world, 0, para(0), 10..16);
        type_at(&mut world, 1, para(0), "先に");
        type_at(&mut world, 1, para(0), "もっと");
        send(&mut world, usize::from(!anchor_first));
        world.check();
        for device in 0..3 {
            let found = paragraph(&world, device, para(0));
            assert_eq!(texts(&found), (Some("もっと先に場面0の段落0"), vec![]));
            assert_eq!(pointed(&world, device, id), ["段落"]);
        }
        assert!(world.devices.iter().all(|device| device.conflicts == 0));
    }
}

/// 目印と同時に、分ける・つなぐ・消す。
#[test]
fn an_anchor_does_not_conflict_with_a_split_a_join_or_a_removal() {
    for anchor_first in [true, false] {
        let mut world = world(2);
        let split = point(&mut world, 0, para(0), 0..16);
        let joined = point(&mut world, 0, para(1), 0..6);
        let gone = point(&mut world, 0, para(2), 0..6);
        let at = |index, byte| Pos {
            para: para(index),
            byte,
        };
        let mut pen = world.devices[1].pen(&mut world.ledger);
        replace(&mut pen, body(), at(0, 10), at(0, 10), "\n").unwrap();
        let end = "場面0の段落1".len();
        replace(&mut pen, body(), at(1, end), at(2, 0), "").unwrap();
        replace(&mut pen, body(), at(1, end), at(1, end + 10), "").unwrap();
        send(&mut world, usize::from(!anchor_first));
        world.check();
        assert!(world.devices.iter().all(|device| device.conflicts == 0));
        for device in 0..2 {
            // 先に分けられていたら、元の段落に残った分だけを指す
            let expected = if anchor_first {
                vec!["場面0の", "段落"]
            } else {
                vec!["場面0の"]
            };
            assert_eq!(pointed(&world, device, split), expected);
            assert_eq!(pointed(&world, device, joined), ["場面"]);
            assert!(pointed(&world, device, gone).is_empty());
        }
    }
}

/// 離れている間に目印が付き、まとめ直されても、戻った端末は止まらない。
#[test]
fn an_anchor_does_not_look_like_a_reused_identity() {
    let mut world = world(3);
    world.cut(0);
    type_at(&mut world, 0, para(0), "離れて");
    world.devices[0].replica.seal();
    world.flush(0);
    let id = point(&mut world, 1, para(0), 10..16);
    send(&mut world, 1);
    world.compact(1, u64::MAX, false);
    world.settle_only(&[1, 2]);
    assert!(world.server.records.is_empty(), "記録はまとめに入った");
    world.check();
    assert_eq!(world.devices[0].replica.stopped(), None);
    let found = paragraph(&world, 0, para(0));
    assert_eq!(texts(&found), (Some("離れて場面0の段落0"), vec![]));
    assert_eq!(pointed(&world, 0, id), ["段落"]);
}

/// 直す元にした段落が、同じ版のまま違う文字になっていたら止まる。目印が違うだけなら止まらない。
///
/// ほかの端末とサーバーがどちらも古い状態に戻り、同じ番号で別の文を書いた場合に当たる。
#[test]
fn a_base_with_other_text_stops_the_sync() {
    for text in ["同じ", "別の"] {
        let mut here = world(2);
        type_at(&mut here, 1, para(0), "同じ");
        send(&mut here, 1);
        here.check();
        here.cut(0);
        type_at(&mut here, 0, para(0), "手元");

        let mut there = world(2);
        there.cut(0);
        type_at(&mut there, 1, para(0), text);
        there.devices[1].replica.seal();
        point(&mut there, 1, para(0), 0..6);
        there.devices[1].replica.seal();
        there.settle_only(&[1]);
        there.compact(1, u64::MAX, false);
        there.settle_only(&[1]);
        assert!(there.server.records.is_empty(), "記録はまとめに入った");

        std::mem::swap(&mut here.devices[0], &mut there.devices[0]);
        there.connect(0);
        there.up(0);
        let link = there.server.links.get_mut(&0).unwrap();
        let replica = &mut there.devices[0].replica;
        let results = link.down.drain(..).map(|message| replica.receive(message));
        let result: Result<Vec<_>, _> = results.collect();
        let expected = match text {
            "同じ" => None,
            _ => Some(Error::IdentityReused),
        };
        assert_eq!(result.err(), expected);
        let found = paragraph(&there, 0, para(0));
        assert!(texts(&found).0.unwrap().starts_with("手元同じ"));
    }
}

/// 元にした版が捨てられ、中身を添えて送り直しても、付いていた目印は消えない。
///
/// つながったままなら記録は断られ、届いていた目印ごと添える。離れていたら、目印の無い中身を添える。
#[test]
fn an_attached_base_does_not_erase_an_anchor() {
    for away in [false, true] {
        let mut world = world(3);
        if away {
            world.cut(0);
        }
        type_at(&mut world, 0, para(0), "手元");
        world.devices[0].replica.seal();
        world.flush(0);
        // サーバーが受け取る前に、もう1台が目印を付け、文字も直して、まとめ直す
        let id = point(&mut world, 1, para(0), 10..16);
        type_at(&mut world, 1, para(0), "別に");
        world.devices[1].replica.seal();
        world.settle_only(&[1]);
        world.compact(1, u64::MAX, false);
        world.settle_only(&[1]);
        assert!(world.server.records.is_empty(), "記録はまとめに入った");
        world.check();
        assert_eq!(world.server.counts.rejected, usize::from(!away));
        for device in 0..3 {
            let found = paragraph(&world, device, para(0));
            let others = vec!["手元場面0の段落0"];
            assert_eq!(texts(&found), (Some("別に場面0の段落0"), others));
            assert!(pointed(&world, device, id).contains(&"段落".to_owned()));
        }
        let mut archive = world.server.archive.iter();
        let attached = archive.find_map(|(_, sealed)| {
            let batch = Record::open(sealed).unwrap().batch;
            batch.attached.into_iter().next()
        });
        let attached = attached.expect("中身を添えた");
        assert_eq!(attached.content.marks.is_empty(), away);
    }
}

/// 目印の記録が古く、見ていた版がもう捨てられていても、違う場所を指さない。
#[test]
fn a_late_anchor_finds_its_text_or_nothing() {
    let start = "場面0の段落0";
    // （別の端末が直す範囲、置き換える文字、目印が指す文字）
    for (range, text, expected) in [
        (0..0, "前に", vec!["段落"]),
        (start.len()..start.len(), "後に", vec!["段落"]),
        (13..13, "長い", vec!["段長い落"]),
        (0..13, "書き直した", vec!["落"]),
        (0..start.len(), "まったく別の文", vec![]),
        (10..16, "章", vec![]),
    ] {
        let mut world = world(3);
        world.cut(0);
        let id = point(&mut world, 0, para(0), 10..16);
        world.devices[0].replica.seal();
        world.flush(0);
        let at = |byte| Pos {
            para: para(0),
            byte,
        };
        let mut pen = world.devices[1].pen(&mut world.ledger);
        replace(&mut pen, body(), at(range.start), at(range.end), text).unwrap();
        send(&mut world, 1);
        type_at(&mut world, 2, para(1), "続き");
        world.settle_only(&[1, 2]);
        world.compact(1, u64::MAX, false);
        world.settle_only(&[1, 2]);
        let base = world.devices[1].replica.confirmed();
        assert!(base.content(para(0), para(0).0).is_none(), "元の版は捨てた");
        world.check();
        let mut batches = world.server.archive.iter();
        assert!(batches.any(|(_, sealed)| {
            let batch = Record::open(sealed).unwrap().batch;
            batch.device == 1 && !batch.attached.is_empty()
        }));
        for device in 0..3 {
            assert_eq!(pointed(&world, device, id), expected, "{range:?} {text}");
        }
    }
}
