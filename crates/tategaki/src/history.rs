//! 元に戻す・やり直す。戻すのは自分の変更だけ。

use std::{collections::BTreeMap, ops::Range, sync::Arc};

use model::{Change, Content, Edit, Mark, MarkKind};

use crate::{diff::Hunk, document::Document};

/// 戻せる回数の上限
const LIMIT: usize = 1000;

/// 書き換えの種類。同じ種類が続いたら、まとめて1回で戻す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// 変換を通さない1文字
    Typing,
    Backspace,
    Delete,
    /// 変換の確定、貼り付け、改行など。1つずつ戻す
    Other,
}

/// 記録にしている最中の書き換えが、どこから来たか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Write(Kind),
    Undo,
    Redo,
}

/// 戻すときの1回分。
#[derive(Clone, Debug)]
pub(crate) enum Step {
    Write(Write),
    /// 飾りだけの書き換え。段落ごとに分ける
    Marks(Vec<Restyled>),
}

/// 文字の書き換え1つを戻すのに要るもの。
#[derive(Clone, Debug)]
pub(crate) struct Write {
    /// 書き換えたあとの文字の範囲。本文の始めからのバイト数で、段落の切れ目を1と数える
    pub range: Range<usize>,
    /// その範囲に入れた文字
    pub inserted: String,
    /// 書き換える前の段落
    pub before: Vec<Arc<Content>>,
    /// 書き換えた範囲の、始めの段落の中の始まり
    pub from: usize,
    /// 書き換えた範囲の、終わりの段落の中の終わり
    pub to: usize,
    pub kind: Kind,
}

impl Write {
    fn old_text(&self) -> String {
        let last = self.before.len() - 1;
        let lines = self.before.iter().enumerate().map(|(line, content)| {
            let from = if line == 0 { self.from } else { 0 };
            let to = if line == last {
                self.to
            } else {
                content.text.len()
            };
            &content.text[from..to]
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    fn old_len(&self) -> usize {
        let last = self.before.len() - 1;
        let whole = self.before[..last].iter().map(|c| c.text.len() + 1);
        whole.sum::<usize>() + self.to - self.from
    }

    /// 続けて打った、または続けて消した分なら、1つにまとめる。
    fn absorb(&mut self, next: &Self) -> bool {
        if self.kind != next.kind || next.before.len() > 1 {
            return false;
        }
        let old = next.old_len();
        match self.kind {
            Kind::Typing if old == 0 && next.range.start == self.range.end => {
                self.range.end = next.range.end;
                self.inserted += &next.inserted;
            }
            Kind::Backspace if next.range.start + old == self.range.start => {
                self.from -= old;
                self.range = next.range.clone();
            }
            Kind::Delete if next.range.start == self.range.start => self.to += old,
            _ => return false,
        }
        true
    }

    /// 今の本文で、この書き換えの範囲にある文字。
    fn found(&self, document: &Document) -> String {
        let at = |flat| document.pos_at_flat(flat);
        document.text_in(at(self.range.start)..at(self.range.end))
    }

    /// 戻すための書き換え。戻す文字の飾りも、書き換える前のとおりにする。
    fn edit(&self, document: &Document) -> Edit {
        let start = document.pos_at_flat(self.range.start);
        let end = document.pos_at_flat(self.range.end);
        let text = |pos| {
            let (index, byte) = document.locate(pos);
            document.paragraphs()[index].text().split_at(byte)
        };
        let (head, tail) = (text(start).0, text(end).1);
        // 範囲のすぐ外の文字に付いている傍点
        let dots = |pos| {
            let (index, byte) = document.locate(pos);
            let marks = document.paragraphs()[index].marks().iter();
            let dots = marks.filter(|mark| mark.kind == MarkKind::Emphasis);
            dots.map(move |mark| (mark.range.clone(), byte))
        };
        let dots_head = dots(start).find(|(dots, at)| dots.start < *at && *at <= dots.end);
        let dots_tail = dots(end).find(|(dots, at)| dots.start <= *at && *at < dots.end);
        let last = self.before.len() - 1;
        let mut marks = Vec::new();
        for (line, content) in self.before.iter().enumerate() {
            let from = if line == 0 { self.from } else { 0 };
            let to = if line == last {
                self.to
            } else {
                content.text.len()
            };
            for mark in &content.marks {
                let Range { start, end } = mark.range;
                // 空の範囲では、またいでいるものだけが残る。書き換えで外れた分に当たる
                if start >= to || end <= from {
                    continue;
                }
                // 始めの段落だけは、前にある文字の長さが変わっていることがある
                let place = |byte: usize| match line {
                    0 => byte + head.len() - from,
                    _ => byte,
                };
                let inside = start.max(from)..end.min(to);
                if mark.kind == MarkKind::Emphasis {
                    let head = dots_head.as_ref().filter(|_| start < from);
                    let tail = dots_tail.as_ref().filter(|_| end > to);
                    // 外の文字に残ったはずの傍点が今は無いなら、外したのはほかの端末なので、付け直さない
                    let removed = (start < from || end > to) && head.is_none() && tail.is_none();
                    if !removed && !inside.is_empty() {
                        let range = head.map_or(place(inside.start), |(dots, _)| dots.start)
                            ..place(inside.end) + tail.map_or(0, |(dots, at)| dots.end - at);
                        let kind = MarkKind::Emphasis;
                        marks.push((line, Mark { range, kind }));
                    }
                    continue;
                }
                // 範囲の外にはみ出した分は、外の文字が今も同じときだけ付け直す
                let fits_head = start >= from || head.ends_with(&content.text[start..from]);
                let fits_tail = end <= to || tail.starts_with(&content.text[to..end]);
                let range = match mark.kind {
                    MarkKind::Anchor(_) => inside,
                    _ if fits_head && fits_tail => start..end,
                    _ => continue,
                };
                if range.is_empty() {
                    continue;
                }
                marks.push((
                    line,
                    Mark {
                        range: place(range.start)..place(range.end),
                        kind: mark.kind.clone(),
                    },
                ));
            }
        }
        Edit {
            start,
            end,
            text: self.old_text(),
            marks: Some(marks),
        }
    }
}

/// 1つの段落で、付けた飾りと外した飾り。範囲は本文の始めからのバイト数で、段落の切れ目を1と数える。
#[derive(Clone, Debug)]
pub(crate) struct Restyled {
    added: Vec<Mark>,
    removed: Vec<Mark>,
}

impl Restyled {
    /// `start` は、段落の始まり。変わっていなければ `None`。
    pub fn new(before: &Content, after: &Content, start: usize) -> Option<Self> {
        let only = |a: &Content, b: &Content| -> Vec<Mark> {
            let only = differing(a, b).cloned();
            let only = only.map(|Mark { range, kind }| Mark {
                range: range.start + start..range.end + start,
                kind,
            });
            only.collect()
        };
        let (added, removed) = (only(after, before), only(before, after));
        (!added.is_empty() || !removed.is_empty()).then_some(Self { added, removed })
    }

    fn marks(&mut self) -> impl Iterator<Item = &mut Mark> {
        self.added.iter_mut().chain(&mut self.removed)
    }

    /// 戻したあとの段落の中身と、段落の番号。
    ///
    /// 付けた飾りが今もそのままあり、外した所に別の飾りが付いていないときだけ戻せる。
    fn undone(&self, document: &Document) -> Option<(usize, Content)> {
        let first = self.added.iter().chain(&self.removed).next()?.range.start;
        let (index, byte) = document.locate(document.pos_at_flat(first));
        let start = first - byte;
        let local = |mark: &Mark| {
            Some(Mark {
                range: mark.range.start.checked_sub(start)?..mark.range.end.checked_sub(start)?,
                kind: mark.kind.clone(),
            })
        };
        let mut content = (**document.paragraphs()[index].content()).clone();
        for mark in &self.added {
            let mark = local(mark)?;
            let found = content.marks.iter().position(|old| *old == mark)?;
            content.marks.remove(found);
        }
        for mark in &self.removed {
            let count = content.marks.len();
            let put = content.change(&Change::Mark(local(mark)?));
            if !put || content.marks.len() != count + 1 {
                return None;
            }
        }
        Some((index, content))
    }

    /// 書き換わった所の外なら、位置を動かして `true` を返す。
    fn rebase(&mut self, at: usize, delete: usize, insert: usize) -> bool {
        let start = self.marks().map(|mark| mark.range.start).min();
        let end = self.marks().map(|mark| mark.range.end).max();
        if start.is_some_and(|start| at + delete <= start) {
            for mark in self.marks() {
                let Range { start, end } = mark.range;
                mark.range = start - delete + insert..end - delete + insert;
            }
            return true;
        }
        end.is_some_and(|end| end <= at)
    }
}

/// `a` にだけある飾り。目印は、飾りの操作では変わらないので見ない。
fn differing<'a>(a: &'a Content, b: &Content) -> impl Iterator<Item = &'a Mark> {
    let shown = a.marks.iter().filter(|mark| !mark.kind.is_anchor());
    shown.filter(|mark| !b.marks.contains(mark))
}

/// 段落の飾りを `after` のとおりにする書き換え。`after` は段落の番号と中身で、文字は今と同じ。
/// 変わる所が無ければ `None`。
pub(crate) fn restyle(document: &Document, mut after: BTreeMap<usize, Content>) -> Option<Edit> {
    let paragraphs = document.paragraphs();
    after.retain(|index, content| content.marks != paragraphs[*index].marks());
    let (&first, &last) = (after.keys().next()?, after.keys().next_back()?);
    let changed = |index: usize| {
        let (old, new) = (&**paragraphs[index].content(), &after[&index]);
        let changed = differing(old, new).chain(differing(new, old));
        changed.map(|mark| mark.range.clone())
    };
    let start = changed(first).map(|range| range.start).min()?;
    let end = changed(last).map(|range| range.end).max()?;
    let mut marks = Vec::new();
    for (line, index) in (first..=last).enumerate() {
        let content = after.get(&index).unwrap_or(paragraphs[index].content());
        let from = if index == first { start } else { 0 };
        let to = if index == last { end } else { usize::MAX };
        let inside = content.marks.iter().filter(|mark| {
            !mark.kind.is_anchor() && mark.range.start < to && from < mark.range.end
        });
        marks.extend(inside.map(|mark| (line, mark.clone())));
    }
    let (start, end) = (document.at(first, start), document.at(last, end));
    Some(Edit {
        start,
        end,
        text: document.text_in(start..end),
        marks: Some(marks),
    })
}

#[derive(Debug, Default)]
pub(crate) struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
}

impl History {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self, document: &Document) -> Option<Edit> {
        top(&mut self.undo, document)
    }

    pub fn redo(&mut self, document: &Document) -> Option<Edit> {
        top(&mut self.redo, document)
    }

    /// 書き換えを、戻せるように覚える。
    pub fn record(&mut self, step: Step, source: Source) {
        match source {
            Source::Write(_) => {
                self.redo.clear();
                let merged = match (self.undo.last_mut(), &step) {
                    (Some(Step::Write(top)), Step::Write(step)) => top.absorb(step),
                    _ => false,
                };
                if !merged {
                    self.undo.push(step);
                }
                if self.undo.len() > LIMIT {
                    self.undo.remove(0);
                }
            }
            Source::Undo => {
                self.undo.pop();
                self.seal();
                self.redo.push(step);
            }
            Source::Redo => {
                self.redo.pop();
                self.undo.push(step);
            }
        }
    }

    /// ここまでと、次の書き換えをまとめない。
    pub fn seal(&mut self) {
        if let Some(Step::Write(top)) = self.undo.last_mut() {
            top.kind = Kind::Other;
        }
    }

    /// ほかの端末が書き換えた分だけ、覚えている位置を動かす。書き換わった所の分は、戻せないので忘れる。
    ///
    /// `conflicted` は、自分の書き換えがほかの端末とぶつかって、横に置かれたか。
    pub fn rebase(&mut self, hunks: &[Hunk], conflicted: bool) {
        for stack in [&mut self.undo, &mut self.redo] {
            if conflicted {
                forget_returned(stack, hunks);
            }
            for hunk in hunks.iter().rev() {
                rebase(stack, hunk);
            }
        }
        self.seal();
    }
}

/// いちばん上の段を戻す書き換え。戻せない段は忘れて、次を見る。
fn top(stack: &mut Vec<Step>, document: &Document) -> Option<Edit> {
    while let Some(step) = stack.last() {
        match step {
            // 戻すときに消してよいのは、その書き換えが入れた文字だけ。位置の計算が合っていれば、
            // 忘れることは無い
            Step::Write(write) => {
                let found = write.found(document);
                if found == write.inserted {
                    return Some(write.edit(document));
                }
                debug_assert!(false, "{:?} のはずが {found:?}", write.inserted);
            }
            Step::Marks(places) => {
                let undone = places.iter().filter_map(|place| place.undone(document));
                let edit = restyle(document, undone.collect());
                if edit.is_some() {
                    return edit;
                }
            }
        }
        forget(stack, stack.len() - 1);
    }
    None
}

/// `index` の段を忘れる。
///
/// 下の段の位置は、この段を戻した本文のもの。戻さないことになるので、その分だけ動かす。
fn forget(stack: &mut Vec<Step>, index: usize) {
    let above = stack.split_off(index + 1);
    if let Some(Step::Write(write)) = stack.pop() {
        let hunk = Hunk {
            at: write.range.start,
            delete: write.old_len(),
            insert: write.inserted,
        };
        rebase(stack, &hunk);
    }
    stack.extend(above);
}

/// 消した文字が、ぶつかって本文に戻ってきた段を忘れる。もう1度戻すと二重になる。
///
/// 戻った文字には、ほかの端末の直しが混ざることがある。行ごとに、前半か後半が残っているかを見る。
fn forget_returned(stack: &mut Vec<Step>, hunks: &[Hunk]) {
    for index in (0..stack.len()).rev() {
        let Some(Step::Write(write)) = stack.get(index) else {
            continue;
        };
        let old = write.old_text();
        let halves = old.split('\n').flat_map(|line| {
            let (head, tail) = line.split_at(line.floor_char_boundary(line.len() / 2));
            [head, tail]
        });
        let mut halves = halves.filter(|half| !half.is_empty());
        if halves.any(|half| hunks.iter().any(|hunk| hunk.insert.contains(half))) {
            forget(stack, index);
        }
    }
}

fn rebase(stack: &mut Vec<Step>, hunk: &Hunk) {
    let (mut at, mut delete, mut insert) = (hunk.at, hunk.delete, hunk.insert.len());
    // 上の段の位置は今の本文のもの。下の段の位置は、上の段を戻した本文のもの
    for index in (0..stack.len()).rev() {
        let write = match &mut stack[index] {
            Step::Write(write) => write,
            Step::Marks(places) => {
                // 文字の位置は変わらないので、忘れても下の段には響かない
                places.retain_mut(|place| place.rebase(at, delete, insert));
                if places.is_empty() {
                    stack.remove(index);
                }
                continue;
            }
        };
        let (Range { start, end }, old) = (write.range.clone(), write.old_len());
        if at + delete <= start {
            write.range = start - delete + insert..end - delete + insert;
        } else if end <= at {
            at = at - (end - start) + old;
        } else {
            // この段を忘れ、両方を合わせた範囲が書き換わったものとして、下の段へ渡す
            let union = start.min(at)..end.max(at + delete);
            insert += union.len() - delete;
            delete = union.len() - (end - start) + old;
            at = union.start;
            stack.remove(index);
        }
    }
}
