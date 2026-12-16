use std::{
    ops::Range,
    sync::{Arc, LazyLock},
};

use model::{Content, Mark, OpId, ParaId, Pos};

use crate::paragraph::{common_prefix, common_suffix};

/// 段落の id と中身。
pub(crate) type Shown<'a> = (ParaId, &'a Arc<Content>);

/// 本文のうち、画面に出す段落。
///
/// 1つも無ければ、カーソルを置くための空の段落を1つ置く。id は、どの変更の id とも重ならない。
pub(crate) fn shown(body: &[Arc<model::Paragraph>]) -> Vec<Shown<'_>> {
    static EMPTY: LazyLock<Arc<Content>> = LazyLock::new(Arc::default);
    let main = body.iter().filter_map(|p| Some((p.id, p.main.as_ref()?)));
    let mut shown: Vec<_> = main.map(|(id, main)| (id, &main.content)).collect();
    if shown.is_empty() {
        shown.push((ParaId(OpId::default()), &EMPTY));
    }
    shown
}

#[derive(Clone, Debug)]
pub struct Paragraph {
    id: ParaId,
    content: Arc<Content>,
    utf16_len: usize,
    /// 字の幅の合計。全角を1とする
    width: f32,
    /// UTF-16 とバイトの位置を、長い段落で速く行き来するための目印
    points: Arc<[Point]>,
}

/// 同じ段落かどうかは、目印を見ずに、id と中身で決める。
impl PartialEq for Paragraph {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.content == other.content
            && self.utf16_len == other.utf16_len
            && self.width == other.width
    }
}

/// 段落の中の1点。バイト位置と UTF-16 の位置が、どちらも文字の境目に当たる。
#[derive(Clone, Copy, Debug)]
struct Point {
    byte: usize,
    utf16: usize,
}

/// 目印の間隔（UTF-16 の長さ）。
const STRIDE: usize = 256;

/// 目印をつけずに使う、短い段落の長さ（バイト）。
const SHORT: usize = 2048;

/// `text` を数え、`start` から `STRIDE` ごとに、目印を `points` に足す。`start` の位置と、そこまでの UTF-16
/// の長さが `base`。数えた UTF-16 の長さと、字の幅の合計（全角を1とする）を返す。
fn scan(text: &str, base: Point, points: &mut Vec<Point>) -> (usize, f32) {
    let (mut utf16, mut width) = (0, 0.);
    let mut last = 0;
    for (byte, ch) in text.char_indices() {
        if utf16 - last >= STRIDE {
            points.push(Point {
                byte: base.byte + byte,
                utf16: base.utf16 + utf16,
            });
            last = utf16;
        }
        utf16 += ch.len_utf16();
        width += if ch.is_ascii() { 0.5 } else { 1. };
    }
    (utf16, width)
}

/// UTF-16 での長さと、字の幅の合計（全角を1とする）。
fn measure(text: &str) -> (usize, f32) {
    scan(text, Point { byte: 0, utf16: 0 }, &mut Vec::new())
}

impl Paragraph {
    pub(crate) fn new(id: ParaId, content: Arc<Content>) -> Self {
        debug_assert!(!content.text.contains('\n'));
        let mut points = Vec::new();
        let base = Point { byte: 0, utf16: 0 };
        let (utf16_len, width) = if content.text.len() < SHORT {
            measure(&content.text)
        } else {
            scan(&content.text, base, &mut points)
        };
        Self {
            id,
            content,
            utf16_len,
            width,
            points: points.into(),
        }
    }

    /// 同じ段落の、書き換えたあとの姿。変わった所と、その前後の目印の間だけを数えるので、長い段落でも速い。
    pub(crate) fn revised(&self, content: Arc<Content>) -> Self {
        let (old, new) = (&self.content.text, &content.text);
        if old.len() < SHORT || new.len() < SHORT {
            return Self::new(self.id, content);
        }
        let prefix = common_prefix(old, new);
        let suffix = common_suffix(&old[prefix..], &new[prefix..]);
        let (old_end, new_end) = (old.len() - suffix, new.len() - suffix);
        let (cut_old, cut_new) = (
            measure(&old[prefix..old_end]),
            measure(&new[prefix..new_end]),
        );
        let utf16_len = self.utf16_len + cut_new.0 - cut_old.0;
        let width = self.width + cut_new.1 - cut_old.1;

        // 変わった所より前の目印と、あとの目印は使い回す。間は数え直す
        let head = self.points.partition_point(|point| point.byte <= prefix);
        let tail = self.points.partition_point(|point| point.byte < old_end);
        let from = head
            .checked_sub(1)
            .map_or(Point { byte: 0, utf16: 0 }, |at| self.points[at]);
        let shift = |point: &Point| Point {
            byte: point.byte + new.len() - old.len(),
            utf16: (point.utf16 + utf16_len) - self.utf16_len,
        };
        let to = self
            .points
            .get(tail)
            .map_or(new.len(), |point| shift(point).byte);
        let mut points = self.points[..head].to_vec();
        scan(&new[from.byte..to], from, &mut points);
        points.extend(self.points[tail..].iter().map(shift));
        Self {
            id: self.id,
            content,
            utf16_len,
            width,
            points: points.into(),
        }
    }

    /// バイト位置を UTF-16 の位置にする。段落の始めから数える。
    pub(crate) fn utf16_at(&self, byte: usize) -> usize {
        let text = self.text();
        let at = self.points.partition_point(|point| point.byte <= byte);
        let base = at
            .checked_sub(1)
            .map_or(Point { byte: 0, utf16: 0 }, |at| self.points[at]);
        base.utf16 + text[base.byte..byte].encode_utf16().count()
    }

    /// UTF-16 の位置をバイト位置にする。文字の途中の値は、その文字の先頭に寄せる。
    pub(crate) fn byte_at(&self, utf16: usize) -> usize {
        let text = self.text();
        let at = self.points.partition_point(|point| point.utf16 <= utf16);
        let base = at
            .checked_sub(1)
            .map_or(Point { byte: 0, utf16: 0 }, |at| self.points[at]);
        base.byte + utf16_to_byte(&text[base.byte..], utf16 - base.utf16)
    }

    pub fn id(&self) -> ParaId {
        self.id
    }

    pub fn content(&self) -> &Arc<Content> {
        &self.content
    }

    pub fn text(&self) -> &str {
        &self.content.text
    }

    pub fn marks(&self) -> &[Mark] {
        &self.content.marks
    }

    /// 組まずに見積もった行の数。`letters` は、1行に入る全角の字の数。
    pub(crate) fn estimated_lines(&self, letters: f32) -> f32 {
        (self.width / letters).ceil().max(1.)
    }

    pub(crate) fn is(&self, (id, content): &Shown) -> bool {
        self.id == *id && self.content == **content
    }

    /// 範囲を超えた値は末尾に、文字の途中の値はその文字の先頭に寄せる。
    pub(crate) fn floor(&self, byte: usize) -> usize {
        let mut byte = byte.min(self.text().len());
        while !self.text().is_char_boundary(byte) {
            byte -= 1;
        }
        byte
    }
}

/// 段落の並び。必ず1段落以上ある。
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    paragraphs: Vec<Paragraph>,
}

impl Document {
    pub(crate) fn new(shown: &[Shown]) -> Self {
        let paragraphs = shown.iter().map(|(id, content)| (*id, (*content).clone()));
        Self {
            paragraphs: paragraphs
                .map(|(id, content)| Paragraph::new(id, content))
                .collect(),
        }
    }

    pub fn paragraphs(&self) -> &[Paragraph] {
        &self.paragraphs
    }

    pub(crate) fn splice(&mut self, range: Range<usize>, new: Vec<Paragraph>) -> Vec<Paragraph> {
        self.paragraphs.splice(range, new).collect()
    }

    pub fn start(&self) -> Pos {
        self.at(0, 0)
    }

    pub fn end(&self) -> Pos {
        self.at(self.paragraphs.len() - 1, usize::MAX)
    }

    /// 段落の番号。本文に出ていなければ `None`。
    pub fn index(&self, para: ParaId) -> Option<usize> {
        self.paragraphs.iter().position(|p| p.id == para)
    }

    /// 段落の番号とバイト位置から作る。文字の途中なら、その文字の先頭に寄せる。
    pub fn at(&self, index: usize, byte: usize) -> Pos {
        let paragraph = &self.paragraphs[index];
        Pos {
            para: paragraph.id,
            byte: paragraph.floor(byte),
        }
    }

    /// 段落の番号とバイト位置にする。段落が無ければ末尾に、文字の途中ならその文字の先頭に寄せる。
    pub fn locate(&self, pos: Pos) -> (usize, usize) {
        let last = self.paragraphs.len() - 1;
        self.index(pos.para)
            .map_or((last, self.paragraphs[last].text().len()), |index| {
                (index, self.paragraphs[index].floor(pos.byte))
            })
    }

    /// 本文の始めからのバイト数にする。段落の切れ目を1と数える。
    pub(crate) fn flat(&self, pos: Pos) -> usize {
        let (index, byte) = self.locate(pos);
        self.flat_start(index) + byte
    }

    pub(crate) fn flat_start(&self, index: usize) -> usize {
        let before = self.paragraphs[..index].iter();
        before.map(|p| p.text().len() + 1).sum()
    }

    pub(crate) fn pos_at_flat(&self, mut flat: usize) -> Pos {
        for (index, paragraph) in self.paragraphs.iter().enumerate() {
            let length = paragraph.text().len();
            if flat <= length {
                return self.at(index, flat);
            }
            flat -= length + 1;
        }
        self.end()
    }

    pub fn text_in(&self, range: Range<Pos>) -> String {
        let (start, end) = (self.locate(range.start), self.locate(range.end));
        let mut out = String::new();
        let inside = self.paragraphs.iter().enumerate();
        for (index, paragraph) in inside.take(end.0 + 1).skip(start.0) {
            let text = paragraph.text();
            let from = if index == start.0 { start.1 } else { 0 };
            let to = if index == end.0 { end.1 } else { text.len() };
            if index > start.0 {
                out.push('\n');
            }
            out.push_str(&text[from..to]);
        }
        out
    }

    /// 全体の UTF-16 の長さ。段落の切れ目を1と数える。
    pub fn utf16_len(&self) -> usize {
        let all = self.paragraphs.iter();
        all.map(|p| p.utf16_len + 1).sum::<usize>() - 1
    }

    pub fn pos_to_utf16(&self, pos: Pos) -> usize {
        let (index, byte) = self.locate(pos);
        let before = self.paragraphs[..index].iter();
        let before: usize = before.map(|p| p.utf16_len + 1).sum();
        before + self.paragraphs[index].utf16_at(byte)
    }

    /// 範囲を超えた値は末尾に、文字の途中の値はその文字の先頭に寄せる。
    pub fn pos_from_utf16(&self, mut offset: usize) -> Pos {
        for (index, paragraph) in self.paragraphs.iter().enumerate() {
            if offset <= paragraph.utf16_len {
                return self.at(index, paragraph.byte_at(offset));
            }
            offset -= paragraph.utf16_len + 1;
        }
        self.end()
    }
}

/// UTF-16 の位置をバイト位置にする。文字の途中の値は、その文字の先頭に寄せる。
pub(crate) fn utf16_to_byte(text: &str, offset: usize) -> usize {
    let mut units = 0;
    let found = text.char_indices().find(|(_, ch)| {
        units += ch.len_utf16();
        units > offset
    });
    found.map_or(text.len(), |(byte, _)| byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraph(text: &str) -> Paragraph {
        Paragraph::new(ParaId(OpId::default()), Arc::new(Content::plain(text)))
    }

    /// 目印の通りに数えた答えが、段落の始めから数えた答えと同じ。
    fn assert_same_as_whole(
        revised: &Paragraph,
        step: usize,
        next: &mut impl FnMut(usize) -> usize,
    ) {
        let text = revised.text();
        let whole = paragraph(text);
        assert_eq!(revised.utf16_len, whole.utf16_len, "{step}回目の長さ");
        assert_eq!(revised.width, whole.width, "{step}回目の幅");
        assert_eq!(*revised, whole);
        let points = &revised.points;
        for pair in points.windows(2) {
            assert!(pair[0].byte < pair[1].byte && pair[0].utf16 < pair[1].utf16);
            assert!(
                pair[1].utf16 - pair[0].utf16 <= 3 * STRIDE,
                "目印の間が開きすぎ"
            );
        }
        for point in points.iter() {
            assert!(text.is_char_boundary(point.byte));
            assert_eq!(text[..point.byte].encode_utf16().count(), point.utf16);
        }
        for _ in 0..40 {
            let byte = (0..=next(text.len() + 1))
                .rev()
                .find(|at| text.is_char_boundary(*at))
                .unwrap();
            let units = text[..byte].encode_utf16().count();
            assert_eq!(revised.utf16_at(byte), units);
            assert_eq!(revised.byte_at(units), byte);
            assert_eq!(revised.byte_at(units + 1), utf16_to_byte(text, units + 1));
        }
        assert_eq!(revised.byte_at(revised.utf16_len + 5), text.len());
    }

    /// 長い段落を続けて書き換えても、数え直した長さ・幅・位置の変換は、全部数えたものと同じ。
    #[test]
    fn 書き換えた段落の長さと位置は全部数えたものと同じ() {
        let parts = [
            "あ",
            "a",
            "😀",
            "漢字かな交じり",
            "abc",
            "é",
            "\u{20e3}",
            "ｱ",
        ];
        let mut seed = 12345u64;
        let mut next = move |bound: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % bound
        };
        for _ in 0..12 {
            let mut text = String::new();
            while text.len() < 3000 + next(6000) {
                text.push_str(parts[next(parts.len())]);
            }
            let mut current = paragraph(&text);
            assert_same_as_whole(&current, 0, &mut next);
            for step in 1..=60 {
                let mut changed = current.text().to_owned();
                let boundaries: Vec<_> = (0..=changed.len())
                    .filter(|at| changed.is_char_boundary(*at))
                    .collect();
                let from = boundaries[next(boundaries.len())];
                // ほとんどは1字から数字の書き換え。たまに長い範囲を消す
                let span = if next(10) == 0 { 2000 } else { 20 };
                let to = (from + next(span)).min(changed.len());
                let to = (0..=to)
                    .rev()
                    .find(|at| changed.is_char_boundary(*at))
                    .unwrap()
                    .max(from);
                let mut insert = String::new();
                let size = if next(10) == 0 { 400 } else { 3 };
                for _ in 0..next(size) {
                    insert.push_str(parts[next(parts.len())]);
                }
                changed.replace_range(from..to, &insert);
                current = current.revised(Arc::new(Content::plain(changed)));
                assert_same_as_whole(&current, step, &mut next);
            }
        }
    }
}
