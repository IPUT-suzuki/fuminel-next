//! でたらめな書き換えを続けても、画面用の本文と、記録を当てた本文が同じになるか。

mod support;

use std::collections::HashMap;

use model::{Change, Mark, MarkKind, Op};
use support::{FONT, HOME, METRICS, Page, Pair, Random, page};
use tategaki::{Movement, Pos, Typesetter};

const SOURCE: &str = "吾輩《わがはい》は猫で《《ある》》。\n名前は12まだ無い。\n\nhello——1⃣";
const PIECES: [&str; 12] = [
    "あ",
    "𠮷",
    "\n",
    "か\nき",
    "ab",
    "、」",
    "1",
    "⃣",
    "——",
    "\n\n",
    "漢字",
    "か\u{3099}",
];
const MOVEMENTS: [Movement; 8] = [
    Movement::NextCharacter,
    Movement::PreviousCharacter,
    Movement::NextLine,
    Movement::PreviousLine,
    Movement::LineStart,
    Movement::LineEnd,
    Movement::DocumentStart,
    Movement::DocumentEnd,
];

/// 画面に出ている所の範囲。
fn somewhere(page: &Page, random: &mut Random) -> std::ops::Range<Pos> {
    let document = page.document();
    let length = document.utf16_len();
    let from = random.below(length + 1);
    let to = (from + random.below(5)).min(length);
    document.pos_from_utf16(from)..document.pos_from_utf16(to)
}

#[derive(Debug, Default)]
struct Counts(HashMap<&'static str, usize>);

impl Counts {
    fn add(&mut self, name: &'static str, happened: bool) {
        *self.0.entry(name).or_default() += usize::from(happened);
    }
}

/// 打つ、消す、選ぶ、動く、元に戻すのどれかを行う。
fn edit(page: &mut Page, random: &mut Random, counts: &mut Counts) {
    let composing = page.marked().is_some();
    match random.below(20) {
        0..4 => page.write(random.pick(&PIECES)),
        4..6 => {
            let range = somewhere(page, random);
            let edit = page.insert(Some(range), random.pick(&PIECES));
            page.record(edit);
        }
        6..10 => {
            let range = (random.below(4) == 0).then(|| somewhere(page, random));
            let text = *random.pick(&["k", "か", "かん", "漢𠮷", "", "か\nん"]);
            let selected = (random.below(3) == 0).then(|| random.below(2)..random.below(3) + 1);
            page.compose(range.clone(), text, selected);
            if let Some(marked) = page.marked() {
                let shown = page.document().text_in(marked);
                assert!(range.is_some() || shown == text.replace('\n', ""));
                counts.add("変換の途中", true);
            }
        }
        10..12 => {
            let edit = page.unmark();
            counts.add("変換の確定", edit.is_some());
            page.record(edit);
        }
        12..14 => page.erase(random.below(2) == 0),
        14 => {
            let range = somewhere(page, random);
            page.select(range);
        }
        15 => {
            let movement = *random.pick(&MOVEMENTS);
            page.move_by(movement, random.below(3) == 0).unwrap();
        }
        _ => {
            for _ in 0..random.below(6) {
                counts.add("元に戻す", page.undo_once());
            }
            for _ in 0..random.below(6) {
                counts.add("やり直す", page.redo_once());
            }
        }
    }
    counts.add("変換中のほかの操作", composing);
}

/// エディタを通さない変更。飾り、目印、段落の移動、ぶつかった段落を選ぶ。
fn other(page: &mut Page, random: &mut Random, counts: &mut Counts) {
    let body = page.replica.view().body(HOME);
    let conflict = body.iter().find(|p| !p.others.is_empty());
    let op = if let Some(paragraph) = conflict.filter(|_| random.below(2) == 0) {
        let versions: Vec<_> = paragraph.variants().map(|v| v.version).collect();
        let keep = (random.below(5) > 0).then(|| *random.pick(&versions));
        let drop = versions.into_iter().filter(|v| Some(*v) != keep).collect();
        counts.add("ぶつかった段落を選ぶ", true);
        Op::Resolve {
            para: paragraph.id,
            keep,
            drop,
        }
    } else {
        let shown: Vec<_> = body.iter().filter(|p| p.main.is_some()).collect();
        let Some(paragraph) = (!shown.is_empty()).then(|| *random.pick(&shown)) else {
            return;
        };
        let main = paragraph.main.as_ref().unwrap();
        let text = &main.content.text;
        let mut ends: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
        ends.push(text.len());
        let from = random.below(ends.len());
        let to = (from + random.below(4)).min(ends.len() - 1);
        let range = ends[from]..ends[to];
        match random.below(6) {
            0 => Op::MovePara {
                para: paragraph.id,
                home: HOME,
                order: random.pick(&shown).order.clone(),
            },
            1 => Op::Edit {
                para: paragraph.id,
                from: main.version,
                changes: vec![Change::Unmark(range)],
            },
            _ if range.is_empty() => return,
            2 | 3 => Op::Anchor {
                places: vec![(paragraph.id, main.version, range)],
            },
            kind => {
                let kind = if kind == 4 {
                    MarkKind::Emphasis
                } else {
                    MarkKind::Ruby("よみ".into())
                };
                Op::Edit {
                    para: paragraph.id,
                    from: main.version,
                    changes: vec![Change::Mark(Mark { range, kind })],
                }
            }
        }
    };
    page.replica.push(op).unwrap();
    page.editor.refresh(page.replica.view().body(HOME));
    page.check();
}

/// カーソルが本文の中にあり、組んだ結果が、今の本文を組み直したものと同じか。
fn check_screen(page: &mut Page, fresh: &mut Typesetter) {
    page.reveal_caret(300.).unwrap();
    page.caret().unwrap();
    for pos in [page.selection().start, page.selection().end] {
        let (index, byte) = page.document().locate(pos);
        assert_eq!(page.at(index, byte), pos, "位置が本文の中にある");
    }
    for (index, _) in page.visible(300.).unwrap() {
        let content = page.document().paragraphs()[index].content().clone();
        let expected = fresh.layout(&content).unwrap();
        let glyphs = |glyphs: &[tategaki::Glyph]| format!("{glyphs:?}");
        let found = page.layout(index).unwrap();
        assert_eq!(glyphs(found.glyphs()), glyphs(expected.glyphs()));
    }
}

#[test]
fn でたらめに書き換えても本文と同じ() {
    let mut fresh = Typesetter::new(FONT.to_vec(), METRICS).unwrap();
    let mut counts = Counts::default();
    for seed in 0..30 {
        let mut random = Random(seed);
        let mut pair = Pair::new(SOURCE);
        for step in 0..500 {
            let index = random.below(2);
            match random.below(10) {
                0..6 => edit(&mut pair.pages[index], &mut random, &mut counts),
                6 => other(&mut pair.pages[index], &mut random, &mut counts),
                7 => pair.send(index),
                _ => {
                    for _ in 0..random.below(6) {
                        let composing = pair.pages[index].marked().is_some();
                        let found = pair.receive(index);
                        counts.add("変換の途中に届く", found && composing);
                        counts.add("届く", found);
                    }
                }
            }
            if step % 10 == 0 {
                check_screen(&mut pair.pages[index], &mut fresh);
            }
        }
        for page in &mut pair.pages {
            assert!(page.insert(None, "").is_none());
            page.check();
        }
        pair.settle();
        let mut paras = pair.pages.iter().map(|page| {
            let shown = page.document().paragraphs().iter();
            shown
                .map(|p| (p.id(), p.content().clone()))
                .collect::<Vec<_>>()
        });
        assert_eq!(paras.next(), paras.next());
        // 戻せるだけ戻しても、本文と食い違わない
        while pair.pages[0].undo_once() {}
        while pair.pages[0].redo_once() {}
    }
    println!("{counts:?}");
    assert!(counts.0.values().all(|count| *count > 200), "{counts:?}");
}

/// 2台がそれぞれ自分の文字だけを足したり消したりする。元に戻しても、相手の文字は増えも減りもしない。
#[test]
fn 元に戻しても相手の文字は変わらない() {
    let (mut undone, mut redone) = (0, 0);
    for seed in 0..20 {
        let mut random = Random(seed);
        let mut pair = Pair::new("一二三四五\n六七八九十\n百千万億兆");
        for _ in 0..300 {
            let index = random.below(2);
            let own = |ch: char| match index {
                0 => ch.is_ascii_lowercase(),
                _ => ('あ'..='ん').contains(&ch),
            };
            match random.below(8) {
                0..4 => {
                    let page = &mut pair.pages[index];
                    if random.below(2) == 0 {
                        let at = somewhere(page, &mut random).start;
                        page.select(at..at);
                    }
                    let pieces = [["a", "bc", "d"], ["あ", "いう", "え"]];
                    page.write(random.pick(&pieces[index]));
                }
                4 => {
                    let page = &mut pair.pages[index];
                    for _ in 0..random.below(3) {
                        let (at, byte) = page.place();
                        let text = page.document().paragraphs()[at].text();
                        if text[..byte].chars().next_back().is_some_and(own) {
                            page.erase(false);
                        }
                    }
                }
                5 => {
                    let page = &mut pair.pages[index];
                    let others = |page: &Page| page.body().replace(own, "");
                    let before = others(page);
                    for _ in 0..random.below(5) {
                        undone += usize::from(page.undo_once());
                    }
                    for _ in 0..random.below(5) {
                        redone += usize::from(page.redo_once());
                    }
                    assert_eq!(others(page), before, "{seed}");
                }
                6 => pair.send(index),
                _ => while pair.receive(index) {},
            }
        }
    }
    assert!(undone > 500 && redone > 300, "{undone} {redone}");
}

/// 1台だけで書いたなら、すべて戻すと始めの本文に、すべてやり直すと最後の本文になる。
#[test]
fn すべて戻すと始めの本文になる() {
    type Contents = Vec<(String, Vec<Mark>)>;
    let contents = |page: &Page| -> Contents {
        let paragraphs = page.document().paragraphs().iter();
        let contents = paragraphs.map(|p| (p.text().to_owned(), p.marks().to_vec()));
        contents.collect()
    };
    for seed in 0..40 {
        let mut random = Random(seed);
        let mut page = page(SOURCE);
        let para = page.document().paragraphs()[0].id();
        sync::anchor(
            &mut page.replica,
            HOME,
            Pos { para, byte: 3 },
            Pos { para, byte: 12 },
        )
        .unwrap();
        page.editor.refresh(page.replica.view().body(HOME));
        let first = contents(&page);
        let mut counts = Counts::default();
        for _ in 0..60 {
            edit(&mut page, &mut random, &mut counts);
        }
        assert!(page.insert(None, "").is_none());
        while page.redo_once() {}
        let last = contents(&page);
        while page.undo_once() {}
        assert_eq!(contents(&page), first, "{seed}");
        while page.redo_once() {}
        assert_eq!(contents(&page), last, "{seed}");
    }
}
