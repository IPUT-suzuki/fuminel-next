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
    let place = |page: &mut Page, index| page.layout(index).unwrap().glyphs().as_ptr();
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
