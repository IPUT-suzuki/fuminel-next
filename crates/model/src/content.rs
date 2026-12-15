use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MarkKind {
    Ruby(String),
    /// 傍点
    Emphasis,
    /// 縦中横
    Upright,
}

/// 文字の範囲に付く飾り。範囲は段落の中の UTF-8 のバイト位置。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub range: Range<usize>,
    pub kind: MarkKind,
}

/// 段落の中身。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Content {
    pub text: String,
    pub marks: Vec<Mark>,
}

/// 段落の中の小さな変更。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// `at` から `delete` バイトを消し、`insert` を入れる。
    Splice {
        at: usize,
        delete: usize,
        insert: String,
    },
    /// 飾りを付ける。重なっている同じ種類の飾りは外す。
    Mark(Mark),
    /// 範囲に重なる飾りをすべて外す。
    Unmark(Range<usize>),
}

impl Content {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            marks: Vec::new(),
        }
    }

    /// 飾りが、文字のある範囲に、並びの順で、同じ種類どうし重ならずに付いているか。
    pub fn is_valid(&self) -> bool {
        let inside = self
            .marks
            .iter()
            .all(|mark| !mark.range.is_empty() && self.text.get(mark.range.clone()).is_some());
        // 並びの順は、飾りを付けるときの並べ方と同じ
        let sorted = self
            .marks
            .is_sorted_by(|a, b| (a.range.start, &a.kind) <= (b.range.start, &b.kind));
        let mut ends = [0; 3];
        inside
            && sorted
            && self.marks.iter().all(|mark| {
                let end = &mut ends[match mark.kind {
                    MarkKind::Ruby(_) => 0,
                    MarkKind::Emphasis => 1,
                    MarkKind::Upright => 2,
                }];
                let apart = *end <= mark.range.start;
                *end = mark.range.end;
                apart
            })
    }

    /// 変更を当てる。範囲が文字に合わなければ `false` を返し、何も変えない。
    ///
    /// 飾りの扱いは `tategaki` と同じ。内側だけの書き換えでは傍点を伸び縮みさせ、ほかは外す。
    /// ここを変えると、同じ記録から違う中身ができる。変えるときは記録の形の版を上げる。
    #[must_use]
    pub fn change(&mut self, change: &Change) -> bool {
        match change {
            Change::Splice { at, delete, insert } => {
                let Some(end) = at.checked_add(*delete) else {
                    return false;
                };
                if self.text.get(*at..end).is_none() {
                    return false;
                }
                self.text.replace_range(*at..end, insert);
                self.marks.retain_mut(|mark| {
                    let Range { start, end: stop } = mark.range;
                    if stop <= *at {
                        return true;
                    }
                    let shifted = |byte: usize| byte - delete + insert.len();
                    if start >= end {
                        mark.range = shifted(start)..shifted(stop);
                        return true;
                    }
                    let inside = start < *at && end < stop;
                    if inside && mark.kind == MarkKind::Emphasis {
                        mark.range.end = shifted(stop);
                        return true;
                    }
                    false
                });
                true
            }
            Change::Mark(mark) => {
                if mark.range.is_empty() || self.text.get(mark.range.clone()).is_none() {
                    return false;
                }
                let same = |kind: &MarkKind| {
                    std::mem::discriminant(kind) == std::mem::discriminant(&mark.kind)
                };
                self.marks
                    .retain(|old| !(same(&old.kind) && overlaps(&old.range, &mark.range)));
                self.marks.push(mark.clone());
                self.marks
                    .sort_by(|a, b| (a.range.start, &a.kind).cmp(&(b.range.start, &b.kind)));
                true
            }
            Change::Unmark(range) => {
                if self.text.get(range.clone()).is_none() {
                    return false;
                }
                self.marks.retain(|mark| !overlaps(&mark.range, range));
                true
            }
        }
    }

    /// 位置で2つに分ける。境目をまたぐ飾りは外す。
    pub fn split(&self, at: usize) -> Option<(Self, Self)> {
        let (head, tail) = self.text.split_at_checked(at)?;
        let (mut head, mut tail) = (Self::plain(head), Self::plain(tail));
        for mark in &self.marks {
            if mark.range.end <= at {
                head.marks.push(mark.clone());
            } else if mark.range.start >= at {
                tail.marks.push(Mark {
                    range: mark.range.start - at..mark.range.end - at,
                    kind: mark.kind.clone(),
                });
            }
        }
        Some((head, tail))
    }

    pub fn join(&self, next: &Self) -> Self {
        let mut joined = self.clone();
        let base = joined.text.len();
        joined.text.push_str(&next.text);
        joined.marks.extend(next.marks.iter().map(|mark| Mark {
            range: mark.range.start + base..mark.range.end + base,
            kind: mark.kind.clone(),
        }));
        joined
    }
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

impl Change {
    /// 続けて打った文字を1つの変更にまとめる。まとめられなければ `false` を返す。
    ///
    /// まとめても、1つずつ当てたときと同じ中身になる場合だけまとめる。
    pub fn absorb(&mut self, next: &Self) -> bool {
        let (
            Self::Splice { at, delete, insert },
            Self::Splice {
                at: next_at,
                delete: next_delete,
                insert: next_insert,
            },
        ) = (self, next)
        else {
            return false;
        };
        let next_end = next_at + next_delete;
        if *next_at >= *at && next_end <= *at + insert.len() {
            insert.replace_range(next_at - *at..next_end - *at, next_insert);
            return true;
        }
        if insert.is_empty() && next_insert.is_empty() && next_end == *at {
            *at = *next_at;
            *delete += next_delete;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn splice(at: usize, delete: usize, insert: &str) -> Change {
        Change::Splice {
            at,
            delete,
            insert: insert.to_owned(),
        }
    }

    /// まとめた変更と、1つずつ当てた変更が同じ中身になることを、でたらめな組で見る。
    #[test]
    fn absorbing_keeps_the_result() {
        let mut random = 11u64;
        let mut next = |limit: usize| {
            random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
            (random >> 33) as usize % limit
        };
        let mut absorbed = 0;
        for _ in 0..200_000 {
            let mut start = Content::plain("abcdefghij");
            for kind in [
                MarkKind::Emphasis,
                MarkKind::Ruby("r".into()),
                MarkKind::Upright,
            ] {
                let from = next(9);
                let range = from..from + 1 + next(10 - from);
                assert!(start.change(&Change::Mark(Mark { range, kind })));
            }
            let mut pick = |length: usize| {
                let at = next(length + 1);
                splice(at, next(length - at + 1), &"xyz"[..next(4)])
            };
            let first = pick(10);
            let mut one = start.clone();
            assert!(one.change(&first));
            let second = pick(one.text.len());
            assert!(one.change(&second));
            assert!(one.is_valid());
            let mut merged = first.clone();
            if merged.absorb(&second) {
                absorbed += 1;
                let mut other = start.clone();
                assert!(other.change(&merged));
                assert_eq!(one, other, "{start:?} {first:?} {second:?}");
            }
        }
        assert!(absorbed > 10_000);
    }

    #[test]
    fn rejects_a_range_inside_a_character() {
        let mut content = Content::plain("猫");
        assert!(!content.change(&splice(1, 0, "x")));
        assert!(!content.change(&splice(0, 4, "")));
        assert_eq!(content, Content::plain("猫"));
    }

    #[test]
    fn rejects_marks_out_of_place() {
        let ruby = |range| Mark {
            range,
            kind: MarkKind::Ruby("r".into()),
        };
        let with = |marks| Content {
            text: "吾輩は".into(),
            marks,
        };
        assert!(with(vec![ruby(0..3), ruby(3..6)]).is_valid());
        #[allow(clippy::reversed_empty_ranges)]
        let reversed = 6..3;
        for marks in [
            vec![ruby(reversed.clone())],
            vec![ruby(3..3)],
            vec![ruby(0..4)],
            vec![ruby(0..12)],
            vec![ruby(3..6), ruby(0..3)],
            vec![ruby(0..6), ruby(3..9)],
        ] {
            assert!(!with(marks.clone()).is_valid(), "{marks:?}");
        }
        let mut content = with(vec![ruby(0..3)]);
        for change in [
            Change::Unmark(reversed.clone()),
            Change::Unmark(0..99),
            Change::Mark(ruby(reversed)),
        ] {
            assert!(!content.change(&change), "{change:?}");
        }
        assert_eq!(content, with(vec![ruby(0..3)]));
    }

    #[test]
    fn split_and_join_keep_marks_on_each_side() {
        let mut content = Content::plain("吾輩は猫である");
        for (range, kind) in [
            (0..6, MarkKind::Ruby("わがはい".into())),
            (9..12, MarkKind::Emphasis),
        ] {
            assert!(content.change(&Change::Mark(Mark { range, kind })));
        }
        let (head, tail) = content.split(9).unwrap();
        assert_eq!(head.join(&tail), content);
        assert_eq!(content.split(3).unwrap().0.marks, []);
    }
}
