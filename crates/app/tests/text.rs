//! 文字列の読み込みと書き出し。

use std::time::Duration;

use app::{Event, ExportOptions, SceneBreak, Storage, Work, WriteError, export, import};
use model::{Content, Kind, MarkKind, NodeId, Op, Order, Place, Style, WorkField};
use sync::{Save, Stored};

/// 何もしない窓口。
struct Nothing;

impl Storage for Nothing {
    fn save(&mut self, _: Save) {}
    fn release(&mut self) {}
    fn refuse(&mut self) {}
    fn take_over(&mut self) {}
    fn read(&mut self) {}
    fn close(&mut self) {}
}

const NOW: Duration = Duration::ZERO;

fn opened() -> Work<Nothing> {
    let mut work = Work::new(Nothing, 1, NOW);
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

fn node(
    work: &mut Work<Nothing>,
    parent: Option<NodeId>,
    kind: Kind,
    title: &str,
    n: u16,
) -> NodeId {
    let order = Order::from_digits(vec![n, 1]);
    let place = Place { parent, order };
    let create = Op::CreateNode {
        kind,
        place,
        title: title.to_owned(),
    };
    NodeId(work.push(create, NOW).unwrap())
}

fn paragraphs(lines: &[&str]) -> Vec<Content> {
    lines
        .iter()
        .map(|line| model::parse(line).pop().unwrap_or_default())
        .collect()
}

fn options(style: Style, titles: bool, scene_break: SceneBreak) -> ExportOptions {
    ExportOptions {
        style,
        titles,
        scene_break,
    }
}

/// 作品「吾輩は猫である」の、章1つ・話2つ（1つ目は場面2つ）・ゴミ箱の話1つ。
fn novel() -> Work<Nothing> {
    let mut work = opened();
    work.push(Op::Work(WorkField::Title("吾輩は猫である".into())), NOW)
        .unwrap();
    let chapter = node(&mut work, None, Kind::Chapter, "一", 2);
    // 順は、作った順ではなく並びの印で決まる
    let second = node(&mut work, Some(chapter), Kind::Episode, "", 20);
    let first = node(&mut work, Some(chapter), Kind::Episode, "はじまり", 10);
    let dropped = node(&mut work, Some(chapter), Kind::Episode, "捨てた話", 30);
    for (parent, n, lines) in [
        (
            first,
            1,
            &["｜吾輩《わがはい》は猫である。", "名前はまだ無い。"][..],
        ),
        (first, 2, &["", "どこで生れたか。"]),
        (second, 1, &["《《泣いて》》いた。"]),
        (dropped, 1, &["出さない。"]),
    ] {
        let scene = node(&mut work, Some(parent), Kind::Scene, "", n);
        let home = model::Home {
            node: scene,
            part: model::Part::Body,
        };
        for content in paragraphs(lines) {
            work.append_paragraph(home, content, NOW).unwrap();
        }
    }
    work.push(Op::Trash { node: dropped }, NOW).unwrap();
    work
}

#[test]
fn 作品全体をカクヨムの形で書き出す() {
    let work = novel();
    let state = work.view().unwrap();
    let exported = export(
        state,
        None,
        &options(Style::Kakuyomu, true, SceneBreak::BlankLine),
    );
    assert_eq!(
        exported.text,
        "吾輩は猫である\n\n一\n\nはじまり\n\n｜吾輩《わがはい》は猫である。\n名前はまだ無い。\n\n\nどこで生れたか。\n\n《《泣いて》》いた。\n"
    );
    assert_eq!(exported.dropped, 0);
}

#[test]
fn 場面の境目は空行か_星の行を選べる() {
    let work = novel();
    let state = work.view().unwrap();
    let exported = export(state, None, &options(Style::Plain, false, SceneBreak::Mark));
    assert_eq!(
        exported.text,
        "吾輩は猫である。\n名前はまだ無い。\n\n＊\n\n\nどこで生れたか。\n\n＊\n\n泣いていた。\n"
    );
}

#[test]
fn 節を渡すとその下だけを書き出す() {
    let work = novel();
    let state = work.view().unwrap();
    let chapter = state
        .nodes
        .iter()
        .find(|(_, n)| n.kind == Kind::Chapter)
        .map(|(id, _)| *id);
    let exported = export(
        state,
        chapter,
        &options(Style::Aozora, true, SceneBreak::BlankLine),
    );
    assert!(
        exported
            .text
            .starts_with("一\n\nはじまり\n\n｜吾輩《わがはい》は")
    );
    assert!(!exported.text.contains("吾輩は猫である\n"));
    let empty = Work::new(Nothing, 1, NOW);
    assert_eq!(empty.view(), None);
}

#[test]
fn 何も無い作品は空の文字列() {
    let work = opened();
    let state = work.view().unwrap();
    let exported = export(
        state,
        None,
        &options(Style::Kakuyomu, true, SceneBreak::Mark),
    );
    assert_eq!(exported.text, "");
}

#[test]
fn 行の分け方はどれでもよく最後の改行は段落にならない() {
    let lines = |scenes: Vec<Vec<Content>>| -> Vec<String> {
        assert_eq!(scenes.len(), 1);
        scenes[0]
            .iter()
            .map(|content| content.text.clone())
            .collect()
    };
    for source in ["あ\r\nい\r\n", "あ\rい\r", "あ\nい\n", "あ\nい", "あ\r\nい"] {
        assert_eq!(lines(import(source, false)), ["あ", "い"], "{source:?}");
    }
    assert_eq!(lines(import("", false)), Vec::<String>::new());
    assert_eq!(lines(import("\n", false)), [""]);
    assert_eq!(lines(import("あ\n\nい\n\n", false)), ["あ", "", "い", ""]);
}

#[test]
fn 使えない制御文字と先頭の印を除く() {
    let scenes = import("\u{FEFF}あ\0\u{1}い\tう\u{200D}\n", false);
    assert_eq!(scenes[0][0].text, "あい\tう\u{200D}");
}

#[test]
fn ルビと傍点を読み込む() {
    let scenes = import("｜吾輩《わがはい》は《《猫》》。\n", false);
    let marks = &scenes[0][0].marks;
    assert_eq!(marks.len(), 2);
    assert!(matches!(marks[0].kind, MarkKind::Ruby(_)));
    assert_eq!(marks[1].kind, MarkKind::Emphasis);
}

#[test]
fn 星だけの行で場面に分ける() {
    let texts = |scenes: Vec<Vec<Content>>| -> Vec<Vec<String>> {
        scenes
            .into_iter()
            .map(|scene| scene.into_iter().map(|c| c.text).collect())
            .collect()
    };
    let source = "あ\nい\n\n＊\n\nう\n＊\nえ\n\n\n＊\n\n";
    assert_eq!(
        texts(import(source, true)),
        [vec!["あ", "い"], vec!["う"], vec!["え", ""]]
    );
    // 分けないなら、星の行も本文
    let all = texts(import(source, false));
    assert_eq!(all.len(), 1);
    assert!(all[0].contains(&"＊".to_owned()));
    // 星しか無くても、場面は1つ残る
    assert_eq!(texts(import("＊\n", true)), [Vec::<String>::new()]);
    assert_eq!(texts(import("", true)), [Vec::<String>::new()]);
}

#[test]
fn 書き出して読み込むと同じ作品の本文になる() {
    let work = novel();
    let state = work.view().unwrap();
    let options = options(Style::Kakuyomu, false, SceneBreak::Mark);
    let text = export(state, None, &options).text;
    let scenes = import(&text, true);
    assert_eq!(scenes.len(), 3);
    let mut other = opened();
    let episode = other.add_episode(None, "読み込み", scenes, NOW).unwrap();
    let again = export(other.view().unwrap(), Some(episode), &options).text;
    assert_eq!(again, text);
}

#[test]
fn 読み込んだものを話として足す() {
    let mut work = opened();
    let chapter = node(&mut work, None, Kind::Chapter, "章", 5);
    let first = work
        .add_episode(None, "先", import("い\n", false), NOW)
        .unwrap();
    let inside = work
        .add_episode(Some(chapter), "中", import("ろ\n＊\nは\n", true), NOW)
        .unwrap();
    let last = work.add_episode(None, "後", Vec::new(), NOW).unwrap();
    let state = work.view().unwrap();
    for (id, kind, parent) in [
        (first, Kind::Episode, None),
        (inside, Kind::Episode, Some(chapter)),
    ] {
        let node = &state.nodes[&id];
        assert_eq!((node.kind.clone(), node.parent), (kind, parent));
    }
    // 一番上は、先に作った順に並ぶ。章（5）のあとに足した話は、章の後ろ
    let orders: Vec<_> = [chapter, first, last]
        .iter()
        .map(|id| &state.nodes[id].order)
        .collect();
    assert!(orders[0] < orders[1] && orders[1] < orders[2]);
    let scenes = state
        .nodes
        .values()
        .filter(|node| node.parent == Some(inside))
        .count();
    assert_eq!(scenes, 2);
    let options = options(Style::Plain, true, SceneBreak::BlankLine);
    assert_eq!(
        export(state, Some(inside), &options).text,
        "中\n\nろ\n\nは\n"
    );
}

#[test]
fn 書けないときは何も足さない() {
    let mut work = Work::new(Nothing, 1, NOW);
    let result = work.add_episode(None, "話", import("あ", false), NOW);
    assert_eq!(result, Err(WriteError::NotWriting));
    assert_eq!(work.view(), None);
}

#[test]
fn 置けない所には何も足さない() {
    let mut work = opened();
    let chapter = node(&mut work, None, Kind::Chapter, "章", 5);
    let episode = work.add_episode(Some(chapter), "話", Vec::new(), NOW);
    let episode = episode.unwrap();
    let below = work.add_episode(Some(episode), "中", Vec::new(), NOW);
    assert_eq!(below, Err(WriteError::Misplaced));
    work.trash(chapter, NOW).unwrap();
    let trashed = work.add_episode(Some(chapter), "中", Vec::new(), NOW);
    assert_eq!(trashed, Err(WriteError::Trashed));
    // 章・話・空の場面の3つのまま
    assert_eq!(work.view().unwrap().nodes.len(), 3);
}

#[test]
#[ignore = "時間を測る。cargo test --release -p app --test text -- --ignored --nocapture"]
fn 長い文章を足す時間() {
    let source =
        "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗い所で\n"
            .repeat(5_000);
    let mut work = opened();
    let began = std::time::Instant::now();
    let scenes = import(&source, false);
    let read = began.elapsed();
    work.add_episode(None, "話", scenes, NOW).unwrap();
    println!(
        "{}字：読む {read:?}、足すまで {:?}",
        source.chars().count(),
        began.elapsed()
    );
}
