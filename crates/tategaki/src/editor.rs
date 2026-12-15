use std::ops::Range;

use jlreq::{Affinity, LayoutError};

use crate::{
    document::{Document, Pos},
    layout::{Metrics, ParagraphLayout, Span, Typesetter},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Movement {
    NextCharacter,
    PreviousCharacter,
    NextLine,
    PreviousLine,
    LineStart,
    LineEnd,
    DocumentStart,
    DocumentEnd,
}

/// 本文と、カーソル・選択・変換中の範囲・表示の位置。
pub struct Editor {
    document: Document,
    typesetter: Typesetter,
    /// 段落ごとの組んだ結果。見えたときに組み、書き換えた段落だけ捨てる
    layouts: Vec<Option<ParagraphLayout>>,
    anchor: Pos,
    head: Pos,
    affinity: Affinity,
    marked: Option<Range<Pos>>,
    /// 行を移る間だけ覚えておく、行の中の位置
    goal: Option<f32>,
    /// 表示の先頭：段落の番号と、その段落の始めからのずれ
    top: (usize, f32),
}

impl Editor {
    pub fn new(document: Document, typesetter: Typesetter) -> Self {
        let count = document.paragraphs().len();
        Self {
            document,
            typesetter,
            layouts: std::iter::repeat_with(|| None).take(count).collect(),
            anchor: Pos::default(),
            head: Pos::default(),
            affinity: Affinity::Downstream,
            marked: None,
            goal: None,
            top: (0, 0.),
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// 本文をまるごと入れ替え、先頭から表示する。
    pub fn replace_document(&mut self, document: Document) {
        self.layouts.clear();
        self.layouts
            .resize_with(document.paragraphs().len(), || None);
        self.document = document;
        self.marked = None;
        self.top = (0, 0.);
        self.select(Pos::default()..Pos::default());
    }

    pub fn metrics(&self) -> Metrics {
        self.typesetter.metrics()
    }

    /// 版面を変える。見ている段落は保つ。
    pub fn set_metrics(&mut self, metrics: Metrics) -> Result<(), LayoutError> {
        if metrics != self.typesetter.metrics() {
            self.typesetter.set_metrics(metrics)?;
            self.layouts.fill_with(|| None);
            self.top.1 = 0.;
            self.goal = None;
        }
        Ok(())
    }

    pub fn layout(&mut self, paragraph: usize) -> Result<&ParagraphLayout, LayoutError> {
        if self.layouts[paragraph].is_none() {
            let layout = self
                .typesetter
                .layout(&self.document.paragraphs()[paragraph])?;
            self.layouts[paragraph] = Some(layout);
        }
        Ok(self.layouts[paragraph]
            .as_ref()
            .expect("直前で組んだ段落がある"))
    }

    // --- カーソルと選択 ---

    pub fn head(&self) -> Pos {
        self.head
    }

    pub fn selection(&self) -> Range<Pos> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn selection_reversed(&self) -> bool {
        self.head < self.anchor
    }

    pub fn marked(&self) -> Option<Range<Pos>> {
        self.marked.clone()
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    pub fn select(&mut self, range: Range<Pos>) {
        self.anchor = range.start;
        self.head = range.end;
        self.affinity = Affinity::Downstream;
        self.goal = None;
    }

    pub fn select_all(&mut self) {
        self.select(Pos::default()..self.document.end());
    }

    pub fn caret(&mut self) -> Result<Span, LayoutError> {
        let (head, affinity) = (self.head, self.affinity);
        Ok(self.layout(head.paragraph)?.caret(head.byte, affinity))
    }

    fn place(&mut self, pos: Pos, affinity: Affinity, extend: bool) {
        self.head = pos;
        self.affinity = affinity;
        if !extend {
            self.anchor = pos;
        }
    }

    pub fn move_by(&mut self, movement: Movement, extend: bool) -> Result<(), LayoutError> {
        let goal = self.goal.take();
        let selection = self.selection();
        if !extend && !selection.is_empty() {
            match movement {
                Movement::NextCharacter => {
                    self.place(selection.end, Affinity::Downstream, false);
                    return Ok(());
                }
                Movement::PreviousCharacter => {
                    self.place(selection.start, Affinity::Downstream, false);
                    return Ok(());
                }
                _ => {}
            }
        }
        let head = self.head;
        let mut affinity = Affinity::Downstream;
        let target = match movement {
            Movement::NextCharacter => self.next(head)?,
            Movement::PreviousCharacter => self.previous(head)?,
            Movement::DocumentStart => Pos::default(),
            Movement::DocumentEnd => self.document.end(),
            Movement::LineStart | Movement::LineEnd => {
                let line = self.caret()?.line;
                let inline = if movement == Movement::LineStart {
                    0.
                } else {
                    f32::from(u16::MAX)
                };
                let (byte, side) = self.layout(head.paragraph)?.hit(line, inline);
                affinity = side;
                Pos::new(head.paragraph, byte)
            }
            Movement::NextLine | Movement::PreviousLine => {
                let caret = self.caret()?;
                let inline = goal.unwrap_or(caret.start);
                self.goal = Some(inline);
                let Some((paragraph, line)) =
                    self.neighbor_line(head.paragraph, caret.line, movement)?
                else {
                    return Ok(());
                };
                let (byte, side) = self.layout(paragraph)?.hit(line, inline);
                affinity = side;
                Pos::new(paragraph, byte)
            }
        };
        self.place(target, affinity, extend);
        Ok(())
    }

    fn neighbor_line(
        &mut self,
        paragraph: usize,
        line: usize,
        movement: Movement,
    ) -> Result<Option<(usize, usize)>, LayoutError> {
        if movement == Movement::NextLine {
            if line + 1 < self.layout(paragraph)?.line_count() {
                return Ok(Some((paragraph, line + 1)));
            }
            return Ok((paragraph + 1 < self.layouts.len()).then_some((paragraph + 1, 0)));
        }
        if line > 0 {
            return Ok(Some((paragraph, line - 1)));
        }
        if paragraph == 0 {
            return Ok(None);
        }
        Ok(Some((
            paragraph - 1,
            self.layout(paragraph - 1)?.line_count() - 1,
        )))
    }

    fn next(&mut self, pos: Pos) -> Result<Pos, LayoutError> {
        let length = self.document.paragraphs()[pos.paragraph].text().len();
        if pos.byte < length {
            let byte = self.layout(pos.paragraph)?.next_grapheme(pos.byte);
            return Ok(Pos::new(pos.paragraph, byte.unwrap_or(length)));
        }
        Ok(if pos.paragraph + 1 < self.layouts.len() {
            Pos::new(pos.paragraph + 1, 0)
        } else {
            pos
        })
    }

    fn previous(&mut self, pos: Pos) -> Result<Pos, LayoutError> {
        if pos.byte > 0 {
            let byte = self.layout(pos.paragraph)?.prev_grapheme(pos.byte);
            return Ok(Pos::new(pos.paragraph, byte.unwrap_or(0)));
        }
        Ok(if pos.paragraph > 0 {
            let length = self.document.paragraphs()[pos.paragraph - 1].text().len();
            Pos::new(pos.paragraph - 1, length)
        } else {
            pos
        })
    }

    // --- 書き換え ---

    /// 範囲を置き換え、カーソルを置いた文字の後ろへ移す。範囲を省くと、変換中の範囲か選択を使う。
    pub fn insert(&mut self, range: Option<Range<Pos>>, text: &str) {
        let range = self.target(range);
        let end = self.replace(range, text);
        self.marked = None;
        self.select(end..end);
        self.affinity = Affinity::Upstream;
    }

    /// 変換中の文字を置く。`selected` は、置いた文字の中の UTF-16 の範囲。
    pub fn compose(
        &mut self,
        range: Option<Range<Pos>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) {
        let range = self.target(range);
        let start = range.start;
        let end = self.replace(range, text);
        self.marked = (!text.is_empty()).then_some(start..end);
        let selection = selected.map_or(end..end, |selected| {
            let base = self.document.pos_to_utf16(start);
            let limit = text.encode_utf16().count();
            let at = |offset: usize| self.document.pos_from_utf16(base + offset.min(limit));
            at(selected.start)..at(selected.end)
        });
        self.select(selection);
        self.affinity = Affinity::Upstream;
    }

    pub fn delete(&mut self, forward: bool) -> Result<(), LayoutError> {
        let mut range = self.selection();
        if range.is_empty() {
            range = if forward {
                range.start..self.next(range.start)?
            } else {
                self.previous(range.start)?..range.start
            };
        }
        self.insert(Some(range), "");
        Ok(())
    }

    fn target(&self, range: Option<Range<Pos>>) -> Range<Pos> {
        range
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection())
    }

    fn replace(&mut self, range: Range<Pos>, text: &str) -> Pos {
        let end = self.document.replace(range.clone(), text);
        self.layouts.splice(
            range.start.paragraph..=range.end.paragraph,
            std::iter::repeat_with(|| None).take(end.paragraph - range.start.paragraph + 1),
        );
        let last = self.layouts.len() - 1;
        if self.top.0 > last {
            self.top = (last, 0.);
        }
        end
    }

    // --- 表示の位置 ---

    /// 見えている段落を組み、段落の番号と、表示の先頭からのずれを返す。
    pub fn visible(&mut self, view_extent: f32) -> Result<Vec<(usize, f32)>, LayoutError> {
        let mut out = Vec::new();
        let (mut paragraph, offset) = self.top;
        let mut block = -offset;
        while block < view_extent && paragraph < self.layouts.len() {
            out.push((paragraph, block));
            block += self.extent(paragraph)?;
            paragraph += 1;
        }
        Ok(out)
    }

    fn extent(&mut self, paragraph: usize) -> Result<f32, LayoutError> {
        let pitch = self.metrics().line_pitch;
        Ok(self.layout(paragraph)?.line_count() as f32 * pitch)
    }

    pub fn scroll_by(&mut self, delta: f32) -> Result<(), LayoutError> {
        let (mut paragraph, mut offset) = (self.top.0, self.top.1 + delta);
        while offset < 0. && paragraph > 0 {
            paragraph -= 1;
            offset += self.extent(paragraph)?;
        }
        let last = self.layouts.len() - 1;
        loop {
            let extent = self.extent(paragraph)?;
            if offset < extent {
                break;
            }
            if paragraph == last {
                offset = extent - self.metrics().line_pitch;
                break;
            }
            offset -= extent;
            paragraph += 1;
        }
        self.top = (paragraph, offset.max(0.));
        Ok(())
    }

    /// 割合（0〜1）の段落へ飛ぶ。
    pub fn scroll_to_fraction(&mut self, fraction: f32) {
        let last = self.layouts.len() - 1;
        self.top = ((fraction.clamp(0., 1.) * last as f32).round() as usize, 0.);
    }

    /// カーソルのある行が見える位置まで動かす。
    pub fn reveal_caret(&mut self, view_extent: f32) -> Result<(), LayoutError> {
        let pitch = self.metrics().line_pitch;
        let caret = self.caret()?;
        let (paragraph, offset) = (self.head.paragraph, caret.line as f32 * pitch);
        if (paragraph, offset) < (self.top.0, self.top.1) {
            self.top = (paragraph, offset);
            return Ok(());
        }
        let visible = self.visible(view_extent)?;
        let shown = visible.iter().find(|(index, _)| *index == paragraph);
        match shown {
            Some((_, block)) if block + offset + pitch <= view_extent => Ok(()),
            _ => {
                self.top = (paragraph, offset);
                self.scroll_by(pitch - view_extent.max(pitch))
            }
        }
    }

    /// 表示の先頭からの `block` と、行の中の位置から、本文の位置を探す。
    pub fn click(&mut self, block: f32, inline: f32, extend: bool) -> Result<(), LayoutError> {
        let (pos, affinity) = self.hit(block, inline)?;
        self.goal = None;
        self.place(pos, affinity, extend);
        Ok(())
    }

    pub fn hit(&mut self, block: f32, inline: f32) -> Result<(Pos, Affinity), LayoutError> {
        let pitch = self.metrics().line_pitch;
        let (paragraph, start) = self
            .visible(block.max(0.) + 1.)?
            .into_iter()
            .rfind(|(_, start)| *start <= block.max(0.))
            .unwrap_or((self.top.0, -self.top.1));
        let line = ((block - start) / pitch).floor().max(0.) as usize;
        let (byte, affinity) = self.layout(paragraph)?.hit(line, inline);
        Ok((Pos::new(paragraph, byte), affinity))
    }

    pub fn select_word(&mut self) -> Result<(), LayoutError> {
        let head = self.head;
        if let Some(word) = self.layout(head.paragraph)?.word(head.byte) {
            self.select(Pos::new(head.paragraph, word.start)..Pos::new(head.paragraph, word.end));
        }
        Ok(())
    }
}
