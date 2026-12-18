mod support;

use model::{Mark, MarkKind, Op};
use support::{HOME, METRICS, Page, Pair, page};
use tategaki::{Edit, Movement, parse};

/// 段落の飾りと、それが付いている文字。
fn marks(page: &Page, index: usize) -> Vec<(&str, &MarkKind)> {
    let paragraph = &page.document().paragraphs()[index];
    let text = |mark: &Mark| &paragraph.text()[mark.range.clone()];
    let marks = paragraph.marks().iter();
    marks.map(|mark| (text(mark), &mark.kind)).collect()
}

#[test]
fn ルビと傍点の記法を読む() {
    let page = page("｜吾輩《わがはい》は猫《ねこ》で《《ある》》。");
    assert_eq!(page.text(), "吾輩は猫である。");
    assert_eq!(
        marks(&page, 0),
        [
            ("吾輩", &MarkKind::Ruby("わがはい".into())),
            ("猫", &MarkKind::Ruby("ねこ".into())),
            ("ある", &MarkKind::Emphasis),
        ]
    );
}

#[test]
fn 閉じていない記法は本文に残す() {
    assert_eq!(parse("｜吾輩《わが")[0].text, "｜吾輩《わが");
    assert_eq!(parse("《《》》")[0].text, "《《》》");
}

#[test]
fn 書き換えても飾りは同じ文字に付く() {
    let mut page = page("あ｜漢字《かんじ》い《《うえお》》");
    page.write("前\n");
    assert_eq!(page.place(), (1, 0));
    assert_eq!(marks(&page, 1)[0].0, "漢字");
    page.put_caret(1, "あ漢字いう".len());
    page.write("ん");
    assert_eq!(marks(&page, 1)[1].0, "うんえお");
}

#[test]
fn utf16の位置を行き来できる() {
    let page = page("a𠮷い\n\nう");
    let document = page.document();
    assert_eq!(document.utf16_len(), 4 + 1 + 1 + 1);
    for (pos, offset) in [
        (document.at(0, 1), 1),
        (document.at(0, 5), 3),
        (document.at(1, 0), 5),
        (document.at(2, 3), 7),
    ] {
        assert_eq!(document.pos_to_utf16(pos), offset);
        assert_eq!(document.pos_from_utf16(offset), pos);
    }
    assert_eq!(document.pos_from_utf16(2), document.at(0, 1));
    assert_eq!(document.pos_from_utf16(99), document.end());
}

#[test]
fn 変換の途中は本文に入らず確定すると入る() {
    let mut page = page("前後");
    page.put_caret(0, 3);
    for step in ["k", "か", "かn", "かん", "かんじ", "漢字", "感じ"] {
        page.compose(None, step, None);
        assert_eq!(page.text(), format!("前{step}後"));
        assert_eq!(page.body(), "前後");
        assert_eq!(page.place(), (0, 3 + step.len()));
    }
    // Web 版は、確定した文字を渡してから、変換の終わりを知らせる
    page.write("漢字");
    assert!(page.unmark().is_none());
    assert_eq!(page.text(), "前漢字後");
    assert_eq!(page.body(), "前漢字後");
    assert_eq!(page.place(), (0, 9));

    page.compose(None, "かな", Some(1..1));
    assert_eq!(page.place(), (0, 12));
    let edit = page.unmark();
    page.record(edit);
    assert_eq!(page.body(), "前漢字かな後");
}

/// 変換中の文字の、面の目当てが、本文のどこかを調べるための形。（段落の番号、位置）
fn target(page: &mut Page) -> (usize, usize) {
    let (pos, _) = page.typing_target();
    page.document().locate(pos)
}

#[test]
fn 打っている間の目当ては_かなになる前のローマ字を除いた所() {
    let mut page = page("前後");
    page.put_caret(0, 3);
    let kana_end = 3 + "しきょ".len();
    // 変換中の文字の始まりは、「前」の後ろ
    let steps = [
        ("s", 3),
        ("sh", 3),
        ("し", 3 + 3),
        ("しk", 3 + 3),
        ("しky", 3 + 3),
        ("しきょ", kana_end),
        ("しきょｓ", kana_end),
        ("しきょsｈ", kana_end),
    ];
    for (text, at) in steps {
        page.compose(None, text, None);
        assert_eq!(target(&mut page), (0, at), "{text}");
    }
    // 英字が4字以上なら、英語を打っているとみなして、カーソルに合わせる
    for (text, letters) in [("abc", 3), ("abcd", 4), ("ＡＢＣＤ", 4)] {
        page.compose(None, text, None);
        let marked = page.marked().unwrap();
        let end = page.document().locate(marked.end);
        let expected = if letters <= 3 { 3 } else { end.1 };
        assert_eq!(target(&mut page), (0, expected), "{text}");
    }
    // 英字を除くだけ。かなの中にある英字は残す
    page.compose(None, "aいb", None);
    assert_eq!(target(&mut page), (0, 3 + 1 + 3), "aいb");
    // 変換が確定したら、カーソルの位置
    page.write("私");
    assert!(page.unmark().is_none());
    assert_eq!(target(&mut page), page.place());
}

#[test]
fn 変換中でも_カーソルが変換の終わりでなければ目当てはカーソルのまま() {
    let mut page = page("前後");
    page.put_caret(0, 3);
    page.compose(None, "かなsh", Some(1..1));
    let cursor = page.place();
    assert_eq!(target(&mut page), cursor);
    // 変換の外に選択があっても同じ
    page.compose(None, "かなsh", None);
    let start = page.document().at(0, 0);
    page.select(start..start);
    assert_eq!(target(&mut page), (0, 0));
}

#[test]
fn ローマ字だけが次の行へ出ても_目当ての行は元の行に残る() {
    // 1行は10字
    let mut page = page("あいうえおかきくけ");
    page.put_caret(0, "あいうえおかきくけ".len());
    let line = |page: &mut Page| page.caret().unwrap().line;
    page.compose(None, "こ", None);
    assert_eq!(line(&mut page), 0);
    for text in ["こs", "こsh"] {
        page.compose(None, text, None);
        // ローマ字は次の行にいるが、目当ては「こ」の行
        assert_eq!(line(&mut page), 1, "{text}");
        let (pos, affinity) = page.typing_target();
        assert_eq!(page.caret_at(pos, affinity).unwrap().line, 0, "{text}");
    }
    // 11字目になった「し」は次の行にある。目当てもそこへ移る（動くのは1回）
    page.compose(None, "こし", None);
    let (pos, affinity) = page.typing_target();
    assert_eq!(page.caret_at(pos, affinity).unwrap().line, 1);
    assert_eq!(line(&mut page), 1);
}

#[test]
fn 変換を取り消すと元に戻る() {
    let mut page = page("前漢字《かんじ》後\n次");
    let selection = page.at(0, 3)..page.at(1, 0);
    let before = page.document().clone();
    for end in ["compose", "insert"] {
        page.select(selection.clone());
        page.compose(None, "か", None);
        assert_eq!(page.text(), "前か次");
        page.compose(None, "かんじ", None);
        match end {
            "compose" => assert!(!page.compose(None, "", None)),
            _ => assert!(page.insert(None, "").is_none()),
        }
        assert_eq!(page.document(), &before);
        assert_eq!(page.marked(), None);
        assert_eq!(page.selection(), selection);
    }
}

#[test]
fn 変換中の文字の一部を直しても1つの変換のまま() {
    let mut page = page("前後");
    page.put_caret(0, 3);
    page.compose(None, "かなじ", None);
    let part = page.at(0, 6)..page.at(0, 9);
    page.compose(Some(part), "ん", None);
    assert_eq!(page.text(), "前かんじ後");
    assert_eq!(page.place(), (0, 9));
    // 変換中の文字の外まで含めて確定する
    let part = page.at(0, 9)..page.at(0, 15);
    let edit = page.insert(Some(part), "字。");
    page.record(edit);
    assert_eq!(page.body(), "前かん字。");
}

#[test]
fn 同じ文字での置き換えは記録にしない() {
    let mut page = page("前漢字《かんじ》後");
    let range = page.at(0, 3)..page.at(0, 9);
    page.compose(Some(range), "漢字", None);
    assert!(page.unmark().is_none());
    assert_eq!(marks(&page, 0).len(), 1);
    assert_eq!(page.place(), (0, 9));
}

#[test]
fn 段落の無い本文にも書ける() {
    let mut page = page("");
    assert_eq!(page.text(), "");
    page.compose(None, "あ", None);
    page.write("あ\nい");
    assert_eq!(page.body(), "あ\nい");
    assert!(page.undo_once());
    assert_eq!(page.body(), "");
    assert!(page.redo_once());
    assert_eq!(page.body(), "あ\nい");
}

#[test]
fn 縦書きでは文字が下へ行が左へ進む() {
    let mut page = page("あいうえおかきくけこさしすせそ");
    let layout = page.layout(0).unwrap();
    assert_eq!(layout.line_count(), 2);
    let glyphs = layout.glyphs();
    assert!(glyphs[1].inline > glyphs[0].inline);
    assert!((glyphs[0].block - 20.).abs() < 0.1);
    assert!(glyphs[10].block > glyphs[0].block + 30.);
    page.put_caret(0, 0);
    page.move_by(Movement::NextCharacter, false).unwrap();
    assert_eq!(page.place(), (0, 3));
    page.move_by(Movement::NextLine, false).unwrap();
    assert_eq!(page.place(), (0, 33));
    page.move_by(Movement::PreviousLine, false).unwrap();
    assert_eq!(page.place(), (0, 3));
}

#[test]
fn カーソルは段落をまたぎ空の段落も通る() {
    let mut page = page("あ\n\nい");
    for expected in [(0, 3), (1, 0), (2, 0), (2, 3), (2, 3)] {
        page.move_by(Movement::NextCharacter, false).unwrap();
        assert_eq!(page.place(), expected);
    }
    page.put_caret(2, 0);
    page.erase(false);
    assert_eq!(page.text(), "あ\nい");
}

#[test]
fn 押した場所とカーソルの場所が合う() {
    let mut page = page("一行目の文章はここまで続きます。\n二つ目の段落。");
    for block in [10., 44., 78.] {
        for inline in [0., 41., 99.] {
            page.click(block, inline, false).unwrap();
            let head = page.place();
            let caret = page.caret().unwrap();
            let start = page
                .visible(400.)
                .unwrap()
                .iter()
                .find(|(p, _)| *p == head.0)
                .unwrap()
                .1;
            let line = start + caret.line as f32 * METRICS.line_pitch;
            assert!((line..line + METRICS.line_pitch).contains(&block));
            assert!((caret.start - inline).abs() <= 20., "{inline} と {caret:?}");
        }
    }
}

#[test]
fn カーソルを見える位置に出す() {
    let source =
        vec!["この段落は見えるところまで動かすための文章です。"; 200].join("\n");
    let mut page = page(&source);
    page.move_by(Movement::DocumentEnd, false).unwrap();
    page.reveal_caret(300.).unwrap();
    let caret = page.caret().unwrap();
    let start = page
        .visible(300.)
        .unwrap()
        .iter()
        .find(|(p, _)| *p == 199)
        .unwrap()
        .1;
    let line = start + caret.line as f32 * METRICS.line_pitch;
    assert!(line >= 0. && line + METRICS.line_pitch <= 300.1, "{line}");
}

// --- 元に戻す ---

#[test]
fn 続けて打った分と変換1回はまとめて戻す() {
    let mut page = page("前後");
    page.put_caret(0, 3);
    for letter in ["a", "b", "c"] {
        page.write(letter);
    }
    for word in ["漢字", "感じ"] {
        page.compose(None, "かんじ", None);
        page.write(word);
    }
    page.write("\n");
    page.write("d");
    page.write("e");
    let texts = [
        "前後",
        "前abc後",
        "前abc漢字後",
        "前abc漢字感じ後",
        "前abc漢字感じ\n後",
    ];
    assert_eq!(page.body(), "前abc漢字感じ\nde後");
    for text in texts.iter().rev() {
        assert!(page.undo_once());
        assert_eq!(page.body(), *text);
    }
    assert!(!page.undo_once());
    assert_eq!(page.place(), (0, 3));
    for text in &texts[1..] {
        assert!(page.redo_once());
        assert_eq!(page.body(), *text);
    }
    assert!(page.redo_once());
    assert_eq!(page.body(), "前abc漢字感じ\nde後");
    assert!(!page.redo_once());
    // 戻してから書くと、やり直しは無くなる
    page.undo_once();
    page.write("x");
    assert!(!page.redo_once());
}

#[test]
fn カーソルを動かすと別の1回になる() {
    let mut page = page("");
    page.write("a");
    page.write("b");
    page.move_by(Movement::PreviousCharacter, false).unwrap();
    page.move_by(Movement::NextCharacter, false).unwrap();
    page.write("c");
    page.undo_once();
    assert_eq!(page.body(), "ab");
    // 戻したあとに打った分も、戻す前の分とまとめない
    page.write("d");
    page.undo_once();
    assert_eq!(page.body(), "ab");
}

#[test]
fn 続けて消した分はまとめて戻し飾りも戻る() {
    for forward in [false, true] {
        let mut page = page("あ｜漢字《かんじ》《《いう》》え\nお");
        let before = page.document().clone();
        page.put_caret(0, if forward { 3 } else { 15 });
        for _ in 0..4 {
            page.erase(forward);
        }
        assert_eq!(page.body(), "あえ\nお");
        assert!(page.undo_once());
        assert_eq!(page.document(), &before);
        assert!(!page.undo_once());
    }
    // 段落をつなぐ所では切る
    let mut page = page("あい\nう");
    page.put_caret(1, 3);
    for _ in 0..3 {
        page.erase(false);
    }
    assert_eq!(page.body(), "あ");
    for text in ["あい", "あい\n", "あい\nう"] {
        page.undo_once();
        assert_eq!(page.body(), text);
    }
}

#[test]
fn ルビの内側を直して戻すとルビも戻る() {
    let mut page = page("｜吾輩《わがはい》は");
    let before = page.document().clone();
    for text in ["x", "\n"] {
        page.put_caret(0, 3);
        page.write(text);
        assert!(marks(&page, 0).is_empty());
        page.undo_once();
        assert_eq!(page.document().paragraphs().len(), 1);
        assert_eq!(page.document(), &before);
    }
}

// --- 飾り ---

/// 段落の番号とバイト位置で選ぶ。
fn choose(page: &mut Page, start: (usize, usize), end: (usize, usize)) {
    let range = page.at(start.0, start.1)..page.at(end.0, end.1);
    page.select(range);
}

/// 本文を記法で書いたもの。傍点は `《《》》`、ルビは `｜《》`。
fn written(page: &Page) -> String {
    let paragraphs = page.document().paragraphs().iter();
    let lines = paragraphs.map(|paragraph| {
        let mut line = String::new();
        for at in 0..=paragraph.text().len() {
            let marks = || paragraph.marks().iter();
            for mark in marks().filter(|mark| mark.range.end == at) {
                match &mark.kind {
                    MarkKind::Emphasis => line += "》》",
                    MarkKind::Ruby(reading) => line += &format!("《{reading}》"),
                    _ => {}
                }
            }
            for mark in marks().filter(|mark| mark.range.start == at) {
                match &mark.kind {
                    MarkKind::Emphasis => line += "《《",
                    MarkKind::Ruby(_) => line.push('｜'),
                    _ => {}
                }
            }
            line.extend(
                paragraph
                    .text()
                    .get(at..)
                    .and_then(|rest| rest.chars().next()),
            );
        }
        line
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[test]
fn 飾りの付け外しを1回ずつ戻してやり直せる() {
    let mut page = page("吾輩は猫である");
    let mut seen = vec![written(&page)];
    choose(&mut page, (0, 0), (0, 6));
    assert!(page.read_as("わがはい"));
    seen.push(written(&page));
    assert!(page.read_as("われ"));
    seen.push(written(&page));
    choose(&mut page, (0, 9), (0, 12));
    assert!(page.dot(true));
    seen.push(written(&page));
    // 文字の書き換えと混ざっても、順番どおりに戻る
    page.put_caret(0, 12);
    page.write("と");
    page.write("犬");
    seen.push(written(&page));
    choose(&mut page, (0, 0), (0, 18));
    assert!(page.dot(false));
    seen.push(written(&page));
    assert!(page.read_as(""));
    seen.push(written(&page));
    assert_eq!(
        seen,
        [
            "吾輩は猫である",
            "｜吾輩《わがはい》は猫である",
            "｜吾輩《われ》は猫である",
            "｜吾輩《われ》は《《猫》》である",
            "｜吾輩《われ》は《《猫》》と犬である",
            "｜吾輩《われ》は猫と犬である",
            "吾輩は猫と犬である",
        ]
    );
    for _ in 0..2 {
        for text in seen.iter().rev().skip(1) {
            assert!(page.undo_once());
            assert_eq!(written(&page), *text);
        }
        assert!(!page.undo_once());
        for text in &seen[1..] {
            assert!(page.redo_once());
            assert_eq!(written(&page), *text);
        }
        assert!(!page.redo_once());
    }
}

/// 端の文字を消すか直すか、段落を分けても、残った文字の傍点は残り、戻すと元の範囲に付く。
#[test]
fn 縮んだ傍点も戻してやり直せる() {
    for (source, [start, end], text, expected) in [
        (
            "あ《《いうえ》》お",
            [(0, 9), (0, 12)],
            "",
            "あ《《いう》》お",
        ),
        (
            "あ《《いうえ》》お",
            [(0, 9), (0, 12)],
            "か",
            "あ《《いう》》かお",
        ),
        (
            "あ《《いうえ》》お",
            [(0, 3), (0, 6)],
            "か",
            "あか《《うえ》》お",
        ),
        ("あ《《いうえ》》お", [(0, 6), (0, 15)], "", "あ《《い》》"),
        (
            "あ《《いうえ》》お",
            [(0, 6), (0, 9)],
            "\n",
            "あ《《い》》\n《《え》》お",
        ),
        (
            "あ《《いうえ》》お",
            [(0, 6), (0, 6)],
            "\n",
            "あ《《い》》\n《《うえ》》お",
        ),
        (
            "《《あい》》う\n《《えお》》",
            [(0, 3), (1, 3)],
            "",
            "《《あお》》",
        ),
        (
            "《《あ》》い《《う》》",
            [(0, 3), (0, 6)],
            "",
            "《《あ》》《《う》》",
        ),
        (
            "《《あ》》い\n《《う》》",
            [(0, 3), (1, 0)],
            "",
            "《《あう》》",
        ),
    ] {
        let mut page = page(source);
        replace(&mut page, [start, end], text);
        assert_eq!(written(&page), expected, "{source}");
        for _ in 0..2 {
            assert!(page.undo_once());
            assert_eq!(written(&page), source);
            assert!(page.redo_once());
            assert_eq!(written(&page), expected, "{source}");
        }
    }
    // 続けて消した分も、まとめて戻る
    let mut page = page("あ《《いうえ》》お");
    page.put_caret(0, 15);
    for _ in 0..3 {
        page.erase(false);
    }
    assert_eq!(written(&page), "あ《《い》》");
    assert!(page.undo_once());
    assert_eq!(written(&page), "あ《《いうえ》》お");
}

#[test]
fn 飾りを戻しても選択は残る() {
    let mut page = page("あいう\nかきく");
    choose(&mut page, (0, 3), (1, 3));
    assert!(page.dot(true));
    let selection = page.at(1, 3)..page.at(1, 6);
    page.select(selection.clone());
    for _ in 0..2 {
        assert!(page.undo_once());
        assert_eq!(written(&page), "あいう\nかきく");
        assert_eq!(page.selection(), selection);
        assert!(page.redo_once());
        assert_eq!(written(&page), "あ《《いう》》\n《《か》》きく");
        assert_eq!(page.selection(), selection);
    }
}

#[test]
fn 選択に付いている飾りを答える() {
    let mut page = page("《《あい》》｜東《とう》｜京《きょう》\n《《う》》え");
    let mut ask = |start, end| {
        choose(&mut page, start, end);
        let found = page.decorations().unwrap();
        (found.emphasis, found.rubies.join("/"), found.takes_ruby)
    };
    let answer = |emphasis, rubies: &str, takes_ruby| (emphasis, rubies.to_owned(), takes_ruby);
    assert_eq!(ask((0, 0), (0, 6)), answer(true, "", true));
    assert_eq!(ask((0, 3), (0, 9)), answer(false, "とう", true));
    assert_eq!(ask((0, 6), (0, 12)), answer(false, "とう/きょう", true));
    assert_eq!(ask((0, 9), (1, 3)), answer(false, "きょう", false));
    // 段落の切れ目だけがかかる段落は数えない
    assert_eq!(ask((0, 9), (1, 0)), answer(false, "きょう", true));
    assert_eq!(ask((0, 12), (1, 3)), answer(true, "", true));
    assert_eq!(ask((0, 3), (0, 3)), answer(false, "", false));
    assert_eq!(ask((0, 12), (1, 0)), answer(false, "", false));
}

/// `source` の範囲に傍点を付けたものと、外したもの。
#[test]
fn 傍点は重なる傍点とつなぎ選んだ分だけ外す() {
    for (source, range, on, off) in [
        ("あいう", 3..6, "あ《《い》》う", "あいう"),
        (
            "《《あい》》うえ",
            3..9,
            "《《あいう》》え",
            "《《あ》》いうえ",
        ),
        ("《《あ》》いう", 3..6, "《《あい》》う", "《《あ》》いう"),
        (
            "《《あいう》》",
            3..6,
            "《《あいう》》",
            "《《あ》》い《《う》》",
        ),
        ("《《あ》》い《《う》》", 0..9, "《《あいう》》", "あいう"),
        // ルビには触らない
        (
            "｜あい《x》う",
            3..9,
            "｜あ《《い《x》う》》",
            "｜あい《x》う",
        ),
    ] {
        for (dots, expected) in [(true, on), (false, off)] {
            let mut page = page(source);
            let before = written(&page);
            choose(&mut page, (0, range.start), (0, range.end));
            let changed = page.dot(dots);
            assert_eq!(written(&page), expected, "{source} {dots}");
            assert_eq!(changed, before != expected);
            assert_eq!(page.undo_once(), changed);
            assert_eq!(written(&page), before);
            assert_eq!(page.redo_once(), changed);
            assert_eq!(written(&page), expected);
            let on = page.decorations().unwrap().emphasis;
            assert_eq!(on, dots);
        }
    }
}

/// `source` の範囲にルビを付けたものと、外したもの。一部だけかかるルビも、全体を1つとして扱う。
#[test]
fn ルビは一部だけ選んでも全体を直す() {
    for (source, range, on, off) in [
        ("あいう", 3..6, "あ｜い《y》う", "あいう"),
        ("｜あいう《x》", 3..6, "｜あいう《y》", "あいう"),
        ("｜あい《x》うえ", 3..9, "｜あいう《y》え", "あいうえ"),
        (
            "｜あ《x》いう",
            3..6,
            "｜あ《x》｜い《y》う",
            "｜あ《x》いう",
        ),
        (
            "｜あい《x》｜うえ《z》",
            3..9,
            "｜あいうえ《y》",
            "あいうえ",
        ),
        ("《《あ》》い", 0..6, "｜《《あ》》い《y》", "《《あ》》い"),
    ] {
        for (reading, expected) in [(" y\n", on), ("　", off)] {
            let mut page = page(source);
            let before = written(&page);
            choose(&mut page, (0, range.start), (0, range.end));
            let changed = page.read_as(reading);
            assert_eq!(changed, before != expected);
            assert_eq!(written(&page), expected, "{source}");
            assert_eq!(page.undo_once(), changed);
            assert_eq!(written(&page), before);
        }
    }
}

#[test]
fn 段落をまたぐ選択には傍点だけが付く() {
    let mut page = page("あいう\n\n｜かき《x》く\nさし");
    let before = written(&page);
    choose(&mut page, (0, 3), (3, 3));
    assert!(!page.read_as("よみ"));
    assert_eq!(written(&page), before);
    assert!(page.dot(true));
    let dotted = "あ《《いう》》\n\n｜《《かき《x》く》》\n《《さ》》し";
    assert_eq!(written(&page), dotted);
    assert!(page.decorations().unwrap().emphasis);
    // 外すのは、またいでいてもできる
    assert!(page.read_as(""));
    assert_eq!(
        written(&page),
        "あ《《いう》》\n\n《《かきく》》\n《《さ》》し"
    );
    assert!(page.undo_once());
    assert!(page.undo_once());
    assert_eq!(written(&page), before);
    assert!(!page.undo_once());
}

#[test]
fn 段落をまたぐ選択のルビは一度に外れて一度に戻る() {
    let mut page = page("｜あい《x》う\n｜え《y》｜お《z》\n\nか｜き《v》｜く《w》");
    let before = written(&page);
    // はじめのルビの途中から、3つめの段落のはじめのルビまで。最後のルビは選ばない
    choose(&mut page, (0, 3), (3, 6));
    let found = page.decorations().unwrap();
    assert_eq!(found.rubies, ["x", "y", "z", "v"]);
    assert!(!found.takes_ruby);
    assert!(page.read_as(""));
    assert_eq!(written(&page), "あいう\nえお\n\nかき｜く《w》");
    assert!(page.decorations().unwrap().rubies.is_empty());
    assert!(page.undo_once());
    assert_eq!(written(&page), before);
    assert!(!page.undo_once());
}

#[test]
fn 飾りは字のまとまりの境目まで広げる() {
    // 「か」と濁点で1つの字、「1」と囲みで1つの字
    let mut page = page("か\u{3099}い1\u{20e3}う");
    choose(&mut page, (0, 3), (0, 10));
    assert!(page.dot(true));
    assert_eq!(marks(&page, 0)[0].0, "か\u{3099}い1\u{20e3}");
    assert!(page.decorations().unwrap().emphasis);
    // まとまりの途中にカーソルがあるだけでは、何も選んでいない
    page.put_caret(0, 3);
    assert!(!page.dot(false));
    assert!(!page.read_as("x"));
}

#[test]
fn 変換の途中は飾りを変えない() {
    let mut page = page("あ《《い》》う");
    choose(&mut page, (0, 3), (0, 6));
    page.compose(None, "漢字", Some(0..2));
    assert!(!page.dot(false));
    assert!(!page.dot(true));
    assert!(!page.read_as("かんじ"));
    assert_eq!(page.decorations().unwrap(), Default::default());
    assert_eq!(page.text(), "あ漢字う");
    page.compose(None, "", None);
    assert!(page.decorations().unwrap().emphasis);
}

#[test]
fn ほかの端末が直した所の飾りは戻さない() {
    let mut pair = Pair::new("あいう\nかきく\nさしす");
    let page = &mut pair.pages[1];
    choose(page, (0, 0), (2, 9));
    page.dot(true);
    pair.settle();
    // 1つ目は前に文字を足し、2つ目は間に足し、3つ目は傍点の一部を外す
    let page = &mut pair.pages[0];
    replace(page, [(0, 0), (0, 0)], "先");
    replace(page, [(1, 3), (1, 3)], "間");
    choose(page, (2, 0), (2, 3));
    page.dot(false);
    pair.settle();
    let page = &mut pair.pages[1];
    let before = "先《《あいう》》\n《《か間きく》》\nさ《《しす》》";
    assert_eq!(written(page), before);
    assert!(page.undo_once());
    let after = "先あいう\n《《か間きく》》\nさ《《しす》》";
    assert_eq!(written(page), after);
    assert!(!page.undo_once());
    assert!(page.redo_once());
    assert_eq!(written(page), before);
}

/// 外したルビの所に、ほかの端末が別のルビを付けたら、元のルビを戻さない。
#[test]
fn ほかの端末が付けた飾りを外さない() {
    let mut pair = Pair::new("｜あい《x》うえ");
    choose(&mut pair.pages[1], (0, 0), (0, 6));
    pair.pages[1].read_as("");
    pair.settle();
    choose(&mut pair.pages[0], (0, 3), (0, 9));
    pair.pages[0].read_as("y");
    pair.settle();
    let page = &mut pair.pages[1];
    assert!(!page.undo_once());
    assert_eq!(written(page), "あ｜いう《y》え");

    // 自分が延ばした傍点を相手がすべて外したら、延ばす前の傍点も戻さない
    let mut pair = Pair::new("《《あ》》いう");
    for (index, on) in [(1, true), (0, false)] {
        choose(&mut pair.pages[index], (0, 0), (0, 6));
        assert!(pair.pages[index].dot(on));
        pair.settle();
    }
    assert!(!pair.pages[1].undo_once());

    // 外した所の間に文字が入ったら、戻さない
    let mut pair = Pair::new("｜あい《x》う");
    choose(&mut pair.pages[1], (0, 0), (0, 6));
    pair.pages[1].read_as("");
    pair.settle();
    replace(&mut pair.pages[0], [(0, 3), (0, 3)], "か");
    pair.settle();
    assert!(!pair.pages[1].undo_once());
    assert_eq!(written(&pair.pages[1]), "あかいう");

    // 自分が消した文字をまたぐ傍点を相手が外したら、文字だけを戻す
    let mut pair = Pair::new("《《あいう》》");
    replace(&mut pair.pages[1], [(0, 3), (0, 6)], "");
    pair.settle();
    let page = &mut pair.pages[0];
    page.select_all();
    assert!(page.dot(false));
    pair.settle();
    assert!(pair.pages[1].undo_once());
    assert_eq!(written(&pair.pages[1]), "あいう");

    // 自分の文字を戻すときも、その所をまたぐ相手の傍点は残る。戻した文字は、書き換える前と同じになる
    let hole = "《《あ》》い《《う》》";
    for (from, to, text, expected) in [
        (3, 3, "か", "《《あいう》》"),
        (3, 6, "かき", hole),
        (3, 6, "", hole),
    ] {
        let mut pair = Pair::new("あいう");
        replace(&mut pair.pages[1], [(0, from), (0, to)], text);
        pair.settle();
        let page = &mut pair.pages[0];
        page.select_all();
        page.dot(true);
        pair.settle();
        let page = &mut pair.pages[1];
        let dotted = written(page);
        assert!(page.undo_once());
        assert_eq!(written(page), expected);
        assert!(page.redo_once());
        // 接する傍点は、分かれていても見た目は同じ
        assert_eq!(written(page).replace("》》《《", ""), dotted);
    }
}

/// 同時に直すと、飾りだけでも「ぶつかった段落」になる。横に置かれた飾りは戻すものが無い。
#[test]
fn 同時に直して横に置かれた飾りは戻さずに飛ばす() {
    let mut pair = Pair::new("あいう");
    replace(&mut pair.pages[0], [(0, 9), (0, 9)], "え");
    pair.send(0);
    let page = &mut pair.pages[1];
    choose(page, (0, 3), (0, 6));
    page.dot(true);
    pair.settle();
    let page = &mut pair.pages[1];
    assert_eq!(written(page), "あいうえ");
    let body = page.replica.view().body(HOME);
    assert_eq!(body[0].others.len(), 1);
    assert!(!page.undo_once());
}

// --- ほかの端末の変更 ---

/// 1台目で、`range` を `text` に置き換える。
fn replace(page: &mut Page, range: [(usize, usize); 2], text: &str) {
    let [start, end] = range.map(|(index, byte)| page.at(index, byte));
    let edit = page.insert(Some(start..end), text);
    page.record(edit);
}

#[test]
fn ほかの端末の変更のあともカーソルは同じ文字の所にある() {
    // （相手が直す範囲、文字、カーソル、そのあとのカーソル）
    for (range, text, caret, expected) in [
        ([(0, 0), (0, 0)], "前", (0, 6), (0, 9)),
        ([(0, 6), (0, 6)], "後", (0, 6), (0, 6)),
        ([(0, 0), (0, 9)], "え", (0, 6), (0, 3)),
        // 段落を分ける、つなぐ、消す、足す
        ([(0, 3), (0, 3)], "\n", (0, 6), (1, 3)),
        ([(0, 9), (1, 0)], "", (1, 3), (0, 12)),
        ([(0, 0), (1, 0)], "", (1, 3), (0, 3)),
        ([(0, 9), (0, 9)], "\n新しい", (1, 3), (2, 3)),
        ([(1, 0), (1, 0)], "新しい\n", (1, 3), (2, 3)),
        ([(0, 0), (1, 9)], "", (1, 3), (0, 0)),
    ] {
        let mut pair = Pair::new("あいう\nかきく\nさしす");
        pair.pages[1].put_caret(caret.0, caret.1);
        replace(&mut pair.pages[0], range, text);
        pair.settle();
        assert_eq!(pair.pages[1].place(), expected, "{range:?} {text}");
    }
}

#[test]
fn 選択の端に入った文字は選択に含めない() {
    let mut pair = Pair::new("あいう");
    let page = &mut pair.pages[1];
    let range = page.at(0, 3)..page.at(0, 6);
    page.select(range.end..range.start);
    for at in [6, 3] {
        replace(&mut pair.pages[0], [(0, at), (0, at)], "x");
        pair.settle();
    }
    let page = &pair.pages[1];
    assert_eq!(page.document().text_in(page.selection()), "い");
    assert!(page.selection_reversed());
}

#[test]
fn 変換の途中に届いた変更は終わってから入る() {
    for cancel in [false, true] {
        let mut pair = Pair::new("あいう\nかきく");
        let page = &mut pair.pages[1];
        page.put_caret(0, 6);
        page.compose(None, "へんかん", None);
        replace(&mut pair.pages[0], [(1, 0), (1, 3)], "カ");
        replace(&mut pair.pages[0], [(0, 0), (0, 0)], "先\n");
        pair.settle();
        let page = &mut pair.pages[1];
        assert_eq!(page.text(), "あいへんかんう\nかきく");
        assert_eq!(page.body(), "先\nあいう\nカきく");
        page.compose(None, "変換", None);
        assert_eq!(page.text(), "先\nあい変換う\nカきく");
        if cancel {
            assert!(page.insert(None, "").is_none());
            assert_eq!(page.text(), "先\nあいう\nカきく");
            assert_eq!(page.place(), (1, 6));
        } else {
            page.write("変換");
            assert_eq!(page.body(), "先\nあい変換う\nカきく");
        }
        page.check();
    }
}

#[test]
fn 元に戻すのは自分の変更だけ() {
    let mut pair = Pair::new("あいう\nかきく");
    pair.pages[1].put_caret(0, 3);
    pair.pages[1].write("自分");
    pair.settle();
    replace(&mut pair.pages[0], [(0, 0), (0, 0)], "相手\n");
    replace(&mut pair.pages[0], [(2, 0), (2, 3)], "");
    pair.settle();
    let page = &mut pair.pages[1];
    assert_eq!(page.body(), "相手\nあ自分いう\nきく");
    page.undo_once();
    assert_eq!(page.body(), "相手\nあいう\nきく");
    assert!(!page.undo_once());
    page.redo_once();
    assert_eq!(page.body(), "相手\nあ自分いう\nきく");
    // 相手が書き換えた所の分は、戻さずに飛ばす
    page.put_caret(2, 0);
    page.write("か");
    pair.settle();
    replace(&mut pair.pages[0], [(2, 0), (2, 6)], "");
    pair.settle();
    let page = &mut pair.pages[1];
    page.undo_once();
    assert_eq!(page.body(), "相手\nあいう\nく");
}

#[test]
fn ぶつかって戻ってきた文字を二重にしない() {
    let mut pair = Pair::new("あいう");
    replace(&mut pair.pages[0], [(0, 9), (0, 9)], "え");
    pair.send(0);
    let page = &mut pair.pages[1];
    page.put_caret(0, 6);
    page.erase(false);
    assert_eq!(page.body(), "あう");
    pair.settle();
    let page = &mut pair.pages[1];
    assert_eq!(page.body(), "あいうえ");
    assert!(!page.undo_once());
    assert_eq!(page.body(), "あいうえ");
}

/// 打った文字で隔てられた所へ戻ってきても、気づく。
#[test]
fn ぶつかって離れた所へ戻ってきた文字も二重にしない() {
    let mut pair = Pair::new("あいう");
    replace(&mut pair.pages[0], [(0, 9), (0, 9)], "え");
    pair.send(0);
    let page = &mut pair.pages[1];
    replace(page, [(0, 0), (0, 3)], "\nか\n");
    pair.send(1);
    let page = &mut pair.pages[1];
    replace(page, [(2, 0), (2, 3)], "");
    replace(page, [(1, 3), (2, 0)], "");
    assert_eq!(page.body(), "\nかう");
    pair.settle();
    let page = &mut pair.pages[1];
    let body = page.body();
    assert_eq!(body.matches('い').count(), 1, "{body:?}");
    while page.undo_once() {
        assert_eq!(page.body().matches('い').count(), 1, "{:?}", page.body());
    }
}

/// 同じ鍵の段落が並んでいても、改行はカーソルのすぐ後ろに入り、戻すと隣の段落は残る。
#[test]
fn 同じ鍵の段落の間で改行して戻せる() {
    let mut page = page("あい\nかき\nさし");
    let body = page.replica.view().body(HOME);
    let order = body[0].order.clone();
    for para in [body[1].id, body[2].id] {
        let (home, order) = (HOME, order.clone());
        let op = Op::MovePara { para, home, order };
        page.replica.push(op).unwrap();
    }
    page.editor.refresh(page.replica.view().body(HOME));
    page.put_caret(0, 3);
    page.write("う\nえ");
    assert_eq!(page.body(), "あう\nえい\nかき\nさし");
    assert!(page.undo_once());
    assert_eq!(page.body(), "あい\nかき\nさし");
    assert!(page.redo_once());
    assert_eq!(page.body(), "あう\nえい\nかき\nさし");
}

/// 2台で普通に書いて起きた順番。やり直した段落が、消えた段落と同じ鍵になっていた。
#[test]
fn 戻してやり直した段落の隣も消えない() {
    let mut pair = Pair::new("一二三四五\n六七八九十\n百千万億兆");
    let write = |page: &mut Page, at: usize, text: &str| {
        let at = page.document().pos_from_utf16(at);
        page.select(at..at);
        page.write(text);
    };
    write(&mut pair.pages[0], 2, "d\ne");
    write(&mut pair.pages[0], 2, "\n");
    write(&mut pair.pages[0], 8, "\n");
    pair.send(0);
    while pair.receive(1) {}
    for _ in 0..2 {
        pair.pages[0].undo_once();
    }
    for _ in 0..3 {
        pair.pages[0].redo_once();
    }
    write(&mut pair.pages[1], 3, "え\nお");
    write(&mut pair.pages[1], 9, "いう");
    pair.send(1);
    while pair.receive(0) {}
    pair.pages[0].write("d\ne");
    for _ in 0..3 {
        pair.pages[0].undo_once();
    }
    pair.settle();
    let body = pair.pages[0].replica.view().body(HOME).iter();
    let texts = body.flat_map(|p| p.variants().map(|v| v.content.text.clone()));
    let all = texts.collect::<String>();
    for ch in "一二三四五六七八九十百千万億兆".chars() {
        assert!(all.contains(ch), "{ch} が消えた：{all}");
    }
}

/// 変換中に離れた所を指されても、間の文字と飾りに触らない。
#[test]
fn 変換中に離れた所を書き換えても間の文字は残る() {
    let start = || {
        let mut page = page("あい《《うえ》》お");
        page.put_caret(0, 15);
        page.compose(None, "漢字", None);
        page
    };
    let marked = |page: &Page| page.marked().map(|range| page.document().text_in(range));

    let mut composed = start();
    let at = composed.at(0, 3)..composed.at(0, 3);
    assert!(composed.compose(Some(at), "仮", None));
    assert_eq!(composed.body(), "あいうえお漢字");
    assert_eq!(composed.text(), "あ仮いうえお漢字");
    assert_eq!(marked(&composed).as_deref(), Some("仮"));
    composed.compose(None, "名", None);
    let edit = composed.unmark();
    composed.record(edit);
    assert_eq!(composed.body(), "あ名いうえお漢字");
    assert_eq!(marks(&composed, 0), [("うえ", &MarkKind::Emphasis)]);

    let mut inserted = start();
    let range = inserted.at(0, 0)..inserted.at(0, 3);
    let edit = inserted.insert(Some(range), "ん");
    inserted.record(edit);
    assert_eq!(inserted.body(), "んいうえお漢字");
    assert_eq!(marks(&inserted, 0), [("うえ", &MarkKind::Emphasis)]);
    assert!(inserted.undo_once());
    assert_eq!(inserted.body(), "あいうえお漢字");
}

/// 変換で置き換える範囲に、変換の途中でほかの端末の文字が入っても、見ていない文字は消さない。
#[test]
fn 変換の確定で届いた文字を消さない() {
    let mut pair = Pair::new("あいうえお");
    let page = &mut pair.pages[1];
    let range = page.at(0, 3)..page.at(0, 12);
    page.select(range);
    page.compose(None, "漢字", None);
    replace(&mut pair.pages[0], [(0, 6), (0, 6)], "相手");
    pair.settle();
    let page = &mut pair.pages[1];
    assert_eq!(page.text(), "あ漢字お");
    let edit = page.unmark();
    page.record(edit);
    assert_eq!(page.body(), "あい相手うえ漢字お");

    // 範囲の字が消えただけなら、残りを置き換える
    pair.settle();
    let page = &mut pair.pages[1];
    let range = page.at(0, 3)..page.at(0, 18);
    page.select(range);
    page.compose(None, "仮", None);
    replace(&mut pair.pages[0], [(0, 6), (0, 12)], "");
    pair.settle();
    let page = &mut pair.pages[1];
    let edit = page.unmark();
    page.record(edit);
    assert_eq!(page.body(), "あ仮漢字お");
}

/// 変換の途中でロックされても、打った文字は画面に残り、ロックを外せば本文に入る。
#[test]
fn 記録にできなかった変換は画面に残る() {
    let mut page = page("あいう");
    let lock = |page: &mut Page, locked| {
        let node = HOME.node;
        page.replica.push(Op::Lock { node, locked }).unwrap();
    };
    page.put_caret(0, 3);
    page.compose(None, "かん", None);
    lock(&mut page, true);
    let fail = |page: &mut Page, edit: Option<Edit>| {
        let edit = edit.unwrap();
        sync::edit(&mut page.replica, HOME, &edit).unwrap_err();
        page.keep(&edit);
        assert_eq!(page.body(), "あいう");
    };
    let edit = page.insert(None, "漢字");
    fail(&mut page, edit);
    assert_eq!(page.text(), "あ漢字いう");
    let edit = page.unmark();
    fail(&mut page, edit);
    // 次の変換も、取り消しも、残した文字を消さない
    let edit = page.editor.compose(None, "か", None);
    fail(&mut page, edit);
    assert!(page.insert(None, "").is_none());
    assert_eq!(page.text(), "あ漢字いう");
    // 続けて打った文字は後ろにつながり、消すこともできる
    let edit = page.insert(None, "仮名");
    fail(&mut page, edit);
    assert_eq!(page.text(), "あ漢字仮名いう");
    let edit = page.delete(false).unwrap();
    fail(&mut page, edit);
    assert_eq!(page.text(), "あ漢字仮いう");

    lock(&mut page, false);
    assert!(page.compose(None, "め", None));
    assert_eq!(page.body(), "あ漢字仮いう");
    assert_eq!(page.text(), "あ漢字仮めいう");
    let edit = page.unmark();
    page.record(edit);
    assert_eq!(page.body(), "あ漢字仮めいう");
}

/// 変わっていない段落は、組み直さない。
#[test]
fn 変わった段落だけを組み直す() {
    let mut pair = Pair::new("あいう\nかきく\nさしす");
    let page = &mut pair.pages[1];
    page.visible(1000.).unwrap();
    let place = |page: &mut Page, index| page.layout(index).unwrap().chunk_ids();
    let before: Vec<_> = (0..3).map(|index| place(page, index)).collect();
    replace(&mut pair.pages[0], [(1, 3), (1, 3)], "\n");
    replace(&mut pair.pages[0], [(0, 9), (0, 9)], "\n新しい");
    pair.settle();
    let page = &mut pair.pages[1];
    assert_eq!(page.body(), "あいう\n新しい\nか\nきく\nさしす");
    assert_eq!(place(page, 0), before[0]);
    assert_eq!(place(page, 4), before[2]);
}

// --- 単語（#37） ---

#[test]
fn 単語を文字の種類か渡した切れ目で選ぶ() {
    let mut page = page("前の段落\n吾輩は猫である。");
    let mut select = |byte, boundaries: Option<&[usize]>| {
        page.put_caret(1, byte);
        page.select_word(boundaries).unwrap();
        page.document().text_in(page.selection())
    };
    for (byte, word) in [
        (0, "吾輩"),
        (3, "吾輩"),
        (6, "は"),
        (9, "猫"),
        (15, "である"),
        (21, "。"),
    ] {
        assert_eq!(select(byte, None), word);
    }
    assert_eq!(select(15, Some(&[6, 9, 12, 15, 21, 24])), "ある");
}

// --- ぶら下がった字（#112） ---

/// 1行5字で、1行目の終わりの「。」が枠の外にぶら下がる本文。
fn hanging(vertical: bool) -> Page {
    let metrics = tategaki::Metrics {
        vertical,
        line_extent: 100.,
        ..METRICS
    };
    support::open(&parse("あいうえお。かきくけこ。さしすせそ"), metrics)
}

const STOP: usize = "あいうえお".len();
const AFTER_STOP: usize = STOP + "。".len();

#[test]
fn ぶら下がった字の前後にカーソルを置ける() {
    for vertical in [true, false] {
        let mut page = hanging(vertical);
        let first = page.layout(0).unwrap();
        assert_eq!(first.line_count(), 3);
        // 句点の前は5字目の後ろ、句点の後ろは枠の外
        page.put_caret(0, STOP);
        let before = page.caret().unwrap();
        assert_eq!((before.line, before.start), (0, 100.), "縦書き {vertical}");
        page.move_by(Movement::NextCharacter, false).unwrap();
        let after = page.caret().unwrap();
        assert_eq!(
            (page.place(), after.line, after.start),
            ((0, AFTER_STOP), 0, 120.)
        );
        // 次の字へ進むと、次の行の中に入る
        page.move_by(Movement::NextCharacter, false).unwrap();
        assert_eq!(page.place(), (0, AFTER_STOP + "か".len()));
        let next = page.caret().unwrap();
        assert_eq!((next.line, next.start), (1, 20.));
        // 戻ると、ぶら下がった字の後ろ、その前に戻る
        page.move_by(Movement::PreviousCharacter, false).unwrap();
        page.move_by(Movement::PreviousCharacter, false).unwrap();
        assert_eq!(page.place(), (0, STOP));
    }
}

#[test]
fn ぶら下がった字の後ろから行頭と行末と上下に動ける() {
    for vertical in [true, false] {
        let mut page = hanging(vertical);
        page.put_caret(0, AFTER_STOP);
        // 行末は、ぶら下がった字の後ろ。行頭は、行の最初の字の前
        page.move_by(Movement::LineStart, false).unwrap();
        assert_eq!(page.place(), (0, 0));
        page.move_by(Movement::LineEnd, false).unwrap();
        assert_eq!(page.place(), (0, AFTER_STOP));
        assert_eq!(page.caret().unwrap().line, 0);
        // 下の行へ行って戻ると、同じ位置に戻る。枠の外の位置からも、下の行の終わりに入る
        page.move_by(Movement::NextLine, false).unwrap();
        let down = page.caret().unwrap();
        assert_eq!(down.line, 1);
        assert_eq!(page.place().1, AFTER_STOP + "かきくけこ。".len());
        page.move_by(Movement::PreviousLine, false).unwrap();
        assert_eq!(page.place(), (0, AFTER_STOP));
    }
}

#[test]
fn ぶら下がった字の後ろで打つと消せる() {
    for vertical in [true, false] {
        let mut page = hanging(vertical);
        page.put_caret(0, AFTER_STOP);
        page.write("ん");
        assert_eq!(page.body(), "あいうえお。んかきくけこ。さしすせそ");
        // 前向きに消すと、打った字が消える
        page.put_caret(0, AFTER_STOP);
        page.erase(true);
        assert_eq!(page.body(), "あいうえお。かきくけこ。さしすせそ");
        // 後ろ向きに消すと、ぶら下がった字そのものが消えて、次の字が前の行へ上がる
        page.erase(false);
        assert_eq!(page.body(), "あいうえおかきくけこ。さしすせそ");
        let layout = page.layout(0).unwrap();
        assert_eq!(layout.line_count(), 3);
    }
}

#[test]
fn ぶら下がった字は選択の帯と押した位置が合う() {
    for vertical in [true, false] {
        let mut page = hanging(vertical);
        let layout = page.layout(0).unwrap();
        // 句点だけを選ぶと、枠の外の1文字分の帯になる
        let bands = layout.selection(STOP..AFTER_STOP);
        assert_eq!(bands.len(), 1);
        assert_eq!(
            (bands[0].line, bands[0].start, bands[0].end),
            (0, 100., 120.)
        );
        // 行の終わりまでの選択にも、句点が入る
        let bands = layout.selection(0..AFTER_STOP);
        assert_eq!(bands.iter().map(|span| span.end).fold(0., f32::max), 120.);
        // 句点の前半を押すと句点の前、後半と、その先の余白を押すと後ろに入る
        for (inline, byte) in [(105., STOP), (115., AFTER_STOP), (150., AFTER_STOP)] {
            page.click(10., inline, false).unwrap();
            assert_eq!(page.place(), (0, byte), "縦書き {vertical}　{inline}");
        }
        // 押した後ろにカーソルを置くと、1行目の終わりにある
        let caret = page.caret().unwrap();
        assert_eq!((caret.line, caret.start), (0, 120.));
        // 選択を伸ばす
        page.click(10., 20., false).unwrap();
        page.click(10., 150., true).unwrap();
        assert_eq!(
            page.selection(),
            page.at(0, "あ".len())..page.at(0, AFTER_STOP)
        );
    }
}

// --- 場面を行き来しても、元に戻す控えを使える（#468、#379） ---

#[test]
fn 場面を離れて戻っても_元に戻す控えを使える() {
    let mut page = page("前後");
    page.put_caret(0, 3);
    page.write("あ");
    page.write("い");
    assert_eq!(page.body(), "前あい後");
    // 別の場面を開くと、エディタの控えは捨てられる。離れる前に取り出しておく
    let shelved = page.shelve();
    let at = page.viewpoint().unwrap();
    let body = page.replica.view().body(HOME).to_vec();
    page.editor.open_at_viewpoint(&body, &at);
    assert!(!page.can_undo(), "開き直すと、控えは空から始まる");
    // 戻ったとき、離れる前と同じ本文なら、控えを戻せる
    assert!(page.editor.resume(shelved, &body));
    assert!(page.can_undo());
    assert!(page.undo_once());
    assert_eq!(page.body(), "前後");
    assert!(!page.undo_once());
    assert!(page.redo_once());
    assert_eq!(page.body(), "前あい後");
}

#[test]
fn 場面を戻ってから続けて打った字は_離れる前の字とまとめて戻さない() {
    let mut page = page("前後");
    page.put_caret(0, 3);
    page.write("あ");
    let shelved = page.shelve();
    let at = page.viewpoint().unwrap();
    let body = page.replica.view().body(HOME).to_vec();
    page.editor.open_at_viewpoint(&body, &at);
    assert!(page.editor.resume(shelved, &body));
    page.write("い");
    assert_eq!(page.body(), "前あい後");
    assert!(page.undo_once());
    assert_eq!(page.body(), "前あ後", "戻ったあとに打った字だけが消える");
    assert!(page.undo_once());
    assert_eq!(page.body(), "前後");
}

#[test]
fn 離れている間に本文が変わったら_控えは捨てる() {
    let mut pair = Pair::new("あいう");
    pair.pages[0].put_caret(0, 0);
    pair.pages[0].write("X");
    pair.send(0);
    pair.settle();
    let shelved = pair.pages[0].shelve();
    // 離れている間に、ほかの端末が同じ段落に書く
    pair.pages[1].put_caret(0, 0);
    pair.pages[1].write("Y");
    pair.send(1);
    pair.settle();
    let at = pair.pages[0].viewpoint().unwrap();
    let body = pair.pages[0].replica.view().body(HOME).to_vec();
    pair.pages[0].editor.open_at_viewpoint(&body, &at);
    assert!(
        !pair.pages[0].editor.resume(shelved, &body),
        "変わった本文には、古い控えを当てない"
    );
    assert!(!pair.pages[0].can_undo());
    let before = pair.pages[0].body();
    assert!(!pair.pages[0].undo_once());
    assert_eq!(pair.pages[0].body(), before, "戻せない控えで本文が変わった");
}

#[test]
fn 控えを持ち出すと_やり直しの控えも一緒に戻る() {
    let mut page = page("前後");
    page.put_caret(0, 3);
    page.write("あ");
    assert!(page.undo_once());
    assert!(page.can_redo());
    let shelved = page.shelve();
    let at = page.viewpoint().unwrap();
    let body = page.replica.view().body(HOME).to_vec();
    page.editor.open_at_viewpoint(&body, &at);
    assert!(page.editor.resume(shelved, &body));
    // やり直しも一緒に戻る（同じ本文だから、そのまま使える）
    assert!(page.can_redo());
    assert!(page.redo_once());
    assert_eq!(page.body(), "前あ後");
}
