//! 目次の行の作り方と、作品を開くときの場面の決め方。

use std::time::Duration;

use app::{
    Add, Banner, Counts, Event, Insert, Landing, Storage, TocLine, Work, banner, drop_place,
    edge_scroll, fill, insert_place, longest, opening_scene, toc_lines, tree_rows,
};
use model::{Kind, NodeId};
use sync::Save;
use sync::Stored;

struct Fake;

impl Storage for Fake {
    fn save(&mut self, _: Save) {}
    fn release(&mut self) {}
    fn refuse(&mut self) {}
    fn take_over(&mut self) {}
    fn read(&mut self) {}
    fn close(&mut self) {}
}

const NOW: Duration = Duration::ZERO;

fn fresh() -> Work<Fake> {
    let mut work = Work::new(Fake, 1, NOW);
    let stored: Option<Stored> = None;
    work.handle(
        Event::Opened {
            writable: true,
            stored,
            at: 0,
        },
        NOW,
    );
    work
}

fn make(
    work: &mut Work<Fake>,
    kind: Kind,
    parent: Option<NodeId>,
    after: Option<NodeId>,
    title: &str,
) -> app::Created {
    work.create(kind, parent, after, title, NOW).unwrap()
}

fn lines(work: &Work<Fake>) -> Vec<TocLine> {
    let state = work.view().unwrap();
    let mut counts = Counts::default();
    counts.update(state);
    toc_lines(&tree_rows(state), &counts)
}

/// 行を「種類:題名」で見る。場面は番号と字下げも付ける。
fn shape(lines: &[TocLine]) -> Vec<String> {
    lines
        .iter()
        .map(|line| match line {
            TocLine::Chapter { title, .. } => format!("章:{title}"),
            TocLine::Outside => "外".to_owned(),
            TocLine::Episode { title, first, .. } => {
                format!("話:{title}{}", if first.is_some() { "" } else { "(空)" })
            }
            TocLine::Scene {
                title,
                ordinal,
                indent,
                ..
            } => format!(
                "場面:{title}:{}:{}",
                ordinal.unwrap_or(0),
                if *indent { "下" } else { "上" }
            ),
        })
        .collect()
}

#[test]
fn an_empty_work_has_no_lines() {
    assert!(lines(&fresh()).is_empty());
}

#[test]
fn a_bare_episode_is_one_line_with_its_scene() {
    let mut work = fresh();
    let made = make(&mut work, Kind::Episode, None, None, "一話");
    let found = lines(&work);
    assert_eq!(shape(&found), ["場面:一話:0:上"]);
    let TocLine::Scene { node, scene, .. } = &found[0] else {
        panic!("場面の行ではない");
    };
    assert_eq!((*node, Some(*scene)), (made.node, made.scene));
    assert_eq!(found[0].target(), made.scene);
}

#[test]
fn an_episode_with_three_scenes_numbers_them() {
    let mut work = fresh();
    let ep = make(&mut work, Kind::Episode, None, None, "話").node;
    let s1 = tree_rows(work.view().unwrap())[1].node;
    let s2 = make(&mut work, Kind::Scene, Some(ep), Some(s1), "").node;
    make(&mut work, Kind::Scene, Some(ep), Some(s2), "");
    let found = lines(&work);
    assert_eq!(
        shape(&found),
        ["話:話", "場面::1:下", "場面::2:下", "場面::3:下"]
    );
    assert_eq!(found[0].target(), Some(s1));
}

#[test]
fn a_one_scene_episode_with_a_titled_scene_is_not_bare() {
    let mut work = fresh();
    let ep = make(&mut work, Kind::Episode, None, None, "話").node;
    let scene = tree_rows(work.view().unwrap())[1].node;
    work.set_title(scene, "夜", NOW).unwrap();
    assert_eq!(shape(&lines(&work)), ["話:話", "場面:夜:1:下"], "話 {ep:?}");
}

#[test]
fn chapters_episodes_and_scenes_mix() {
    let mut work = fresh();
    let c1 = make(&mut work, Kind::Chapter, None, None, "一章").node;
    let e1 = make(&mut work, Kind::Episode, Some(c1), None, "甲").node;
    let c2 = make(&mut work, Kind::Chapter, None, Some(c1), "二章").node;
    make(&mut work, Kind::Episode, Some(c2), None, "乙");
    let found = lines(&work);
    assert_eq!(
        shape(&found),
        ["章:一章", "場面:甲:0:上", "章:二章", "場面:乙:0:上"]
    );
    let _ = e1;
}

#[test]
fn episodes_after_the_chapters_get_one_outside_heading() {
    let mut work = fresh();
    let c = make(&mut work, Kind::Chapter, None, None, "章").node;
    let e = make(&mut work, Kind::Episode, None, Some(c), "外の話").node;
    make(&mut work, Kind::Episode, None, Some(e), "外の話2");
    assert_eq!(
        shape(&lines(&work)),
        ["章:章", "外", "場面:外の話:0:上", "場面:外の話2:0:上"]
    );
}

#[test]
fn episodes_before_any_chapter_have_no_outside_heading() {
    let mut work = fresh();
    let e = make(&mut work, Kind::Episode, None, None, "先").node;
    make(&mut work, Kind::Chapter, None, Some(e), "章");
    assert_eq!(shape(&lines(&work)), ["場面:先:0:上", "章:章"]);
}

#[test]
fn a_trashed_chapter_shows_nothing_below_it() {
    let mut work = fresh();
    let c = make(&mut work, Kind::Chapter, None, None, "章").node;
    make(&mut work, Kind::Episode, Some(c), None, "中");
    let keep = make(&mut work, Kind::Episode, None, Some(c), "残").node;
    work.trash(c, NOW).unwrap();
    assert_eq!(shape(&lines(&work)), ["場面:残:0:上"]);
    let _ = keep;
}

#[test]
fn an_episode_whose_scenes_are_all_trashed_has_no_target() {
    let mut work = fresh();
    let ep = make(&mut work, Kind::Episode, None, None, "話").node;
    let scene = tree_rows(work.view().unwrap())[1].node;
    let other = make(&mut work, Kind::Scene, Some(ep), Some(scene), "").node;
    work.trash(scene, NOW).unwrap();
    work.trash(other, NOW).unwrap();
    let found = lines(&work);
    assert_eq!(shape(&found), ["話:話(空)"]);
    assert_eq!(found[0].target(), None);
}

#[test]
fn a_scene_outside_any_episode_is_not_indented() {
    let mut work = fresh();
    make(&mut work, Kind::Scene, None, None, "ぽつん");
    assert_eq!(shape(&lines(&work)), ["場面:ぽつん:0:上"]);
}

#[test]
fn fill_runs_from_a_floor_to_one() {
    assert_eq!(fill(0, 0), 0.15);
    assert_eq!(fill(0, 100), 0.15);
    assert!((fill(100, 100) - 1.0).abs() < 1e-6);
    assert!((fill(50, 100) - 0.575).abs() < 1e-6);
    assert_eq!(longest(&[]), 0);
}

#[test]
fn opening_uses_the_remembered_scene() {
    let mut work = fresh();
    let ep = make(&mut work, Kind::Episode, None, None, "話").node;
    let first = tree_rows(work.view().unwrap())[1].node;
    let second = make(&mut work, Kind::Scene, Some(ep), Some(first), "").node;
    let state = work.view().unwrap();
    assert_eq!(opening_scene(state, Some(second)), Some(second));
    assert_eq!(opening_scene(state, None), Some(first));
    assert_eq!(
        opening_scene(state, Some(ep)),
        Some(first),
        "場面でない節は使わない"
    );
}

#[test]
fn opening_skips_a_remembered_scene_in_the_trash() {
    // #243 の1つ目：覚えた場面が、ゴミ箱の章の中にある
    let mut work = fresh();
    let c = make(&mut work, Kind::Chapter, None, None, "章").node;
    let inner = make(&mut work, Kind::Episode, Some(c), None, "中").node;
    let other = make(&mut work, Kind::Episode, None, Some(c), "外").node;
    let inner_scene = tree_rows(work.view().unwrap())
        .into_iter()
        .find(|row| row.depth == 2)
        .unwrap()
        .node;
    let _ = inner;
    work.trash(c, NOW).unwrap();
    let state = work.view().unwrap();
    let outer_scene = tree_rows(state)[1].node;
    assert_eq!(opening_scene(state, Some(inner_scene)), Some(outer_scene));
    let _ = other;
}

#[test]
fn opening_without_memory_takes_the_first_scene_in_reading_order() {
    // #243 の2つ目：章の下の場面と、上にある場面が混ざる。読む順で最初（章の下）
    let mut work = fresh();
    let top = make(&mut work, Kind::Episode, None, None, "上").node;
    let c = make(&mut work, Kind::Chapter, None, None, "章").node;
    let inner = make(&mut work, Kind::Episode, Some(c), None, "中").node;
    let _ = top;
    let state = work.view().unwrap();
    let rows = tree_rows(state);
    let first_in_reading_order = rows
        .iter()
        .find(|row| row.kind == Kind::Scene)
        .unwrap()
        .node;
    assert_eq!(opening_scene(state, None), Some(first_in_reading_order));
    // 章が先頭（章が上）なので、その下の話の場面
    let inner_scene = rows.iter().find(|row| row.depth == 2).unwrap().node;
    assert_eq!(first_in_reading_order, inner_scene);
    let _ = inner;
}

#[test]
fn opening_a_work_without_scenes_gives_nothing() {
    let mut work = fresh();
    make(&mut work, Kind::Chapter, None, None, "章");
    assert_eq!(opening_scene(work.view().unwrap(), None), None);
    assert_eq!(opening_scene(fresh().view().unwrap(), None), None);
}

#[test]
fn counts_are_shown_on_scene_lines_only() {
    let mut work = fresh();
    make(&mut work, Kind::Episode, None, None, "話");
    let found = lines(&work);
    assert_eq!(found[0].characters(), Some(0));
    assert_eq!(longest(&found), 0);
}

// --- 端末に残す位置 ---

mod spots {
    use app::{SEATS, Seat, Spots};
    use model::{NodeId, OpId, ParaId, Pos};

    fn id(seq: u32) -> OpId {
        OpId {
            device: 3,
            seq,
            index: 1,
        }
    }

    fn seat(seq: u32) -> Seat {
        let at = |byte| Pos {
            para: ParaId(id(seq)),
            byte,
        };
        Seat {
            anchor: at(1),
            head: at(4),
            top: (ParaId(id(seq + 1)), 12.5),
        }
    }

    #[test]
    fn what_is_written_is_read_back() {
        let mut spots = Spots::default();
        spots.set_last(NodeId(id(7)));
        spots.remember(NodeId(id(7)), seat(10));
        spots.remember(NodeId(id(8)), seat(20));
        let again = Spots::parse(&spots.text());
        assert_eq!(again, spots);
        assert_eq!(again.last(), Some(NodeId(id(7))));
        assert_eq!(again.seat(NodeId(id(8))), Some(seat(20)));
    }

    #[test]
    fn broken_text_means_nothing_is_remembered() {
        for text in [
            "",
            "ほげ",
            "last x.y",
            "seat 1.2.3",
            "seat a b c d e f g\n\0",
        ] {
            assert_eq!(Spots::parse(text), Spots::default(), "{text:?}");
        }
        // 壊れた行だけを捨てる
        let good = Spots::parse("seat 3.7.1 3.7.1 0 3.7.1 2 3.8.1 NaN\nlast 3.9.1");
        assert_eq!(good.last(), Some(NodeId(id(9))));
        assert_eq!(good.seat(NodeId(id(7))), None);
    }

    #[test]
    fn the_oldest_scenes_are_dropped_after_two_hundred() {
        let mut spots = Spots::default();
        for seq in 0..(SEATS as u32 + 5) {
            spots.remember(NodeId(id(seq)), seat(seq));
        }
        assert_eq!(spots.seat(NodeId(id(0))), None);
        assert_eq!(spots.seat(NodeId(id(4))), None);
        assert!(spots.seat(NodeId(id(5))).is_some());
        // 開き直した場面は新しい側に移り、捨てられない
        spots.remember(NodeId(id(5)), seat(5));
        spots.remember(NodeId(id(999)), seat(999));
        assert!(spots.seat(NodeId(id(5))).is_some());
        assert_eq!(spots.seat(NodeId(id(6))), None);
    }
}

#[test]
fn empty_titles_get_a_name_by_kind_and_number() {
    let mut work = fresh();
    let c = make(&mut work, Kind::Chapter, None, None, "").node;
    let ep = make(&mut work, Kind::Episode, Some(c), None, "").node;
    let first = tree_rows(work.view().unwrap())[2].node;
    make(&mut work, Kind::Scene, Some(ep), Some(first), "");
    let after = make(&mut work, Kind::Episode, None, Some(c), "").node;
    make(&mut work, Kind::Scene, None, Some(after), "");
    let labels: Vec<_> = lines(&work).iter().map(TocLine::label).collect();
    assert_eq!(
        labels,
        [
            "無題の章",
            "無題の話",
            "場面 1",
            "場面 2",
            "章に入っていない話",
            "無題の話",
            "無題の場面"
        ]
    );
}

#[test]
fn a_seeded_tree_has_the_shape_and_counts_it_was_given() {
    use app::TreeSeed;
    let scene = |title: &str, chars| TreeSeed {
        kind: Kind::Scene,
        title: title.to_owned(),
        chars,
        children: Vec::new(),
    };
    let tree = [
        TreeSeed {
            kind: Kind::Chapter,
            title: "章".to_owned(),
            chars: 0,
            children: vec![TreeSeed {
                kind: Kind::Episode,
                title: "話".to_owned(),
                chars: 0,
                children: vec![scene("甲", 5), scene("乙", 7)],
            }],
        },
        TreeSeed {
            kind: Kind::Episode,
            title: "ひとつ".to_owned(),
            chars: 3,
            children: Vec::new(),
        },
    ];
    let mut work = fresh();
    work.seed_tree(&tree, NOW).unwrap();
    let found = lines(&work);
    assert_eq!(
        shape(&found),
        [
            "章:章",
            "話:話",
            "場面:甲:1:下",
            "場面:乙:2:下",
            "外",
            "場面:ひとつ:0:上"
        ]
    );
    let counts: Vec<_> = found.iter().filter_map(TocLine::characters).collect();
    assert_eq!(counts, [5, 7, 3]);
}

fn place(work: &Work<Fake>, current: Option<NodeId>, add: Add) -> Insert {
    insert_place(work.view().unwrap(), current, add)
}

fn at(kind: Kind, parent: Option<NodeId>, after: Option<NodeId>) -> Insert {
    Insert {
        kind,
        parent,
        after,
    }
}

/// 章 > 話（場面 2つ）と、章の外の話。
fn built() -> (Work<Fake>, NodeId, NodeId, NodeId, NodeId, NodeId) {
    let mut work = fresh();
    let chapter = make(&mut work, Kind::Chapter, None, None, "章").node;
    let episode = make(&mut work, Kind::Episode, Some(chapter), None, "話");
    let first = episode.scene.unwrap();
    let second = make(
        &mut work,
        Kind::Scene,
        Some(episode.node),
        Some(first),
        "二",
    )
    .node;
    let outside = make(&mut work, Kind::Episode, None, Some(chapter), "外");
    (work, chapter, episode.node, first, second, outside.node)
}

#[test]
fn adding_in_an_episode_follows_the_current_scene() {
    let (work, chapter, episode, first, _, _) = built();
    let found = place(&work, Some(first), Add::Scene);
    assert_eq!(found, at(Kind::Scene, Some(episode), Some(first)));
    let found = place(&work, Some(first), Add::Episode);
    assert_eq!(found, at(Kind::Episode, Some(chapter), Some(episode)));
    let found = place(&work, Some(first), Add::Chapter);
    assert_eq!(found, at(Kind::Chapter, None, Some(chapter)));
}

#[test]
fn adding_after_a_bare_episode_scene_puts_a_second_scene_in_it() {
    let mut work = fresh();
    let episode = make(&mut work, Kind::Episode, None, None, "");
    let scene = episode.scene.unwrap();
    let found = place(&work, Some(scene), Add::Scene);
    assert_eq!(found, at(Kind::Scene, Some(episode.node), Some(scene)));
}

#[test]
fn a_top_level_scene_gets_siblings_at_the_top() {
    let mut work = fresh();
    let scene = make(&mut work, Kind::Scene, None, None, "").node;
    assert_eq!(
        place(&work, Some(scene), Add::Scene),
        at(Kind::Scene, None, Some(scene))
    );
    assert_eq!(
        place(&work, Some(scene), Add::Episode),
        at(Kind::Episode, None, Some(scene))
    );
}

#[test]
fn a_chapter_is_added_after_the_chapter_of_the_current_scene() {
    let (work, _, _, _, _, outside) = built();
    // 章の外の話の場面では、上に章が無いので、いちばん上の最後
    let scene = work.view().unwrap().nodes.iter().find_map(|(id, node)| {
        (node.parent == Some(outside) && node.kind == Kind::Scene).then_some(*id)
    });
    assert_eq!(
        place(&work, scene, Add::Chapter),
        at(Kind::Chapter, None, Some(outside))
    );
}

#[test]
fn a_work_without_chapters_gets_a_chapter_at_the_end() {
    let mut work = fresh();
    let one = make(&mut work, Kind::Episode, None, None, "一");
    let last = make(&mut work, Kind::Episode, None, Some(one.node), "二");
    assert_eq!(
        place(&work, last.scene, Add::Chapter),
        at(Kind::Chapter, None, Some(last.node))
    );
}

#[test]
fn trashed_nodes_are_never_the_previous_one() {
    let (mut work, _, _, _, _, outside) = built();
    work.trash(outside, NOW).unwrap();
    let top = tree_rows(work.view().unwrap())
        .iter()
        .rfind(|row| row.depth == 0)
        .map(|row| row.node);
    assert_ne!(top, Some(outside));
    assert_eq!(
        place(&work, None, Add::Episode),
        at(Kind::Episode, None, top)
    );
}

#[test]
fn without_a_current_scene_episodes_go_last_and_scenes_become_episodes() {
    let (mut work, chapter, _, first, _, outside) = built();
    for add in [Add::Episode, Add::Scene] {
        assert_eq!(
            place(&work, None, add),
            at(Kind::Episode, None, Some(outside))
        );
    }
    assert_eq!(
        place(&work, None, Add::Chapter),
        at(Kind::Chapter, None, Some(outside))
    );
    // 今の場面がゴミ箱の中にあるときも、無いときと同じ
    work.trash(chapter, NOW).unwrap();
    assert_eq!(
        place(&work, Some(first), Add::Scene),
        at(Kind::Episode, None, Some(outside))
    );
}

#[test]
fn a_scene_added_after_a_trashed_neighbour_stays_before_it_when_restored() {
    let (mut work, _, episode, first, second, _) = built();
    work.trash(second, NOW).unwrap();
    let found = place(&work, Some(first), Add::Scene);
    assert_eq!(found, at(Kind::Scene, Some(episode), Some(first)));
    let made = work
        .create(found.kind, found.parent, found.after, "", NOW)
        .unwrap();
    work.restore(second, NOW).unwrap();
    let order: Vec<_> = tree_rows(work.view().unwrap())
        .iter()
        .map(|row| row.node)
        .collect();
    let index = |node| order.iter().position(|n| *n == node).unwrap();
    assert!(index(first) < index(made.node) && index(made.node) < index(second));
}

#[test]
fn rename_target_is_the_node_and_its_own_title() {
    let mut work = fresh();
    let chapter = make(&mut work, Kind::Chapter, None, None, "序章");
    let episode = make(&mut work, Kind::Episode, Some(chapter.node), None, "");
    make(&mut work, Kind::Scene, Some(episode.node), None, "朝");
    make(&mut work, Kind::Scene, Some(episode.node), None, "夕");
    let found = lines(&work);
    let targets: Vec<_> = found.iter().map(TocLine::rename_target).collect();
    assert!(targets.iter().all(Option::is_some));
    assert_eq!(targets[0], Some((chapter.node, "序章")));
    assert!(targets.iter().flatten().any(|(_, title)| *title == "夕"));
    assert_eq!(TocLine::Outside.rename_target(), None);
}

// --- 並べ替え ---

fn dest(parent: Option<NodeId>, after: Option<NodeId>) -> app::Dest {
    app::Dest { parent, after }
}

fn moves_of(work: &Work<Fake>, node: NodeId) -> app::Moves {
    app::moves(work.view().unwrap(), node)
}

fn order(work: &Work<Fake>) -> Vec<String> {
    tree_rows(work.view().unwrap())
        .iter()
        .filter(|row| row.kind != Kind::Scene || !row.title.is_empty())
        .map(|row| format!("{}{}", "-".repeat(row.depth), row.title))
        .collect()
}

/// 上のほうの話 3つ（あ・い・う）。
fn three() -> (Work<Fake>, NodeId, NodeId, NodeId) {
    let mut work = fresh();
    let a = make(&mut work, Kind::Episode, None, None, "あ").node;
    let b = make(&mut work, Kind::Episode, None, Some(a), "い").node;
    let c = make(&mut work, Kind::Episode, None, Some(b), "う").node;
    (work, a, b, c)
}

#[test]
fn the_first_has_no_up_and_the_last_has_no_down() {
    let (work, a, b, c) = three();
    let first = moves_of(&work, a);
    assert_eq!((first.up, first.down), (None, Some(dest(None, Some(b)))));
    let middle = moves_of(&work, b);
    assert_eq!(middle.up, Some(dest(None, None)));
    assert_eq!(middle.down, Some(dest(None, Some(c))));
    let last = moves_of(&work, c);
    assert_eq!((last.up, last.down), (Some(dest(None, Some(a))), None));
}

#[test]
fn trashed_brothers_are_skipped() {
    let (mut work, a, b, c) = three();
    work.trash(b, NOW).unwrap();
    assert_eq!(moves_of(&work, c).up, Some(dest(None, None)));
    assert_eq!(moves_of(&work, a).down, Some(dest(None, Some(c))));
    work.move_node(c, None, None, NOW).unwrap();
    assert_eq!(order(&work), ["う", "あ"]);
}

#[test]
fn a_bare_episode_moves_as_an_episode() {
    let mut work = fresh();
    let chapter = make(&mut work, Kind::Chapter, None, None, "章").node;
    let bare = make(&mut work, Kind::Episode, None, Some(chapter), "").node;
    let found = moves_of(&work, bare);
    assert_eq!(found.up, Some(dest(None, None)));
    let labels: Vec<_> = found.targets.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["章"]);
}

#[test]
fn a_chapter_has_no_targets() {
    let (work, chapter, ..) = built();
    assert!(moves_of(&work, chapter).targets.is_empty());
}

#[test]
fn an_episode_in_a_chapter_can_go_to_the_top() {
    let (work, chapter, episode, _, _, outside) = built();
    let found = moves_of(&work, episode);
    let labels: Vec<_> = found.targets.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["章に入っていない所"]);
    assert_eq!(found.targets[0].dest, dest(None, Some(outside)));
    // 外の話は、今の親が無いので、全部の章が行き先
    let found = moves_of(&work, outside);
    let labels: Vec<_> = found.targets.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["章"]);
    assert_eq!(found.targets[0].dest.parent, Some(chapter));
}

#[test]
fn a_scene_targets_every_episode_but_its_own() {
    let (work, chapter, episode, first, _, outside) = built();
    let found = moves_of(&work, first);
    assert_eq!(found.targets.len(), 1);
    assert_eq!(found.targets[0].label, "外");
    assert_eq!(
        found.targets[0].group.as_deref(),
        Some("章に入っていない話")
    );
    assert_eq!(found.targets[0].dest.parent, Some(outside));
    let _ = (chapter, episode);
}

#[test]
fn the_target_goes_after_the_last_live_child() {
    let (mut work, _, episode, first, second, outside) = built();
    let extra = make(&mut work, Kind::Scene, Some(outside), None, "末").node;
    work.trash(extra, NOW).unwrap();
    let found = moves_of(&work, first);
    let target = found.targets.iter().find(|t| t.label == "外").unwrap();
    // 外の話の最後の子はゴミ箱。その前の子（話と一緒に作った場面）の後ろ
    let own = work
        .view()
        .unwrap()
        .nodes
        .iter()
        .find(|(id, n)| n.parent == Some(outside) && **id != extra);
    assert_eq!(target.dest.after, own.map(|(id, _)| *id));
    let _ = (episode, second);
}

#[test]
fn applying_a_place_reorders_the_rows() {
    let (mut work, a, b, c) = three();
    let down = moves_of(&work, a).down.unwrap();
    work.move_node(a, down.parent, down.after, NOW).unwrap();
    assert_eq!(order(&work), ["い", "あ", "う"]);
    let up = moves_of(&work, c).up.unwrap();
    work.move_node(c, up.parent, up.after, NOW).unwrap();
    assert_eq!(order(&work), ["い", "う", "あ"]);
    let _ = b;
}

// --- つかんで動かす（#468、設計は #220 の子の案 D） ---

/// 並べ替えの試験用の木。行の番号は次のとおり。
///
/// ```text
///  0 章 一
///  1 話 甲（場面2つ）      2 場面 甲1   3 場面 甲2
///  4 話 乙（場面1つで題名なし。1行だけ）
///  5 章 二
///  6 話 丙（場面2つ）      7 場面 丙1   8 場面 丙2
///  9 章に入っていない話の見出し
/// 10 話 丁（1行だけ）
/// 11 場面 戊（話に入っていない、いちばん上の場面）
/// ```
struct Tree {
    work: Work<Fake>,
    chapter_one: NodeId,
    kou: NodeId,
    otsu: NodeId,
    chapter_two: NodeId,
    hei: NodeId,
    hei_one: NodeId,
    hei_two: NodeId,
    tei: NodeId,
    bo: NodeId,
}

fn tree() -> Tree {
    let mut work = fresh();
    let chapter_one = make(&mut work, Kind::Chapter, None, None, "一").node;
    let kou = make(&mut work, Kind::Episode, Some(chapter_one), None, "甲");
    let kou_one = kou.scene.unwrap();
    work.set_title(kou_one, "甲1", NOW).unwrap();
    make(&mut work, Kind::Scene, Some(kou.node), Some(kou_one), "甲2");
    let otsu = make(
        &mut work,
        Kind::Episode,
        Some(chapter_one),
        Some(kou.node),
        "乙",
    )
    .node;
    let chapter_two = make(&mut work, Kind::Chapter, None, Some(chapter_one), "二").node;
    let hei = make(&mut work, Kind::Episode, Some(chapter_two), None, "丙");
    let hei_one = hei.scene.unwrap();
    work.set_title(hei_one, "丙1", NOW).unwrap();
    let hei_two = make(&mut work, Kind::Scene, Some(hei.node), Some(hei_one), "丙2").node;
    let tei = make(&mut work, Kind::Episode, None, Some(chapter_two), "丁").node;
    let bo = make(&mut work, Kind::Scene, None, Some(tei), "戊").node;
    Tree {
        work,
        chapter_one,
        kou: kou.node,
        otsu,
        chapter_two,
        hei: hei.node,
        hei_one,
        hei_two,
        tei,
        bo,
    }
}

#[test]
fn the_dragging_tree_has_the_lines_the_tests_assume() {
    let tree = tree();
    assert_eq!(
        shape(&lines(&tree.work)),
        [
            "章:一",
            "話:甲",
            "場面:甲1:1:下",
            "場面:甲2:2:下",
            "場面:乙:0:上",
            "章:二",
            "話:丙",
            "場面:丙1:1:下",
            "場面:丙2:2:下",
            "外",
            "場面:丁:0:上",
            "場面:戊:0:上",
        ]
    );
}

/// 動かす節を、その行の `node` で決めて、`gap`（行と行の間。0 はいちばん上、行の数はいちばん下）に置く所を決める。
fn drop_at(tree: &Tree, dragged: NodeId, gap: usize) -> Option<Landing> {
    drop_place(&lines(&tree.work), dragged, gap)
}

/// 置く所を、親・すぐ前・線を出す行の間・字下げで見る。
fn put(found: Option<Landing>) -> (Option<NodeId>, Option<NodeId>, usize, usize, bool) {
    let found = found.expect("置ける所");
    (
        found.parent,
        found.after,
        found.line,
        found.depth,
        found.stays,
    )
}

#[test]
fn a_scene_goes_between_the_scenes_of_an_episode() {
    let tree = tree();
    // 丙1 を、甲1 と 甲2 の間へ。親は話の甲、すぐ前は甲1（行 2 の場面）
    let TocLine::Scene { scene: kou_one, .. } = lines(&tree.work)[2].clone() else {
        panic!("場面の行");
    };
    assert_eq!(
        put(drop_at(&tree, tree.hei_one, 3)),
        (Some(tree.kou), Some(kou_one), 3, 1, false)
    );
}

#[test]
fn a_scene_goes_first_under_an_episode_heading() {
    let tree = tree();
    assert_eq!(
        put(drop_at(&tree, tree.hei_one, 2)),
        (Some(tree.kou), None, 2, 1, false)
    );
}

#[test]
fn a_scene_dropped_below_a_one_line_episode_joins_that_episode() {
    let tree = tree();
    // 乙は場面1つで題名なしの話（1行）。その下に置くと、乙の2つ目の場面になる
    let otsu_scene = tree
        .work
        .view()
        .unwrap()
        .nodes
        .iter()
        .find_map(|(id, node)| (node.parent == Some(tree.otsu)).then_some(*id));
    assert_eq!(
        put(drop_at(&tree, tree.hei_one, 5)),
        (Some(tree.otsu), otsu_scene, 5, 1, false)
    );
}

#[test]
fn a_scene_cannot_go_where_no_episode_is_above() {
    let tree = tree();
    // 章の見出しのすぐ下、いちばん上、章に入っていない話の見出しのすぐ下、いちばん上の場面のすぐ下
    for gap in [1, 0, 6, 10, 12] {
        assert_eq!(
            drop_at(&tree, tree.hei_one, gap),
            None,
            "行の間 {gap} は置けない所"
        );
    }
}

#[test]
fn dropping_a_scene_in_its_own_place_changes_nothing() {
    let tree = tree();
    // 丙1 の直前・直後。話の先頭に置き直すだけも、今と同じ所
    for gap in [7, 8] {
        let found = drop_at(&tree, tree.hei_one, gap).expect("今と同じ所は線を出さない形で返す");
        assert!(found.stays, "行の間 {gap} は今と同じ所");
    }
    let found = drop_at(&tree, tree.hei_two, 8).expect("丙2 の直前");
    assert!(found.stays);
}

#[test]
fn an_episode_goes_first_under_a_chapter_heading() {
    let tree = tree();
    assert_eq!(
        put(drop_at(&tree, tree.kou, 6)),
        (Some(tree.chapter_two), None, 6, 0, false)
    );
}

#[test]
fn an_episode_dropped_among_scenes_goes_below_that_episode() {
    let tree = tree();
    // 丙1 と 丙2 の間に落としても、丙の塊の下（章二の最後）に置き、線もそこに出す
    assert_eq!(
        put(drop_at(&tree, tree.kou, 8)),
        (Some(tree.chapter_two), Some(tree.hei), 9, 0, false)
    );
}

#[test]
fn an_episode_goes_among_the_top_level_items() {
    let tree = tree();
    // 章に入っていない話の見出しの下（章二のあとのいちばん上）。丁の下、戊の下
    assert_eq!(
        put(drop_at(&tree, tree.kou, 10)),
        (None, Some(tree.chapter_two), 10, 0, false)
    );
    assert_eq!(
        put(drop_at(&tree, tree.kou, 11)),
        (None, Some(tree.tei), 11, 0, false)
    );
    assert_eq!(
        put(drop_at(&tree, tree.kou, 12)),
        (None, Some(tree.bo), 12, 0, false)
    );
    assert_eq!(put(drop_at(&tree, tree.kou, 0)), (None, None, 0, 0, false));
}

#[test]
fn a_one_line_episode_is_dragged_as_the_episode() {
    let tree = tree();
    // 乙（1行）を、別の章の先頭へ
    assert_eq!(
        put(drop_at(&tree, tree.otsu, 6)),
        (Some(tree.chapter_two), None, 6, 0, false)
    );
}

#[test]
fn a_chapter_lands_below_the_whole_chapter_it_is_dropped_into() {
    let tree = tree();
    // 章二の途中（丙1 と 丙2 の間）に落としても、章二の塊の下に置く
    assert_eq!(
        put(drop_at(&tree, tree.chapter_one, 8)),
        (None, Some(tree.chapter_two), 9, 0, false)
    );
    // 章に入っていない話の見出しの上に落とすと、章二の下（見出しの上）
    assert_eq!(
        put(drop_at(&tree, tree.chapter_one, 10)),
        (None, Some(tree.chapter_two), 9, 0, false)
    );
    // いちばん下は、いちばん上の最後の節（戊）の下
    assert_eq!(
        put(drop_at(&tree, tree.chapter_one, 12)),
        (None, Some(tree.bo), 12, 0, false)
    );
}

#[test]
fn dropping_inside_or_next_to_ones_own_block_changes_nothing() {
    let tree = tree();
    // 話の甲（行 1〜3）：自分の中と、すぐ上・すぐ下
    for gap in [1, 2, 3, 4] {
        let found = drop_at(&tree, tree.kou, gap).expect("自分の塊のそば");
        assert!(found.stays, "甲を行の間 {gap} は今と同じ所");
    }
    // 章の一（行 0〜4）：自分の中と、すぐ上・すぐ下
    for gap in [0, 1, 2, 3, 4, 5] {
        let found = drop_at(&tree, tree.chapter_one, gap).expect("自分の塊のそば");
        assert!(found.stays, "章一を行の間 {gap} は今と同じ所");
    }
}

#[test]
fn a_trashed_node_cannot_be_dragged() {
    let mut tree = tree();
    tree.work.trash(tree.tei, NOW).unwrap();
    assert_eq!(drop_at(&tree, tree.tei, 3), None);
}

/// 置く所を `move_node` に当てると、`tree_rows` の並びが、線を出した位置と合う。
fn applied(tree: &mut Tree, dragged: NodeId, gap: usize, block: usize) {
    let before = lines(&tree.work);
    let start = before
        .iter()
        .position(|line| match line {
            TocLine::Chapter { node, .. }
            | TocLine::Episode { node, .. }
            | TocLine::Scene { node, .. } => *node == dragged,
            TocLine::Outside => false,
        })
        .expect("動かす行");
    let found = drop_place(&before, dragged, gap).expect("置ける所");
    assert!(!found.stays);
    tree.work
        .move_node(dragged, found.parent, found.after, NOW)
        .expect("動かせる");
    let after = lines(&tree.work);
    let at = after
        .iter()
        .position(|line| match line {
            TocLine::Chapter { node, .. }
            | TocLine::Episode { node, .. }
            | TocLine::Scene { node, .. } => *node == dragged,
            TocLine::Outside => false,
        })
        .expect("動かした行");
    // 線の行の間は動かす前の数え方。動かす塊が線より上にあれば、塊の行数だけ手前にずれる。
    // この木では、動かしても「章に入っていない話」の見出しは増減しない
    let expected = if found.line > start {
        found.line - block
    } else {
        found.line
    };
    assert_eq!(at, expected, "線の位置と、動かしたあとの並びが違う");
}

#[test]
fn a_scene_lands_where_the_line_was_drawn() {
    let mut tree = tree();
    let dragged = tree.hei_one;
    applied(&mut tree, dragged, 3, 1);
}

#[test]
fn an_episode_lands_where_the_line_was_drawn() {
    let mut tree = tree();
    let dragged = tree.kou;
    applied(&mut tree, dragged, 6, 3);
}

#[test]
fn a_chapter_lands_where_the_line_was_drawn() {
    let mut tree = tree();
    let dragged = tree.chapter_one;
    applied(&mut tree, dragged, 12, 5);
}

#[test]
fn a_dropped_scene_moves_into_the_chosen_episode() {
    let mut tree = tree();
    let before = lines(&tree.work);
    let found = drop_place(&before, tree.hei_two, 3).expect("置ける所");
    tree.work
        .move_node(tree.hei_two, found.parent, found.after, NOW)
        .unwrap();
    let after = shape(&lines(&tree.work));
    assert_eq!(
        after[2..5],
        ["場面:甲1:1:下", "場面:丙2:2:下", "場面:甲2:3:下"]
    );
}

// 端の近くで、つかんだまま送る速さ

#[test]
fn the_list_scrolls_faster_the_closer_the_pointer_is_to_an_edge() {
    let height = 400.;
    // 真ん中は送らない。端から 32px の外も送らない
    assert_eq!(edge_scroll(200., height), 0.);
    assert_eq!(edge_scroll(32.5, height), 0.);
    assert_eq!(edge_scroll(height - 32.5, height), 0.);
    // 上の端は上へ（負）、下の端は下へ（正）。1コマ 2〜12px で、端に近いほど速い
    let mut last = 0.;
    for y in (0..=32).rev() {
        let speed = edge_scroll(y as f32, height);
        assert!(speed < 0., "上の端 {y}px は上へ送る");
        assert!((2. ..=12.).contains(&speed.abs()), "{y}px で {speed}");
        assert!(speed.abs() >= last, "端に近づくほど速い");
        last = speed.abs();
    }
    assert_eq!(edge_scroll(0., height), -12.);
    assert_eq!(edge_scroll(height, height), 12.);
    assert!(edge_scroll(height - 1., height) > 0.);
}

#[test]
fn the_list_stops_scrolling_when_the_pointer_leaves_it() {
    assert_eq!(edge_scroll(-1., 400.), 0.);
    assert_eq!(edge_scroll(401., 400.), 0.);
    assert_eq!(edge_scroll(f32::NAN, 400.), 0.);
}

// --- 上の帯の名前（設計は #220 の子の案 F） ---

fn banner_of(work: &Work<Fake>, scene: NodeId, wide: bool) -> Option<Banner> {
    banner(&lines(work), scene, wide)
}

#[test]
fn the_bar_names_a_one_line_episode_after_the_episode() {
    let tree = tree();
    let otsu_scene = tree
        .work
        .view()
        .unwrap()
        .nodes
        .iter()
        .find_map(|(id, node)| (node.parent == Some(tree.otsu)).then_some(*id))
        .unwrap();
    for wide in [true, false] {
        let found = banner_of(&tree.work, otsu_scene, wide).expect("今の場面の行がある");
        assert_eq!(found.name, "乙");
        assert_eq!(found.lead, None);
        // 帯で直すのは、場面ではなく話の名前
        assert_eq!(found.target, tree.otsu);
    }
}

#[test]
fn the_bar_names_a_scene_and_adds_the_episode_on_wide_screens_only() {
    let tree = tree();
    let wide = banner_of(&tree.work, tree.hei_two, true).unwrap();
    assert_eq!(wide.name, "丙2");
    assert_eq!(wide.lead.as_deref(), Some("丙"));
    assert_eq!(wide.target, tree.hei_two);
    let narrow = banner_of(&tree.work, tree.hei_two, false).unwrap();
    assert_eq!(narrow.name, "丙2");
    assert_eq!(narrow.lead, None);
}

#[test]
fn the_bar_numbers_untitled_scenes_and_names_loose_scenes() {
    let mut work = fresh();
    let episode = make(&mut work, Kind::Episode, None, None, "話");
    let first = episode.scene.unwrap();
    let second = make(&mut work, Kind::Scene, Some(episode.node), Some(first), "").node;
    let found = banner_of(&work, second, true).unwrap();
    assert_eq!(
        (found.name.as_str(), found.lead.as_deref()),
        ("場面 2", Some("話"))
    );
    // 話に入っていない場面には、添える話が無い
    let loose = make(&mut work, Kind::Scene, None, Some(episode.node), "").node;
    let found = banner_of(&work, loose, true).unwrap();
    assert_eq!((found.name.as_str(), found.lead), ("無題の場面", None));
    // 話の名前が空なら、添える名前は「無題の話」
    let nameless = make(&mut work, Kind::Episode, None, None, "");
    let more = make(
        &mut work,
        Kind::Scene,
        Some(nameless.node),
        nameless.scene,
        "",
    )
    .node;
    let found = banner_of(&work, more, true).unwrap();
    assert_eq!(found.lead.as_deref(), Some("無題の話"));
}

#[test]
fn the_bar_adds_nothing_for_an_episode_with_one_titled_scene() {
    let mut work = fresh();
    let episode = make(&mut work, Kind::Episode, None, None, "話");
    let scene = episode.scene.unwrap();
    work.set_title(scene, "ただ一つの場面", NOW).unwrap();
    let found = banner_of(&work, scene, true).unwrap();
    assert_eq!(found.name, "ただ一つの場面");
    assert_eq!(found.lead, None, "場面が2つ以上の話だけ、話の名前を添える");
}

#[test]
fn the_bar_has_no_name_for_a_scene_that_is_not_listed() {
    let mut tree = tree();
    tree.work.trash(tree.hei, NOW).unwrap();
    assert_eq!(banner_of(&tree.work, tree.hei_one, true), None);
}
