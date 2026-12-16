//! 探す・置き換える・まとめて戻す。

use std::{ops::Range, time::Instant};

use app::{FoundKind, ReplaceError, Replaced, Scope, around, find, replace};
use model::{
    Change, Content, Home, Kind, Mark, MarkKind, NodeId, Op, OpId, Order, ParaId, Part, Place,
};
use sync::{Pos, Replica};

struct Book {
    replica: Replica,
}

fn mark(range: Range<usize>, kind: MarkKind) -> Mark {
    Mark { range, kind }
}

/// 文字と、範囲に付ける飾り。
fn content(text: &str, marks: &[Mark]) -> Content {
    let mut content = Content::plain(text);
    for mark in marks {
        assert!(content.change(&Change::Mark(mark.clone())));
    }
    content
}

fn ruby(range: Range<usize>, reading: &str) -> Mark {
    mark(range, MarkKind::Ruby(reading.to_owned()))
}

fn dots(range: Range<usize>) -> Mark {
    mark(range, MarkKind::Emphasis)
}

impl Book {
    fn new() -> Self {
        Self {
            replica: Replica::new(1, 0),
        }
    }

    fn node(&mut self, kind: Kind, parent: Option<NodeId>, after: Option<&Order>) -> NodeId {
        let place = Place {
            parent,
            order: Order::between(after, None, 1),
        };
        let title = String::new();
        let id = self.replica.push(Op::CreateNode { kind, place, title });
        NodeId(id.unwrap())
    }

    fn scene(&mut self) -> Home {
        let last = self.replica.view().nodes.values().map(|n| n.order.clone());
        let last = last.max();
        let node = self.node(Kind::Scene, None, last.as_ref());
        Home {
            node,
            part: Part::Body,
        }
    }

    fn para(&mut self, home: Home, content: Content) -> ParaId {
        sync::append_paragraph(&mut self.replica, home, content).unwrap()
    }

    fn text(&self, para: ParaId) -> String {
        self.main(para).text
    }

    fn main(&self, para: ParaId) -> Content {
        let paragraph = self.replica.view().paragraph(para).unwrap();
        (*paragraph.main.as_ref().unwrap().content).clone()
    }

    fn anchor(&mut self, para: ParaId, range: Range<usize>) -> OpId {
        let at = |byte| Pos { para, byte };
        let home = home_of(&self.replica, para);
        sync::anchor(&mut self.replica, home, at(range.start), at(range.end)).unwrap()
    }

    fn anchored(&self, id: OpId) -> Vec<(ParaId, String)> {
        let found = self.replica.view().anchored(id);
        let text = |para, range: Range<usize>| self.text(para)[range].to_owned();
        found.into_iter().map(|(p, r)| (p, text(p, r))).collect()
    }

    fn find(&self, word: &str) -> Vec<app::Found> {
        find(self.replica.view(), word, &Scope::All)
    }
}

fn home_of(replica: &Replica, para: ParaId) -> Home {
    replica.view().home(para).unwrap()
}

fn replaced(book: &mut Book, found: &[app::Found], with: &str) -> Replaced {
    replace(&mut book.replica, found, with).unwrap()
}

#[test]
fn three_kinds() {
    let mut book = Book::new();
    let home = book.scene();
    // 東京（とうきょう）の空と東京
    let text = "東京の空と東京";
    let para = book.para(home, content(text, &[ruby(0..6, "とうきょう")]));

    let found = book.find("東京");
    let kinds: Vec<_> = found
        .iter()
        .map(|f| (f.kind.clone(), f.range.clone()))
        .collect();
    assert_eq!(
        kinds,
        [(FoundKind::OnRuby, 0..6), (FoundKind::Plain, 15..21)]
    );
    assert!(found.iter().all(|f| f.para == para && !f.locked));

    // 一部だけでもルビの親文字にかかる
    let found = book.find("京の");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, FoundKind::OnRuby);

    let found = book.find("きょ");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, FoundKind::Reading { ruby: 0..6 });
    assert_eq!(found[0].range, 6..12);

    // 区別する
    assert!(book.find("トウキョウ").is_empty());
    assert!(book.find("ｔ").is_empty());
}

#[test]
fn empty_and_newline_words_find_nothing() {
    let mut book = Book::new();
    let home = book.scene();
    book.para(home, Content::plain("あ\nい"));
    assert!(book.find("").is_empty());
    assert!(book.find("あ\nい").is_empty());
    assert!(book.find("\n").is_empty());
}

#[test]
fn overlapping_hits_take_the_first() {
    let mut book = Book::new();
    let home = book.scene();
    book.para(home, Content::plain("aaaa"));
    book.para(home, Content::plain("aaa"));
    let ranges: Vec<_> = book.find("aa").iter().map(|f| f.range.clone()).collect();
    assert_eq!(ranges, [0..2, 2..4, 0..2]);
}

#[test]
fn emoji_and_japanese_are_not_cut() {
    let mut book = Book::new();
    let home = book.scene();
    let para = book.para(home, Content::plain("😀あ😀い"));
    let found = book.find("😀");
    let ranges: Vec<_> = found.iter().map(|f| f.range.clone()).collect();
    assert_eq!(ranges, [0..4, 7..11]);
    let done = replaced(&mut book, &found, "x");
    assert_eq!(done.done, 2);
    assert_eq!(book.text(para), "xあxい");
}

#[test]
fn locked_and_trashed_nodes() {
    let mut book = Book::new();
    let open = book.scene();
    let locked = book.scene();
    let trashed = book.scene();
    let a = book.para(open, Content::plain("猫"));
    let b = book.para(locked, Content::plain("猫"));
    book.para(trashed, Content::plain("猫"));
    book.replica
        .push(Op::Lock {
            node: locked.node,
            locked: true,
        })
        .unwrap();
    book.replica.push(Op::Trash { node: trashed.node }).unwrap();

    let found = book.find("猫");
    assert_eq!(found.len(), 2);
    assert!(!found[0].locked && found[1].locked);
    let done = replaced(&mut book, &found, "犬");
    assert_eq!(
        (done.done, done.locked, done.stale, done.failed),
        (1, 1, 0, 0)
    );
    assert_eq!(book.text(a), "犬");
    assert_eq!(book.text(b), "猫");
}

#[test]
fn reads_in_tree_order_and_in_scope() {
    let mut book = Book::new();
    let chapter = book.node(Kind::Chapter, None, None);
    let order = book.replica.view().nodes[&chapter].order.clone();
    // 先に作った下の節が、後に作った上の節より後ろに並ぶ
    let second = book.node(Kind::Scene, Some(chapter), Some(&order));
    let first = book.node(Kind::Scene, Some(chapter), None);
    let body = |node| Home {
        node,
        part: Part::Body,
    };
    book.para(body(second), Content::plain("二"));
    book.para(body(first), Content::plain("一"));
    let all = find(book.replica.view(), "", &Scope::All);
    assert!(all.is_empty());
    let nodes = |word, scope: Scope| -> Vec<NodeId> {
        find(book.replica.view(), word, &scope)
            .iter()
            .map(|f| f.home.node)
            .collect()
    };
    let words = ["一", "二"];
    let both: Vec<_> = words.iter().flat_map(|w| nodes(w, Scope::All)).collect();
    assert_eq!(both, [first, second]);
    assert_eq!(nodes("二", Scope::Nodes(vec![first])), []);
    assert_eq!(nodes("二", Scope::Nodes(vec![first, second])), [second]);
}

#[test]
fn context_is_cut_by_graphemes() {
    let text = format!("{}猫{}", "あ".repeat(30), "い".repeat(30));
    let at = 90;
    let c = around(&text, &(at..at + 3)).unwrap();
    assert_eq!(c.before.chars().count(), 20);
    assert_eq!(c.after.chars().count(), 20);
    assert_eq!(c.hit, "猫");
    // 組み合わせ文字・絵文字の途中で切らない
    let family = "👨‍👩‍👧";
    let text = format!("{}猫{}", family.repeat(25), family.repeat(25));
    let at = family.len() * 25;
    let c = around(&text, &(at..at + 3)).unwrap();
    assert_eq!(c.before, family.repeat(20));
    assert_eq!(c.after, family.repeat(20));
    let short = around("あ猫い", &(3..6)).unwrap();
    assert_eq!((short.before, short.after), ("あ", "い"));
    assert!(around("あ", &(1..2)).is_none());
}

#[test]
fn replace_keeps_what_is_outside_the_hits() {
    let mut book = Book::new();
    let home = book.scene();
    // 猫は猫と猫が、猫。猫（ねこ）  傍点は「猫と猫」
    let text = "猫と猫が猫の猫です猫";
    let marks = [ruby(0..3, "ねこ"), dots(3..15), ruby(18..21, "ねこ")];
    let before = content(text, &marks);
    assert!(before.is_valid());
    let para = book.para(home, before);
    let between = book.anchor(para, 9..12); // 「が」を含む
    let between_text = book.anchored(between);

    let hits: Vec<_> = book
        .find("猫")
        .into_iter()
        .filter(|f| f.kind == FoundKind::Plain)
        .collect();
    assert_eq!(hits.len(), 3);
    let before_version = book
        .replica
        .view()
        .paragraph(para)
        .unwrap()
        .main
        .as_ref()
        .unwrap()
        .version;
    let done = replaced(&mut book, &hits, "犬");
    assert_eq!(done.done, hits.len());
    let after = book.main(para);
    assert!(after.is_valid());
    assert_ne!(
        book.replica
            .view()
            .paragraph(para)
            .unwrap()
            .main
            .as_ref()
            .unwrap()
            .version,
        before_version
    );
    assert!(after.text.starts_with("猫と"));
    assert_eq!(after.text.matches('犬').count(), hits.len());
    // 最初のルビは外れていない（その猫は選んでいない）
    assert!(after.marks.contains(&ruby(0..3, "ねこ")));
    // 傍点は続く
    assert!(after.is_emphasized(&(3..15)));
    assert!(after.marks.contains(&ruby(18..21, "ねこ")));
    assert_eq!(book.anchored(between), between_text);

    // 戻す
    let restored = done.undo.apply(&mut book.replica);
    assert_eq!(
        (restored.restored, restored.changed, restored.failed),
        (1, 0, 0)
    );
    assert_eq!(*book.main(para).without_anchors(), content(text, &marks));
    assert_eq!(book.anchored(between), between_text);
}

#[test]
fn replacing_on_ruby_drops_it_and_inside_dots_continue() {
    let mut book = Book::new();
    let home = book.scene();
    let para = book.para(
        home,
        content("あ猫い猫う", &[ruby(3..6, "ねこ"), dots(0..9)]),
    );
    let found = book.find("猫");
    assert_eq!(found[0].kind, FoundKind::OnRuby);
    replaced(&mut book, &found, "犬犬");
    let after = book.main(para);
    assert_eq!(after.text, "あ犬犬い犬犬う");
    assert!(after.marks.iter().all(|m| m.kind == MarkKind::Emphasis));
    assert!(after.is_emphasized(&(0..12)));
    assert!(!after.is_emphasized(&(12..13)));
}

#[test]
fn whole_emphasized_word_stays_emphasized() {
    let mut book = Book::new();
    let home = book.scene();
    let para = book.para(home, content("あ猫い", &[dots(3..6)]));
    let found = book.find("猫");
    replaced(&mut book, &found, "犬");
    assert_eq!(book.main(para), content("あ犬い", &[dots(3..6)]));
}

#[test]
fn replace_readings() {
    let mut book = Book::new();
    let home = book.scene();
    let para = book.para(home, content("猫", &[ruby(0..3, "ねこねこ")]));
    let found = book.find("こね");
    assert_eq!(found.len(), 1);
    let done = replaced(&mut book, &found, "X");
    assert_eq!(done.done, 1);
    assert_eq!(book.main(para), content("猫", &[ruby(0..3, "ねXこ")]));
    done.undo.apply(&mut book.replica);
    assert_eq!(book.main(para), content("猫", &[ruby(0..3, "ねこねこ")]));
}

#[test]
fn newline_in_replacement_is_an_error_and_empty_is_fine() {
    let mut book = Book::new();
    let home = book.scene();
    let para = book.para(home, Content::plain("あいあ"));
    let found = book.find("あ");
    assert_eq!(
        replace(&mut book.replica, &found, "x\ny"),
        Err(ReplaceError::Newline)
    );
    assert_eq!(book.text(para), "あいあ");
    let done = replaced(&mut book, &found, "");
    assert_eq!(done.done, 2);
    assert_eq!(book.text(para), "い");
    done.undo.apply(&mut book.replica);
    assert_eq!(book.text(para), "あいあ");
}

#[test]
fn stale_paragraphs_are_left_and_counted() {
    let mut book = Book::new();
    let home = book.scene();
    let a = book.para(home, Content::plain("猫"));
    let b = book.para(home, Content::plain("猫"));
    let found = book.find("猫");
    sync::replace(
        &mut book.replica,
        home,
        Pos { para: b, byte: 0 },
        Pos { para: b, byte: 0 },
        "ほら",
    )
    .unwrap();
    let done = replaced(&mut book, &found, "犬");
    assert_eq!((done.done, done.stale), (1, 1));
    assert_eq!(book.text(a), "犬");
    assert_eq!(book.text(b), "ほら猫");
}

#[test]
fn undo_leaves_paragraphs_rewritten_since() {
    let mut book = Book::new();
    let home = book.scene();
    let a = book.para(home, Content::plain("猫と猫"));
    let b = book.para(home, Content::plain("猫"));
    let found = book.find("猫");
    let done = replaced(&mut book, &found, "犬");
    assert_eq!(done.done, 3);
    sync::replace(
        &mut book.replica,
        home,
        Pos { para: b, byte: 3 },
        Pos { para: b, byte: 3 },
        "！",
    )
    .unwrap();
    let restored = done.undo.apply(&mut book.replica);
    assert_eq!(
        (restored.restored, restored.changed, restored.failed),
        (1, 1, 0)
    );
    assert_eq!(book.text(a), "猫と猫");
    assert_eq!(book.text(b), "犬！");
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const PIECES: [&str; 6] = ["a", "b", "あ", "い", "😀", "é"];

fn random_content(rng: &mut Rng) -> Content {
    let count = 1 + rng.below(14);
    let text: String = (0..count)
        .map(|_| PIECES[rng.below(PIECES.len())])
        .collect();
    let mut content = Content::plain(text.as_str());
    let bounds: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    for _ in 0..rng.below(4) {
        let (a, b) = (rng.below(bounds.len()), rng.below(bounds.len()));
        let range = bounds[a.min(b)]..bounds[a.max(b)];
        let kind = match rng.below(3) {
            0 => MarkKind::Ruby("あb".repeat(1 + rng.below(2))),
            1 => MarkKind::Emphasis,
            _ => MarkKind::Upright,
        };
        let _ = content.change(&Change::Mark(Mark { range, kind }));
    }
    content
}

#[test]
fn replace_then_undo_on_random_text() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for round in 0..3000 {
        let mut book = Book::new();
        let home = book.scene();
        let originals: Vec<_> = (0..1 + rng.below(3))
            .map(|_| random_content(&mut rng))
            .collect();
        let paras: Vec<_> = originals
            .iter()
            .map(|c| book.para(home, c.clone()))
            .collect();
        let anchors: Vec<_> = paras
            .iter()
            .zip(&originals)
            .filter_map(|(para, c)| {
                let end = c.text.len();
                (end > 0 && rng.below(2) == 0).then(|| (book.anchor(*para, 0..end), *para))
            })
            .collect();
        let word: String = (0..1 + rng.below(2))
            .map(|_| PIECES[rng.below(PIECES.len())])
            .collect();
        let with = ["", "x", "いい😀", "ab"][rng.below(4)];
        let with_readings = rng.below(3) == 0;
        let found: Vec<_> = book
            .find(&word)
            .into_iter()
            .filter(|f| with_readings || !matches!(f.kind, FoundKind::Reading { .. }))
            .collect();
        let done = replaced(&mut book, &found, with);
        assert_eq!(done.stale + done.locked + done.failed, 0, "round {round}");
        for (para, original) in paras.iter().zip(&originals) {
            let now = book.main(*para);
            assert!(now.is_valid(), "round {round}: {now:?}");
            if !with_readings {
                assert_eq!(
                    now.text,
                    original.text.replace(&word, with),
                    "round {round}"
                );
            }
        }
        let restored = done.undo.apply(&mut book.replica);
        assert_eq!(restored.changed + restored.failed, 0, "round {round}");
        for (para, original) in paras.iter().zip(&originals) {
            let now = book.main(*para);
            assert_eq!(
                *now.without_anchors(),
                *original,
                "round {round} word {word:?} with {with:?}"
            );
        }
        for (id, para) in anchors {
            // 指す文字が残っていれば、戻したあとも同じ段落を指す
            let places = book.replica.view().anchored(id);
            assert!(places.iter().all(|(p, _)| *p == para), "round {round}");
        }
    }
}

#[test]
fn time_to_find_in_a_long_work() {
    let mut book = Book::new();
    let unit = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。";
    let mut chars = 0;
    while chars < 200_000 {
        let home = book.scene();
        for _ in 0..20 {
            let text = unit.repeat(3);
            chars += text.chars().count();
            book.para(home, content(&text, &[ruby(0..3, "わがはい")]));
        }
    }
    let start = Instant::now();
    let found = book.find("猫");
    let first = start.elapsed();
    let start = Instant::now();
    let none = book.find("存在しない言葉");
    let second = start.elapsed();
    eprintln!(
        "{chars}字: 「猫」{}件 {first:?} / 無い言葉 {}件 {second:?}",
        found.len(),
        none.len()
    );
    assert!(!found.is_empty() && none.is_empty());
}

#[test]
fn typing_after_replace_in_the_same_draft_is_not_overwritten() {
    let mut book = Book::new();
    let home = book.scene();
    let para = book.para(home, Content::plain("猫と猫"));
    let found = book.find("猫");
    let done = replaced(&mut book, &found, "犬");
    // 続けて書くと、段落の版は変わらないことがある
    let end = Pos { para, byte: 9 };
    sync::replace(&mut book.replica, home, end, end, "！").unwrap();
    let restored = done.undo.apply(&mut book.replica);
    assert_eq!((restored.restored, restored.changed), (0, 1));
    assert_eq!(book.text(para), "犬と犬！");
    // 古い当たりは、文字が違えば置き換えない
    let again = replaced(&mut book, &found, "鳥");
    assert_eq!((again.done, again.stale), (0, 2));
    assert_eq!(book.text(para), "犬と犬！");
}

#[test]
fn rewrite_checks_version_lock_and_keeps_anchors() {
    let mut book = Book::new();
    let home = book.scene();
    let para = book.para(home, content("あいうえお", &[ruby(0..3, "x")]));
    let version = book
        .replica
        .view()
        .paragraph(para)
        .unwrap()
        .main
        .as_ref()
        .unwrap()
        .version;
    let anchor = book.anchor(para, 6..9);
    let target = content("あXうえお", &[dots(0..3)]);
    let next = sync::rewrite(&mut book.replica, para, version, &target).unwrap();
    assert_eq!(
        *book.main(para).without_anchors(),
        content("あXうえお", &[dots(0..3)])
    );
    // い（目印の外）を書き換えても、う（目印）は残る
    assert_eq!(book.anchored(anchor), [(para, "う".to_owned())]);
    let old = OpId {
        index: version.index + 100,
        ..version
    };
    let result = sync::rewrite(&mut book.replica, para, old, &target);
    assert_eq!(result, Err(sync::Error::Stale));
    book.replica
        .push(Op::Lock {
            node: home.node,
            locked: true,
        })
        .unwrap();
    let result = sync::rewrite(&mut book.replica, para, next, &Content::plain("z"));
    assert_eq!(result, Err(sync::Error::Locked));
    assert_eq!(book.text(para), "あXうえお");
}
