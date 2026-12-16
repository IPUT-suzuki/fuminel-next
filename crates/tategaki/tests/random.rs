//! でたらめな書き換えを続けても、画面用の本文と、記録を当てた本文が同じになるか。

mod support;

use std::{
    collections::{HashMap, HashSet},
    panic::{AssertUnwindSafe, catch_unwind},
};

use model::{Change, Mark, MarkKind, Op, Order};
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

/// 打つ、消す、選ぶ、動く、飾る、元に戻すのどれかを行う。
fn edit(page: &mut Page, random: &mut Random, counts: &mut Counts) {
    let composing = page.marked().is_some();
    match random.below(23) {
        20.. => {
            if !composing {
                let range = somewhere(page, random);
                page.select(range);
            }
            let changed = match random.below(5) {
                0 | 1 => page.dot(true),
                2 => page.dot(false),
                3 => page.read_as(""),
                _ => page.read_as(random.pick(&["よみ", "ルビ"])),
            };
            assert!(!(changed && composing));
            counts.add("飾り", changed);
        }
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
            let confirmed = page.compose(range.clone(), text, selected);
            counts.add("変換の確定", confirmed);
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
        let (found, expected) = (found.glyphs(), expected.glyphs());
        assert_eq!(found.len(), expected.len());
        // 切れごとに座標の原点が違うので、小数の最後の桁は違うことがある
        let close = |a: f32, b: f32| (a - b).abs() < 0.01;
        for (a, b) in found.iter().zip(&expected) {
            let same = (a.id, a.kind) == (b.id, b.kind)
                && close(a.inline, b.inline)
                && close(a.block, b.block)
                && close(a.size, b.size);
            assert!(same, "{}\n{}", glyphs(&found), glyphs(&expected));
        }
    }
}

#[test]
fn でたらめに書き換えても本文と同じ() {
    run(SOURCE, None, 30, 500, 200);
}

/// 長い段落を、短い窓で切れに分けて組む。打つ・消す・飾る・戻すを重ねても、組み直したものと同じ。
#[test]
fn 切れに分けて組んでも本文と同じ() {
    let long = "吾輩《わがはい》は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。\
        何でも薄暗いじめじめした所で《《ニャーニャー》》泣いていた事だけは記憶している。12月に1\
        3人と会った。hello——world、そして——。";
    let source = format!("{long}{long}{long}\n短い段落\n{long}{long}");
    run(&source, Some(30), 12, 400, 20);
}

fn run(source: &str, window: Option<usize>, seeds: u64, steps: usize, floor: usize) {
    let mut fresh = Typesetter::new(FONT.to_vec(), METRICS).unwrap();
    let mut counts = Counts::default();
    for seed in 0..seeds {
        let mut random = Random(seed);
        let mut pair = Pair::windowed(source, window);
        for step in 0..steps {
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
            if window.is_some() && random.below(3) == 0 {
                // 残りを少しずつ組む。途中で止まっても、組み直したものと同じ
                let mut budget = random.below(3);
                let more = pair.pages[index].lay_rest(|| {
                    let stop = budget == 0;
                    budget = budget.saturating_sub(1);
                    stop
                });
                counts.add("残りを組む", more.unwrap());
            }
            if step % 10 == 0 {
                check_screen(&mut pair.pages[index], &mut fresh);
                let page = &mut pair.pages[index];
                let all = if window.is_some() {
                    page.document().paragraphs().len()
                } else {
                    0
                };
                for paragraph in 0..all {
                    let long = page.document().paragraphs()[paragraph].text().len() > 600;
                    let chunks = page.layout(paragraph).unwrap().chunk_ids().len();
                    counts.add("切れが複数", long && chunks > 1);
                }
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
    assert!(counts.0.values().all(|count| *count > floor), "{counts:?}");
}

/// 打つ文字をすべて違う字にして、どの字が消えたか、二重になったかを数えられるようにした2台。
struct Letters {
    pair: Pair,
    next: u32,
    /// 利用者が消したか、打ったのを元に戻した字。どの端末でも、残っていなくてよい
    gone: HashSet<char>,
    /// 端末ごとの、打った字と、消した字。元に戻す・やり直すで動いてよい
    own: [HashSet<char>; 2],
    /// 消したあとに戻した字。戻すと新しく打った文字として入るので、ほかの端末が同時に同じ段落を
    /// 分けているか、同じ字を消して戻していると、届いたときに本文に2つ並ぶ
    restored: HashSet<char>,
    /// 端末ごとの、消したのに、届いた変更で戻ってきた字
    returned: [HashSet<char>; 2],
    /// 消した行が、ほかの端末で書き直されて戻ってきたあとに、元の行も戻した回数。共通の字が2つになる。
    /// 行の半分が同じなら、元の行は戻さない
    rewritten: usize,
    /// 届いたときに2つ並んだ字。片方を消して戻せば、また2つになる
    doubled: HashSet<char>,
    /// 端末ごとの、今の変換が隠している本文の字
    hidden: [HashSet<char>; 2],
    /// 最後の操作で、傍点が付いたか外れた字
    redotted: HashSet<char>,
    /// 端末ごとの、自分の操作で飾りが変わった字。元に戻す・やり直すで飾りが変わってよい
    restyled: [HashSet<char>; 2],
    /// まだ使っていないルビの読み
    reading: usize,
}

/// 字ごとの、傍点とルビの読み。
fn decorated(page: &Page) -> HashMap<char, (bool, Option<String>)> {
    let body = page.replica.view().body(HOME).iter();
    let contents = body.filter_map(|p| Some(&p.main.as_ref()?.content));
    let letters = contents.flat_map(|content| {
        content.text.char_indices().map(|(at, ch)| {
            let range = at..at + ch.len_utf8();
            let reading = content.rubies(&range).next().map(str::to_owned);
            (ch, (content.is_emphasized(&range), reading))
        })
    });
    letters.collect()
}

fn letters(text: &str) -> HashSet<char> {
    text.chars().filter(|ch| !"\n|".contains(*ch)).collect()
}

/// 飾りごとの、付いている文字。
fn marked_texts(page: &Page) -> Vec<String> {
    let paragraphs = page.document().paragraphs().iter();
    let texts = paragraphs.flat_map(|paragraph| {
        let marks = paragraph.marks().iter();
        marks.map(|mark| paragraph.text()[mark.range.clone()].to_owned())
    });
    texts.collect()
}

/// 本文、ぶつかった段落、ゴミ箱のどこかにある文字。
fn everything(page: &Page) -> HashSet<char> {
    let view = page.replica.view();
    let body = view.body(HOME).iter().flat_map(|p| p.variants());
    let texts = body.map(|variant| &variant.content.text);
    let loose = view.loose.values().map(|loose| &loose.content.text);
    texts.chain(loose).flat_map(|text| letters(text)).collect()
}

/// 2つ以上ある字。
fn doubled(text: &str) -> HashSet<char> {
    let mut seen = HashSet::new();
    let letters = text.chars().filter(|ch| *ch != '\n');
    letters.filter(|ch| !seen.insert(*ch)).collect()
}

impl Letters {
    /// 1文字から3文字の、まだ使っていない字。改行が混ざることがある。
    fn fresh(&mut self, random: &mut Random) -> String {
        let mut text = String::new();
        for _ in 0..=random.below(3) {
            if random.below(3) == 0 {
                text.push('\n');
            } else {
                text.extend(char::from_u32(self.next));
                self.next += 1;
            }
        }
        text
    }

    /// `index` 台目で1つ行い、`allowed` のほかの字が消えず、どの字も二重にならないことを見る。
    /// 飾りの変わった字を返す。
    fn check(
        &mut self,
        index: usize,
        act: impl FnOnce(&mut Pair),
        allowed: impl FnOnce(&Self) -> HashSet<char>,
    ) -> HashSet<char> {
        let old_style = decorated(&self.pair.pages[index]);
        let before = self.pair.pages[index].body();
        let all = everything(&self.pair.pages[index]);
        let allowed = allowed(self);
        act(&mut self.pair);
        let page = &self.pair.pages[index];
        let after = page.body();
        let (old, new) = (letters(&before), letters(&after));
        let lost: HashSet<_> = old.difference(&new).copied().collect();
        assert!(lost.is_subset(&allowed), "{lost:?}\n{before:?}\n{after:?}");
        let added = new.difference(&old).filter(|ch| self.gone.contains(ch));
        self.restored.extend(added);
        let doubled = &doubled(&after) - &self.doubled;
        self.rewritten += usize::from(!doubled.is_empty());
        assert!(
            doubled.is_subset(&self.returned[index]),
            "{doubled:?} が二重になった\n{before:?}\n{after:?}"
        );
        self.doubled.extend(doubled);
        // 残った字の順番も変わらない
        let kept = |text: &str, other: &HashSet<char>| -> String {
            let kept = text.chars().filter(|ch| other.contains(ch));
            kept.filter(|ch| !self.doubled.contains(ch)).collect()
        };
        assert_eq!(kept(&before, &new), kept(&after, &old));
        assert!(
            all.difference(&lost)
                .all(|ch| everything(page).contains(ch))
        );
        self.own[index].extend(new.difference(&old));
        self.own[index].extend(&lost);
        self.gone.extend(lost);
        // 2つある字は、どちらの飾りか分からない
        let style = decorated(page).into_iter();
        let style = style.filter(|(ch, _)| !self.doubled.contains(ch));
        let changed = style.filter(|(ch, new)| old_style.get(ch).is_some_and(|old| old != new));
        let changed: HashMap<_, _> = changed.collect();
        let dots = changed.iter().filter(|(ch, new)| old_style[*ch].0 != new.0);
        self.redotted = dots.map(|(ch, _)| *ch).collect();
        let changed: HashSet<_> = changed.into_keys().collect();
        self.restyled[index].extend(&changed);
        changed
    }

    /// 文字だけの書き換えを行う。残った字の傍点は変わらない。
    fn rewrite(
        &mut self,
        index: usize,
        act: impl FnOnce(&mut Pair),
        allowed: impl FnOnce(&Self) -> HashSet<char>,
    ) {
        self.check(index, act, allowed);
        let redotted = &self.redotted;
        assert!(redotted.is_empty(), "{redotted:?} の傍点が変わった");
    }

    /// 選んだ字だけに傍点を付けるか外す。または、選んだ字と、それにかかるルビの字だけのルビを変える。
    fn decorate(&mut self, index: usize, random: &mut Random) -> bool {
        let page = &mut self.pair.pages[index];
        let range = somewhere(page, random);
        page.select(range);
        let chosen = letters(&page.document().text_in(page.selection()));
        let one = page.decorations().unwrap().takes_ruby;
        let old = decorated(page);
        let (dots, on) = (random.below(2) == 0, random.below(3) > 0);
        self.reading += 1;
        let reading = if on {
            self.reading.to_string()
        } else {
            String::new()
        };
        let act = |pair: &mut Pair| {
            let page = &mut pair.pages[index];
            let _ = if dots {
                page.dot(on)
            } else {
                page.read_as(&reading)
            };
        };
        let changed = self.check(index, act, |_| HashSet::new());
        let new = decorated(&self.pair.pages[index]);
        // 2つある字は、どちらの飾りか分からない
        if !chosen.is_disjoint(&self.doubled) {
            return !changed.is_empty();
        }
        let touched: HashSet<_> = chosen.iter().filter_map(|ch| old[ch].1.clone()).collect();
        for (ch, (dot, ruby)) in &new {
            if self.doubled.contains(ch) {
                continue;
            }
            let (old_dot, old_ruby) = &old[ch];
            let inside = chosen.contains(ch);
            assert_eq!(*dot, if dots && inside { on } else { *old_dot });
            let whole = old_ruby.as_ref().is_some_and(|old| touched.contains(old));
            if !dots && (one || !on) && (inside || whole) {
                assert_eq!(*ruby, on.then(|| reading.clone()));
            } else if !whole {
                assert_eq!(ruby, old_ruby);
            }
        }
        !changed.is_empty()
    }

    fn receive(&mut self, index: usize) -> bool {
        let before = everything(&self.pair.pages[index]);
        let old = letters(&self.pair.pages[index].body());
        let found = self.pair.receive(index);
        let new = letters(&self.pair.pages[index].body());
        self.returned[index].extend(&(&new - &old) & &self.gone);
        self.agree(index, &before);
        found
    }

    /// 送受信のあと、だれも消していない字がすべて残り、本文のどの字も二重になっていない。
    fn agree(&mut self, index: usize, before: &HashSet<char>) {
        let page = &self.pair.pages[index];
        let after = everything(page);
        let mut lost = before.difference(&after);
        assert!(
            lost.all(|ch| self.gone.contains(ch)),
            "{before:?} {after:?}"
        );
        let doubled = doubled(&page.body());
        assert!(
            doubled.is_subset(&(&self.restored | &self.doubled)),
            "{doubled:?} が二重になった\n{:?}",
            page.body()
        );
        self.doubled.extend(doubled);
    }

    fn step(&mut self, random: &mut Random, counts: &mut Counts) {
        let index = random.below(2);
        let composing = self.pair.pages[index].marked().is_some();
        let range = somewhere(&self.pair.pages[index], random);
        let inside = self.pair.pages[index].document().text_in(range.clone());
        let inside = move |letters: &Self| &self::letters(&inside) | &letters.hidden[index];
        match random.below(23) {
            20.. if !composing => counts.add("飾り", self.decorate(index, random)),
            0..5 => {
                let text = self.fresh(random);
                let range = match random.below(3) {
                    0 => Some(range),
                    1 => Some(range.start..range.start),
                    _ => None,
                };
                let page = &self.pair.pages[index];
                let selection = page.document().text_in(page.selection());
                // 変換中でなければ、打った文字がどこに入るかまで、段落の切れ目も含めて分かる
                let expected = (!composing).then(|| {
                    let range = range.clone().unwrap_or(page.selection());
                    let document = page.document();
                    document.text_in(document.start()..range.start)
                        + &text
                        + &document.text_in(range.end..document.end())
                });
                let write = |pair: &mut Pair| {
                    let page = &mut pair.pages[index];
                    let edit = page.insert(range, &text);
                    page.record(edit);
                };
                self.rewrite(index, write, |all| &inside(all) | &letters(&selection));
                if let Some(expected) = expected {
                    assert_eq!(self.pair.pages[index].body(), expected);
                }
            }
            5..8 => {
                let text = self.fresh(random).replace('\n', "");
                let range = (random.below(2) == 0).then_some(range);
                let page = &self.pair.pages[index];
                let screen = letters(&page.text());
                let marked = page.marked().map(|range| page.document().text_in(range));
                let asked = range.clone().unwrap_or(page.selection());
                let asked = letters(&page.document().text_in(asked));
                let act = |pair: &mut Pair| {
                    let confirmed = pair.pages[index].compose(range, &text, None);
                    counts.add("離れた所で変換を始める", confirmed);
                };
                self.rewrite(index, act, |all| all.hidden[index].clone());
                // 本文にあるのに画面から消えるのは、指した範囲の文字だけ
                let page = &self.pair.pages[index];
                let shown = letters(&page.text());
                let body = letters(&page.body());
                let covered: HashSet<_> = screen.difference(&shown).copied().collect();
                let covered = &covered & &body;
                let marked = letters(&marked.unwrap_or_default());
                assert!(covered.is_subset(&(&asked | &marked)), "{covered:?}");
                let hidden = &(&asked | &self.hidden[index]) & &body;
                self.hidden[index] = hidden;
            }
            8..10 => {
                let unmark = |pair: &mut Pair| {
                    let edit = pair.pages[index].unmark();
                    counts.add("変換の確定", edit.is_some());
                    pair.pages[index].record(edit);
                };
                self.rewrite(index, unmark, |all| all.hidden[index].clone());
            }
            10 | 11 => {
                let forward = random.below(2) == 0;
                let page = &self.pair.pages[index];
                let (document, selection) = (page.document(), page.selection());
                let target = if selection.start != selection.end {
                    document.text_in(selection)
                } else if forward {
                    let rest = document.text_in(selection.end..document.end());
                    rest.chars().take(1).collect()
                } else {
                    let rest = document.text_in(document.start()..selection.start);
                    rest.chars().next_back().into_iter().collect()
                };
                let erase = |pair: &mut Pair| pair.pages[index].erase(forward);
                self.rewrite(index, erase, |all| &letters(&target) | &all.hidden[index]);
            }
            12 => {
                self.pair.pages[index].select(range);
                return;
            }
            13 => {
                let page = &mut self.pair.pages[index];
                let before = everything(page);
                let body = page.replica.view().body(HOME);
                let (para, beside) = (random.pick(body).id, random.below(body.len()));
                // 半分は、わざと同じ鍵にする
                let order = match random.below(2) {
                    0 => body[beside].order.clone(),
                    _ => {
                        let next = body.get(beside + 1).map(|p| &p.order);
                        Order::between(Some(&body[beside].order), next, index as u16 + 1)
                    }
                };
                let home = HOME;
                page.replica
                    .push(Op::MovePara { para, home, order })
                    .unwrap();
                page.editor.refresh(page.replica.view().body(HOME));
                page.check();
                counts.add("段落の移動", true);
                self.agree(index, &before);
                return;
            }
            14..16 if !composing => {
                for step in 0..random.below(10) {
                    let turn = |pair: &mut Pair| {
                        let page = &mut pair.pages[index];
                        if step < 5 {
                            counts.add("元に戻す", page.undo_once());
                        } else {
                            counts.add("やり直す", page.redo_once());
                        }
                    };
                    let mine = &self.restyled[index] | &self.own[index];
                    let marked = marked_texts(&self.pair.pages[index]);
                    let changed = self.check(index, turn, |all| all.own[index].clone());
                    let redotted = &self.redotted;
                    assert!(
                        redotted.is_subset(&mine),
                        "{redotted:?} の傍点は自分が変えていない"
                    );
                    // 戻す文字が相手のルビの中にあれば、打ったり消したりしたときと同じ決まりで外れる
                    let body = self.pair.pages[index].body();
                    let cut = marked.iter().filter(|text| {
                        !body.contains(*text) || !letters(text).is_disjoint(&self.doubled)
                    });
                    let cut: HashSet<_> = cut.flat_map(|text| letters(text)).collect();
                    let others = &(&changed - &mine) - &cut;
                    assert!(others.is_empty(), "{others:?} の飾りは自分が変えていない");
                    counts.add("元に戻す・やり直すで飾りが変わる", !changed.is_empty());
                }
            }
            14..17 => self.pair.send(index),
            _ => {
                for _ in 0..random.below(6) {
                    counts.add("届く", self.receive(index));
                }
                return;
            }
        }
        if self.pair.pages[index].marked().is_none() {
            self.hidden[index].clear();
        }
    }
}

/// 打つ、変換する、消す、飾る、段落を分ける・つなぐ・動かす、元に戻す・やり直す、送受信を2台で混ぜる。
/// どの操作のあとも、自分が消していない文字は消えず、本文の文字は二重にならない。元に戻す・やり直すは、
/// 自分が変えていない飾りを変えない。
///
/// 回数は `EDIT_RUNS`、始めの種は `EDIT_SEED` で変えられる。
#[test]
fn 消していない文字は消えず二重にもならない() {
    let setting = |name, default| {
        std::env::var(name).map_or(default, |value| value.parse().expect("数を入れる"))
    };
    let (first, runs) = (setting("EDIT_SEED", 0), setting("EDIT_RUNS", 100));
    let mut counts = Counts::default();
    let mut rewritten = 0;
    for seed in first..first + runs {
        let mut random = Random(seed);
        let mut letters = Letters {
            pair: Pair::new("一二三四五\n六七八九十\n百千万億兆"),
            next: 0xac00,
            gone: HashSet::new(),
            own: Default::default(),
            restored: HashSet::new(),
            returned: Default::default(),
            rewritten: 0,
            doubled: HashSet::new(),
            hidden: Default::default(),
            redotted: HashSet::new(),
            restyled: Default::default(),
            reading: 0,
        };
        let run = AssertUnwindSafe(|| {
            for _ in 0..200 {
                letters.step(&mut random, &mut counts);
            }
            for page in &mut letters.pair.pages {
                assert!(page.insert(None, "").is_none());
            }
            letters.pair.settle();
            let mut typed = self::letters("一二三四五六七八九十百千万億兆");
            typed.extend(letters.own.iter().flatten());
            for index in 0..2 {
                letters.agree(index, &typed);
            }
        });
        assert!(
            catch_unwind(run).is_ok(),
            "失敗した種：EDIT_SEED={seed} EDIT_RUNS=1"
        );
        rewritten += letters.rewritten;
    }
    println!("{counts:?} 書き直されて戻った行：{rewritten}");
    let enough = counts.0.values().all(|count| *count as u64 > runs);
    assert!(runs < 100 || enough, "{counts:?}");
    assert!(rewritten as u64 <= runs / 20 + 1, "{rewritten}");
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
