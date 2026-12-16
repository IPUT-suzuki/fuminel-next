//! とても長い段落は、変わった所から見えている所までだけをその場で組み、残りはあとで組む（#61）。

mod support;

use model::{Content, Mark, MarkKind};
use support::{METRICS, Page, open_windowed};
use tategaki::{Goal, Typesetter};

/// 1段落の長さ（字）
const LENGTH: usize = 6000;
/// 1回に組む字数。短くして、切れを多くする
const WINDOW: usize = 150;

fn long_text() -> String {
    let sentence = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。";
    sentence.chars().cycle().take(LENGTH).collect()
}

fn open_long() -> Page {
    open_windowed(&[Content::plain(long_text())], METRICS, Some(WINDOW))
}

/// 本文の真ん中あたりの、字の境目。
fn middle(page: &Page) -> usize {
    let text = page.document().paragraphs()[0].text();
    let at = text.len() / 2;
    (0..)
        .map(|back| at - back)
        .find(|at| text.is_char_boundary(*at))
        .unwrap()
}

#[test]
fn 変わった所より前の切れは組み直さない() {
    let mut page = open_long();
    let before = page.layout(0).unwrap().chunk_ids();
    assert!(before.len() > 20, "切れの数 {}", before.len());
    let at = middle(&page);
    page.put_caret(0, at);
    page.write("あ");
    let layout = page.layout(0).unwrap();
    let after = layout.chunk_ids();
    // 真ん中より前の切れは、同じものを使っている。窓が重なる分の2つは組み直してよい
    let same = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| a == b)
        .count();
    assert!(
        same + 3 >= before.len() / 2,
        "同じ切れ {same} / {}",
        before.len()
    );
    assert!(
        same * 2 <= before.len() + 2,
        "変えた所より後ろまで同じ：{same}"
    );
}

#[test]
fn 打った所から見える所までだけを組み残りはあとで組む() {
    // 1字ずつ違う長い文は、行の始まりが重ならないので、残りを組む（重なる場合は次のテスト）
    let text: String = ('\u{4e00}'..).take(LENGTH).collect();
    let mut page = open_windowed(&[Content::plain(text)], METRICS, Some(WINDOW));
    page.layout(0).unwrap();
    let at = middle(&page);
    page.put_caret(0, at);
    page.write("あ");
    page.reveal_caret(300.).unwrap();
    page.visible(300.).unwrap();
    let layout = page.layout_to(0, Goal::Line(0)).unwrap();
    let laid = layout.laid_bytes();
    assert!(!layout.is_complete() || laid >= LENGTH * 3);
    assert!(laid > at, "組んだ所 {laid} / {at}");
    // 組んでいない所の行の数は、見積もりで、組んだ行より少なくならない
    assert!(layout.line_count() >= layout.laid_lines());
    // 少しずつ組めば、終わりまで組める
    let mut calls = 0;
    while page
        .lay_rest(|| {
            calls += 1;
            calls % 2 == 0
        })
        .unwrap()
    {}
    assert!(calls > 3, "一度に組み終えた");
    assert!(!page.has_rest());
    let content = page.document().paragraphs()[0].content().clone();
    let layout = page.layout_to(0, Goal::Line(0)).unwrap();
    assert!(layout.is_complete());
    let expected = Typesetter::new(support::FONT.to_vec(), METRICS)
        .unwrap()
        .layout(&content)
        .unwrap();
    assert_eq!(layout.line_count(), expected.line_count());
    assert_eq!(layout.glyphs().len(), expected.glyphs().len());
}

#[test]
fn 行の始まりが重なれば後ろの切れは組み直さない() {
    let mut page = open_long();
    let before = page.layout(0).unwrap().chunk_ids();
    let at = middle(&page);
    page.put_caret(0, at);
    page.write("あ");
    page.reveal_caret(300.).unwrap();
    // 句読点がぶら下がるので、1字増えても行の始まりはすぐに元に重なる
    let after = page.layout(0).unwrap().chunk_ids();
    let behind = before.iter().rev().zip(after.iter().rev());
    let same = behind.take_while(|(a, b)| a == b).count();
    assert!(
        same * 2 >= before.len() - 4,
        "後ろで同じ切れ {same} / {}",
        before.len()
    );
}

#[test]
fn 組んだ所までは組み終えたものと同じ() {
    let mut page = open_long();
    let at = middle(&page);
    page.put_caret(0, at);
    page.write("あ");
    let partial = page.layout_to(0, Goal::Byte(at)).unwrap();
    let (laid, lines) = (partial.laid_bytes(), partial.laid_lines());
    let partial = partial.glyphs();
    let whole = page.layout(0).unwrap();
    assert!(whole.laid_bytes() > laid);
    // 組み終えると、途中までの行はそのまま、同じ字形で残る
    let whole = whole.glyphs();
    let pitch = METRICS.line_pitch;
    for (found, expected) in partial.iter().zip(&whole) {
        assert_eq!(found.id, expected.id);
        assert!((found.block - expected.block).abs() < 0.01);
        assert!(found.block < (lines + 1) as f32 * pitch);
    }
    assert!(partial.len() <= whole.len() && !partial.is_empty());
}

#[test]
fn 飾りを付けても後ろの切れは組み直さない() {
    let mut page = open_long();
    let before = page.layout(0).unwrap().chunk_ids();
    let at = middle(&page);
    let next = page.document().paragraphs()[0].text()[at..]
        .chars()
        .next()
        .unwrap()
        .len_utf8();
    let range = page.at(0, at)..page.at(0, at + next);
    page.select(range);
    assert!(page.read_as("ねこ"));
    let after = page.layout(0).unwrap().chunk_ids();
    assert_eq!(before.len(), after.len());
    // 行の始まりが変わらないので、後ろの切れは前のものをそのまま使う
    let behind = before.iter().rev().zip(after.iter().rev());
    let same = behind.take_while(|(a, b)| a == b).count();
    assert!(
        same + 3 >= before.len() / 2,
        "後ろで同じ切れ {same} / {}",
        before.len()
    );
    let front = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| a == b)
        .count();
    assert!(front * 2 >= before.len() - 4, "前で同じ切れ {front}");
}

#[test]
fn 末尾へ飛ぶと終わりまで組む() {
    let mut page = open_long();
    page.move_by(tategaki::Movement::DocumentEnd, false)
        .unwrap();
    page.reveal_caret(300.).unwrap();
    let layout = page.layout_to(0, Goal::Line(0)).unwrap();
    assert!(layout.is_complete());
    let caret = page.caret().unwrap();
    assert_eq!(caret.line + 1, page.layout(0).unwrap().line_count());
}

/// 3字ごとに、1字へ2字の読みを付けた1段落。
fn with_rubies(count: usize) -> Content {
    tategaki::parse(&"｜漢《かん》字は".repeat(count)).remove(0)
}

fn lay(content: &Content, window: Option<usize>) -> Vec<tategaki::Glyph> {
    let mut typesetter = Typesetter::new(support::FONT.to_vec(), METRICS).unwrap();
    if let Some(window) = window {
        typesetter.set_window(window);
    }
    typesetter.layout(content).unwrap().glyphs()
}

#[test]
fn ルビが4096個を超えても全部出る() {
    let count = 7000;
    let plain = with_rubies(count);
    let mut dotted = plain.clone();
    // 段落全体に付けた傍点は、途中で切って組んでよい（#97）
    let range = 0..dotted.text.len();
    let kind = MarkKind::Emphasis;
    dotted.marks.insert(0, Mark { range, kind });
    for (name, content, dots) in [("ルビ", plain, 0), ("傍点とルビ", dotted, count * 3)] {
        let glyphs = lay(&content, None);
        // 本文と、読みの2字と、傍点
        assert_eq!(glyphs.len(), count * 3 + count * 2 + dots, "{name}");
    }
}

#[test]
fn 長い傍点の途中で切って組んでも形は変わらない() {
    let mut content = with_rubies(200);
    let range = 0..content.text.len();
    let kind = MarkKind::Emphasis;
    content.marks.insert(0, Mark { range, kind });
    let whole = lay(&content, Some(usize::MAX / 4));
    let cut = lay(&content, Some(WINDOW));
    assert_eq!(whole.len(), cut.len());
    for (whole, cut) in whole.iter().zip(&cut) {
        assert_eq!((whole.id, whole.kind), (cut.id, cut.kind));
        let gaps = [
            whole.inline - cut.inline,
            whole.block - cut.block,
            whole.size - cut.size,
        ];
        assert!(gaps.iter().all(|gap| gap.abs() < 0.01), "{whole:?} {cut:?}");
    }
}
