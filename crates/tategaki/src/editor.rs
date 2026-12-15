use std::{collections::HashMap, ops::Range, sync::Arc};

use jlreq::{Affinity, LayoutError};
use model::{Change, Content, Edit, ParaId, Pos};

use crate::{
    diff::{Side, hunks, shift},
    document::{Document, Paragraph, Shown, shown, utf16_to_byte},
    history::{History, Kind, Source, Step},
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

/// 変換の途中。本文にはまだ入れず、画面に出す段落だけを差し替えておく。
struct Composing {
    /// 差し替えた段落の番号
    index: usize,
    /// 差し替える前の段落
    hidden: Vec<Paragraph>,
    /// 置き換える範囲の、始めの段落の中の始まり
    start: usize,
    /// 置き換える範囲の、終わりの段落の中の終わり
    end: usize,
    text: String,
    /// 変換を始める前の選択
    anchor: Pos,
    head: Pos,
}

/// 本文の写しと、カーソル・選択・変換中の範囲・表示の位置。
pub struct Editor {
    /// 画面に出す本文。変換の途中の文字のほかは、`model` の本文と同じ
    document: Document,
    typesetter: Typesetter,
    /// 段落ごとの組んだ結果。見えたときに組み、書き換えた段落だけ捨てる
    layouts: Vec<Option<ParagraphLayout>>,
    anchor: Pos,
    head: Pos,
    affinity: Affinity,
    composing: Option<Composing>,
    /// 変換の途中に届いた本文。変換が終わってから取り込む
    pending: Option<Vec<(ParaId, Arc<Content>)>>,
    history: History,
    /// 最後に返した書き換えの出どころ
    source: Source,
    /// 行を移る間だけ覚えておく、行の中の位置
    goal: Option<f32>,
    /// 表示の先頭：段落の番号と、その段落の始めからのずれ
    top: (usize, f32),
}

impl Editor {
    pub fn new(body: &[Arc<model::Paragraph>], typesetter: Typesetter) -> Self {
        let document = Document::new(&shown(body));
        let start = document.start();
        Self {
            layouts: document.paragraphs().iter().map(|_| None).collect(),
            document,
            typesetter,
            anchor: start,
            head: start,
            affinity: Affinity::Downstream,
            composing: None,
            pending: None,
            history: History::default(),
            source: Source::Write(Kind::Other),
            goal: None,
            top: (0, 0.),
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// 別の本文を開き、先頭から表示する。変換の途中の文字と、元に戻すための控えは捨てる。
    pub fn open(&mut self, body: &[Arc<model::Paragraph>]) {
        self.document = Document::new(&shown(body));
        let paragraphs = self.document.paragraphs();
        self.layouts = paragraphs.iter().map(|_| None).collect();
        self.composing = None;
        self.pending = None;
        self.history = History::default();
        self.top = (0, 0.);
        self.goal = None;
        self.affinity = Affinity::Downstream;
        self.anchor = self.document.start();
        self.head = self.anchor;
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
                .layout(self.document.paragraphs()[paragraph].content())?;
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

    /// 選択の範囲。本文の順に並べる。
    pub fn selection(&self) -> Range<Pos> {
        if self.selection_reversed() {
            self.head..self.anchor
        } else {
            self.anchor..self.head
        }
    }

    pub fn selection_reversed(&self) -> bool {
        self.document.locate(self.head) < self.document.locate(self.anchor)
    }

    /// 変換中の文字の範囲。
    pub fn marked(&self) -> Option<Range<Pos>> {
        let composing = self.composing.as_ref()?;
        let at = |byte| self.document.at(composing.index, byte);
        Some(at(composing.start)..at(composing.start + composing.text.len()))
    }

    pub fn select(&mut self, range: Range<Pos>) {
        self.goal = None;
        self.set_selection(range.start, range.end, Affinity::Downstream);
    }

    pub fn select_all(&mut self) {
        self.select(self.document.start()..self.document.end());
    }

    pub fn caret(&mut self) -> Result<Span, LayoutError> {
        let ((index, byte), affinity) = (self.document.locate(self.head), self.affinity);
        Ok(self.layout(index)?.caret(byte, affinity))
    }

    fn set_selection(&mut self, anchor: Pos, head: Pos, affinity: Affinity) {
        let place = |pos| {
            let (index, byte) = self.document.locate(pos);
            self.document.at(index, byte)
        };
        let (anchor, head) = (place(anchor), place(head));
        if (anchor, head) != (self.anchor, self.head) {
            self.history.seal();
        }
        (self.anchor, self.head, self.affinity) = (anchor, head, affinity);
    }

    fn place(&mut self, pos: Pos, affinity: Affinity, extend: bool) {
        let anchor = if extend { self.anchor } else { pos };
        self.set_selection(anchor, pos, affinity);
    }

    pub fn move_by(&mut self, movement: Movement, extend: bool) -> Result<(), LayoutError> {
        let goal = self.goal.take();
        let selection = self.selection();
        if !extend && selection.start != selection.end {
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
        let head = self.document.locate(self.head);
        let mut affinity = Affinity::Downstream;
        let (index, byte) = match movement {
            Movement::NextCharacter => self.next(head)?,
            Movement::PreviousCharacter => self.previous(head)?,
            Movement::DocumentStart => (0, 0),
            Movement::DocumentEnd => self.document.locate(self.document.end()),
            Movement::LineStart | Movement::LineEnd => {
                let line = self.caret()?.line;
                let inline = if movement == Movement::LineStart {
                    0.
                } else {
                    f32::from(u16::MAX)
                };
                let (byte, side) = self.layout(head.0)?.hit(line, inline);
                affinity = side;
                (head.0, byte)
            }
            Movement::NextLine | Movement::PreviousLine => {
                let caret = self.caret()?;
                let inline = goal.unwrap_or(caret.start);
                self.goal = Some(inline);
                let Some((paragraph, line)) = self.neighbor_line(head.0, caret.line, movement)?
                else {
                    return Ok(());
                };
                let (byte, side) = self.layout(paragraph)?.hit(line, inline);
                affinity = side;
                (paragraph, byte)
            }
        };
        self.place(self.document.at(index, byte), affinity, extend);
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

    fn next(&mut self, (index, byte): (usize, usize)) -> Result<(usize, usize), LayoutError> {
        let length = self.document.paragraphs()[index].text().len();
        if byte < length {
            let next = self.layout(index)?.next_grapheme(byte);
            return Ok((index, next.unwrap_or(length)));
        }
        let more = index + 1 < self.layouts.len();
        Ok(if more { (index + 1, 0) } else { (index, byte) })
    }

    fn previous(&mut self, (index, byte): (usize, usize)) -> Result<(usize, usize), LayoutError> {
        if byte > 0 {
            let previous = self.layout(index)?.prev_grapheme(byte);
            return Ok((index, previous.unwrap_or(0)));
        }
        Ok(if index > 0 {
            let length = self.document.paragraphs()[index - 1].text().len();
            (index - 1, length)
        } else {
            (index, byte)
        })
    }

    // --- 書き換え ---

    /// 範囲を置き換える。範囲を省くと、変換中の範囲か選択を使う。変換の確定にも使う。
    ///
    /// 記録にする書き換えを返す。何も変わらなければ `None` を返す。範囲を省いて空の文字を渡すと、
    /// 変換を取り消す。
    #[must_use = "記録にしないと、本文に入らない"]
    pub fn insert(&mut self, range: Option<Range<Pos>>, text: &str) -> Option<Edit> {
        if range.is_none() && text.is_empty() {
            self.uncompose(None);
            return None;
        }
        let mut letters = text.chars();
        let single = letters.next().is_some_and(|ch| ch != '\n') && letters.next().is_none();
        let kind = if single && self.composing.is_none() {
            Kind::Typing
        } else {
            Kind::Other
        };
        let (range, text, _) = self.take_target(range, text);
        self.write(range, text, kind)
    }

    /// 変換中の文字を確定する。
    #[must_use = "記録にしないと、本文に入らない"]
    pub fn unmark(&mut self) -> Option<Edit> {
        let text = self.composing.as_ref()?.text.clone();
        self.insert(None, &text)
    }

    /// 変換中の文字を置く。`selected` は、置いた文字の中の UTF-16 の範囲。空の文字なら変換を取り消す。
    ///
    /// 本文には入らない。確定すると [`Self::insert`] か [`Self::unmark`] が書き換えを返す。
    pub fn compose(
        &mut self,
        range: Option<Range<Pos>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) {
        let text = text.replace(['\n', '\r'], "");
        // 変換中の文字は1段落に収める。ほかの段落まで指されたら、変換中の段落の分だけにする
        let range = range.map(|range| match &self.composing {
            Some(composing) => {
                let first = self.document.at(composing.index, 0);
                let last = self.document.at(composing.index, usize::MAX);
                self.within(range.start, first, last)..self.within(range.end, first, last)
            }
            None => range,
        });
        let (range, whole, offset) = self.take_target(range, &text);
        if whole.is_empty() {
            return;
        }
        let (first, start) = self.document.locate(range.start);
        let (last, end) = self.document.locate(range.end);
        let paragraphs = self.document.paragraphs();
        // 段落をまたぐときの飾りの扱いも、確定したときと同じにする
        let mut content = (**paragraphs[first].content()).clone();
        let splice = |content: &mut Content, at, end, insert: &str| {
            let change = Change::Splice {
                at,
                delete: end - at,
                insert: insert.to_owned(),
            };
            assert!(content.change(&change), "範囲は文字の境目にある");
        };
        if first == last {
            splice(&mut content, start, end, &whole);
        } else {
            let length = content.text.len();
            splice(&mut content, start, length, &whole);
            let mut tail = (**paragraphs[last].content()).clone();
            splice(&mut tail, 0, end, "");
            content = content.join(&tail);
        }
        let paragraph = Paragraph::new(range.start.para, Arc::new(content));
        let hidden = self.put(first..last + 1, vec![paragraph]);
        self.composing = Some(Composing {
            index: first,
            hidden,
            start,
            end,
            text: whole,
            anchor: self.anchor,
            head: self.head,
        });
        let at = |units: Option<usize>| {
            let byte = units.map_or(text.len(), |units| utf16_to_byte(&text, units));
            self.document.at(first, start + offset + byte)
        };
        let selected = selected.map_or((None, None), |range| (Some(range.start), Some(range.end)));
        (self.anchor, self.head) = (at(selected.0), at(selected.1));
        self.affinity = Affinity::Upstream;
        self.goal = None;
    }

    /// 選択を消す。選択が無ければ、カーソルの前か後ろの1文字を消す。
    pub fn delete(&mut self, forward: bool) -> Result<Option<Edit>, LayoutError> {
        let mut range = self.selection();
        let mut kind = Kind::Other;
        if range.start == range.end {
            let from = self.document.locate(range.start);
            let to = if forward {
                self.next(from)?
            } else {
                self.previous(from)?
            };
            let to = self.document.at(to.0, to.1);
            // 段落をつなぐときは、前後とまとめない
            if to.para == range.start.para && self.composing.is_none() {
                kind = if forward {
                    Kind::Delete
                } else {
                    Kind::Backspace
                };
            }
            range = if forward {
                range.start..to
            } else {
                to..range.start
            };
        }
        let (range, text, _) = self.take_target(Some(range), "");
        Ok(self.write(range, text, kind))
    }

    /// 自分の最後の書き換えを戻す。
    #[must_use = "記録にしないと、本文に入らない"]
    pub fn undo(&mut self) -> Option<Edit> {
        if self.composing.is_some() {
            return None;
        }
        self.source = Source::Undo;
        self.history.undo(&self.document)
    }

    /// 戻した書き換えを、もう1度行う。
    #[must_use = "記録にしないと、本文に入らない"]
    pub fn redo(&mut self) -> Option<Edit> {
        if self.composing.is_some() {
            return None;
        }
        self.source = Source::Redo;
        self.history.redo(&self.document)
    }

    /// 返した書き換えを記録にしたあとに呼ぶ。`end` は書いた文字の終わり、`body` は今の本文。
    ///
    /// 記録にできなかったときは呼ばない。本文は書き換える前のまま残る。
    pub fn done(&mut self, edit: &Edit, end: Pos, body: &[Arc<model::Paragraph>]) {
        let (first, from) = self.document.locate(edit.start);
        let (last, to) = self.document.locate(edit.end);
        let start = self.document.flat(edit.start);
        let before = self.document.paragraphs()[first..=last].iter();
        let before = before.map(|p| p.content().clone()).collect();
        if let Some((range, new)) = self.changed(&shown(body)) {
            self.put(range, new);
        }
        let kind = match self.source {
            Source::Write(kind) => kind,
            Source::Undo | Source::Redo => Kind::Other,
        };
        let step = Step {
            range: start..self.document.flat(end),
            before,
            from,
            to,
            kind,
        };
        self.history.record(step, self.source);
        (self.anchor, self.head) = (end, end);
        self.affinity = Affinity::Upstream;
        self.goal = None;
    }

    /// ほかの端末の変更を取り込む。`body` は今の本文。
    ///
    /// 変わった段落だけを組み直し、カーソルと選択は同じ文字の所に残す。変換の途中なら、変換が終わるまで
    /// 取っておく。
    pub fn refresh(&mut self, body: &[Arc<model::Paragraph>]) {
        let new = shown(body);
        if self.composing.is_some() {
            let new = new.into_iter();
            self.pending = Some(new.map(|(id, content)| (id, content.clone())).collect());
        } else {
            self.take_in(&new, None);
        }
    }

    fn write(&mut self, range: Range<Pos>, text: String, kind: Kind) -> Option<Edit> {
        let Range { start, end } = range;
        if self.document.text_in(start..end) == text {
            self.place(end, Affinity::Upstream, false);
            return None;
        }
        // 記録にできなかったときは、置き換えるはずだった所を選んでおく
        (self.anchor, self.head) = (start, end);
        self.source = Source::Write(kind);
        Some(Edit {
            start,
            end,
            text,
            marks: None,
        })
    }

    /// 位置を `first` から `last` までに収める。
    fn within(&self, pos: Pos, first: Pos, last: Pos) -> Pos {
        let at = |pos| self.document.locate(pos);
        if at(pos) < at(first) {
            first
        } else if at(last) < at(pos) {
            last
        } else {
            pos
        }
    }

    /// 変換を終え、置き換える本文の範囲と文字を決める。範囲を省くと、変換中の範囲か選択を使う。
    /// 最後の値は、決めた文字の中で `text` が始まる位置。
    ///
    /// 変換中の文字の一部や外を指されたら、変換中の文字とつないで1つにする。
    fn take_target(
        &mut self,
        range: Option<Range<Pos>>,
        text: &str,
    ) -> (Range<Pos>, String, usize) {
        let range = range.map(|range| {
            let (start, end) = (
                self.document.locate(range.start),
                self.document.locate(range.end),
            );
            let (start, end) = (start.min(end), start.max(end));
            self.document.at(start.0, start.1)..self.document.at(end.0, end.1)
        });
        let Some(composing) = &self.composing else {
            let range = range.unwrap_or_else(|| self.selection());
            return (range, text.to_owned(), 0);
        };
        let marked = self.marked().expect("変換中");
        let range = range.unwrap_or_else(|| marked.clone());
        let at = |pos| self.document.locate(pos);
        let start = if at(range.start) < at(marked.start) {
            range.start
        } else {
            marked.start
        };
        let end = if at(range.end) > at(marked.end) {
            range.end
        } else {
            marked.end
        };
        let before = self.document.text_in(start..range.start);
        let after = self.document.text_in(range.end..end);
        let whole = before.clone() + text + &after;
        // 画面の位置を、差し替える前の本文の位置にする
        let hidden = composing.hidden.last().expect("1段落以上ある");
        let end = if end.para == marked.end.para {
            Pos {
                para: hidden.id(),
                byte: end.byte - marked.end.byte + composing.end,
            }
        } else {
            end
        };
        let range = self.uncompose(Some(start..end)).expect("範囲を渡した");
        (range, whole, before.len())
    }

    /// 変換の途中の文字を外し、本文と選択を元に戻す。届いていた変更があれば取り込み、`range` も合わせて動かす。
    fn uncompose(&mut self, range: Option<Range<Pos>>) -> Option<Range<Pos>> {
        let Some(composing) = self.composing.take() else {
            return range;
        };
        let index = composing.index;
        self.put(index..index + 1, composing.hidden);
        (self.anchor, self.head) = (composing.anchor, composing.head);
        self.goal = None;
        let Some(body) = self.pending.take() else {
            return range;
        };
        let body: Vec<_> = body.iter().map(|(id, content)| (*id, content)).collect();
        self.take_in(&body, range)
    }

    /// 新しい本文を取り込み、選択と `range` と、元に戻すための位置を動かす。
    fn take_in(&mut self, body: &[Shown], range: Option<Range<Pos>>) -> Option<Range<Pos>> {
        let Some((changed, new)) = self.changed(body) else {
            return range;
        };
        let hunks = hunks(&self.document, changed.start, changed.len(), &new);
        // 段落が残り、文字も変わっていなければ、同じ所に残る
        let stays = |pos: Pos, side| {
            let index = self.document.index(pos.para)?;
            if !changed.contains(&index) {
                return Some(pos);
            }
            let same = new.iter().find(|p| p.id() == pos.para)?;
            let head = pos.byte == 0 && side == Side::Before;
            let unchanged = same.text() == self.document.paragraphs()[index].text();
            (head || unchanged).then_some(pos)
        };
        let moved = |pos, side| {
            stays(pos, side).ok_or_else(|| shift(&hunks, self.document.flat(pos), side))
        };
        // 範囲の端にちょうど入った文字は、範囲に含めない
        let ends = |range: Range<Pos>| {
            let side = if range.start == range.end {
                Side::Before
            } else {
                Side::After
            };
            (moved(range.start, side), moved(range.end, Side::Before))
        };
        let reversed = self.selection_reversed();
        let selection = ends(self.selection());
        let range = range.map(ends);
        self.put(changed, new);
        let place =
            |pos: Result<Pos, usize>| pos.unwrap_or_else(|flat| self.document.pos_at_flat(flat));
        let (start, end) = (place(selection.0), place(selection.1));
        let range = range.map(|(start, end)| {
            let (start, end) = (place(start), place(end));
            // 段落が動かされて順番が逆になったら、間にある文字を消さないように、終わりの所だけにする
            let reversed = self.document.locate(start) > self.document.locate(end);
            if reversed { end..end } else { start..end }
        });
        (self.anchor, self.head) = if reversed { (end, start) } else { (start, end) };
        if !hunks.is_empty() {
            self.goal = None;
            self.history.rebase(&hunks);
        }
        range
    }

    /// 今の本文と違う段落の範囲と、そこに入る段落。
    fn changed(&self, body: &[Shown]) -> Option<(Range<usize>, Vec<Paragraph>)> {
        let old = self.document.paragraphs();
        let same = |(a, b): &(&Paragraph, &Shown)| a.is(b);
        let first = old.iter().zip(body).take_while(same).count();
        let rest = old[first..].iter().rev().zip(body[first..].iter().rev());
        let last = rest.take_while(same).count();
        let range = first..old.len() - last;
        let new = &body[first..body.len() - last];
        if range.is_empty() && new.is_empty() {
            return None;
        }
        let new = new
            .iter()
            .map(|(id, content)| Paragraph::new(*id, (*content).clone()));
        Some((range, new.collect()))
    }

    /// 段落を差し替え、外した段落を返す。文字と飾りの同じ段落は、組んだ結果を使い回す。
    fn put(&mut self, range: Range<usize>, new: Vec<Paragraph>) -> Vec<Paragraph> {
        let count = new.len();
        let layouts = std::iter::repeat_with(|| None).take(count);
        let mut layouts: Vec<_> = self.layouts.splice(range.clone(), layouts).collect();
        let old = self.document.splice(range.clone(), new);
        let new = &self.document.paragraphs()[range.start..range.start + count];
        let places: HashMap<_, _> = new.iter().enumerate().map(|(at, p)| (p.id(), at)).collect();
        for (paragraph, layout) in old.iter().zip(&mut layouts) {
            if let Some(&at) = places.get(&paragraph.id())
                && new[at].content().without_anchors() == paragraph.content().without_anchors()
            {
                self.layouts[range.start + at] = layout.take();
            }
        }
        let top = self.top.0;
        if top >= range.end {
            self.top.0 = top - range.len() + count;
        } else if top >= range.start {
            let at = places.get(&old[top - range.start].id());
            self.top = match at {
                Some(at) => (range.start + at, self.top.1),
                None => (range.start.min(self.layouts.len() - 1), 0.),
            };
        }
        old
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
        let paragraph = self.document.locate(self.head).0;
        let offset = caret.line as f32 * pitch;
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
        Ok((self.document.at(paragraph, byte), affinity))
    }

    pub fn select_word(&mut self) -> Result<(), LayoutError> {
        let (index, byte) = self.document.locate(self.head);
        if let Some(word) = self.layout(index)?.word(byte) {
            self.select(self.document.at(index, word.start)..self.document.at(index, word.end));
        }
        Ok(())
    }
}
