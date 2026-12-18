use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

use jlreq::{Affinity, LayoutError};
use model::{Change, Content, Edit, ParaId, Pos, Version};

use crate::{
    diff::{Side, hunks, shift},
    document::{Document, Paragraph, Shown, shown, utf16_to_byte},
    history::{History, Kind, Restyled, Source, Step, Write, restyle},
    layout::{Goal, Metrics, Span, Typesetter},
    paragraph::ParagraphLayout,
};

/// 場面を離れるときに覚える、書いていた位置。カーソル（選択）と、表示の先頭。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewpoint {
    pub anchor: Pos,
    pub head: Pos,
    /// 表示の先頭の段落と、その段落の頭からの送り
    pub top: (ParaId, f32),
}

/// かなになる前のローマ字として、目当てから除く英字の多さ。ふつうの綴りは3字まで（`kya` など）
pub const ROMAJI_MAX: usize = 3;

/// 半角と全角の英字。
fn is_roman(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '\u{FF21}'..='\u{FF3A}' | '\u{FF41}'..='\u{FF5A}')
}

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
    /// 差し替える前の段落の、組んだ結果。戻すときに使う
    hidden_layouts: Vec<Option<ParagraphLayout>>,
    /// 置き換える範囲の、始めの段落の中の始まり
    start: usize,
    /// 置き換える範囲の、終わりの段落の中の終わり
    end: usize,
    text: String,
    /// 変換を始める前の選択
    anchor: Pos,
    head: Pos,
    /// 確定したのに記録にできず、画面に残した文字か。続けて打った文字で置き換えない
    kept: bool,
}

/// 変換中の範囲から離れた所でしたかったこと。前の変換を確定したあとに行う。
enum Next {
    Compose(String, Option<Range<usize>>),
    Write(String, Kind),
}

/// 今の選択に付いている飾り。道具の見せ方を決めるのに使う。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decorations {
    /// 選んだ文字すべてに傍点が付いているか
    pub emphasis: bool,
    /// 選んだ文字にかかるルビの読み。前から順に並べる
    pub rubies: Vec<String>,
    /// 選んだ文字が1つの段落に収まり、ルビを付けられるか
    pub takes_ruby: bool,
}

/// 見積もった、本文の長さと段落の位置。組んである段落は正しい長さ、ほかは字の数から出した長さを使う。
pub struct Outline {
    /// 段落のはじめの位置。最後に、全体の長さを足してある
    starts: Vec<f32>,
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
    /// 次に行うことと、その範囲。確定したあとの本文の始めからのバイト数
    next: Option<(Range<usize>, Next)>,
    /// 最後に返した書き換えが、変換中の文字を確定するものか
    confirming: bool,
    /// 変換の途中に届いた本文。変換が終わってから取り込む
    pending: Option<Vec<(ParaId, Arc<Content>)>>,
    /// ぶつかって、選ぶのを待っている中身
    others: HashSet<Version>,
    /// まだ取り込んでいない変更の中に、新しくぶつかったものがあるか
    conflicted: bool,
    history: History,
    /// 最後に返した書き換えの出どころ
    source: Source,
    /// 行を移る間だけ覚えておく、行の中の位置
    goal: Option<f32>,
    /// 表示の先頭：段落の番号と、その段落の始めからのずれ
    top: (usize, f32),
}

fn others(body: &[Arc<model::Paragraph>]) -> HashSet<Version> {
    let others = body.iter().flat_map(|paragraph| &paragraph.others);
    others.map(|variant| variant.version).collect()
}

/// 場面を離れるときに持ち出した、元に戻す控え（[`Editor::shelve`]）。
#[derive(Debug)]
pub struct Shelved {
    history: History,
    /// 持ち出したときの本文。戻すとき、同じ本文か確かめる
    document: Document,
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
            next: None,
            confirming: false,
            pending: None,
            others: others(body),
            conflicted: false,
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
        self.open_at(body, None);
    }

    /// 別の本文を開き、カーソルを `at` に置く。`at` の段落が本文に無ければ（`None` も）先頭。
    /// 表示の位置は、見せる側が [`Self::reveal_caret`] で決める。
    pub fn open_at(&mut self, body: &[Arc<model::Paragraph>], at: Option<Pos>) {
        self.document = Document::new(&shown(body));
        let paragraphs = self.document.paragraphs();
        self.layouts = paragraphs.iter().map(|_| None).collect();
        self.composing = None;
        self.next = None;
        self.pending = None;
        self.others = others(body);
        self.conflicted = false;
        self.history = History::default();
        self.top = (0, 0.);
        self.goal = None;
        self.affinity = Affinity::Downstream;
        let start = self.document.start();
        let at = at.filter(|at| self.document.paragraphs().iter().any(|p| p.id() == at.para));
        self.anchor = at.unwrap_or(start);
        self.head = self.anchor;
    }

    /// 場面を離れるとき、元に戻す控えと、そのときの本文を持ち出す。エディタの控えは空になる。
    /// 別の本文を開いたあと、[`Self::resume`] で戻す。控えは保存しない。
    pub fn shelve(&mut self) -> Shelved {
        // 戻ってから続けて打った字を、離れる前の字とまとめて1回で消さない
        self.history.seal();
        Shelved {
            history: std::mem::take(&mut self.history),
            document: self.document.clone(),
        }
    }

    /// 持ち出した控えを戻す。開いている本文が、持ち出したときと同じときだけ戻して真を返す。
    /// 離れている間にほかの端末や別の操作で変わっていたら、控えの位置がずれるので、捨てて偽を返す。
    pub fn resume(&mut self, shelved: Shelved, body: &[Arc<model::Paragraph>]) -> bool {
        let same =
            shelved.document == Document::new(&shown(body)) && shelved.document == self.document;
        if same {
            self.history = shelved.history;
        }
        same
    }

    /// 今の位置。段落が1つも無ければ `None`。
    pub fn viewpoint(&self) -> Option<Viewpoint> {
        let paragraph = self.document.paragraphs().get(self.top.0)?;
        Some(Viewpoint {
            anchor: self.anchor,
            head: self.head,
            top: (paragraph.id(), self.top.1),
        })
    }

    /// 別の本文を開き、覚えていた位置を当てる。段落がもう無ければ先頭、字の位置が段落より長ければ
    /// 段落の終わり（字の途中なら手前の切れ目）にする。
    pub fn open_at_viewpoint(&mut self, body: &[Arc<model::Paragraph>], at: &Viewpoint) {
        self.open_at(body, None);
        let clamp = |editor: &Self, pos: Pos| {
            let found = editor
                .document
                .paragraphs()
                .iter()
                .find(|paragraph| paragraph.id() == pos.para)?;
            let text = found.text();
            let mut byte = pos.byte.min(text.len());
            while !text.is_char_boundary(byte) {
                byte -= 1;
            }
            Some(Pos { byte, ..pos })
        };
        let start = self.document.start();
        let (anchor, head) = (clamp(self, at.anchor), clamp(self, at.head));
        // 片方でも無ければ、選びは作らず、残った側（無ければ先頭）にカーソルだけを置く
        let both = anchor.zip(head);
        let (anchor, head) = both.unwrap_or_else(|| {
            let one = anchor.or(head).unwrap_or(start);
            (one, one)
        });
        (self.anchor, self.head) = (anchor, head);
        let index = self
            .document
            .paragraphs()
            .iter()
            .position(|paragraph| paragraph.id() == at.top.0);
        self.top = index.map_or((0, 0.), |index| (index, at.top.1.max(0.)));
    }

    /// 窓を組んだ回数。測るときに使う。
    pub fn composed(&self) -> usize {
        self.typesetter.composed()
    }

    pub fn metrics(&self) -> Metrics {
        self.typesetter.metrics()
    }

    /// 版面を変える。表示の先頭には、今の先頭の行にある文字を残す。
    pub fn set_metrics(&mut self, metrics: Metrics) -> Result<(), LayoutError> {
        if metrics != self.typesetter.metrics() {
            let first = self.first_shown();
            self.typesetter.set_metrics(metrics)?;
            self.layouts.fill_with(|| None);
            self.goal = None;
            self.top.1 = 0.;
            if let Some((first, _)) = first {
                self.show_first(first, 0.)?;
            }
        }
        Ok(())
    }

    /// 表示の先頭の行のはじめの文字と、行の途中まで送ってある長さ。段落のはじめの行なら `None`。
    fn first_shown(&mut self) -> Option<(Pos, f32)> {
        let (paragraph, offset) = self.top;
        let pitch = self.metrics().line_pitch;
        let line = (offset / pitch + 0.001).floor();
        if line <= 0. {
            return None;
        }
        let layout = self.layout_to(paragraph, Goal::Line(line as usize)).ok()?;
        let byte = layout.hit(line as usize, 0.).0;
        Some((self.document.at(paragraph, byte), offset - line * pitch))
    }

    /// `first` のある行を、表示の先頭にする。
    fn show_first(&mut self, first: Pos, offset: f32) -> Result<(), LayoutError> {
        let (paragraph, byte) = self.document.locate(first);
        let pitch = self.metrics().line_pitch;
        // 行が折り返す所では、`Downstream` だと前の行の終わりになる
        let line = self
            .layout_to(paragraph, Goal::Byte(byte))?
            .caret(byte, Affinity::Upstream)
            .line;
        self.top = (paragraph, line as f32 * pitch + offset);
        Ok(())
    }

    /// 段落を終わりまで組む。
    pub fn layout(&mut self, paragraph: usize) -> Result<&ParagraphLayout, LayoutError> {
        self.layout_to(paragraph, Goal::All)
    }

    /// 段落を `goal` まで組む。長い段落は、必要な所までしか組まない（#61）。
    pub fn layout_to(
        &mut self,
        paragraph: usize,
        goal: Goal,
    ) -> Result<&ParagraphLayout, LayoutError> {
        let layout = match &mut self.layouts[paragraph] {
            Some(layout) => layout,
            empty => {
                let content = Arc::clone(self.document.paragraphs()[paragraph].content());
                empty.insert(self.typesetter.begin(content))
            }
        };
        self.typesetter.lay(layout, goal)?;
        Ok(&*layout)
    }

    /// 段落の、今ある組んだ結果。組んでいなければ `None`。見える所は [`Self::visible`] が組む。
    pub fn laid(&self, paragraph: usize) -> Option<&ParagraphLayout> {
        self.layouts.get(paragraph)?.as_ref()
    }

    /// 組み残しのある、カーソルと表示の先頭の段落を、少しだけ組む。`stop` は組む前に呼び、`true` を
    /// 返したら止める。組み残しがまだあれば `true` を返す。
    ///
    /// 長い段落は、打った所から見える所までだけをその場で組み、残りはここで組む（#61）。
    pub fn lay_rest(&mut self, mut stop: impl FnMut() -> bool) -> Result<bool, LayoutError> {
        let head = self.document.locate(self.head).0;
        for paragraph in [head, self.top.0] {
            while let Some(layout) = self.layouts.get_mut(paragraph).and_then(Option::as_mut) {
                if layout.is_complete() {
                    break;
                }
                if stop() {
                    return Ok(true);
                }
                self.typesetter.lay_chunk(layout)?;
            }
        }
        Ok(self.has_rest())
    }

    /// カーソルと表示の先頭の段落に、組み残しがあるか。
    pub fn has_rest(&self) -> bool {
        let head = self.document.locate(self.head).0;
        [head, self.top.0].iter().any(
            |index| matches!(self.layouts.get(*index), Some(Some(layout)) if !layout.is_complete()),
        )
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
        self.caret_at(self.head, self.affinity)
    }

    /// `pos` の位置にカーソルを置いたときの、カーソルの形。
    pub fn caret_at(&mut self, pos: Pos, affinity: Affinity) -> Result<Span, LayoutError> {
        let (index, byte) = self.document.locate(pos);
        Ok(self
            .layout_to(index, Goal::Byte(byte))?
            .caret(byte, affinity))
    }

    /// 打っている間に、面をどこに合わせるかの目当て。普段はカーソルの位置。
    ///
    /// ローマ字をかなに直している間は、かなになる前の英字（多くて [`ROMAJI_MAX`] 字）を除いた所。
    /// 英字は、かなになると字数が減るうえ、行の終わりでは次の行に出て戻るので、
    /// 目当てにすると面が行き来する。4字以上なら英語を打っているとみなして、カーソルに合わせる。
    pub fn typing_target(&self) -> (Pos, Affinity) {
        let plain = (self.head, self.affinity);
        let (Some(composing), Some(marked)) = (&self.composing, self.marked()) else {
            return plain;
        };
        if self.anchor != self.head || self.head != marked.end {
            return plain;
        }
        let letters = composing.text.chars().rev().take_while(|c| is_roman(*c));
        let (count, bytes) = letters.fold((0, 0), |(n, b), c| (n + 1, b + c.len_utf8()));
        if count == 0 || count > ROMAJI_MAX {
            return plain;
        }
        let end = composing.start + composing.text.len();
        // 英字だけが次の行へ出ても、目当ては元の行の終わりに残す。
        // 行が折り返す所では、`Downstream` が前の行の終わりになる
        (
            self.document.at(composing.index, end - bytes),
            Affinity::Downstream,
        )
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
                let (byte, side) = self.layout_to(head.0, Goal::Line(line))?.hit(line, inline);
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
                let (byte, side) = self
                    .layout_to(paragraph, Goal::Line(line))?
                    .hit(line, inline);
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
            if line + 1
                < self
                    .layout_to(paragraph, Goal::Line(line + 1))?
                    .line_count()
            {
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
            let next = self.layout_to(index, Goal::Byte(byte))?.next_grapheme(byte);
            return Ok((index, next.unwrap_or(length)));
        }
        let more = index + 1 < self.layouts.len();
        Ok(if more { (index + 1, 0) } else { (index, byte) })
    }

    fn previous(&mut self, (index, byte): (usize, usize)) -> Result<(usize, usize), LayoutError> {
        if byte > 0 {
            let previous = self
                .layout_to(index, Goal::Byte(byte - 1))?
                .prev_grapheme(byte);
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
            // 残した文字は、後から始めた変換を取り消しても消さない
            if self.composing.as_ref().is_some_and(|c| !c.kept) {
                self.uncompose(None);
            }
            return None;
        }
        let mut letters = text.chars();
        let single = letters.next().is_some_and(|ch| ch != '\n') && letters.next().is_none();
        let kind = if single && self.composing.is_none() {
            Kind::Typing
        } else {
            Kind::Other
        };
        self.replace(range, text, kind)
    }

    /// 変換中の文字を確定する。
    #[must_use = "記録にしないと、本文に入らない"]
    pub fn unmark(&mut self) -> Option<Edit> {
        let text = self.composing.as_ref()?.text.clone();
        self.insert(self.marked(), &text)
    }

    /// 変換中の文字を置く。`selected` は、置いた文字の中の UTF-16 の範囲。空の文字なら変換を取り消す。
    ///
    /// 本文には入らない。確定すると [`Self::insert`] か [`Self::unmark`] が書き換えを返す。
    ///
    /// 変換中の範囲から離れた所を指されたら、前の変換を確定する書き換えを返し、新しい変換は
    /// [`Self::done`] で始める。
    #[must_use = "記録にしないと、前の変換が本文に入らない"]
    pub fn compose(
        &mut self,
        range: Option<Range<Pos>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) -> Option<Edit> {
        let range = range.map(|range| self.sorted(range));
        if let Some(apart) = self.apart(range.as_ref()) {
            return self.confirm(apart, Next::Compose(text.to_owned(), selected));
        }
        self.start(range, text, selected);
        None
    }

    /// 変換中の文字を確定し、`next` をそのあとに行う。`apart` は、差し替える前の本文の位置。
    fn confirm(&mut self, apart: Range<Pos>, next: Next) -> Option<Edit> {
        // 届いていた変更を取り込むと位置が動くので、選択として動かしてもらう
        let composing = self.composing.as_mut().expect("変換中");
        (composing.anchor, composing.head) = (apart.start, apart.end);
        let text = composing.text.clone();
        let (target, whole, _) = self.take_target(self.marked(), &text);
        let flat = |pos| self.document.flat(pos);
        let (from, to) = (flat(target.start), flat(target.end));
        let after = from + whole.len();
        let range = self.selection();
        let (start, end) = (flat(range.start), flat(range.end));
        // ほかの端末の変更で近くに寄っても、確定する文字を範囲に入れない
        let range = if start >= to {
            start - to + after..end - to + after
        } else if end <= from {
            start..end
        } else {
            after..after
        };
        let edit = self.write(target, whole, Kind::Other);
        self.next = Some((range, next));
        edit.or_else(|| self.follow())
    }

    fn follow(&mut self) -> Option<Edit> {
        let (range, next) = self.next.take()?;
        let at = |flat| self.document.pos_at_flat(flat);
        self.select(at(range.start)..at(range.end));
        match next {
            Next::Compose(text, selected) => {
                self.start(None, &text, selected);
                None
            }
            Next::Write(text, kind) => self.replace(None, &text, kind),
        }
    }

    /// 変換中の範囲から離れた所なら、その範囲を、差し替える前の本文の位置で返す。
    fn apart(&self, range: Option<&Range<Pos>>) -> Option<Range<Pos>> {
        let composing = self.composing.as_ref()?;
        let marked = self.marked()?;
        let at = |pos| self.document.locate(pos);
        let range = match range {
            Some(range) => {
                let before = at(range.end) < at(marked.start);
                let after = at(marked.end) < at(range.start);
                (before || after).then(|| range.clone())?
            }
            None if composing.kept => marked.end..marked.end,
            None => return None,
        };
        Some(self.behind(range.start)..self.behind(range.end))
    }

    fn start(&mut self, range: Option<Range<Pos>>, text: &str, selected: Option<Range<usize>>) {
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
        let (hidden, hidden_layouts) = self.put(first..last + 1, vec![paragraph]);
        self.composing = Some(Composing {
            index: first,
            hidden,
            hidden_layouts,
            start,
            end,
            text: whole,
            anchor: self.anchor,
            head: self.head,
            kept: false,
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
        Ok(self.replace(Some(range), "", kind))
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    // --- 飾り ---

    /// 今の選択に付いている飾り。何も選んでいないときと、変換の途中は、何も付いていないとする。
    pub fn decorations(&mut self) -> Result<Decorations, LayoutError> {
        let selected = self.selected()?;
        let paragraphs = self.document.paragraphs();
        let contents = || {
            let places = selected.iter();
            places.map(|(index, range)| (paragraphs[*index].content(), range))
        };
        let rubies = contents().flat_map(|(content, range)| content.rubies(range));
        Ok(Decorations {
            emphasis: !selected.is_empty()
                && contents().all(|(content, range)| content.is_emphasized(range)),
            rubies: rubies.map(str::to_owned).collect(),
            takes_ruby: selected.len() == 1,
        })
    }

    /// 選んだ文字に傍点を付けるか、外す。選択は変えない。
    ///
    /// 記録にする書き換えを返す。変わる所が無いときと、変換の途中は `None` を返す。
    pub fn emphasize(&mut self, on: bool) -> Result<Option<Edit>, LayoutError> {
        let selected = self.selected()?;
        Ok(self.decorate(selected, |content, range| content.emphasize(range, on)))
    }

    /// 選んだ文字にルビを付けるか、読みを直す。読みが空なら外す。選択は変えない。
    ///
    /// 選んだ文字に一部でもかかるルビは、全体を1つのルビに直すか、全体を外す。段落をまたいで付けることは
    /// できない。記録にする書き換えを返す。変わる所が無いときと、変換の途中は `None` を返す。
    pub fn ruby(&mut self, reading: &str) -> Result<Option<Edit>, LayoutError> {
        let reading = reading.replace(['\n', '\r'], "");
        let reading = reading.trim();
        let selected = self.selected()?;
        if selected.len() > 1 && !reading.is_empty() {
            return Ok(None);
        }
        Ok(self.decorate(selected, |content, range| content.set_ruby(range, reading)))
    }

    /// 選んだ文字の、段落の番号と範囲。1つの字として扱うまとまりの途中なら、境目まで広げる。
    /// 変換の途中は空。
    fn selected(&mut self) -> Result<Vec<(usize, Range<usize>)>, LayoutError> {
        let Range { start, end } = self.selection();
        if start == end || self.composing.is_some() {
            return Ok(Vec::new());
        }
        let ((first, from), (last, to)) = (self.document.locate(start), self.document.locate(end));
        let layout = self.layout_to(first, Goal::Byte(from))?;
        let from = match layout.next_grapheme(from) {
            Some(next) => layout.prev_grapheme(next).unwrap_or(0),
            None => from,
        };
        let layout = self.layout_to(last, Goal::Byte(to.saturating_sub(1)))?;
        let to = match layout.prev_grapheme(to) {
            Some(previous) => layout.next_grapheme(previous).unwrap_or(to),
            None => to,
        };
        let paragraphs = self.document.paragraphs()[first..=last].iter();
        let places = paragraphs.zip(first..).map(|(paragraph, index)| {
            let from = if index == first { from } else { 0 };
            let length = paragraph.text().len();
            (index, from..if index == last { to } else { length })
        });
        Ok(places.filter(|(_, range)| !range.is_empty()).collect())
    }

    fn decorate(
        &mut self,
        places: Vec<(usize, Range<usize>)>,
        change: impl Fn(&mut Content, Range<usize>) -> bool,
    ) -> Option<Edit> {
        let after = places.into_iter().map(|(index, range)| {
            let mut content = (**self.document.paragraphs()[index].content()).clone();
            assert!(change(&mut content, range), "範囲は文字の境目にある");
            (index, content)
        });
        let edit = restyle(&self.document, after.collect())?;
        self.next = None;
        (self.source, self.confirming) = (Source::Write(Kind::Other), false);
        Some(edit)
    }

    // --- 元に戻す ---

    /// 自分の最後の書き換えを戻す。
    #[must_use = "記録にしないと、本文に入らない"]
    pub fn undo(&mut self) -> Option<Edit> {
        if self.composing.is_some() {
            return None;
        }
        (self.source, self.confirming) = (Source::Undo, false);
        self.history.undo(&self.document)
    }

    /// 戻した書き換えを、もう1度行う。
    #[must_use = "記録にしないと、本文に入らない"]
    pub fn redo(&mut self) -> Option<Edit> {
        if self.composing.is_some() {
            return None;
        }
        (self.source, self.confirming) = (Source::Redo, false);
        self.history.redo(&self.document)
    }

    /// 返した書き換えを記録にしたあとに呼ぶ。`end` は書いた文字の終わり、`body` は今の本文。
    ///
    /// 続けて記録にする書き換えがあれば返す。変換中に、離れた所を書き換えたときに起きる。
    /// 記録にできなかったときは、代わりに [`Self::keep`] を呼ぶ。
    #[must_use = "記録にしないと、本文に入らない"]
    pub fn done(&mut self, edit: &Edit, end: Pos, body: &[Arc<model::Paragraph>]) -> Option<Edit> {
        let (first, from) = self.document.locate(edit.start);
        let (last, to) = self.document.locate(edit.end);
        let start = self.document.flat(edit.start);
        let before = self.document.paragraphs()[first..=last].iter();
        let before: Vec<_> = before.map(|p| p.content().clone()).collect();
        let marks_only =
            edit.marks.is_some() && self.document.text_in(edit.start..edit.end) == edit.text;
        if let Some((range, new)) = self.changed(&shown(body)) {
            self.put(range, new);
        }
        if marks_only {
            let mut start = self.document.flat_start(first);
            let mut places = Vec::new();
            for (before, after) in before.iter().zip(&self.document.paragraphs()[first..]) {
                places.extend(Restyled::new(before, after.content(), start));
                start += after.text().len() + 1;
            }
            // 文字は変わらないので、選択とカーソルは動かさない
            self.history.record(Step::Marks(places), self.source);
            return None;
        }
        let kind = match self.source {
            Source::Write(kind) => kind,
            Source::Undo | Source::Redo => Kind::Other,
        };
        debug_assert_eq!(
            self.document.text_in(self.document.pos_at_flat(start)..end),
            edit.text,
            "打った文字は、指した所に入る"
        );
        let write = Write {
            range: start..self.document.flat(end),
            inserted: edit.text.clone(),
            before,
            from,
            to,
            kind,
        };
        self.history.record(Step::Write(write), self.source);
        (self.anchor, self.head) = (end, end);
        self.affinity = Affinity::Upstream;
        self.goal = None;
        self.follow()
    }

    /// 返した書き換えを記録にできなかったときに呼ぶ。本文は書き換える前のまま残る。
    ///
    /// 変換を確定するところだったなら、その文字を変換中として画面に残し、次に確定するときに、もう1度
    /// 記録にする。それまでに打った文字は後ろにつなぐ。要らなければ [`Self::delete`] で消せる。
    pub fn keep(&mut self, edit: &Edit) {
        self.next = None;
        if self.confirming {
            self.start(Some(edit.start..edit.end), &edit.text, None);
            if let Some(composing) = &mut self.composing {
                composing.kept = true;
            }
        }
    }

    /// ほかの端末の変更を取り込む。`body` は今の本文。
    ///
    /// 変わった段落だけを組み直し、カーソルと選択、表示の先頭は同じ文字の所に残す。変換の途中なら、変換が終わるまで
    /// 取っておく。
    pub fn refresh(&mut self, body: &[Arc<model::Paragraph>]) {
        let new = shown(body);
        let others = others(body);
        self.conflicted |= !others.is_subset(&self.others);
        self.others = others;
        if self.composing.is_some() {
            let new = new.into_iter();
            self.pending = Some(new.map(|(id, content)| (id, content.clone())).collect());
        } else {
            self.take_in(&new, None);
        }
    }

    /// 変換中の文字の一部か隣なら、変換中の文字とつないで1つの書き換えにする。離れた所なら、
    /// 変換の確定と別の書き換えにして、間の文字に触らない。
    fn replace(&mut self, range: Option<Range<Pos>>, text: &str, kind: Kind) -> Option<Edit> {
        let range = range.map(|range| self.sorted(range));
        if range.is_some()
            && let Some(apart) = self.apart(range.as_ref())
        {
            return self.confirm(apart, Next::Write(text.to_owned(), kind));
        }
        let (range, text, _) = self.take_target(range, text);
        self.write(range, text, kind)
    }

    fn write(&mut self, range: Range<Pos>, text: String, kind: Kind) -> Option<Edit> {
        let Range { start, end } = range;
        self.next = None;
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

    /// 範囲を、本文にある位置にして、前から後ろへ並べる。
    fn sorted(&self, range: Range<Pos>) -> Range<Pos> {
        let at = |pos| self.document.locate(pos);
        let (start, end) = (at(range.start), at(range.end));
        let (start, end) = (start.min(end), start.max(end));
        self.document.at(start.0, start.1)..self.document.at(end.0, end.1)
    }

    /// 変換中の文字の外の位置を、差し替える前の本文の位置にする。
    fn behind(&self, pos: Pos) -> Pos {
        let (Some(composing), Some(marked)) = (&self.composing, self.marked()) else {
            return pos;
        };
        if pos.para != marked.end.para || pos.byte < marked.end.byte {
            return pos;
        }
        let hidden = composing.hidden.last().expect("1段落以上ある");
        Pos {
            para: hidden.id(),
            byte: pos.byte - marked.end.byte + composing.end,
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
        let range = range.map(|range| self.sorted(range));
        self.confirming = self.composing.is_some();
        let Some(composing) = &self.composing else {
            let range = range.unwrap_or_else(|| self.selection());
            return (range, text.to_owned(), 0);
        };
        let marked = self.marked().expect("変換中");
        let range = range.unwrap_or_else(|| match composing.kept {
            true => marked.end..marked.end,
            false => marked.clone(),
        });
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
        let range = start..self.behind(end);
        let range = self.uncompose(Some(range)).expect("範囲を渡した");
        (range, whole, before.len())
    }

    /// 変換の途中の文字を外し、本文と選択を元に戻す。届いていた変更があれば取り込み、`range` も合わせて動かす。
    fn uncompose(&mut self, range: Option<Range<Pos>>) -> Option<Range<Pos>> {
        let Some(composing) = self.composing.take() else {
            return range;
        };
        let index = composing.index;
        let count = composing.hidden.len();
        self.put(index..index + 1, composing.hidden);
        // 差し替える前の段落は、組んだ結果もそのまま戻す
        let metrics = self.typesetter.metrics();
        let saved = composing.hidden_layouts.into_iter();
        for (layout, slot) in saved.zip(&mut self.layouts[index..index + count]) {
            *slot = layout.filter(|layout| layout.metrics == metrics);
        }
        (self.anchor, self.head) = (composing.anchor, composing.head);
        self.goal = None;
        let Some(body) = self.pending.take() else {
            return range;
        };
        let body: Vec<_> = body.iter().map(|(id, content)| (*id, content)).collect();
        self.take_in(&body, range)
    }

    /// 新しい本文を取り込み、選択と `range` と、元に戻すための位置を動かす。
    ///
    /// `range` があるのは、変換の途中に届いた分を取り込んで、すぐに書き換えるとき。届いた文字はまだ
    /// 画面で見ていないので、書き換える範囲に入ったら、範囲を終わりの所だけにして消さない。
    fn take_in(&mut self, body: &[Shown], range: Option<Range<Pos>>) -> Option<Range<Pos>> {
        let conflicted = std::mem::take(&mut self.conflicted);
        let Some((changed, new)) = self.changed(body) else {
            return range;
        };
        let first = self.first_shown();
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
        let selection = self.selection();
        let text = |range: &Range<Pos>| self.document.text_in(range.clone());
        let seen = range.as_ref().map(|range| [text(&selection), text(range)]);
        let [selection_seen, range_seen] = seen.map_or([None, None], |seen| seen.map(Some));
        let selection = ends(selection);
        let range = range.map(ends);
        let first = first.map(|(pos, offset)| (moved(pos, Side::After), offset));
        self.put(changed, new);
        let place =
            |pos: Result<Pos, usize>| pos.unwrap_or_else(|flat| self.document.pos_at_flat(flat));
        let place = |(start, end), seen: Option<String>| {
            let range = place(start)..place(end);
            // 段落が動かされて、順番が逆になることもある
            let reversed = self.document.locate(range.start) > self.document.locate(range.end);
            let only_seen = |seen: String| {
                let mut seen = seen.chars();
                let text = self.document.text_in(range.clone());
                text.chars().all(|ch| seen.any(|old| old == ch))
            };
            if reversed || !seen.is_none_or(only_seen) {
                range.end..range.end
            } else {
                range
            }
        };
        let Range { start, end } = place(selection, selection_seen);
        let range = range.map(|range| place(range, range_seen));
        let first = first.map(|(pos, offset)| {
            let pos = pos.unwrap_or_else(|flat| self.document.pos_at_flat(flat));
            (pos, offset)
        });
        (self.anchor, self.head) = if reversed { (end, start) } else { (start, end) };
        if !hunks.is_empty() {
            self.goal = None;
            self.history.rebase(&hunks, conflicted);
        }
        if let Some((first, offset)) = first
            && self.show_first(first, offset).is_err()
        {
            self.top.1 = 0.; // 組めない段落は、描くときに知らせる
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
        // 同じ段落の書き換えは、変わった所だけを数え直す
        let olds: HashMap<_, _> = old[range.clone()].iter().map(|p| (p.id(), p)).collect();
        let new = new.iter().map(|(id, content)| match olds.get(id) {
            Some(old) => old.revised(Arc::clone(content)),
            None => Paragraph::new(*id, Arc::clone(content)),
        });
        Some((range, new.collect()))
    }

    /// 段落を差し替え、外した段落と、その組んだ結果を返す。文字と飾りの同じ段落は、組んだ結果を使い回す。
    /// 文字や飾りが変わった段落は、変わった所より前の切れを使い回す（#61）。
    fn put(
        &mut self,
        range: Range<usize>,
        new: Vec<Paragraph>,
    ) -> (Vec<Paragraph>, Vec<Option<ParagraphLayout>>) {
        let count = new.len();
        let layouts = std::iter::repeat_with(|| None).take(count);
        let mut layouts: Vec<_> = self.layouts.splice(range.clone(), layouts).collect();
        let old = self.document.splice(range.clone(), new);
        let new = &self.document.paragraphs()[range.start..range.start + count];
        let places: HashMap<_, _> = new.iter().enumerate().map(|(at, p)| (p.id(), at)).collect();
        let saved = layouts.clone();
        for (paragraph, layout) in old.iter().zip(&mut layouts) {
            if let Some(&at) = places.get(&paragraph.id()) {
                let content = new[at].content();
                self.layouts[range.start + at] =
                    if content.without_anchors() == paragraph.content().without_anchors() {
                        layout.take()
                    } else {
                        let rebased = layout.take();
                        rebased.map(|layout| self.typesetter.rebase(layout, Arc::clone(content)))
                    };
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
        (old, saved)
    }

    // --- 表示の位置 ---

    /// 見えている段落を組み、段落の番号と、表示の先頭からのずれを返す。
    pub fn visible(&mut self, view_extent: f32) -> Result<Vec<(usize, f32)>, LayoutError> {
        let mut out = Vec::new();
        let (mut paragraph, offset) = self.top;
        let mut block = -offset;
        while block < view_extent && paragraph < self.layouts.len() {
            out.push((paragraph, block));
            block += self.extent_through(paragraph, view_extent - block)?;
            paragraph += 1;
        }
        Ok(out)
    }

    /// 段落の長さ。終わりまで組む。
    fn extent(&mut self, paragraph: usize) -> Result<f32, LayoutError> {
        let pitch = self.metrics().line_pitch;
        Ok(self.layout(paragraph)?.line_count() as f32 * pitch)
    }

    /// 段落の長さ。始めから `block` の所まで組み、終わりがその先なら、組み終えるまでは見積もりを返す。
    ///
    /// 見積もりは、組んだ行より短くならないので、`block` より長い段落は必ず `block` より長いと答える。
    fn extent_through(&mut self, paragraph: usize, block: f32) -> Result<f32, LayoutError> {
        let pitch = self.metrics().line_pitch;
        let line = (block.max(0.) / pitch).ceil() as usize;
        Ok(self.layout_to(paragraph, Goal::Line(line))?.line_count() as f32 * pitch)
    }

    /// 面の先頭の位置。段落の番号と、その段落の頭からの送り。
    /// 送っても動かなかった（始めか終わりに着いている）ことを、前後で比べて知るのに使う。
    pub fn scroll_top(&self) -> (usize, f32) {
        self.top
    }

    pub fn scroll_by(&mut self, delta: f32) -> Result<(), LayoutError> {
        let (mut paragraph, mut offset) = (self.top.0, self.top.1 + delta);
        while offset < 0. && paragraph > 0 {
            paragraph -= 1;
            offset += self.extent(paragraph)?;
        }
        let last = self.layouts.len() - 1;
        loop {
            let extent = self.extent_through(paragraph, offset + self.metrics().line_pitch)?;
            if paragraph == last {
                // 終わりは、最後の行の頭まで。その手前なら、そのまま
                offset = offset.min(extent - self.metrics().line_pitch);
                break;
            }
            if offset < extent {
                break;
            }
            offset -= extent;
            paragraph += 1;
        }
        self.top = (paragraph, offset.max(0.));
        Ok(())
    }

    /// 段落ごとの、見積もった長さ。
    fn estimates(&self) -> impl Iterator<Item = f32> {
        let metrics = self.metrics();
        let letters = metrics.line_extent / metrics.font_size;
        let paragraphs = self.document.paragraphs().iter();
        paragraphs
            .zip(&self.layouts)
            .map(move |(paragraph, layout)| {
                let lines = match layout {
                    Some(layout) => layout.line_count() as f32,
                    None => paragraph.estimated_lines(letters),
                };
                lines * metrics.line_pitch
            })
    }

    /// 表示の先頭の位置と、本文全体の長さ。どちらも見積もり。
    pub fn position(&self) -> (f32, f32) {
        let mut total = 0.;
        let mut position = self.top.1;
        for (index, extent) in self.estimates().enumerate() {
            if index < self.top.0 {
                position += extent;
            }
            total += extent;
        }
        (position, total)
    }

    pub fn outline(&self) -> Outline {
        let mut starts = Vec::with_capacity(self.layouts.len() + 1);
        starts.push(0.);
        for extent in self.estimates() {
            starts.push(starts[starts.len() - 1] + extent);
        }
        Outline { starts }
    }

    /// 割合の所へ送る。0 で先頭、1 で末尾の行が面のおわりに来る。
    ///
    /// 同じ `outline` を使う限り、割合を増やせば必ず先へ進む。本文が変わったら作り直す。
    pub fn scroll_to(
        &mut self,
        outline: &Outline,
        fraction: f32,
        view_extent: f32,
    ) -> Result<(), LayoutError> {
        let last = self.layouts.len() - 1;
        let starts = &outline.starts;
        if starts.len() != last + 2 {
            return Ok(());
        }
        if fraction >= 1. {
            self.top = (last, self.extent(last)?);
        } else {
            let target = fraction.max(0.) * (starts[last + 1] - view_extent).max(0.);
            let index = starts.partition_point(|&start| start <= target) - 1;
            let index = index.min(last);
            // 見積もりと組んだ長さが違っても、段落の中の同じくらいの所を見せる
            let within = (target - starts[index]) / (starts[index + 1] - starts[index]);
            // 長い段落は、組み終えるまでは見積もりの長さで測る。見える所は、`visible` が組む
            self.top = (index, within.min(1.) * self.extent_through(index, 0.)?);
        }
        // 末尾より先まで送らない
        let visible = self.visible(view_extent)?;
        let end = match visible.last() {
            Some(&(index, start)) if index == last => {
                start + self.extent_through(last, view_extent - start)?
            }
            Some(_) => return Ok(()),
            None => 0.,
        };
        if end < view_extent {
            self.scroll_by(end - view_extent)?;
        }
        Ok(())
    }

    /// カーソルのある行を、表示の先頭から `block` の所に置く。本文の先頭より前へは送らない。
    pub fn hold_caret(&mut self, block: f32) -> Result<(), LayoutError> {
        self.hold_caret_at(self.head, self.affinity, block)
    }

    /// `pos` にカーソルがあるものとして、その行を、表示の先頭から `block` の所に置く。
    pub fn hold_caret_at(
        &mut self,
        pos: Pos,
        affinity: Affinity,
        block: f32,
    ) -> Result<(), LayoutError> {
        let line = self.caret_at(pos, affinity)?.line as f32;
        self.top = (
            self.document.locate(pos).0,
            line * self.metrics().line_pitch,
        );
        self.scroll_by(-block)
    }

    /// カーソルのある行が見える位置まで動かす。
    pub fn reveal_caret(&mut self, view_extent: f32) -> Result<(), LayoutError> {
        let line = self.caret()?.line;
        self.reveal_line(self.document.locate(self.head).0, line, view_extent)
    }

    /// `pos` にある文字の行が見える位置まで動かす。カーソルは動かさない。
    pub fn reveal(&mut self, pos: Pos, view_extent: f32) -> Result<(), LayoutError> {
        let (paragraph, byte) = self.document.locate(pos);
        // `pos` は文字の前。行が折り返す所では、`Downstream` だと前の行の終わりになる
        let caret = self
            .layout_to(paragraph, Goal::Byte(byte))?
            .caret(byte, Affinity::Upstream);
        self.reveal_line(paragraph, caret.line, view_extent)
    }

    fn reveal_line(
        &mut self,
        paragraph: usize,
        line: usize,
        view_extent: f32,
    ) -> Result<(), LayoutError> {
        let pitch = self.metrics().line_pitch;
        let offset = line as f32 * pitch;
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

    /// 表示の先頭より前の `block`（負の値）なら、前の行を探す。
    pub fn hit(&mut self, block: f32, inline: f32) -> Result<(Pos, Affinity), LayoutError> {
        let pitch = self.metrics().line_pitch;
        let (mut paragraph, offset) = self.top;
        let mut start = -offset;
        while block < start && paragraph > 0 {
            paragraph -= 1;
            start -= self.extent(paragraph)?;
        }
        while paragraph + 1 < self.layouts.len() {
            let extent = self.extent_through(paragraph, block - start + pitch)?;
            if start + extent > block {
                break;
            }
            start += extent;
            paragraph += 1;
        }
        let line = ((block - start) / pitch).floor().max(0.) as usize;
        let (byte, affinity) = self
            .layout_to(paragraph, Goal::Line(line))?
            .hit(line, inline);
        Ok((self.document.at(paragraph, byte), affinity))
    }

    /// カーソルの所の単語を選ぶ。`boundaries` は、その段落の単語の切れ目（バイトの位置）。
    pub fn select_word(&mut self, boundaries: Option<&[usize]>) -> Result<(), LayoutError> {
        let (index, byte) = self.document.locate(self.head);
        // 単語が切れの境目をまたぐことがあるので、次の切れまで組む
        let laid = self.layout_to(index, Goal::Byte(byte))?.laid_bytes();
        let layout = self.layout_to(index, Goal::Byte(laid))?;
        if let Some(word) = layout.word(byte, boundaries) {
            self.select(self.document.at(index, word.start)..self.document.at(index, word.end));
        }
        Ok(())
    }
}
