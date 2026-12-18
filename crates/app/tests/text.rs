//! 文字列の読み込みと書き出し。

use std::time::Duration;

use app::{
    Event, ExportOptions, ImportOptions, Importer, SceneBreak, Storage, Work, WriteError,
    episode_of, export, file_name, import,
};
use model::{Content, Kind, Mark, MarkKind, NodeId, Op, Order, Place, Style, WorkField};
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

/// 書き方によって、書けるものと書けないものが分かれる3つの段落を持つ作品。
fn tricky() -> Work<Nothing> {
    let mut work = opened();
    let episode = node(&mut work, None, Kind::Episode, "", 1);
    let scene = node(&mut work, Some(episode), Kind::Scene, "", 1);
    let home = model::Home {
        node: scene,
        part: model::Part::Body,
    };
    let mark = |text: &str, from: usize, to: usize, kind: MarkKind| Content {
        text: text.to_owned(),
        marks: vec![Mark {
            range: from..to,
            kind,
        }],
    };
    let contents = [
        // 読みに「》」が入るルビ：どの書き方でも書けない
        mark("猫", 0, 3, MarkKind::Ruby("ね》こ".into())),
        // 親文字が「｜」で始まるルビ：カクヨムの形だけ、本文の「｜」と区別できない
        mark("｜猫", 0, 6, MarkKind::Ruby("ねこ".into())),
        // 「》」で終わる傍点：カクヨムの形だけ、終わりの印と区別できない
        mark("猫》", 0, 6, MarkKind::Emphasis),
        mark("吾輩", 0, 6, MarkKind::Ruby("わがはい".into())),
    ];
    for content in contents {
        work.append_paragraph(home, content, NOW).unwrap();
    }
    work
}

#[test]
fn 書き出す形ごとに本文と表せないものの数が決まる() {
    let work = tricky();
    let state = work.view().unwrap();
    let run = |style| export(state, None, &options(style, false, SceneBreak::BlankLine));
    let kakuyomu = run(Style::Kakuyomu);
    assert_eq!(kakuyomu.text, "猫\n｜｜猫\n猫》\n｜吾輩《わがはい》\n");
    assert_eq!(kakuyomu.dropped, 3);
    let aozora = run(Style::Aozora);
    assert_eq!(
        aozora.text,
        "猫\n｜※［＃縦線、1-1-35］猫《ねこ》\n［＃傍点］猫※［＃終わり二重山括弧、1-1-53］［＃傍点終わり］\n｜吾輩《わがはい》\n"
    );
    assert_eq!(aozora.dropped, 1);
    // ルビも傍点も出さない書き方は、飾りを数えない
    let plain = run(Style::Plain);
    assert_eq!(plain.text, "猫\n｜猫\n猫》\n吾輩\n");
    assert_eq!(plain.dropped, 0);
}

#[test]
fn 飾りの無い作品はどの形でも表せないものが0() {
    let work = novel();
    let state = work.view().unwrap();
    for style in [Style::Kakuyomu, Style::Aozora, Style::Plain] {
        let exported = export(state, None, &options(style, true, SceneBreak::BlankLine));
        assert_eq!(exported.dropped, 0, "{style:?}");
    }
}

#[test]
fn 今の話は場面から上の話をたどる() {
    let work = novel();
    let state = work.view().unwrap();
    let find = |title: &str| {
        let found = state.nodes.iter().find(|(_, node)| node.title == title);
        *found.map(|(id, _)| id).unwrap()
    };
    let first = find("はじまり");
    let scene = state
        .nodes
        .iter()
        .find(|(_, node)| node.parent == Some(first) && node.kind == Kind::Scene)
        .map(|(id, _)| *id)
        .unwrap();
    assert_eq!(episode_of(state, scene), first);
    // 話そのもの、話の外の場面は、そのまま
    assert_eq!(episode_of(state, first), first);
    let chapter = find("一");
    assert_eq!(episode_of(state, chapter), chapter);
    // 1つの話だけを書き出すと、その話の題名と本文だけ
    let exported = export(
        state,
        Some(episode_of(state, scene)),
        &options(Style::Kakuyomu, true, SceneBreak::BlankLine),
    );
    assert!(
        exported
            .text
            .starts_with("はじまり\n\n｜吾輩《わがはい》は")
    );
    assert!(!exported.text.contains("泣いて"));
}

#[test]
fn 書き出すファイルの名前() {
    assert_eq!(file_name("吾輩は猫である", None), "吾輩は猫である.txt");
    assert_eq!(
        file_name("吾輩は猫である", Some("はじまり")),
        "吾輩は猫である はじまり.txt"
    );
    // 使えない字は替え、空と空白だけは「無題」。前の「.」は除く
    assert_eq!(file_name("a/b:c?", None), "a＿b＿c＿.txt");
    assert_eq!(file_name("", None), "無題.txt");
    assert_eq!(file_name("  \n ", Some("")), "無題.txt");
    assert_eq!(file_name("..hidden", None), "hidden.txt");
    assert_eq!(file_name("", Some("話")), "話.txt");
    // 長い題名は切る
    let long = "あ".repeat(500);
    assert_eq!(file_name(&long, None).chars().count(), 60 + ".txt".len());
}

// --- 少しずつ読む（#426） ---

fn run(source: &str, split_scenes: bool, split_episodes: bool, budget: usize) -> Vec<app::Episode> {
    let options = ImportOptions {
        split_scenes,
        split_episodes,
    };
    let mut importer = Importer::new(source.to_owned(), options);
    while !importer.step(budget) {}
    importer.into_episodes()
}

fn shape(episodes: &[app::Episode]) -> Vec<(String, Vec<Vec<String>>)> {
    (episodes.iter())
        .map(|episode| {
            let scenes = (episode.scenes.iter())
                .map(|scene| scene.iter().map(|c| c.text.clone()).collect())
                .collect();
            (episode.title.clone(), scenes)
        })
        .collect()
}

#[test]
fn 書き出して読み込むと本文とルビと傍点が同じになる() {
    // 書き出した本文を読み込み、もう一度書き出すと同じ文字列になる。青空文庫の傍点（［＃傍点］）は
    // 読み込みが読まないので、ルビだけの話（はじまり）で見る
    let work = novel();
    let state = work.view().unwrap();
    let first = (state.nodes.iter())
        .find(|(_, node)| node.title == "はじまり")
        .map(|(id, _)| *id)
        .unwrap();
    let cases = [
        (Style::Kakuyomu, None),
        (Style::Aozora, Some(first)),
        (Style::Plain, None),
    ];
    for (style, root) in cases {
        for scene_break in [SceneBreak::Mark, SceneBreak::BlankLine] {
            let options = options(style, false, scene_break);
            let text = export(state, root, &options).text;
            let episodes = run(&text, scene_break == SceneBreak::Mark, false, 7);
            assert_eq!(episodes.len(), 1);
            let mut other = opened();
            let episode = other
                .add_episode(None, "", episodes[0].scenes.clone(), NOW)
                .unwrap();
            let again = export(other.view().unwrap(), Some(episode), &options).text;
            assert_eq!(again, text, "{style:?} {scene_break:?}");
        }
    }
    // ルビと傍点が、飾りとして取り戻されている
    let options = options(Style::Kakuyomu, false, SceneBreak::Mark);
    let text = export(state, None, &options).text;
    let scenes = &run(&text, true, false, 64)[0].scenes;
    assert_eq!(scenes.len(), 3);
    assert_eq!(scenes[0][0].text, "吾輩は猫である。");
    assert!(
        scenes[0][0]
            .marks
            .iter()
            .any(|mark| matches!(mark.kind, MarkKind::Ruby(ref reading) if reading == "わがはい"))
    );
    assert!(
        scenes[2][0]
            .marks
            .iter()
            .any(|mark| mark.kind == MarkKind::Emphasis)
    );
}

#[test]
fn 小分けに読んでも1度に読んだ結果と同じ() {
    let source = "前書き\n\n第1話　はじまり\n\nあ\n＊\nい\n\n第二話\nう\n\n\nえ\n";
    let all = shape(&run(source, true, true, usize::MAX / 2));
    for budget in [1, 2, 5, 13] {
        assert_eq!(shape(&run(source, true, true, budget)), all, "{budget}");
    }
    assert_eq!(
        all,
        [
            ("".to_owned(), vec![vec!["前書き".to_owned()]]),
            (
                "第1話　はじまり".to_owned(),
                vec![vec!["あ".to_owned()], vec!["い".to_owned()]]
            ),
            (
                "第二話".to_owned(),
                vec![vec![
                    "う".to_owned(),
                    String::new(),
                    String::new(),
                    "え".to_owned()
                ]]
            ),
        ]
    );
}

#[test]
fn 見出しで話を分けるのは選んだときだけ() {
    let source = "第1話\nあ\n第2話\nい\n";
    assert_eq!(run(source, false, false, 100).len(), 1);
    assert_eq!(run(source, false, true, 100).len(), 2);
    // 見出しが無ければ、題名の無い話が1つ
    let one = run("あ\nい\n", false, true, 100);
    assert_eq!(
        shape(&one),
        [("".to_owned(), vec![vec!["あ".to_owned(), "い".to_owned()]])]
    );
}

#[test]
fn 本文の文は見出しにしない() {
    let source = "第一話は面白かった。\n第3回の続き\n第一\n第一話の\n";
    let episodes = run(source, false, true, 100);
    // 「第3回の続き」は、「回」のあとが「の」なので本文
    assert_eq!(episodes.len(), 1);
    assert_eq!(episodes[0].title, "");
    assert_eq!(episodes[0].scenes[0].len(), 4);
    // 長い行は見出しにしない
    let long = format!("第1話{}\nあ\n", "あ".repeat(40));
    assert_eq!(run(&long, false, true, 100).len(), 1);
}

#[test]
fn 空のテキストと星だけでも話と場面が1つ残る() {
    for source in ["", "\n", "＊\n"] {
        let episodes = run(source, true, true, 100);
        assert_eq!(episodes.len(), 1, "{source:?}");
        assert!(!episodes[0].scenes.is_empty());
    }
    // 見出しだけで本文が無い話も、空の場面を1つ持つ
    let episodes = run("第1話\n", false, true, 100);
    assert_eq!(
        shape(&episodes),
        [("第1話".to_owned(), vec![Vec::<String>::new()])]
    );
}

#[test]
fn 字数は話ごとにルビの読みを数えずに出る() {
    let source = "第1話\n｜吾輩《わがはい》は猫\n第2話\nあいう\n";
    let episodes = run(source, false, true, 100);
    assert_eq!(
        episodes
            .iter()
            .map(|episode| episode.chars)
            .collect::<Vec<_>>(),
        [4, 3]
    );
}

#[test]
fn 話を作ってから本文を少しずつ足せる() {
    let mut work = opened();
    let (episode, homes) = work.begin_episode(None, "話", 2, NOW).unwrap();
    assert_eq!(homes.len(), 2);
    work.append_paragraphs(homes[1], paragraphs(&["い", "う"]), NOW)
        .unwrap();
    work.append_paragraphs(homes[0], paragraphs(&["あ"]), NOW)
        .unwrap();
    work.append_paragraphs(homes[1], paragraphs(&["え"]), NOW)
        .unwrap();
    let state = work.view().unwrap();
    assert_eq!(state.nodes[&episode].title, "話");
    let text = |home: model::Home| -> Vec<String> {
        (state.body(home).iter())
            .filter_map(|paragraph| paragraph.main.as_ref())
            .map(|variant| variant.content.text.clone())
            .collect()
    };
    assert_eq!(text(homes[0]), ["あ"]);
    assert_eq!(text(homes[1]), ["い", "う", "え"]);
    // 場面の数は0でも1つ作る
    let (_, homes) = work.begin_episode(None, "", 0, NOW).unwrap();
    assert_eq!(homes.len(), 1);
}
