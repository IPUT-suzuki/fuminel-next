use std::{borrow::Cow, collections::HashMap, ops::Range};

use crate::OpId;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MarkKind {
    Ruby(String),
    /// 傍点
    Emphasis,
    /// 縦中横
    Upright,
    /// 本文の場所の目印。中は、付けた変更の id。画面には出ない。
    ///
    /// 文字と一緒に動き、指す文字が1つでも残る間は残る。段落を分けると、同じ id のまま両方に分かれる。
    /// 付けても段落の版は変わらない（[`crate::Op::Anchor`]）ので、同じ版でも、目印があるかは端末で違いうる。
    Anchor(OpId),
}

impl MarkKind {
    /// 同じ文字に重ねて付けられない種類か。目印は、別のものなら重ねられる。
    fn excludes(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Anchor(a), Self::Anchor(b)) => a == b,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }

    pub fn is_anchor(&self) -> bool {
        matches!(self, Self::Anchor(_))
    }

    /// 付いた文字の一部が書き換わっても、残った文字の分が残る種類か。ルビは読みが、縦中横は字の組が
    /// 合わなくなるので残さない。
    fn is_divisible(&self) -> bool {
        matches!(self, Self::Emphasis | Self::Anchor(_))
    }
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
    /// 飾りを付ける。重なっている同じ種類の飾りは外す。目印は、重なるか接する同じ目印とつなぐ。
    Mark(Mark),
    /// 範囲に重なる飾りをすべて外す。目印は残す。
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
        let mut anchors = HashMap::new();
        inside
            && sorted
            && self.marks.iter().all(|mark| {
                let end = match mark.kind {
                    MarkKind::Ruby(_) => &mut ends[0],
                    MarkKind::Emphasis => &mut ends[1],
                    MarkKind::Upright => &mut ends[2],
                    MarkKind::Anchor(id) => anchors.entry(id).or_default(),
                };
                let apart = *end <= mark.range.start;
                *end = mark.range.end;
                apart
            })
    }

    /// 変更を当てる。範囲が文字に合わなければ `false` を返し、何も変えない。
    ///
    /// 傍点と目印は、内側だけの書き換えでは伸び縮みさせ、端にかかる書き換えでは残った文字の分に縮める。
    /// ほかの飾りは、一部でも書き換わったら外す。
    ///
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
                    if !mark.kind.is_divisible() {
                        return false;
                    }
                    mark.range = match (start < *at, end < stop) {
                        (true, true) => start..shifted(stop),
                        (true, false) => start..*at,
                        (false, true) => *at + insert.len()..shifted(stop),
                        (false, false) => return false,
                    };
                    true
                });
                self.sort();
                true
            }
            Change::Mark(mark) => {
                if mark.range.is_empty() || self.text.get(mark.range.clone()).is_none() {
                    return false;
                }
                let mut mark = mark.clone();
                self.marks.retain(|old| {
                    let same = old.kind.excludes(&mark.kind);
                    if same && mark.kind.is_anchor() && touches(&old.range, &mark.range) {
                        mark.range = hull(&old.range, &mark.range);
                        return false;
                    }
                    !(same && overlaps(&old.range, &mark.range))
                });
                self.marks.push(mark);
                self.sort();
                true
            }
            Change::Unmark(range) => {
                if self.text.get(range.clone()).is_none() {
                    return false;
                }
                self.marks
                    .retain(|mark| mark.kind.is_anchor() || !overlaps(&mark.range, range));
                true
            }
        }
    }

    /// 範囲の文字すべてに傍点が付いているか。
    pub fn is_emphasized(&self, range: &Range<usize>) -> bool {
        let dots = self.marks.iter().filter(|m| m.kind == MarkKind::Emphasis);
        let reached = dots.fold(range.start, |reached, mark| match mark.range.start {
            start if start <= reached => reached.max(mark.range.end),
            _ => reached,
        });
        reached >= range.end
    }

    /// 範囲に傍点を付けるか、外す。範囲が文字に合わなければ `false` を返し、何も変えない。
    ///
    /// 付けるときは、重なるか接する傍点とつなぐ。外すときは、範囲の外の傍点を残す。
    #[must_use]
    pub fn emphasize(&mut self, range: Range<usize>, on: bool) -> bool {
        let mut mark = Mark {
            range,
            kind: MarkKind::Emphasis,
        };
        if on {
            if self.is_emphasized(&mark.range) {
                return self.text.get(mark.range).is_some();
            }
            for old in self.marks.iter().filter(|old| old.kind == mark.kind) {
                if touches(&old.range, &mark.range) {
                    mark.range = hull(&old.range, &mark.range);
                }
            }
            return self.change(&Change::Mark(mark));
        }
        let Range { start, end } = mark.range;
        if self.text.get(start..end).is_none() {
            return false;
        }
        if start == end {
            return true;
        }
        let mut rest = Vec::new();
        self.marks.retain(|old| {
            if old.kind != mark.kind || !overlaps(&old.range, &(start..end)) {
                return true;
            }
            rest.extend([old.range.start..start, end..old.range.end]);
            false
        });
        let rest = rest.into_iter().filter(|range| !range.is_empty());
        self.marks.extend(rest.map(|range| Mark {
            range,
            kind: MarkKind::Emphasis,
        }));
        self.sort();
        true
    }

    /// 範囲にかかるルビの読み。前から順に返す。
    pub fn rubies(&self, range: &Range<usize>) -> impl Iterator<Item = &str> {
        self.marks.iter().filter_map(|mark| match &mark.kind {
            MarkKind::Ruby(reading) if overlaps(&mark.range, range) => Some(&**reading),
            _ => None,
        })
    }

    /// 範囲にルビを付ける。読みが空なら外す。範囲が文字に合わなければ `false` を返し、何も変えない。
    ///
    /// ルビの読みは分けられないので、範囲に一部でもかかるルビがあれば、その全体を範囲に含めて、1つの
    /// ルビにする。外すときも全体を外す。
    #[must_use]
    pub fn set_ruby(&mut self, mut range: Range<usize>, reading: &str) -> bool {
        if range.is_empty() || self.text.get(range.clone()).is_none() {
            return false;
        }
        self.marks.retain(|old| {
            let found = matches!(old.kind, MarkKind::Ruby(_)) && overlaps(&old.range, &range);
            if found {
                range = hull(&old.range, &range);
            }
            !found
        });
        let kind = MarkKind::Ruby(reading.to_owned());
        reading.is_empty() || self.change(&Change::Mark(Mark { range, kind }))
    }

    fn sort(&mut self) {
        self.marks
            .sort_by(|a, b| (a.range.start, &a.kind).cmp(&(b.range.start, &b.kind)));
    }

    /// 位置で2つに分ける。境目をまたぐ傍点と目印は両方に分け、ほかの飾りは外す。
    pub fn split(&self, at: usize) -> Option<(Self, Self)> {
        let (head, tail) = self.text.split_at_checked(at)?;
        let (mut head, mut tail) = (Self::plain(head), Self::plain(tail));
        for mark in &self.marks {
            let Range { start, end } = mark.range;
            if start < at && at < end && !mark.kind.is_divisible() {
                continue;
            }
            let part = |range| Mark {
                range,
                kind: mark.kind.clone(),
            };
            if start < at {
                head.marks.push(part(start..end.min(at)));
            }
            if end > at {
                tail.marks.push(part(start.max(at) - at..end - at));
            }
        }
        tail.sort();
        Some((head, tail))
    }

    pub fn join(&self, next: &Self) -> Self {
        let mut joined = self.clone();
        let base = joined.text.len();
        joined.text.push_str(&next.text);
        for mark in &next.marks {
            let range = mark.range.start + base..mark.range.end + base;
            let halves = |old: &&mut Mark| old.range.end == range.start && old.kind == mark.kind;
            match joined.marks.iter_mut().find(halves) {
                // 分けた傍点と目印を、つないだときに1つに戻す
                Some(old) if mark.kind.is_divisible() => old.range.end = range.end,
                _ => joined.marks.push(Mark {
                    range,
                    kind: mark.kind.clone(),
                }),
            }
        }
        joined.sort();
        joined
    }

    /// 目印を除いた中身。
    pub fn without_anchors(&self) -> Cow<'_, Self> {
        if !self.marks.iter().any(|mark| mark.kind.is_anchor()) {
            return Cow::Borrowed(self);
        }
        let marks = self.marks.iter().filter(|mark| !mark.kind.is_anchor());
        Cow::Owned(Self {
            text: self.text.clone(),
            marks: marks.cloned().collect(),
        })
    }

    /// `seen` を見て `range` に付けた目印を足す。文字が書き換わっていれば、残った文字の所へ移す。
    /// 指す文字がもう無ければ、何も足さない。範囲が `seen` の文字に合わなければ `false` を返す。
    #[must_use]
    pub(crate) fn anchor(&mut self, seen: &Self, range: &Range<usize>, id: OpId) -> bool {
        let mut moved = Self::plain(&*seen.text);
        let mark = Mark {
            range: range.clone(),
            kind: MarkKind::Anchor(id),
        };
        if !moved.change(&Change::Mark(mark)) {
            return false;
        }
        if let Some((old, new)) = difference(&seen.text, &self.text) {
            let change = Change::Splice {
                at: old.start,
                delete: old.len(),
                insert: new.to_owned(),
            };
            assert!(moved.change(&change), "2つの文字から作った変更は、必ず合う");
        }
        for mark in moved.marks {
            assert!(self.change(&Change::Mark(mark)), "文字は同じ");
        }
        true
    }
}

/// `old` のどの範囲を何に替えると `new` になるか。始めと終わりの同じ所を除いた1か所で答える。
pub fn difference<'a>(old: &str, new: &'a str) -> Option<(Range<usize>, &'a str)> {
    if old == new {
        return None;
    }
    let pairs = old.bytes().zip(new.bytes());
    let mut start = pairs.take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let pairs = old[start..].bytes().rev().zip(new[start..].bytes().rev());
    let mut end = pairs.take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - end) || !new.is_char_boundary(new.len() - end) {
        end -= 1;
    }
    Some((start..old.len() - end, &new[start..new.len() - end]))
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

fn touches(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start <= b.end && b.start <= a.end
}

fn hull(a: &Range<usize>, b: &Range<usize>) -> Range<usize> {
    a.start.min(b.start)..a.end.max(b.end)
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

    fn anchor(index: u32) -> OpId {
        OpId {
            index,
            ..OpId::default()
        }
    }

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
                MarkKind::Anchor(anchor(1)),
                MarkKind::Anchor(anchor(2)),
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

    /// 目印が指す文字。
    fn pointed(content: &Content) -> Vec<&str> {
        let marks = content.marks.iter().filter(|mark| mark.kind.is_anchor());
        marks
            .map(|mark| &content.text[mark.range.clone()])
            .collect()
    }

    /// 「吾輩は猫である」の「は猫で」に目印を付けたもの。
    fn pointing() -> Content {
        let mut content = Content::plain("吾輩は猫である");
        let (range, kind) = (6..15, MarkKind::Anchor(anchor(1)));
        assert!(content.change(&Change::Mark(Mark { range, kind })));
        assert_eq!(pointed(&content), ["は猫で"]);
        content
    }

    #[test]
    fn anchors_follow_a_rewrite() {
        for (at, delete, insert, expected) in [
            (0, 6, "私", vec!["は猫で"]),
            (6, 0, "さん", vec!["は猫で"]),
            (15, 0, "は", vec!["は猫で"]),
            (9, 0, "三毛", vec!["は三毛猫で"]),
            (9, 3, "犬", vec!["は犬で"]),
            (9, 3, "", vec!["はで"]),
            (3, 6, "輩が", vec!["猫で"]),
            (12, 6, "だ", vec!["は猫"]),
            // 指す文字がすべて無くなれば、目印も無くなる
            (6, 9, "", vec![]),
            (6, 9, "は犬で", vec![]),
            (0, 21, "", vec![]),
        ] {
            let mut content = pointing();
            assert!(content.change(&splice(at, delete, insert)));
            assert!(content.is_valid());
            assert_eq!(pointed(&content), expected, "{at} {delete} {insert}");
        }
    }

    /// 端の文字を消すか直すと、残った文字の傍点は残る。ルビは外れる。
    #[test]
    fn dots_shrink_to_the_text_that_is_left() {
        for (at, delete, insert, expected) in [
            (12, 3, "", Some("は猫")),
            (12, 3, "の", Some("は猫")),
            (6, 3, "", Some("猫で")),
            (6, 3, "の", Some("猫で")),
            (12, 9, "", Some("は猫")),
            (0, 9, "", Some("猫で")),
            (9, 3, "犬", Some("は犬で")),
            (6, 0, "の", Some("は猫で")),
            (15, 0, "の", Some("は猫で")),
            (6, 9, "の", None),
            (0, 21, "", None),
        ] {
            let put = |kind| {
                let mut content = Content::plain("吾輩は猫である");
                assert!(content.change(&Change::Mark(Mark { range: 6..15, kind })));
                assert!(content.change(&splice(at, delete, insert)));
                assert!(content.is_valid());
                let marks = content.marks.iter();
                let texts = marks.map(|mark| content.text[mark.range.clone()].to_owned());
                texts.collect::<Vec<_>>()
            };
            let case = format!("{at} {delete} {insert}");
            assert_eq!(put(MarkKind::Emphasis), Vec::from_iter(expected), "{case}");
            let untouched = at + delete <= 6 || 15 <= at;
            let ruby = put(MarkKind::Ruby("r".into()));
            assert_eq!(ruby.len(), usize::from(untouched), "{case}");
        }
    }

    #[test]
    fn dots_are_divided_by_a_split_and_restored_by_a_join() {
        let mut content = Content::plain("吾輩は猫である");
        assert!(content.emphasize(6..15, true));
        for at in [3, 6, 9, 12, 15, 18] {
            let (head, tail) = content.split(at).unwrap();
            let dotted = |content: &Content| {
                let marks = content.marks.iter();
                marks.map(|mark| mark.range.len()).sum::<usize>()
            };
            assert_eq!(dotted(&head), at.clamp(6, 15) - 6);
            assert_eq!(dotted(&head) + dotted(&tail), 9);
            assert_eq!(head.join(&tail), content);
        }
    }

    #[test]
    fn anchors_survive_a_split_and_a_join() {
        let content = pointing();
        for (at, head, tail) in [
            (3, vec![], vec!["は猫で"]),
            (6, vec![], vec!["は猫で"]),
            (9, vec!["は"], vec!["猫で"]),
            (15, vec!["は猫で"], vec![]),
        ] {
            let halves = content.split(at).unwrap();
            assert_eq!((pointed(&halves.0), pointed(&halves.1)), (head, tail));
            assert_eq!(halves.0.join(&halves.1), content, "つなぐと元に戻る");
        }
    }

    #[test]
    fn anchors_stay_when_marks_are_removed_or_put_on() {
        let mut content = pointing();
        let emphasis = |range| {
            Change::Mark(Mark {
                range,
                kind: MarkKind::Emphasis,
            })
        };
        assert!(content.change(&emphasis(0..12)));
        assert!(content.change(&emphasis(9..21)));
        assert!(content.change(&Change::Unmark(0..21)));
        assert_eq!(content, pointing());
        assert_eq!(*content.without_anchors(), Content::plain("吾輩は猫である"));
        // 別の目印は重なってよい
        let (range, kind) = (9..21, MarkKind::Anchor(anchor(2)));
        assert!(content.change(&Change::Mark(Mark { range, kind })));
        assert!(content.is_valid());
        assert_eq!(pointed(&content), ["は猫で", "猫である"]);
    }

    /// 古い文字を見て付けた目印が、今の文字のどこに付くか。
    #[test]
    fn a_late_anchor_moves_to_the_text_that_is_left() {
        let seen = Content::plain("吾輩は猫である");
        for (now, expected) in [
            ("吾輩は猫である", vec!["猫"]),
            ("さて、吾輩は猫である", vec!["猫"]),
            // 違いは1か所とみなすので、前と後ろの両方が直されていると、間の文字も替わったものとする
            ("さて、吾輩は猫である。", vec![]),
            ("吾輩は猫", vec!["猫"]),
            ("吾輩は犬である", vec![]),
            ("", vec![]),
        ] {
            let mut content = Content::plain(now);
            assert!(content.anchor(&seen, &(9..12), anchor(1)));
            assert!(content.is_valid());
            assert_eq!(pointed(&content), expected, "{now}");
        }
        for range in [9..9, 9..11, 9..99] {
            let mut content = seen.clone();
            assert!(!content.anchor(&seen, &range, anchor(1)));
            assert_eq!(content, seen);
        }
    }

    #[test]
    fn difference_is_one_span_on_character_boundaries() {
        for (old, new, expected) in [
            ("あい", "あい", None),
            ("あい", "あうい", Some((3..3, "う"))),
            ("ああ", "あああ", Some((6..6, "あ"))),
            // 「あ」と「い」は先頭の2バイトが同じ
            ("あ", "い", Some((0..3, "い"))),
            ("", "あ", Some((0..0, "あ"))),
            ("あい", "", Some((0..6, ""))),
        ] {
            assert_eq!(difference(old, new), expected, "{old} {new}");
        }
    }
}
