//! ルビと傍点の読み書き。

use std::ops::Range;

use model::{Content, Mark, MarkKind, Style, parse, write};

fn ruby(range: Range<usize>, reading: &str) -> Mark {
    Mark {
        range,
        kind: MarkKind::Ruby(reading.to_owned()),
    }
}

fn emphasis(range: Range<usize>) -> Mark {
    Mark {
        range,
        kind: MarkKind::Emphasis,
    }
}

fn one(source: &str) -> Content {
    let mut all = parse(source);
    assert_eq!(all.len(), 1, "{source}");
    all.remove(0)
}

#[test]
fn 本文の山括弧と縦線は縦線を前に付けて読む() {
    assert_eq!(one("｜《あ》"), Content::plain("《あ》"));
    assert_eq!(one("a｜｜b"), Content::plain("a｜b"));
    assert_eq!(one("｜｜｜《"), Content::plain("｜《"));
    // 前の字にルビが付かない
    assert_eq!(one("漢｜《かん》"), Content::plain("漢《かん》"));
    let content = one("｜｜漢字《かんじ》");
    assert_eq!(content.text, "｜漢字");
    assert_eq!(
        content.marks,
        [ruby("｜".len()..content.text.len(), "かんじ")]
    );
}

#[test]
fn 親文字と傍点の中の縦線と山括弧を戻す() {
    let content = one("｜a｜｜b｜《c《き》");
    assert_eq!(content.text, "a｜b《c");
    assert_eq!(content.marks, [ruby(0..content.text.len(), "き")]);
    let content = one("《《｜《あ｜｜》》");
    assert_eq!(content.text, "《あ｜");
    assert_eq!(content.marks, [emphasis(0..content.text.len())]);
}

#[test]
fn 今までの書き方の読み方は変わらない() {
    let content = one("吾輩は｜猫《ねこ》である。漢字《かんじ》《《傍点》》。｜単独");
    assert_eq!(content.text, "吾輩は猫である。漢字傍点。｜単独");
    assert_eq!(content.marks.len(), 3);
    // 閉じていない・空のものは本文の字として残る
    assert_eq!(one("｜漢字《》").text, "｜漢字《》");
    assert_eq!(one("｜漢字《か").text, "｜漢字《か");
    assert!(
        one("《《》》")
            .marks
            .iter()
            .all(|mark| mark.kind != MarkKind::Emphasis)
    );
}

fn sample() -> Content {
    let text = "吾輩は猫である。名前はまだ無い。";
    let at = |needle: &str| {
        let start = text.find(needle).unwrap();
        start..start + needle.len()
    };
    Content {
        text: text.to_owned(),
        marks: vec![
            ruby(at("吾輩"), "わがはい"),
            emphasis(at("猫")),
            emphasis(at("名前")),
        ],
    }
}

#[test]
fn 書き方ごとに出す() {
    let content = sample();
    let kakuyomu = write(&content, Style::Kakuyomu);
    assert_eq!(
        kakuyomu.line,
        "｜吾輩《わがはい》は《《猫》》である。《《名前》》はまだ無い。"
    );
    assert_eq!(kakuyomu.dropped, 0);
    let aozora = write(&content, Style::Aozora);
    assert_eq!(
        aozora.line,
        "｜吾輩《わがはい》は［＃傍点］猫［＃傍点終わり］である。［＃傍点］名前［＃傍点終わり］はまだ無い。"
    );
    let plain = write(&content, Style::Plain);
    assert_eq!(plain.line, content.text);
    assert_eq!(plain.dropped, 0);
}

#[test]
fn 本文の記号は書き方ごとに書く() {
    let content = Content::plain("《a》｜b※［c］");
    assert_eq!(write(&content, Style::Kakuyomu).line, "｜《a》｜｜b※［c］");
    assert_eq!(write(&content, Style::Plain).line, "《a》｜b※［c］");
    assert_eq!(
        write(&content, Style::Aozora).line,
        "※［＃始め二重山括弧、1-1-52］a※［＃終わり二重山括弧、1-1-53］※［＃縦線、1-1-35］b※［＃米印、1-2-8］※［＃始め角括弧、1-1-46］c※［＃終わり角括弧、1-1-47］"
    );
}

#[test]
fn ルビと傍点が同じ字に付くと傍点を落として数える() {
    let content = Content {
        text: "あいうえお".to_owned(),
        marks: vec![emphasis(0..15), ruby(3..9, "x")],
    };
    let kakuyomu = write(&content, Style::Kakuyomu);
    assert_eq!(kakuyomu.line, "《《あ》》｜いう《x》《《えお》》");
    assert_eq!(kakuyomu.dropped, 1);
    // 青空文庫の形では、傍点の中に収まるルビは両方書く
    let aozora = write(&content, Style::Aozora);
    assert_eq!(aozora.line, "［＃傍点］あ｜いう《x》えお［＃傍点終わり］");
    assert_eq!(aozora.dropped, 0);
    // はみ出すときは、ルビを残す
    let partly = Content {
        text: "あいうえお".to_owned(),
        marks: vec![emphasis(0..6), ruby(3..9, "x")],
    };
    let aozora = write(&partly, Style::Aozora);
    assert_eq!(aozora.line, "［＃傍点］あ［＃傍点終わり］｜いう《x》えお");
    assert_eq!(aozora.dropped, 1);
}

#[test]
fn 書けない飾りは落として数える() {
    let reading = Content {
        text: "漢字".to_owned(),
        marks: vec![ruby(0..6, "か》ん")],
    };
    let written = write(&reading, Style::Kakuyomu);
    assert_eq!((written.line.as_str(), written.dropped), ("漢字", 1));
    let bar = Content {
        text: "｜漢".to_owned(),
        marks: vec![ruby(0..6, "かん")],
    };
    assert_eq!(write(&bar, Style::Kakuyomu).dropped, 1);
    assert_eq!(write(&bar, Style::Aozora).dropped, 0);
    let end = Content {
        text: "a》".to_owned(),
        marks: vec![emphasis(0..4)],
    };
    assert_eq!(write(&end, Style::Kakuyomu).dropped, 1);
}

/// 乱数。種を固定して、同じ並びを毎回出す。
struct Rng(u64);

impl Rng {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

fn paragraph(rng: &mut Rng) -> Content {
    const LETTERS: [&str; 16] = [
        "あ",
        "い",
        "漢",
        "字",
        "a",
        "b",
        "《",
        "》",
        "｜",
        "《",
        "》",
        "｜",
        "😀",
        "👨‍👩‍👧",
        "、",
        "々",
    ];
    let count = rng.next(14);
    let mut text = String::new();
    let mut edges = vec![0];
    for _ in 0..count {
        text.push_str(LETTERS[rng.next(LETTERS.len())]);
        edges.push(text.len());
    }
    let mut marks = Vec::new();
    // ルビと傍点は別々に、重ならないように付ける。両者は重なってよい
    for kind in 0..2 {
        let mut from = 0;
        while from + 1 < edges.len() && rng.next(3) != 0 {
            let start = from + rng.next(edges.len() - from - 1);
            let end = start + 1 + rng.next((edges.len() - start - 1).min(4));
            let range = edges[start]..edges[end];
            marks.push(if kind == 0 {
                let readings = ["よみ", "か", "《", "》", "｜", "あ｜い", "👨‍👩‍👧"];
                ruby(range, readings[rng.next(readings.len())])
            } else {
                emphasis(range)
            });
            from = end;
        }
    }
    marks.sort_by(|a, b| (a.range.start, &a.kind).cmp(&(b.range.start, &b.kind)));
    let content = Content { text, marks };
    assert!(content.is_valid(), "{content:?}");
    content
}

#[test]
fn でたらめな段落をカクヨムの形で書いて読むと元に戻る() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut exact, mut lossy) = (0, 0);
    for _ in 0..5000 {
        let original = paragraph(&mut rng);
        let written = write(&original, Style::Kakuyomu);
        assert!(!written.line.contains('\n'));
        // 空の行は、`parse` では段落にならない
        let back = if written.line.is_empty() {
            vec![Content::default()]
        } else {
            parse(&written.line)
        };
        assert_eq!(back.len(), 1, "{original:?} → {}", written.line);
        if written.dropped == 0 {
            assert_eq!(back[0], original, "{}", written.line);
            exact += 1;
        } else {
            // 落としたときも、本文の字は変わらない
            assert_eq!(back[0].text, original.text, "{}", written.line);
            lossy += 1;
        }
    }
    // 落とさずに戻る段落も、落とす段落も、十分に試されていること
    assert!(exact > 1500 && lossy > 100, "{exact} {lossy}");
}

#[test]
fn 文字だけの書き方は本文だけを出し落とした数に入れない() {
    let mut rng = Rng(7);
    for _ in 0..500 {
        let original = paragraph(&mut rng);
        let written = write(&original, Style::Plain);
        assert_eq!(written.line, original.text);
        assert_eq!(written.dropped, 0);
    }
}
