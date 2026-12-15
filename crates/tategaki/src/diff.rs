//! ほかの端末の変更が入る前と後の本文を比べ、カーソルなどの位置を移す。

use std::collections::HashMap;

use model::difference;

use crate::document::{Document, Paragraph};

/// 書き換わった1か所。位置は、書き換わる前の本文の始めからのバイト数で、段落の切れ目を1と数える。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hunk {
    pub at: usize,
    pub delete: usize,
    pub insert: String,
}

/// 位置にちょうど文字が入ったとき、位置がどちらに残るか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Before,
    After,
}

impl Hunk {
    fn new(at: usize, old: &str, new: &str) -> Option<Self> {
        let (range, insert) = difference(old, new)?;
        Some(Self {
            at: at + range.start,
            delete: range.len(),
            insert: insert.to_owned(),
        })
    }

    pub fn end(&self) -> usize {
        self.at + self.delete
    }

    fn shift(&self, pos: usize, side: Side) -> usize {
        let insert = self.insert.len();
        if pos < self.at || pos == self.at && (side == Side::Before || self.delete > 0) {
            pos
        } else if pos >= self.end() {
            pos - self.delete + insert
        } else {
            self.at + (pos - self.at).min(insert)
        }
    }
}

/// 位置を、書き換わったあとの位置にする。
pub(crate) fn shift(hunks: &[Hunk], pos: usize, side: Side) -> usize {
    let hunks = hunks.iter().rev();
    hunks.fold(pos, |pos, hunk| hunk.shift(pos, side))
}

/// `old` の `first` 段落目から `count` 段落が `new` に替わるときの、書き換わる所。前から順に並べる。
///
/// 文字の変わらない段落で区切り、その間ごとに1か所とみなす。
pub(crate) fn hunks(old: &Document, first: usize, count: usize, new: &[Paragraph]) -> Vec<Hunk> {
    let all = old.paragraphs();
    let removed = &all[first..first + count];
    let mut at = old.flat_start(first);
    let mut out = Vec::new();
    let (mut from, mut to) = (0, 0);
    let ends = [(removed.len(), new.len())];
    for (next, next_new) in unchanged(removed, new).into_iter().chain(ends) {
        let (old, new) = (&removed[from..next], &new[to..next_new]);
        let same = old.len() == new.len() && old.iter().zip(new).all(|(a, b)| a.id() == b.id());
        if same {
            for (old, new) in old.iter().zip(new) {
                out.extend(Hunk::new(at, old.text(), new.text()));
                at += old.text().len() + 1;
            }
        } else {
            let length: usize = old.iter().map(|p| p.text().len() + 1).sum();
            let lines = |part: &[Paragraph]| {
                let lines: Vec<_> = part.iter().map(Paragraph::text).collect();
                lines.join("\n")
            };
            let (before, after) = (lines(old), lines(new));
            out.extend(if first + next < all.len() {
                // 後ろの段落との切れ目までを含める
                let ended = |text: String, part: &[Paragraph]| match part {
                    [] => text,
                    _ => text + "\n",
                };
                Hunk::new(at, &ended(before, old), &ended(after, new))
            } else if first + from > 0 {
                let started = |text: String, part: &[Paragraph]| match part {
                    [] => text,
                    _ => "\n".to_owned() + &text,
                };
                Hunk::new(at - 1, &started(before, old), &started(after, new))
            } else {
                Hunk::new(at, &before, &after)
            });
            at += length;
        }
        at += removed.get(next).map_or(0, |p| p.text().len() + 1);
        (from, to) = (next + 1, next_new + 1);
    }
    out
}

/// 文字の同じ段落の組を、順番を変えずにいちばん多く取れるように選ぶ。
///
/// 段落を分けると後ろの文字は新しい id の段落に移るので、id が違っても、ほかに同じ文字の段落が無ければ
/// 同じ段落とみなす。
fn unchanged(old: &[Paragraph], new: &[Paragraph]) -> Vec<(usize, usize)> {
    let ids: HashMap<_, _> = new.iter().enumerate().map(|(at, p)| (p.id(), at)).collect();
    // 文字ごとの、`old` と `new` での数と、`new` での番号
    let mut texts: HashMap<&str, (usize, usize, usize)> = HashMap::new();
    for paragraph in old {
        texts.entry(paragraph.text()).or_default().0 += 1;
    }
    for (at, paragraph) in new.iter().enumerate() {
        let found = texts.entry(paragraph.text()).or_default();
        (found.1, found.2) = (found.1 + 1, at);
    }
    // 長さごとに、終わりがいちばん前にある並びの最後の組
    let mut tails: Vec<usize> = Vec::new();
    let mut pairs: Vec<(usize, usize, Option<usize>)> = Vec::new();
    for (at, paragraph) in old.iter().enumerate() {
        let same = ids.get(&paragraph.id()).copied();
        let same = same.filter(|place| new[*place].text() == paragraph.text());
        let only = match texts[paragraph.text()] {
            (1, 1, place) => Some(place),
            _ => None,
        };
        let Some(place) = same.or(only) else {
            continue;
        };
        let length = tails.partition_point(|tail| pairs[*tail].1 < place);
        let before = length.checked_sub(1).map(|index| tails[index]);
        pairs.push((at, place, before));
        match tails.get_mut(length) {
            Some(tail) => *tail = pairs.len() - 1,
            None => tails.push(pairs.len() - 1),
        }
    }
    let mut out = Vec::new();
    let mut next = tails.last().copied();
    while let Some(index) = next {
        let (at, place, before) = pairs[index];
        out.push((at, place));
        next = before;
    }
    out.reverse();
    out
}
