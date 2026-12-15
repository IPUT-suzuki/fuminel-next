use std::{
    ops::Range,
    sync::{Arc, LazyLock},
};

use model::{Content, Mark, OpId, ParaId, Pos};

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

#[derive(Clone, Debug, PartialEq)]
pub struct Paragraph {
    id: ParaId,
    content: Arc<Content>,
    utf16_len: usize,
    /// 字の幅の合計。全角を1とする
    width: f32,
}

impl Paragraph {
    pub(crate) fn new(id: ParaId, content: Arc<Content>) -> Self {
        debug_assert!(!content.text.contains('\n'));
        let (mut utf16_len, mut width) = (0, 0.);
        for ch in content.text.chars() {
            utf16_len += ch.len_utf16();
            width += if ch.is_ascii() { 0.5 } else { 1. };
        }
        Self {
            id,
            content,
            utf16_len,
            width,
        }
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
        let text = &self.paragraphs[index].text()[..byte];
        before + text.encode_utf16().count()
    }

    /// 範囲を超えた値は末尾に、文字の途中の値はその文字の先頭に寄せる。
    pub fn pos_from_utf16(&self, mut offset: usize) -> Pos {
        for (index, paragraph) in self.paragraphs.iter().enumerate() {
            if offset <= paragraph.utf16_len {
                return self.at(index, utf16_to_byte(paragraph.text(), offset));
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
