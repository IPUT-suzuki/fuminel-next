use std::ops::Range;

/// 本文の位置。段落の番号と、段落の中の UTF-8 のバイト位置。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub paragraph: usize,
    pub byte: usize,
}

impl Pos {
    pub const fn new(paragraph: usize, byte: usize) -> Self {
        Self { paragraph, byte }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkKind {
    Ruby(String),
    /// 傍点
    Emphasis,
}

/// 本文の一部に付く飾り。範囲は段落の中のバイト位置。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub range: Range<usize>,
    pub kind: MarkKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paragraph {
    text: String,
    marks: Vec<Mark>,
    utf16_len: usize,
}

impl Paragraph {
    pub fn new(text: String, marks: Vec<Mark>) -> Self {
        debug_assert!(!text.contains('\n'));
        let utf16_len = text.encode_utf16().count();
        Self {
            text,
            marks,
            utf16_len,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// 位置で2つに分ける。境目をまたぐ飾りは外す（本文は残る）。
    fn split(&self, byte: usize) -> (Self, Self) {
        let (mut head, mut tail) = (Vec::new(), Vec::new());
        for mark in &self.marks {
            if mark.range.end <= byte {
                head.push(mark.clone());
            } else if mark.range.start >= byte {
                tail.push(Mark {
                    range: mark.range.start - byte..mark.range.end - byte,
                    kind: mark.kind.clone(),
                });
            }
        }
        (
            Self::new(self.text[..byte].to_owned(), head),
            Self::new(self.text[byte..].to_owned(), tail),
        )
    }

    fn append(&mut self, other: Self) {
        let base = self.text.len();
        self.text.push_str(&other.text);
        self.utf16_len += other.utf16_len;
        self.marks.extend(other.marks.into_iter().map(|mark| Mark {
            range: mark.range.start + base..mark.range.end + base,
            kind: mark.kind,
        }));
    }
}

/// 段落の並び。必ず1段落以上ある。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    paragraphs: Vec<Paragraph>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl Document {
    pub fn new(mut paragraphs: Vec<Paragraph>) -> Self {
        if paragraphs.is_empty() {
            paragraphs.push(Paragraph::default());
        }
        Self { paragraphs }
    }

    pub fn paragraphs(&self) -> &[Paragraph] {
        &self.paragraphs
    }

    pub fn end(&self) -> Pos {
        let last = self.paragraphs.len() - 1;
        Pos::new(last, self.paragraphs[last].text.len())
    }

    /// 範囲を置き換え、置き換えた文字の終わりの位置を返す。
    ///
    /// 飾りの内側だけの書き換えでは傍点を伸び縮みさせ、ルビは外す（読みが合わなくなるため）。
    pub fn replace(&mut self, range: Range<Pos>, text: &str) -> Pos {
        let inner = (range.start.paragraph == range.end.paragraph && !text.contains('\n'))
            .then(|| {
                let marks = &self.paragraphs[range.start.paragraph].marks;
                marks
                    .iter()
                    .find(|mark| {
                        mark.kind == MarkKind::Emphasis
                            && mark.range.start < range.start.byte
                            && range.end.byte < mark.range.end
                    })
                    .cloned()
            })
            .flatten();

        let (mut merged, _) = self.paragraphs[range.start.paragraph].split(range.start.byte);
        let (_, tail) = self.paragraphs[range.end.paragraph].split(range.end.byte);
        let mut lines = text.split('\n');
        merged.append(Paragraph::new(
            lines.next().unwrap_or_default().to_owned(),
            Vec::new(),
        ));
        let mut replaced = vec![merged];
        replaced.extend(lines.map(|line| Paragraph::new(line.to_owned(), Vec::new())));

        let last = replaced.len() - 1;
        let end = Pos::new(range.start.paragraph + last, replaced[last].text.len());
        replaced[last].append(tail);
        if let Some(mut mark) = inner {
            mark.range.end = mark.range.end - (range.end.byte - range.start.byte) + text.len();
            replaced[0].marks.push(mark);
            replaced[0].marks.sort_by_key(|mark| mark.range.start);
        }
        self.paragraphs
            .splice(range.start.paragraph..=range.end.paragraph, replaced);
        end
    }

    pub fn text_in(&self, range: Range<Pos>) -> String {
        let mut out = String::new();
        let paragraphs = &self.paragraphs[range.start.paragraph..=range.end.paragraph];
        for (index, paragraph) in paragraphs.iter().enumerate() {
            let mut inside = 0..paragraph.text.len();
            if index == 0 {
                inside.start = range.start.byte;
            } else {
                out.push('\n');
            }
            if index == paragraphs.len() - 1 {
                inside.end = range.end.byte;
            }
            out.push_str(&paragraph.text[inside]);
        }
        out
    }

    /// 全体の UTF-16 の長さ。段落の切れ目を1と数える。
    pub fn utf16_len(&self) -> usize {
        self.paragraphs
            .iter()
            .map(|p| p.utf16_len + 1)
            .sum::<usize>()
            - 1
    }

    pub fn pos_to_utf16(&self, pos: Pos) -> usize {
        let before: usize = self.paragraphs[..pos.paragraph]
            .iter()
            .map(|p| p.utf16_len + 1)
            .sum();
        let text = &self.paragraphs[pos.paragraph].text;
        before + text[..pos.byte].encode_utf16().count()
    }

    /// 範囲を超えた値は末尾に、文字の途中の値はその文字の先頭に寄せる。
    pub fn pos_from_utf16(&self, mut offset: usize) -> Pos {
        for (index, paragraph) in self.paragraphs.iter().enumerate() {
            if offset <= paragraph.utf16_len {
                let mut units = 0;
                let byte = paragraph
                    .text
                    .char_indices()
                    .find(|(_, ch)| {
                        units += ch.len_utf16();
                        units > offset
                    })
                    .map_or(paragraph.text.len(), |(byte, _)| byte);
                return Pos::new(index, byte);
            }
            offset -= paragraph.utf16_len + 1;
        }
        self.end()
    }
}
