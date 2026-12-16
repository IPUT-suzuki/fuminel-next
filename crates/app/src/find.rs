//! 作品の本文を探し、置き換え、まとめて戻す。
//!
//! 当て方は、大文字と小文字、全角と半角、ひらがなとカタカナを区別し、同じ文字の並びだけに当てる。
//! 位置は段落の中の UTF-8 のバイト。見るのは、本文に出している中身だけ。

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

use model::{Content, Home, Kind, MarkKind, NodeId, ParaId, Part, State, Version};
use sync::{Author, Error};
use unicode_segmentation::UnicodeSegmentation;

/// 探す範囲。どちらも、読む順に探す。ゴミ箱の節は見ない。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// 作品の全部
    All,
    /// 指した節の本文だけ。下の節は含まない
    Nodes(Vec<NodeId>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FoundKind {
    /// ルビの付いていない文字
    Plain,
    /// ルビの親文字に、全部でも一部でもかかる。置き換えるとルビが外れる
    OnRuby,
    /// ルビの読みの中。`ruby` は、その親文字の範囲。`Found::range` は読みの中の位置
    Reading { ruby: Range<usize> },
}

/// 当たった1か所。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub home: Home,
    pub para: ParaId,
    /// 見つけたときの段落の版。置き換えるときに、今の版と同じか確かめる
    pub version: Version,
    pub kind: FoundKind,
    pub range: Range<usize>,
    /// 当たった文字。置き換えるときに、段落の同じ所にまだあるか確かめる
    pub text: String,
    /// 本文がロックされている。ロックされた所は置き換えられない
    pub locked: bool,
}

/// 読む順の、本文を持つ節。
fn reading_order(state: &State, scope: &Scope) -> Vec<NodeId> {
    let mut children: BTreeMap<Option<NodeId>, Vec<_>> = BTreeMap::new();
    for (id, node) in &state.nodes {
        if matches!(node.kind, Kind::Item(_)) || state.is_trashed(*id) {
            continue;
        }
        children
            .entry(node.parent)
            .or_default()
            .push((&node.order, *id));
    }
    for list in children.values_mut() {
        list.sort();
    }
    let wanted: Option<BTreeSet<_>> = match scope {
        Scope::All => None,
        Scope::Nodes(nodes) => Some(nodes.iter().copied().collect()),
    };
    let mut out = Vec::new();
    let mut stack: Vec<_> = children
        .get(&None)
        .into_iter()
        .flatten()
        .rev()
        .map(|(_, id)| *id)
        .collect();
    while let Some(id) = stack.pop() {
        if wanted.as_ref().is_none_or(|set| set.contains(&id)) {
            out.push(id);
        }
        let below = children.get(&Some(id)).into_iter().flatten();
        stack.extend(below.rev().map(|(_, id)| *id));
    }
    out
}

/// `word` が当たる所を、読む順に返す。
///
/// 空の言葉と、改行を含む言葉では何も返さない。同じ段落の中で重なる当たりは、前から順に、重ならない
/// ものだけを取る。
pub fn find(state: &State, word: &str, scope: &Scope) -> Vec<Found> {
    let mut found = Vec::new();
    if word.is_empty() || word.contains('\n') {
        return found;
    }
    for node in reading_order(state, scope) {
        let home = Home {
            node,
            part: Part::Body,
        };
        let locked = state.is_locked(home);
        for paragraph in state.body(home) {
            let Some(main) = &paragraph.main else {
                continue;
            };
            let mut here = in_content(&main.content, word);
            here.sort_by_key(|(kind, range)| match kind {
                FoundKind::Reading { ruby } => (ruby.start, 1, range.start),
                _ => (range.start, 0, range.start),
            });
            found.extend(here.into_iter().map(|(kind, range)| Found {
                home,
                para: paragraph.id,
                version: main.version,
                kind,
                range,
                text: word.to_owned(),
                locked,
            }));
        }
    }
    found
}

fn in_content(content: &Content, word: &str) -> Vec<(FoundKind, Range<usize>)> {
    let mut here = Vec::new();
    let rubies: Vec<_> = content
        .marks
        .iter()
        .filter_map(|mark| match &mark.kind {
            MarkKind::Ruby(reading) => Some((mark.range.clone(), reading)),
            _ => None,
        })
        .collect();
    for (at, _) in content.text.match_indices(word) {
        let range = at..at + word.len();
        let on_ruby = rubies
            .iter()
            .any(|(ruby, _)| ruby.start < range.end && range.start < ruby.end);
        let kind = if on_ruby {
            FoundKind::OnRuby
        } else {
            FoundKind::Plain
        };
        here.push((kind, range));
    }
    for (ruby, reading) in rubies {
        for (at, _) in reading.match_indices(word) {
            let kind = FoundKind::Reading { ruby: ruby.clone() };
            here.push((kind, at..at + word.len()));
        }
    }
    here
}

/// 当たった所のまわりの文字。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Around<'a> {
    pub before: &'a str,
    pub hit: &'a str,
    pub after: &'a str,
}

/// 当たった所の前後を、それぞれ20字まで取り出す。書記素の途中では切らない。
///
/// 範囲が文字に合わなければ `None`。
pub fn around<'a>(text: &'a str, range: &Range<usize>) -> Option<Around<'a>> {
    const SIDE: usize = 20;
    let hit = text.get(range.clone())?;
    let (head, tail) = (&text[..range.start], &text[range.end..]);
    let before = head
        .grapheme_indices(true)
        .rev()
        .nth(SIDE - 1)
        .map_or(head, |(at, _)| &head[at..]);
    let after = tail
        .grapheme_indices(true)
        .nth(SIDE)
        .map_or(tail, |(at, _)| &tail[..at]);
    Some(Around { before, hit, after })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplaceError {
    /// 替える文字に改行がある
    Newline,
}

/// 置き換えた段落の、戻すための記録。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Undo {
    paragraphs: Vec<Undone>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Undone {
    para: ParaId,
    /// 替える前の中身
    before: Content,
    /// 替えたあとの中身。目印は除く
    now: Content,
    /// 替えたあとの版
    after: Version,
    /// 替えたあとの文字の中で、替えた所と、替える前の文字
    hunks: Vec<(Range<usize>, String)>,
}

impl Undo {
    /// 戻すものが無い。
    pub fn is_empty(&self) -> bool {
        self.paragraphs.is_empty()
    }

    /// 替えたあとの版のままの段落を、替える前の中身に書き戻す。
    ///
    /// そのあとで書き直された段落は触らない。
    pub fn apply(self, author: &mut impl Author) -> Restored {
        let mut done = Restored::default();
        for undone in self.paragraphs {
            // 続けて書くと、段落の版は変わらないことがある。中身でも確かめる
            let view = author.view().paragraph(undone.para);
            let shown = view.and_then(|p| p.main.as_ref());
            if shown.is_none_or(|main| *main.content.without_anchors() != undone.now) {
                done.changed += 1;
                continue;
            }
            let hunks: Vec<_> = undone
                .hunks
                .iter()
                .map(|(range, text)| (range.clone(), text.as_str()))
                .collect();
            let result =
                sync::rewrite_by(author, undone.para, undone.after, &hunks, &undone.before);
            match result {
                Ok(_) => done.restored += 1,
                Err(Error::Stale | Error::Locked) => done.changed += 1,
                Err(_) => done.failed += 1,
            }
        }
        done
    }
}

/// 戻した結果。段落の数。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Restored {
    pub restored: usize,
    /// 置き換えたあとに書き直されたか、ロックされたので、触らなかった
    pub changed: usize,
    pub failed: usize,
}

/// 置き換えた結果。数は当たった所の数。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Replaced {
    pub done: usize,
    /// 見つけたあとに段落が書き直されていた
    pub stale: usize,
    pub locked: usize,
    /// 書けなかった
    pub failed: usize,
    pub undo: Undo,
}

/// 当たった所を `with` に置き換える。段落ごとに1つの変更にまとめる。
///
/// 見つけたときと段落の版が違う所と、ロックされた所は置き換えない。1つの段落が失敗しても、ほかの
/// 段落は続ける。ルビの読みの当たりも、渡せば置き換える。当たった所の外の飾りと目印は残し、傍点の
/// 中を替えたら、傍点は続く。
pub fn replace(
    author: &mut impl Author,
    found: &[Found],
    with: &str,
) -> Result<Replaced, ReplaceError> {
    if with.contains('\n') {
        return Err(ReplaceError::Newline);
    }
    let mut groups: BTreeMap<ParaId, Vec<&Found>> = BTreeMap::new();
    for item in found {
        groups.entry(item.para).or_default().push(item);
    }
    let mut out = Replaced::default();
    for (para, items) in groups {
        let count = items.len();
        match replace_in(author, para, &items, with) {
            Outcome::Done { done, bad, undo } => {
                out.done += done.0;
                out.stale += done.1;
                out.locked += done.2;
                out.failed += bad;
                out.undo.paragraphs.extend(undo);
            }
            Outcome::Stale => out.stale += count,
            Outcome::Locked => out.locked += count,
            Outcome::Failed => out.failed += count,
        }
    }
    Ok(out)
}

enum Outcome {
    /// `done` は、置き換えた数・版が違った数・ロックされた数
    Done {
        done: (usize, usize, usize),
        bad: usize,
        undo: Option<Undone>,
    },
    Stale,
    Locked,
    Failed,
}

/// 当たった所に、当たった文字がまだあるか。ルビの読みは、読みの中を見る。
fn same_text(content: &Content, item: &Found) -> bool {
    let FoundKind::Reading { ruby } = &item.kind else {
        return content.text.get(item.range.clone()) == Some(&*item.text);
    };
    let reading = content.marks.iter().find_map(|mark| match &mark.kind {
        MarkKind::Ruby(reading) if mark.range == *ruby => Some(reading),
        _ => None,
    });
    reading.is_some_and(|reading| reading.get(item.range.clone()) == Some(&*item.text))
}

fn replace_in(author: &mut impl Author, para: ParaId, items: &[&Found], with: &str) -> Outcome {
    let view = author.view();
    let Some(main) = view.paragraph(para).and_then(|p| p.main.as_ref()) else {
        return Outcome::Stale;
    };
    let (seen, before) = (main.version, main.content.clone());
    let locked = |item: &Found| item.locked || view.is_locked(item.home);
    if items.iter().all(|item| locked(item)) {
        return Outcome::Locked;
    }
    let (mut stale, mut skipped) = (0, 0);
    let mut usable = Vec::new();
    for item in items {
        if locked(item) {
            skipped += 1;
        } else if item.version != seen || !same_text(&before, item) {
            stale += 1;
        } else {
            usable.push(*item);
        }
    }
    if usable.is_empty() {
        return Outcome::Stale;
    }

    let mut after = (*before).clone();
    let mut bad = 0;
    let mut done = 0;

    // ルビの読みは、文字の位置を動かさないので、先に替える
    let mut readings: Vec<_> = usable
        .iter()
        .filter(|item| matches!(item.kind, FoundKind::Reading { .. }))
        .collect();
    readings.sort_by_key(|item| std::cmp::Reverse(item.range.start));
    for item in readings {
        let FoundKind::Reading { ruby } = &item.kind else {
            continue;
        };
        let mark = after
            .marks
            .iter_mut()
            .find(|mark| mark.range == *ruby && matches!(mark.kind, MarkKind::Ruby(_)));
        let reading = mark.and_then(|mark| match &mut mark.kind {
            MarkKind::Ruby(reading) => Some(reading),
            _ => None,
        });
        match reading {
            Some(reading) if reading.get(item.range.clone()) == Some(&*item.text) => {
                reading.replace_range(item.range.clone(), with);
                done += 1;
            }
            _ => bad += 1,
        }
    }
    after
        .marks
        .retain(|mark| !matches!(&mark.kind, MarkKind::Ruby(reading) if reading.is_empty()));

    // 文字は、後ろから替える
    let mut body: Vec<_> = usable
        .iter()
        .filter(|item| !matches!(item.kind, FoundKind::Reading { .. }))
        .collect();
    body.sort_by_key(|item| item.range.start);
    let mut hunks: Vec<(Range<usize>, &str)> = Vec::new();
    let mut last = 0;
    for item in body {
        let fits = item.range.start >= last && before.text.get(item.range.clone()).is_some();
        if fits {
            last = item.range.end;
            hunks.push((item.range.clone(), with));
            done += 1;
        } else {
            bad += 1;
        }
    }
    for (range, _) in hunks.iter().rev() {
        let dots = !range.is_empty() && after.is_emphasized(range);
        let change = model::Change::Splice {
            at: range.start,
            delete: range.len(),
            insert: with.to_owned(),
        };
        let _ = after.change(&change);
        if dots && !with.is_empty() {
            let _ = after.emphasize(range.start..range.start + with.len(), true);
        }
    }

    match sync::rewrite_by(author, para, seen, &hunks, &after) {
        Ok(next) => {
            let mut delta = 0isize;
            let mut moved = Vec::new();
            for (range, _) in &hunks {
                let start = range.start.checked_add_signed(delta).unwrap_or(0);
                moved.push((
                    start..start + with.len(),
                    before.text[range.clone()].to_owned(),
                ));
                delta += with.len() as isize - range.len() as isize;
            }
            let now = after.without_anchors().into_owned();
            let changed = *before.without_anchors() != now;
            let undo = changed.then_some(Undone {
                para,
                before: (*before).clone(),
                now,
                after: next,
                hunks: moved,
            });
            Outcome::Done {
                done: (done, stale, skipped),
                bad,
                undo,
            }
        }
        Err(Error::Stale) => Outcome::Stale,
        Err(Error::Locked) => Outcome::Locked,
        Err(_) => Outcome::Failed,
    }
}
