//! 目次の行の作り方と、作品を開くときの場面の決め方。

use std::time::Duration;

use app::{
    Counts, Event, Storage, TocLine, Work, fill, longest, opening_scene, toc_lines, tree_rows,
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
