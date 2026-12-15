//! 元に戻す・やり直す。戻すのは自分の変更だけ。

use std::{ops::Range, sync::Arc};

use model::{Content, Edit, Mark, MarkKind};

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

/// 書き換え1つを戻すのに要るもの。
#[derive(Clone, Debug)]
pub(crate) struct Step {
    /// 書き換えたあとの文字の範囲。本文の始めからのバイト数で、段落の切れ目を1と数える
    pub range: Range<usize>,
    /// 書き換える前の段落
    pub before: Vec<Arc<Content>>,
    /// 書き換えた範囲の、始めの段落の中の始まり
    pub from: usize,
    /// 書き換えた範囲の、終わりの段落の中の終わり
    pub to: usize,
    pub kind: Kind,
}

impl Step {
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

    /// 戻すための書き換え。飾りも、外れたものを付け直す。
    fn edit(&self, document: &Document) -> Edit {
        let start = document.pos_at_flat(self.range.start);
        let end = document.pos_at_flat(self.range.end);
        let text = |pos| {
            let (index, byte) = document.locate(pos);
            document.paragraphs()[index].text().split_at(byte)
        };
        let (head, tail) = (text(start).0, text(end).1);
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
                let inside = start.max(from)..end.min(to);
                // 範囲の外にはみ出した分は、外の文字が今も同じときだけ付け直す
                let fits_head = start >= from || head.ends_with(&content.text[start..from]);
                let fits_tail = end <= to || tail.starts_with(&content.text[to..end]);
                let range = match mark.kind {
                    MarkKind::Anchor(_) => inside,
                    _ if fits_head && fits_tail => start..end,
                    MarkKind::Emphasis => inside,
                    MarkKind::Ruby(_) | MarkKind::Upright => continue,
                };
                if range.is_empty() {
                    continue;
                }
                // 始めの段落だけは、前にある文字の長さが変わっていることがある
                let place = |byte: usize| match line {
                    0 => byte + head.len() - from,
                    _ => byte,
                };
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

#[derive(Debug, Default)]
pub(crate) struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
}

impl History {
    pub fn undo(&self, document: &Document) -> Option<Edit> {
        Some(self.undo.last()?.edit(document))
    }

    pub fn redo(&self, document: &Document) -> Option<Edit> {
        Some(self.redo.last()?.edit(document))
    }

    /// 書き換えを、戻せるように覚える。
    pub fn record(&mut self, step: Step, source: Source) {
        match source {
            Source::Write(_) => {
                self.redo.clear();
                let merged = self.undo.last_mut().is_some_and(|top| top.absorb(&step));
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
        if let Some(top) = self.undo.last_mut() {
            top.kind = Kind::Other;
        }
    }

    /// ほかの端末が書き換えた分だけ、覚えている位置を動かす。書き換わった所の分は、戻せないので忘れる。
    pub fn rebase(&mut self, hunks: &[Hunk]) {
        for hunk in hunks.iter().rev() {
            rebase(&mut self.undo, hunk);
            rebase(&mut self.redo, hunk);
        }
        self.seal();
    }
}

fn rebase(stack: &mut Vec<Step>, hunk: &Hunk) {
    let (mut at, mut delete, mut insert) = (hunk.at, hunk.delete, hunk.insert.len());
    let mut text = Some(&*hunk.insert);
    // 上の段の位置は今の本文のもの。下の段の位置は、上の段を戻した本文のもの
    for index in (0..stack.len()).rev() {
        let step = &mut stack[index];
        let (Range { start, end }, old) = (step.range.clone(), step.old_len());
        // 同じ段落がぶつかると、自分が消した文字が本文に戻ってくる。もう1度戻すと二重になる
        let returned = at <= end
            && start <= at + delete
            && old > 0
            && text.is_some_and(|text| text.contains(&step.old_text()));
        if !returned && at + delete <= start {
            step.range = start - delete + insert..end - delete + insert;
        } else if !returned && end <= at {
            at = at - (end - start) + old;
        } else {
            // この段を忘れ、両方を合わせた範囲が書き換わったものとして、下の段へ渡す
            let union = start.min(at)..end.max(at + delete);
            insert += union.len() - delete;
            delete = union.len() - (end - start) + old;
            at = union.start;
            text = None;
            stack.remove(index);
        }
    }
}
