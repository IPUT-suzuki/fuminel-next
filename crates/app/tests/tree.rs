//! 章・話・場面の木。読む処理と、木とゴミ箱の操作。

use std::{cell::RefCell, mem, rc::Rc, time::Duration, time::Instant};

use app::{
    Access, Counts, Event, Restored, Storage, TrashRow, TreeRow, Work, WriteError, trash_rows,
    tree_rows,
};
use model::{Content, Home, Kind, NodeId, Op, OpId, Order, ParaId, Part, Place, State};
use sync::{Save, Stored};

#[derive(Default)]
struct Calls {
    saves: Vec<Save>,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Calls>>);

impl Storage for Fake {
    fn save(&mut self, save: Save) {
        self.0.borrow_mut().saves.push(save);
    }
    fn release(&mut self) {}
    fn refuse(&mut self) {}
    fn take_over(&mut self) {}
    fn read(&mut self) {}
    fn close(&mut self) {}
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

struct Rig {
    work: Work<Fake>,
    calls: Rc<RefCell<Calls>>,
    file: Vec<u8>,
}

/// 時刻はいつも同じにして、同じ時刻の操作が書いた順に並ぶことも確かめる。
const NOW: Duration = Duration::ZERO;

impl Rig {
    fn new() -> Self {
        let fake = Fake::default();
        let calls = fake.0.clone();
        let mut work = Work::new(fake, 1, NOW);
        work.handle(opened(true, None), NOW);
        Self {
            work,
            calls,
            file: Vec::new(),
        }
    }

    fn state(&self) -> &State {
        self.work.view().unwrap()
    }

    fn rows(&self) -> Vec<TreeRow> {
        tree_rows(self.state())
    }

    /// 木を「深さと題名」で見る。
    fn outline(&self) -> Vec<(usize, String)> {
        let rows = self.rows();
        rows.into_iter().map(|r| (r.depth, r.title)).collect()
    }

    /// 題名のある節だけ。
    fn named(&self) -> Vec<String> {
        let titles = self.titles();
        titles.into_iter().filter(|t| !t.is_empty()).collect()
    }

    fn titles(&self) -> Vec<String> {
        self.rows().into_iter().map(|r| r.title).collect()
    }

    fn make(
        &mut self,
        kind: Kind,
        parent: Option<NodeId>,
        after: Option<NodeId>,
        title: &str,
    ) -> NodeId {
        self.work
            .create(kind, parent, after, title, NOW)
            .unwrap()
            .node
    }

    fn save(&mut self) {
        self.work.save_now(NOW);
        loop {
            let saves = mem::take(&mut self.calls.borrow_mut().saves);
            if saves.is_empty() {
                break;
            }
            for save in saves {
                match save {
                    Save::Append(bytes) => self.file.extend(bytes),
                    Save::Rewrite { file, .. } => self.file = file,
                }
            }
            self.work.handle(Event::Saved, NOW);
        }
        assert!(self.work.is_saved());
    }

    /// 保存したものを開き直す。
    fn reopen(&mut self) -> Work<Fake> {
        self.save();
        let mut again = Work::new(Fake::default(), 2, NOW);
        again.handle(opened(true, Some(&self.file)), NOW);
        assert_eq!(again.access(), Access::Writing);
        again
    }
}

fn body(node: NodeId) -> Home {
    Home {
        node,
        part: Part::Body,
    }
}

fn text(rig: &mut Rig, node: NodeId, text: &str) -> ParaId {
    rig.work
        .append_paragraph(body(node), Content::plain(text), NOW)
        .unwrap()
}

#[test]
fn episode_comes_with_a_scene_and_is_bare() {
    let mut rig = Rig::new();
    let chapter = rig.make(Kind::Chapter, None, None, "一章");
    let made = rig
        .work
        .create(Kind::Episode, Some(chapter), None, "一話", NOW)
        .unwrap();
    let scene = made.scene.unwrap();
    let rows = rig.rows();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1].node, made.node);
    assert_eq!(rows[1].children, 1);
    assert!(rows[1].bare);
    assert_eq!((rows[2].node, rows[2].depth), (scene, 2));
    assert!(!rows[0].bare);
    // 場面に題名を付けるか、場面を足すと、話だけでは出せない
    rig.work.set_title(scene, "朝", NOW).unwrap();
    assert!(!rig.rows()[1].bare);
    rig.work.set_title(scene, "", NOW).unwrap();
    assert!(rig.rows()[1].bare);
    rig.make(Kind::Scene, Some(made.node), Some(scene), "");
    assert!(!rig.rows()[1].bare);
    assert_eq!(rig.rows()[1].children, 2);
    // 場面は自分で本文になる。章は本文を持たない
    let created = rig.work.create(Kind::Scene, None, None, "", NOW).unwrap();
    assert_eq!(created.scene, Some(created.node));
    assert_eq!(
        rig.work
            .create(Kind::Chapter, None, None, "", NOW)
            .unwrap()
            .scene,
        None
    );
}

#[test]
fn create_places_after_the_given_node() {
    let mut rig = Rig::new();
    let a = rig.make(Kind::Chapter, None, None, "A");
    let c = rig.make(Kind::Chapter, None, Some(a), "C");
    rig.make(Kind::Chapter, None, Some(a), "B");
    rig.make(Kind::Chapter, None, None, "先頭");
    rig.make(Kind::Chapter, None, Some(c), "末");
    assert_eq!(rig.titles(), ["先頭", "A", "B", "C", "末"]);
}

#[test]
fn places_that_do_not_fit_write_nothing() {
    let mut rig = Rig::new();
    let chapter = rig.make(Kind::Chapter, None, None, "章");
    let episode = rig.make(Kind::Episode, Some(chapter), None, "話");
    let scene = rig.make(Kind::Scene, Some(episode), None, "場面");
    let other = rig.make(Kind::Scene, None, None, "別");
    let before = rig.state().clone();
    let w = &mut rig.work;
    assert_eq!(
        w.create(Kind::Chapter, Some(chapter), None, "", NOW),
        Err(WriteError::Misplaced)
    );
    assert_eq!(
        w.create(Kind::Episode, Some(scene), None, "", NOW),
        Err(WriteError::Misplaced)
    );
    assert_eq!(
        w.create(Kind::Item("x".into()), None, None, "", NOW),
        Err(WriteError::Misplaced)
    );
    // 並べる基準が別の親の下にある
    assert_eq!(
        w.create(Kind::Scene, Some(episode), Some(other), "", NOW),
        Err(WriteError::Misplaced)
    );
    assert_eq!(
        w.move_node(chapter, Some(episode), None, NOW),
        Err(WriteError::Misplaced)
    );
    assert_eq!(
        w.move_node(chapter, Some(chapter), None, NOW),
        Err(WriteError::Misplaced)
    );
    assert_eq!(
        w.move_node(episode, Some(scene), None, NOW),
        Err(WriteError::Misplaced)
    );
    assert_eq!(
        w.move_node(episode, Some(episode), None, NOW),
        Err(WriteError::Misplaced)
    );
    assert_eq!(
        w.move_node(episode, Some(chapter), Some(episode), NOW),
        Err(WriteError::Misplaced)
    );
    assert_eq!(
        w.move_node(episode, Some(chapter), Some(other), NOW),
        Err(WriteError::Misplaced)
    );
    assert_eq!(rig.work.view().unwrap(), &before);
}

#[test]
fn move_changes_parent_and_position() {
    let mut rig = Rig::new();
    let c1 = rig.make(Kind::Chapter, None, None, "一章");
    let c2 = rig.make(Kind::Chapter, None, Some(c1), "二章");
    let e1 = rig.make(Kind::Episode, Some(c1), None, "一話");
    let e2 = rig.make(Kind::Episode, Some(c1), Some(e1), "二話");
    rig.work.move_node(e1, Some(c2), None, NOW).unwrap();
    let outline: Vec<_> = rig
        .outline()
        .into_iter()
        .filter(|(_, t)| !t.is_empty())
        .collect();
    assert_eq!(
        outline
            .iter()
            .map(|(d, t)| (*d, t.as_str()))
            .collect::<Vec<_>>(),
        [(0, "一章"), (1, "二話"), (0, "二章"), (1, "一話")]
    );
    // 並べ替え。2話を2章の1話の後ろへ
    rig.work.move_node(e2, Some(c2), Some(e1), NOW).unwrap();
    assert_eq!(rig.named(), ["一章", "二章", "一話", "二話"]);
    rig.work.move_node(e2, Some(c2), None, NOW).unwrap();
    assert_eq!(rig.named(), ["一章", "二章", "二話", "一話"]);
    // いちばん上へ
    rig.work.move_node(e2, None, Some(c1), NOW).unwrap();
    assert_eq!(rig.named(), ["一章", "二話", "二章", "一話"]);
}

#[test]
fn locks_follow_the_scenes_below() {
    let mut rig = Rig::new();
    let chapter = rig.make(Kind::Chapter, None, None, "章");
    let episode = rig.make(Kind::Episode, Some(chapter), None, "話");
    let s1 = rig
        .work
        .create(Kind::Episode, Some(chapter), Some(episode), "", NOW)
        .unwrap();
    rig.work.set_locked(episode, true, NOW).unwrap();
    let rows = rig.rows();
    assert!(rows[1].locked && rows[2].locked);
    assert!(
        !rows[0].locked && !rows[3].locked,
        "下に外れた場面があれば、上は付かない"
    );
    rig.work.set_locked(chapter, true, NOW).unwrap();
    assert!(rig.rows().iter().all(|r| r.locked));
    assert!(rig.state().nodes[&s1.scene.unwrap()].locked);
    rig.work.set_locked(chapter, false, NOW).unwrap();
    assert!(rig.rows().iter().all(|r| !r.locked));
    // 下に場面が無い話は、ロックの印が付かない
    let empty = rig.make(Kind::Episode, None, None, "空");
    let scene = rig
        .state()
        .nodes
        .iter()
        .find(|(_, n)| n.parent == Some(empty))
        .map(|(id, _)| *id)
        .unwrap();
    rig.work.trash(scene, NOW).unwrap();
    rig.work.set_locked(empty, true, NOW).unwrap();
    assert!(!rig.rows()[0].locked);
}

#[test]
fn trash_and_restore_in_place_and_at_top() {
    let mut rig = Rig::new();
    let chapter = rig.make(Kind::Chapter, None, None, "章");
    let a = rig.make(Kind::Episode, Some(chapter), None, "甲");
    let b = rig.make(Kind::Episode, Some(chapter), Some(a), "乙");
    rig.work.trash(a, NOW).unwrap();
    assert_eq!(rig.titles(), ["章", "乙", ""]);
    assert_eq!(rig.work.restore(a, NOW), Ok(Restored::InPlace));
    assert_eq!(rig.titles(), ["章", "甲", "", "乙", ""]);
    // 親がゴミ箱にあれば、いちばん上の最後
    rig.work.trash(b, NOW).unwrap();
    rig.work.trash(chapter, NOW).unwrap();
    assert!(rig.rows().is_empty());
    assert_eq!(rig.work.restore(b, NOW), Ok(Restored::AtTop));
    assert_eq!(rig.outline()[0], (0, "乙".into()));
    // 親を戻すと、元の位置
    assert_eq!(rig.work.restore(chapter, NOW), Ok(Restored::InPlace));
    assert_eq!(rig.titles(), ["章", "甲", "", "乙", ""]);
    // 戻せないもの
    assert_eq!(rig.work.restore(a, NOW), Err(WriteError::NotTrashed));
    assert_eq!(
        rig.work.trash(
            NodeId(OpId {
                device: 9,
                seq: 9,
                index: 9
            }),
            NOW
        ),
        Err(WriteError::Missing)
    );
}

#[test]
fn trash_then_create_then_restore_keeps_the_order() {
    let mut rig = Rig::new();
    let a = rig.make(Kind::Chapter, None, None, "A");
    let t = rig.make(Kind::Chapter, None, Some(a), "T");
    rig.make(Kind::Chapter, None, Some(t), "Z");
    rig.work.trash(t, NOW).unwrap();
    // 同じ所に作る。ゴミ箱の T の前に入る
    rig.make(Kind::Chapter, None, Some(a), "N");
    assert_eq!(rig.titles(), ["A", "N", "Z"]);
    assert_eq!(rig.work.restore(t, NOW), Ok(Restored::InPlace));
    assert_eq!(rig.titles(), ["A", "N", "T", "Z"]);
    // 間にもう1つ挿せる
    let n = rig.rows()[1].node;
    rig.make(Kind::Chapter, None, Some(n), "M");
    assert_eq!(rig.titles(), ["A", "N", "M", "T", "Z"]);
}

#[test]
fn equal_orders_are_rekeyed_when_something_goes_between() {
    let mut rig = Rig::new();
    let order = Order::between(None, None, 1);
    let place = |order: &Order| Place {
        parent: None,
        order: order.clone(),
    };
    let create = |title: &str| Op::CreateNode {
        kind: Kind::Chapter,
        place: place(&order),
        title: title.into(),
    };
    let a = NodeId(rig.work.push(create("A"), NOW).unwrap());
    rig.work.push(create("B"), NOW).unwrap();
    rig.work.push(create("C"), NOW).unwrap();
    assert_eq!(rig.titles(), ["A", "B", "C"]);
    rig.make(Kind::Chapter, None, Some(a), "N");
    assert_eq!(rig.titles(), ["A", "N", "B", "C"]);
    // 動かすときも同じ
    let d = rig.make(Kind::Chapter, None, None, "D");
    rig.work.move_node(d, None, Some(a), NOW).unwrap();
    assert_eq!(rig.titles(), ["A", "D", "N", "B", "C"]);
}

#[test]
fn trashing_a_parent_gives_one_row_and_trashing_a_child_first_gives_two() {
    let mut rig = Rig::new();
    let chapter = rig.make(Kind::Chapter, None, None, "章");
    let episode = rig.make(Kind::Episode, Some(chapter), None, "話");
    let mut counts = Counts::default();
    rig.work.trash(chapter, NOW).unwrap();
    let rows = trash_rows(rig.state(), &mut counts);
    assert_eq!(rows.len(), 1);
    assert!(
        matches!(&rows[0], TrashRow::Node { node, title, .. } if *node == chapter && title == "章")
    );
    assert!(rig.rows().is_empty());
    assert_eq!(rig.work.restore(chapter, NOW), Ok(Restored::InPlace));

    rig.work.trash(episode, NOW).unwrap();
    rig.work.trash(chapter, NOW).unwrap();
    let rows = trash_rows(rig.state(), &mut counts);
    assert_eq!(rows.len(), 2);
    // 新しく入れたものが先。話は、親がゴミ箱にあるので戻す先が使えない
    assert!(
        matches!(&rows[0], TrashRow::Node { node, parent_title: None, parent_usable: true, .. } if *node == chapter)
    );
    assert!(
        matches!(&rows[1], TrashRow::Node { node, parent_title: Some(t), parent_usable: false, .. } if *node == episode && t == "章")
    );
    // Item は出さない
    assert!(rig.rows().is_empty());
}

#[test]
fn purge_needs_the_trash_and_removes_everything_below() {
    let mut rig = Rig::new();
    let chapter = rig.make(Kind::Chapter, None, None, "章");
    let made = rig
        .work
        .create(Kind::Episode, Some(chapter), None, "話", NOW)
        .unwrap();
    text(&mut rig, made.scene.unwrap(), "本文");
    let keep = rig.make(Kind::Scene, None, Some(chapter), "残る");
    text(&mut rig, keep, "残る本文");
    assert_eq!(rig.work.purge(chapter, NOW), Err(WriteError::NotTrashed));
    rig.work.trash(chapter, NOW).unwrap();
    rig.work.purge(chapter, NOW).unwrap();
    let state = rig.state();
    assert_eq!(state.nodes.len(), 1);
    assert!(state.nodes.contains_key(&keep));
    assert_eq!(state.body(body(keep)).len(), 1);
    assert!(trash_rows(state, &mut Counts::default()).is_empty());
    assert_eq!(rig.work.purge(chapter, NOW), Err(WriteError::Missing));
}

#[test]
fn text_in_the_trash_is_listed_restored_and_purged() {
    let mut rig = Rig::new();
    let scene = rig.make(Kind::Scene, None, None, "場面");
    let gone = NodeId(OpId {
        device: 9,
        seq: 9,
        index: 9,
    });
    let lost = |s: &str| Op::Insert {
        home: body(gone),
        order: Order::between(None, None, 9),
        content: Content::plain(s),
    };
    rig.work.push(lost("迷子の一"), NOW).unwrap();
    rig.work.push(lost("迷子の二 ず"), NOW).unwrap();
    assert_eq!(rig.state().loose.len(), 2);
    let mut counts = Counts::default();
    let rows = trash_rows(rig.state(), &mut counts);
    assert_eq!(rows.len(), 2);
    let TrashRow::Text {
        para,
        version,
        characters,
        home_usable,
        home_title,
        ..
    } = rows[0].clone()
    else {
        panic!("文章の行になる");
    };
    assert_eq!((characters, home_usable, home_title), (5, false, None));
    // 元の場面が無いので、置く所を渡して呼び直す
    let before = rig.state().clone();
    assert_eq!(
        rig.work.restore_text(para, version, None, NOW),
        Err(WriteError::NoHome)
    );
    assert_eq!(
        rig.work.restore_text(
            para,
            version,
            Some(Home {
                node: scene,
                part: Part::Synopsis
            }),
            NOW
        ),
        Err(WriteError::Misplaced)
    );
    assert_eq!(rig.work.view().unwrap(), &before);
    let back = rig
        .work
        .restore_text(para, version, Some(body(scene)), NOW)
        .unwrap();
    assert_eq!(rig.state().body(body(scene))[0].id, back);
    assert_eq!(rig.state().loose.len(), 1);
    let TrashRow::Text { para, version, .. } = trash_rows(rig.state(), &mut counts)[0].clone()
    else {
        panic!();
    };
    rig.work.purge_text(para, version, NOW).unwrap();
    assert!(rig.state().loose.is_empty());
    assert_eq!(
        rig.work.purge_text(para, version, NOW),
        Err(WriteError::Missing)
    );
}

#[test]
fn dropped_text_goes_back_to_its_scene_unless_it_is_locked() {
    let mut rig = Rig::new();
    let scene = rig.make(Kind::Scene, None, None, "場面");
    let first = text(&mut rig, scene, "元");
    let origin = rig
        .state()
        .paragraph(first)
        .unwrap()
        .main
        .as_ref()
        .unwrap()
        .version;
    let edit = |insert: &str| Op::Edit {
        para: first,
        from: origin,
        changes: vec![model::Change::Splice {
            at: 0,
            delete: 0,
            insert: insert.into(),
        }],
    };
    rig.work.push(edit("あ"), NOW).unwrap();
    rig.work.push(edit("い"), NOW).unwrap();
    let paragraph = rig.state().paragraph(first).unwrap().clone();
    assert_eq!(paragraph.variants().count(), 2, "ぶつかった");
    let keep = paragraph.main.as_ref().unwrap().version;
    let drop = paragraph.others[0].version;
    rig.work
        .push(
            Op::Resolve {
                para: first,
                keep: Some(keep),
                drop: vec![drop],
            },
            NOW,
        )
        .unwrap();
    let mut counts = Counts::default();
    let rows = trash_rows(rig.state(), &mut counts);
    let [
        TrashRow::Text {
            para,
            version,
            home_usable: true,
            home_title,
            ..
        },
    ] = &rows[..]
    else {
        panic!("文章が1件: {rows:?}");
    };
    assert_eq!(home_title.as_deref(), Some("場面"));
    rig.work.set_locked(scene, true, NOW).unwrap();
    let before = rig.state().clone();
    assert_eq!(
        rig.work.restore_text(*para, *version, None, NOW),
        Err(WriteError::Edit(sync::Error::Locked))
    );
    assert_eq!(rig.state(), &before);
    rig.work.set_locked(scene, false, NOW).unwrap();
    let back = rig.work.restore_text(*para, *version, None, NOW).unwrap();
    assert_eq!(rig.state().body(body(scene)).len(), 2);
    assert!(rig.state().paragraph(back).is_some());
    assert!(rig.state().loose.is_empty());
    // 場面がゴミ箱にあるあいだは、元へは戻せない
    let _ = (keep, drop);
}

#[test]
fn nothing_is_written_when_not_writing() {
    let mut rig = Rig::new();
    let chapter = rig.make(Kind::Chapter, None, None, "章");
    rig.work.trash(chapter, NOW).unwrap();
    rig.save();
    let mut reader = Work::new(Fake::default(), 3, NOW);
    reader.handle(opened(false, Some(&rig.file)), NOW);
    assert_eq!(reader.access(), Access::ReadOnly);
    let node = chapter;
    let para = ParaId(node.0);
    let w = &mut reader;
    assert_eq!(
        w.create(Kind::Chapter, None, None, "", NOW),
        Err(WriteError::NotWriting)
    );
    assert_eq!(
        w.move_node(node, None, None, NOW),
        Err(WriteError::NotWriting)
    );
    assert_eq!(w.set_title(node, "x", NOW), Err(WriteError::NotWriting));
    assert_eq!(w.set_locked(node, true, NOW), Err(WriteError::NotWriting));
    assert_eq!(w.trash(node, NOW), Err(WriteError::NotWriting));
    assert_eq!(w.restore(node, NOW), Err(WriteError::NotWriting));
    assert_eq!(w.purge(node, NOW), Err(WriteError::NotWriting));
    assert_eq!(w.purge_text(para, node.0, NOW), Err(WriteError::NotWriting));
    assert_eq!(
        w.restore_text(para, node.0, None, NOW),
        Err(WriteError::NotWriting)
    );
    assert!(w.is_saved());
}

#[test]
fn a_saved_tree_opens_the_same() {
    let mut rig = Rig::new();
    let chapter = rig.make(Kind::Chapter, None, None, "章");
    let made = rig
        .work
        .create(Kind::Episode, Some(chapter), None, "話", NOW)
        .unwrap();
    rig.make(Kind::Scene, Some(made.node), made.scene, "二場");
    let loose = rig.make(Kind::Chapter, None, Some(chapter), "捨てる");
    rig.work.trash(loose, NOW).unwrap();
    rig.work.set_locked(made.node, true, NOW).unwrap();
    rig.work.set_title(chapter, "改", NOW).unwrap();
    let again = rig.reopen();
    assert_eq!(tree_rows(again.view().unwrap()), rig.rows());
    let mut counts = Counts::default();
    assert_eq!(
        trash_rows(again.view().unwrap(), &mut counts),
        trash_rows(rig.state(), &mut counts)
    );
}

#[test]
fn counts_match_the_editor_and_recount_only_what_changed() {
    let mut rig = Rig::new();
    let chapter = rig.make(Kind::Chapter, None, None, "章");
    let scene = rig.make(Kind::Scene, Some(chapter), None, "場面");
    let para = text(&mut rig, scene, "あ い\nう　え");
    text(&mut rig, scene, "お");
    let mut counts = Counts::default();
    counts.update(rig.state());
    assert_eq!(counts.characters(scene), 5);
    assert_eq!(counts.characters(chapter), 5);
    assert_eq!(counts.recounted(), 2);
    counts.update(rig.state());
    assert_eq!(counts.recounted(), 0);
    let end = sync::Pos {
        para,
        byte: rig
            .state()
            .paragraph(para)
            .unwrap()
            .main
            .as_ref()
            .unwrap()
            .content
            .text
            .len(),
    };
    rig.work
        .replace(body(scene), end, end, "か き", NOW)
        .unwrap();
    counts.update(rig.state());
    assert_eq!(counts.recounted(), 1);
    assert_eq!(counts.characters(chapter), 7);
    // ゴミ箱に入れた節は、上の字数に入らず、ゴミ箱の行には出る
    rig.work.trash(scene, NOW).unwrap();
    counts.update(rig.state());
    assert_eq!(counts.characters(chapter), 0);
    let rows = trash_rows(rig.state(), &mut counts);
    assert!(matches!(rows[0], TrashRow::Node { characters: 7, .. }));
}

#[test]
fn counts_stay_right_while_typing() {
    let mut rig = Rig::new();
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let chapter = rig.make(Kind::Chapter, None, None, "章");
    let scenes = [(); 2].map(|()| rig.make(Kind::Scene, Some(chapter), None, "場面"));
    for scene in scenes {
        for _ in 0..3 {
            text(&mut rig, scene, "初め の文");
        }
    }
    let mut counts = Counts::default();
    let (mut joined, mut at) = (0, (scenes[0], 0));
    for step in 0..3000 {
        // 同じ段落に続けて打つと、1つの変更にまとまる
        if random.next(6) == 0 {
            at = (scenes[random.next(2)], random.next(3));
        }
        let shown = |rig: &Rig| {
            let paragraph = rig.state().body(body(at.0))[at.1].clone();
            let main = paragraph.main.clone().unwrap();
            (paragraph.id, main.version, main.content.text.clone())
        };
        let (para, version, before) = shown(&rig);
        let edges: Vec<usize> = before.char_indices().map(|(byte, _)| byte).collect();
        let end = before.len();
        let start = match random.next(4) {
            // 終わりの字を消す
            0 => edges.last().copied().unwrap_or(0),
            _ => end,
        };
        let typed = ["", "あ", "か き", "　"][random.next(4)];
        let pos = |byte| sync::Pos { para, byte };
        rig.work
            .replace(body(at.0), pos(start), pos(end), typed, NOW)
            .unwrap();
        let (_, now, after) = shown(&rig);
        joined += usize::from(now == version && after != before);
        if random.next(40) == 0 {
            rig.save();
        }
        counts.update(rig.state());
        assert!(
            counts.recounted() <= if step == 0 { 6 } else { 1 },
            "変えた段落だけ数え直す（{step} 番目）"
        );
        let mut fresh = Counts::default();
        fresh.update(rig.state());
        for node in [chapter, scenes[0], scenes[1]] {
            assert_eq!(
                counts.characters(node),
                fresh.characters(node),
                "{step} 番目"
            );
        }
    }
    assert!(joined > 500, "1つにまとまった書き換えが十分ある: {joined}");
}

#[test]
fn recounting_after_one_paragraph_changes_is_quick() {
    let mut rig = Rig::new();
    let scene = rig.make(Kind::Scene, None, None, "長編");
    let line: String = "あ".repeat(200);
    let first = text(&mut rig, scene, &line);
    for _ in 1..1000 {
        text(&mut rig, scene, &line);
    }
    let mut counts = Counts::default();
    let start = Instant::now();
    counts.update(rig.state());
    let all = start.elapsed();
    assert_eq!(counts.characters(scene), 200_000);
    let end = sync::Pos {
        para: first,
        byte: line.len(),
    };
    rig.work.replace(body(scene), end, end, "い", NOW).unwrap();
    let start = Instant::now();
    counts.update(rig.state());
    let again = start.elapsed();
    assert_eq!(counts.recounted(), 1);
    eprintln!(
        "字数: {}字を初めて数える {all:?}、1段落を変えたあとの数え直し {again:?}",
        counts.characters(scene)
    );
}

/// 試験用の乱数。
struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % below.max(1)
    }
}

#[test]
fn random_operations_keep_the_tree_whole() {
    let mut rig = Rig::new();
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    // 完全に消していない節に書いた文字
    let mut written: Vec<(NodeId, String)> = Vec::new();
    let mut done = 0;
    for step in 0..4000 {
        let ids: Vec<NodeId> = rig.state().nodes.keys().copied().collect();
        let pick = |random: &mut Random| ids.get(random.next(ids.len())).copied();
        let maybe = |random: &mut Random| {
            if random.next(4) == 0 {
                None
            } else {
                pick(random)
            }
        };
        let before = rig.state().clone();
        let result: Result<(), WriteError> = match random.next(10) {
            0 | 1 => {
                let kind = [Kind::Chapter, Kind::Episode, Kind::Scene][random.next(3)].clone();
                let parent = maybe(&mut random);
                let after = if random.next(2) == 0 {
                    None
                } else {
                    maybe(&mut random)
                };
                let created = rig
                    .work
                    .create(kind, parent, after, &format!("節{step}"), NOW);
                created.map(|_| ())
            }
            2 | 3 => {
                let (node, parent, after) =
                    (pick(&mut random), maybe(&mut random), maybe(&mut random));
                node.map_or(Ok(()), |node| rig.work.move_node(node, parent, after, NOW))
            }
            4 => pick(&mut random)
                .map_or(Ok(()), |n| rig.work.set_title(n, &format!("名{step}"), NOW)),
            5 => {
                let locked = random.next(2) == 0;
                pick(&mut random).map_or(Ok(()), |n| rig.work.set_locked(n, locked, NOW))
            }
            6 | 7 => pick(&mut random).map_or(Ok(()), |n| rig.work.trash(n, NOW)),
            8 => {
                let node = pick(&mut random);
                if random.next(3) == 0 {
                    node.map_or(Ok(()), |n| rig.work.purge(n, NOW))
                } else {
                    node.map_or(Ok(()), |n| rig.work.restore(n, NOW).map(|_| ()))
                }
            }
            _ => {
                let scenes: Vec<_> = ids
                    .iter()
                    .filter(|id| rig.state().nodes[id].kind == Kind::Scene)
                    .copied()
                    .collect();
                scenes
                    .get(random.next(scenes.len()))
                    .map_or(Ok(()), |scene| {
                        let line = format!("文{step}");
                        let appended = rig.work.append_paragraph(
                            body(*scene),
                            Content::plain(line.clone()),
                            NOW,
                        );
                        if appended.is_ok() {
                            written.push((*scene, line));
                        }
                        appended.map(|_| ())
                    })
            }
        };
        done += usize::from(result.is_ok());
        if result.is_err() {
            assert_eq!(
                rig.state(),
                &before,
                "失敗したら何も書かない（{step} 番目）"
            );
        }
        // 完全に消した節の下の文字を、覚えから外す
        let alive: std::collections::HashSet<_> = rig.state().nodes.keys().copied().collect();
        written.retain(|(node, _)| alive.contains(node));
        if step % 200 == 0 {
            check(&rig, &written);
        }
    }
    assert!(done > 1500, "成功する操作が十分ある: {done}");
    check(&rig, &written);
    // 開き直しても同じ木
    let again = rig.reopen();
    assert_eq!(tree_rows(again.view().unwrap()), rig.rows());
}

fn check(rig: &Rig, written: &[(NodeId, String)]) {
    let state = rig.state();
    assert!(!State::has_cycle(&state.nodes), "輪が無い");
    let shown: std::collections::HashSet<_> = rig.rows().iter().map(|r| r.node).collect();
    let mut counts = Counts::default();
    let listed: std::collections::HashSet<_> = trash_rows(state, &mut counts)
        .into_iter()
        .filter_map(|row| match row {
            TrashRow::Node { node, .. } => Some(node),
            TrashRow::Text { .. } => None,
        })
        .collect();
    for (id, node) in &state.nodes {
        let hidden = state.is_trashed(*id);
        assert_ne!(shown.contains(id), hidden, "木かゴミ箱のどちらかにある");
        assert_eq!(listed.contains(id), node.trashed.is_some());
        if let Some(parent) = node.parent {
            assert!(state.nodes.contains_key(&parent), "親がある");
        }
    }
    for (node, line) in written {
        let found = state
            .body(body(*node))
            .iter()
            .any(|p| p.variants().any(|v| v.content.text == *line));
        let aside = state.loose.values().any(|l| l.content.text == *line);
        assert!(found || aside, "{line} が残っている");
    }
}
