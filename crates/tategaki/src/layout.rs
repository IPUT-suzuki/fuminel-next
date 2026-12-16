use std::{collections::HashMap, ops::Range};

use icu_segmenter::GraphemeClusterSegmenter;
use jlreq::{
    Affinity, Alignment, DocumentBuilder, FontLibrary, GlyphTransform, LayoutEngine, LayoutError,
    LayoutOptions, MetricsFrame, OpenTypeFeature, OpenTypeTag, Point, ResourceLimits, SpanStyle,
    Style, TextLayout, WritingMode,
    style::{HangingPunctuation, PunctuationSpacing},
};
use model::{Content, MarkKind};

/// 版面の寸法（ピクセル）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub font_size: f32,
    /// 行から行への送り
    pub line_pitch: f32,
    /// 1行の長さ
    pub line_extent: f32,
    pub vertical: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphKind {
    Upright,
    /// 縦書きの中で時計回りに90度回す
    Rotated,
}

/// 描く1文字。`inline`・`block` は段落の始めからの、字形の原点（ベースラインの左端）の位置。
///
/// `block` は縦書きでは行の右端から左へ、横書きでは行の上端から下へ測る。
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub id: u32,
    pub inline: f32,
    pub block: f32,
    pub size: f32,
    pub kind: GlyphKind,
}

/// 1行の中の区間。カーソルでは `start == end`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub line: usize,
    pub start: f32,
    pub end: f32,
}

pub struct ParagraphLayout {
    glyphs: Vec<Glyph>,
    lines: usize,
    /// 空の段落では `None`
    text: Option<TextLayout>,
    metrics: Metrics,
}

impl ParagraphLayout {
    pub fn glyphs(&self) -> &[Glyph] {
        &self.glyphs
    }

    pub fn line_count(&self) -> usize {
        self.lines
    }

    /// 行の番号と、行の中の位置。`Upstream` は後ろの文字の始まり、`Downstream` は前の文字の終わり。
    ///
    /// 段落の始めと終わりには片側の文字しかないので、その文字の側に置く。
    pub fn caret(&self, byte: usize, affinity: Affinity) -> Span {
        let found = self.text.as_ref().and_then(|text| {
            let other = if affinity == Affinity::Upstream {
                Affinity::Downstream
            } else {
                Affinity::Upstream
            };
            let rect = text
                .caret_rect(byte, affinity)
                .or_else(|| text.caret_rect(byte, other))?;
            let (inline, block) = if self.metrics.vertical {
                (rect.y(), rect.x() + rect.width() / 2.)
            } else {
                (rect.x(), rect.y() + rect.height() / 2.)
            };
            // 「——」のように複数の文字で1つの字形になるときは、字形を文字数で割った所に置く
            let joined = text.glyphs().find(|glyph| {
                let range = glyph.source_range();
                glyph.annotation().is_none() && range.start < byte && byte < range.end
            });
            let inline = joined.map_or(inline, |glyph| {
                let (cell, range) = (glyph.cell_bounds(), glyph.source_range());
                let (start, extent) = if self.metrics.vertical {
                    (cell.y(), cell.height())
                } else {
                    (cell.x(), cell.width())
                };
                start + extent * (byte - range.start) as f32 / range.len() as f32
            });
            Some((self.line_at(text, block), inline))
        });
        let (line, inline) = found.unwrap_or((0, 0.));
        Span {
            line,
            start: inline,
            end: inline,
        }
    }

    pub fn selection(&self, range: Range<usize>) -> Vec<Span> {
        let Some(text) = &self.text else {
            return Vec::new();
        };
        text.selection_rects(range)
            .into_iter()
            .map(|rect| {
                let (start, extent, block) = if self.metrics.vertical {
                    (rect.y(), rect.height(), rect.x() + rect.width() / 2.)
                } else {
                    (rect.x(), rect.width(), rect.y() + rect.height() / 2.)
                };
                Span {
                    line: self.line_at(text, block),
                    start,
                    end: start + extent,
                }
            })
            .collect()
    }

    pub fn hit(&self, line: usize, inline: f32) -> (usize, Affinity) {
        let Some(text) = &self.text else {
            return (0, Affinity::Downstream);
        };
        let block = self.line_center(&text.lines()[line.min(self.lines - 1)]);
        let (x, y) = if self.metrics.vertical {
            (block, inline.max(0.))
        } else {
            (inline.max(0.), block)
        };
        Point::try_new(x, y).map_or((0, Affinity::Downstream), |point| {
            let hit = text.hit_test(point);
            (hit.byte_offset(), hit.affinity())
        })
    }

    pub fn next_grapheme(&self, byte: usize) -> Option<usize> {
        self.text.as_ref()?.next_grapheme_boundary(byte)
    }

    pub fn prev_grapheme(&self, byte: usize) -> Option<usize> {
        self.text.as_ref()?.prev_grapheme_boundary(byte)
    }

    /// `byte` の文字を含む単語。`boundaries` は単語の切れ目で、無ければ文字の種類で区切る。
    pub fn word(&self, byte: usize, boundaries: Option<&[usize]>) -> Option<Range<usize>> {
        let text = self.text.as_ref()?;
        match boundaries {
            Some(boundaries) => text.word_range_in(byte, boundaries.iter().copied()),
            None => text.word_range_at(byte),
        }
    }

    fn line_center(&self, line: &jlreq::TextLine) -> f32 {
        let half = self.metrics.font_size / 2.;
        if self.metrics.vertical {
            line.origin().x() - half
        } else {
            line.origin().y() + half
        }
    }

    fn line_at(&self, text: &TextLayout, block: f32) -> usize {
        text.lines()
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let distance = |line| (self.line_center(line) - block).abs();
                distance(a).total_cmp(&distance(b))
            })
            .map_or(0, |(index, _)| index)
    }
}

/// 字形を並べる。フォントは1つだけ持つ。
pub struct Typesetter {
    fonts: FontLibrary,
    engine: LayoutEngine,
    metrics: Metrics,
    options: LayoutOptions,
    /// 傍点の字形。`inline` は文字の中心からのずれ。使うときに作る
    dot: Option<Glyph>,
    /// 続いたダッシュの字形と、始まりからの位置。数ごとに、使うときに作る
    dashes: HashMap<usize, Vec<(u32, f32)>>,
}

impl Typesetter {
    pub fn new(font: Vec<u8>, metrics: Metrics) -> Result<Self, LayoutError> {
        let mut fonts = FontLibrary::new();
        fonts.register_font(font)?;
        Ok(Self {
            fonts,
            engine: LayoutEngine::new(),
            metrics,
            options: options(metrics)?,
            dot: None,
            dashes: HashMap::new(),
        })
    }

    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    pub fn set_metrics(&mut self, metrics: Metrics) -> Result<(), LayoutError> {
        self.options = options(metrics)?;
        self.metrics = metrics;
        self.dot = None;
        self.dashes.clear();
        Ok(())
    }

    /// 段落を組む。飾りがどんな範囲に付いていても組む。飾りと字形が合わなければ、飾りを外して組む。
    ///
    /// 1つの段落が組めないだけで画面の全部が出なくなるので、どんな文字が並んでいても組む（#91）。
    pub fn layout(&mut self, content: &Content) -> Result<ParagraphLayout, LayoutError> {
        let metrics = self.metrics;
        if content.text.is_empty() {
            return Ok(ParagraphLayout {
                glyphs: Vec::new(),
                lines: 1,
                text: None,
                metrics,
            });
        }
        let mut plan = Plan::new(content, metrics);
        let mut text = self.compose(&plan, self.options.clone());
        if text.is_err() && !plan.constructs.is_empty() {
            // 「fi」のような合字の途中に飾りの境目があると組めない。合字を使わずに組む
            let mut options = self.options.clone();
            for name in ["ccmp", "liga", "clig", "calt"] {
                options = options.with_feature(feature(name, 0)?);
            }
            text = self.compose(&plan, options);
        }
        if text.is_err() {
            plan = plan.without_marks();
            text = self.compose(&plan, self.options.clone());
        }
        if text.is_err() {
            plan = Plan::bare(&content.text);
            text = self.compose(&plan, self.options.clone());
        }
        let text = text?;
        let glyphs = self.place(&text, &plan)?;
        Ok(ParagraphLayout {
            glyphs,
            lines: text.lines().len().max(1),
            text: Some(text),
            metrics,
        })
    }

    fn compose(&mut self, plan: &Plan, options: LayoutOptions) -> Result<TextLayout, LayoutError> {
        let mut document = DocumentBuilder::new(&*plan.text);
        for range in plan.dashes.iter().chain(&plan.tabs) {
            // 1つずつ全角の文字として組む。長さの半端な字形と、つながった字形は使わない
            let style = SpanStyle::new()
                .with_frame(MetricsFrame::FullEm)
                .with_feature(feature("fwid", 1)?)
                .with_feature(feature("ccmp", 0)?);
            document.span(range.clone(), style)?;
        }
        for range in &plan.western {
            let style = SpanStyle::new().with_feature(feature("kern", 1)?);
            document.span(range.clone(), style)?;
        }
        for (range, construct) in &plan.constructs {
            match construct {
                Construct::Ruby(reading) => document.group_ruby(range.clone(), reading)?,
                Construct::TateChuYoko => document.tate_chu_yoko(range.clone())?,
            };
        }
        self.engine
            .layout_document(&document.build()?, &self.fonts, options)
    }

    /// 組んだ結果から、描く字形を並べる。
    fn place(&mut self, text: &TextLayout, plan: &Plan) -> Result<Vec<Glyph>, LayoutError> {
        let metrics = self.metrics;
        let descent = self
            .fonts
            .fonts()
            .first()
            .and_then(|font| font.metrics())
            .map_or(-0.12, |metrics| metrics.descent());
        let mut glyphs = Vec::new();
        for (index, line) in text.lines().iter().enumerate() {
            // ルビの幅で行の送りが変わらないよう、行の位置は自分で決める
            let line_block = index as f32 * metrics.line_pitch;
            // 続いているダッシュの、`glyphs` の中の始まりと数
            let mut dashes: Option<(usize, usize)> = None;
            let mut dots = Vec::new();
            // ルビの字の、行の中での範囲
            let mut rubies: Vec<Range<f32>> = Vec::new();
            let mut last = None;
            for glyph in line.glyphs() {
                let cell = glyph.cell_bounds();
                let size = glyph.font_size();
                let ascent = (1. + descent) * size;
                let source = glyph.source_range();
                let base = glyph.annotation().is_none();
                let dash = base && plan.is_dash(source.start);
                let rotated = glyph.transform() == GlyphTransform::RotateClockwise
                    || dash && metrics.vertical;
                let (inline, block) = if metrics.vertical {
                    let x = if rotated {
                        cell.x() - descent * size
                    } else if glyph.offset_y() == 0. {
                        cell.x()
                    } else {
                        // 幅が1字ぶんに足りない記号も、行の中央にそろえる
                        cell.x() + size / 2. + glyph.offset_x()
                    };
                    // 縦に組んだ字形は、原点までのずれをフォントから受け取る。縦中横は横に組まれるので0になる
                    let y = if rotated {
                        cell.y()
                    } else if glyph.offset_y() == 0. {
                        cell.y() + ascent
                    } else {
                        cell.y() + glyph.offset_y()
                    };
                    (y, line_block + line.origin().x() - x)
                } else {
                    (
                        cell.x() + glyph.offset_x(),
                        line_block + cell.y() + cell.height() + descent * size - line.origin().y(),
                    )
                };
                dashes = match dashes {
                    Some((start, count)) if dash => Some((start, count + 1)),
                    ended => {
                        self.connect(&mut glyphs, ended)?;
                        dash.then_some((glyphs.len(), 1))
                    }
                };
                glyphs.push(Glyph {
                    id: glyph.glyph_id(),
                    inline,
                    block,
                    size,
                    kind: if rotated {
                        GlyphKind::Rotated
                    } else {
                        GlyphKind::Upright
                    },
                });
                let (start, extent) = if metrics.vertical {
                    (cell.y(), cell.height())
                } else {
                    (cell.x(), cell.width())
                };
                if !base {
                    rubies.push(start..start + extent);
                } else if last != Some(source.clone()) {
                    let centers = plan.dots(&source).into_iter();
                    dots.extend(centers.map(|(at, center)| (at, start + extent * center)));
                    last = Some(source);
                }
            }
            self.connect(&mut glyphs, dashes)?;
            for (at, center) in dots {
                let dot = self.dot()?;
                let half = dot.size / 2.;
                // 長いルビは、隣の文字の上にもかかる
                let covered =
                    |ruby: &Range<f32>| ruby.start < center + half && center - half < ruby.end;
                let dot = if plan.has_ruby(at) || rubies.iter().any(covered) {
                    self.outer_dot(dot)
                } else {
                    Some(dot)
                };
                glyphs.extend(dot.map(|dot| Glyph {
                    inline: center + dot.inline,
                    block: line_block + dot.block,
                    ..dot
                }));
            }
        }
        Ok(glyphs)
    }

    /// 続いているダッシュを、すき間のない1本の字形に替える。長さと位置は変えない。
    fn connect(
        &mut self,
        glyphs: &mut Vec<Glyph>,
        dashes: Option<(usize, usize)>,
    ) -> Result<(), LayoutError> {
        let Some((start, count)) = dashes.filter(|(_, count)| *count > 1) else {
            return Ok(());
        };
        if !self.dashes.contains_key(&count) {
            let mut document = DocumentBuilder::new("—".repeat(count));
            let style = SpanStyle::new().with_feature(feature("fwid", 1)?);
            document.span(0..count * '—'.len_utf8(), style)?;
            let options = options(Metrics {
                vertical: false,
                line_extent: self.metrics.font_size * (count + 1) as f32,
                ..self.metrics
            })?;
            let text = self
                .engine
                .layout_document(&document.build()?, &self.fonts, options)?;
            let glyphs = text.glyphs();
            let glyphs = glyphs.map(|glyph| (glyph.glyph_id(), glyph.cell_bounds().x()));
            self.dashes.insert(count, glyphs.collect());
        }
        let first = glyphs[start];
        glyphs.truncate(start);
        glyphs.extend(self.dashes[&count].iter().map(|(id, offset)| Glyph {
            id: *id,
            inline: first.inline + offset,
            ..first
        }));
        Ok(())
    }

    /// 傍点の字形。大きさと、文字に接する位置は、1文字だけ組んで決める。
    fn dot(&mut self) -> Result<Glyph, LayoutError> {
        if let Some(dot) = self.dot {
            return Ok(dot);
        }
        let mut document = DocumentBuilder::new("あ");
        document.emphasis_dots(0.."あ".len(), '﹅')?;
        let text =
            self.engine
                .layout_document(&document.build()?, &self.fonts, self.options.clone())?;
        let dot = self.place(&text, &Plan::default())?[1];
        let dot = Glyph {
            inline: dot.inline - self.metrics.font_size / 2.,
            ..dot
        };
        self.dot = Some(dot);
        Ok(dot)
    }

    /// ルビの外側に置く傍点。ルビと隣の行の間に、どちらにも付かない大きさで置く。
    ///
    /// 縮めても読めないほど狭ければ `None` を返し、ルビだけを出す。隣の行には重ねない。
    fn outer_dot(&self, dot: Glyph) -> Option<Glyph> {
        // 傍点の字形の、枠に対する墨の長さ
        const INK: f32 = 0.7;
        // すき間のうち、墨が占めてよい割合。残りは、隣の行の側に多く空ける
        const FILL: f32 = 0.7;
        // すき間がこれより狭いと読めない。本文の文字の大きさを1として測る
        const NARROWEST: f32 = 0.19;
        let Metrics {
            font_size,
            line_pitch,
            ..
        } = self.metrics;
        let ruby = font_size / 2.;
        let room = line_pitch - font_size - ruby;
        if room < font_size * NARROWEST {
            return None;
        }
        let scale = (room * FILL / (dot.size * INK)).min(1.);
        let ink = dot.size * scale * INK;
        // 行間が広くても、ルビから離しすぎない
        let gap = ((room - ink) / 3.).min(dot.size * (1. - INK) / 2.);
        let center = ruby + gap + ink / 2.;
        Some(Glyph {
            inline: dot.inline * scale,
            block: (dot.block + dot.size / 2.) * scale - center,
            size: dot.size * scale,
            ..dot
        })
    }
}

fn options(metrics: Metrics) -> Result<LayoutOptions, LayoutError> {
    LayoutOptions::try_new(metrics.line_extent, metrics.font_size)?
        .with_writing_mode(if metrics.vertical {
            WritingMode::VerticalRl
        } else {
            WritingMode::HorizontalTb
        })
        // 行はそろえない。半端は行の終わりに残し、入りきらない「、」「。」は枠の外に出す（#112）
        .with_alignment(Alignment::Start)
        // 約物も、書体の1文字分の幅のまま置く。空きを足したり詰めたりしない
        .with_style(
            Style::builder()
                .hanging_punctuation(HangingPunctuation::Hanging)
                .punctuation_spacing(PunctuationSpacing::Fixed)
                .build()
                .expect("矛盾しない組み合わせ"),
        )
        // 和文は字の間をそろえて組む。横書きの欧文だけ、`compose` で字詰めを戻す
        .with_feature(feature("kern", u32::from(metrics.vertical))?)
        // 決まりどおりに折ると枠に収まらない並びは、決まりをゆるめて折る（#83）
        .with_emergency_breaks(true)
        // 行は前から1行ずつ決める。段落の終わりに打ち足しても、前の行は動かない（#90）
        .with_sequential_lines(true)
        // 上限を超えた段落は、まるごと組めなくなる。改行の無い長い文を貼り付けても出す（#91）。
        // ルビと縦中横の数の上限（4096）は残す。時間が数の2乗で増えるので、超えたら外して組む
        .with_limits(
            ResourceLimits::DEFAULT
                .with_max_input_bytes(usize::MAX)
                .with_max_paragraphs(usize::MAX)
                .with_max_runs(usize::MAX)
                .with_max_glyphs(usize::MAX)
                .with_max_core_operations(usize::MAX),
        )
        .with_line_gap(metrics.line_pitch - metrics.font_size)
}

fn feature(name: &str, value: u32) -> Result<OpenTypeFeature, LayoutError> {
    Ok(OpenTypeFeature::new(OpenTypeTag::try_new(name)?, value))
}

#[derive(Clone)]
enum Construct {
    Ruby(String),
    TateChuYoko,
}

/// 段落を jlreq に渡す形にしたもの。範囲はどれも、1つの字として扱うまとまりの境目にそろえてある。
#[derive(Clone, Default)]
struct Plan {
    text: String,
    /// 入れ子か、離れている
    constructs: Vec<(Range<usize>, Construct)>,
    /// 続いているダッシュ
    dashes: Vec<Range<usize>>,
    /// 続いているタブ。`text` では半角の空白に替えてあり、1つを全角の空き1つとして組む
    tabs: Vec<Range<usize>>,
    /// 横書きの、続いている欧文
    western: Vec<Range<usize>>,
    /// 傍点を付ける範囲。
    ///
    /// jlreq の傍点は使わない。添え字の付いた文字（JLREQ の文字クラス21）として扱うので、仮名や漢字との
    /// 間に四分の空きが入る。JLREQ の 3.3.9 は傍点を文字の横に置くとだけ決めていて、字間は変わらない
    emphasis: Vec<Range<usize>>,
    /// まとまりの境目。飾りが無ければ空
    boundaries: Vec<usize>,
}

impl Plan {
    fn new(content: &Content, metrics: Metrics) -> Self {
        let vertical = metrics.vertical;
        // 「―」も同じダッシュとして組む。バイト数は変わらない
        let mut plan = Self {
            text: content.text.replace('―', "—").replace('\t', " "),
            tabs: runs(&content.text, '\t'),
            ..Self::default()
        };
        plan.dashes = runs(&plan.text, '—');
        let numbers = if vertical {
            tate_chu_yoko(&plan.text)
        } else {
            plan.western = western(&content.text);
            Vec::new()
        };
        let mut marks = content.marks.iter();
        if numbers.is_empty() && marks.all(|mark| matches!(mark.kind, MarkKind::Anchor(_))) {
            return plan;
        }
        plan.boundaries = GraphemeClusterSegmenter::new()
            .segment_str(&plan.text)
            .collect();

        let mut upright = Vec::new();
        for mark in &content.marks {
            let range = plan.widen(&mark.range);
            match &mark.kind {
                MarkKind::Ruby(reading) if !reading.is_empty() => {
                    let columns = (metrics.line_extent / metrics.font_size) as usize;
                    for (range, reading) in plan.split_ruby(range, reading, columns.max(1)) {
                        plan.add(range, Construct::Ruby(reading));
                    }
                }
                MarkKind::Emphasis => plan.emphasis.push(range),
                MarkKind::Upright if vertical => upright.push(range),
                MarkKind::Ruby(_) | MarkKind::Upright | MarkKind::Anchor(_) => {}
            }
        }
        for range in upright {
            plan.add(range, Construct::TateChuYoko);
        }
        for range in numbers {
            let whole = plan.widen(&range) == range;
            let mut marks = content.marks.iter();
            let marked = marks.any(|mark| {
                !matches!(mark.kind, MarkKind::Anchor(_))
                    && mark.range.start < range.end
                    && range.start < mark.range.end
            });
            if whole && !marked {
                plan.add(range, Construct::TateChuYoko);
            }
        }
        plan
    }

    /// 飾りと縦中横を外したもの。
    fn without_marks(self) -> Self {
        Self {
            constructs: Vec::new(),
            emphasis: Vec::new(),
            boundaries: Vec::new(),
            ..self
        }
    }

    /// 特別な組み方を全部外し、組めない原因になりそうな文字も、同じバイト数の空白か記号に替えたもの。
    ///
    /// ふつうの文字と記号だけを残す。ほかの組み方がすべて失敗したときに、文字だけは出すために使う。
    fn bare(text: &str) -> Self {
        let safe = |ch: char| match ch {
            ' '..='~' | '\u{a1}'..='\u{ac}' | '\u{ae}'..='\u{24f}' => ch,
            'Α'..='Ω' | 'α'..='ω' | 'А'..='я' | '\u{3000}'..='\u{3029}' => ch,
            'ぁ'..='ゖ' | 'ァ'..='ー' | '…' | '‥' | '—' | '―' => ch,
            '\u{3400}'..='\u{4dbf}' | '一'..='\u{9fff}' | '！'..='～' => ch,
            '\u{20000}'..='\u{3ffff}' => ch,
            _ => match ch.len_utf8() {
                1 => ' ',
                2 => '\u{a0}',
                3 => '〓',
                _ => '\u{f0000}',
            },
        };
        Self {
            text: text.chars().map(safe).collect(),
            ..Self::default()
        }
    }

    /// まとまりの途中で切れている範囲を、境目まで広げる。
    fn widen(&self, range: &Range<usize>) -> Range<usize> {
        let start = self.boundaries.partition_point(|at| *at <= range.start) - 1;
        let end = self.boundaries.partition_point(|at| *at < range.end);
        self.boundaries[start]..self.boundaries[end]
    }

    /// 1行に入らない長さのルビを、入る長さに分ける。ふつうの長さなら、そのまま返す。
    ///
    /// 1文字だけで1行を超える読みは、分けても入らないので出さない。`columns` は1行の文字数。
    fn split_ruby(
        &self,
        range: Range<usize>,
        reading: &str,
        columns: usize,
    ) -> Vec<(Range<usize>, String)> {
        let segmenter = GraphemeClusterSegmenter::new();
        let reading_ends: Vec<_> = segmenter.segment_str(reading).collect();
        let first = self.boundaries.partition_point(|at| *at < range.start);
        let last = self.boundaries.partition_point(|at| *at < range.end);
        let (letters, kana) = (last - first, reading_ends.len() - 1);
        // ルビの字は本文の半分の大きさ
        let pieces = letters.div_ceil(columns).max(kana.div_ceil(columns * 2));
        if pieces > letters {
            return Vec::new();
        }
        (0..pieces)
            .map(|piece| {
                let cut = |count: usize| count * piece / pieces..count * (piece + 1) / pieces;
                let (base, part) = (cut(letters), cut(kana));
                (
                    self.boundaries[first + base.start]..self.boundaries[first + base.end],
                    reading[reading_ends[part.start]..reading_ends[part.end]].to_owned(),
                )
            })
            .filter(|(_, reading)| !reading.is_empty())
            .collect()
    }

    /// 同じ種類で重なるものと、互い違いになるものは組めないので、先にあるほうを残す。
    fn add(&mut self, range: Range<usize>, construct: Construct) {
        let fits = self.constructs.iter().all(|(other, kind)| {
            let apart = range.end <= other.start || other.end <= range.start;
            let inside = |a: &Range<usize>, b: &Range<usize>| b.start <= a.start && a.end <= b.end;
            let same = std::mem::discriminant(kind) == std::mem::discriminant(&construct);
            apart || !same && (inside(&range, other) || inside(other, &range))
        });
        if fits {
            self.constructs.push((range, construct));
        }
    }

    fn is_dash(&self, at: usize) -> bool {
        let index = self.dashes.partition_point(|range| range.end <= at);
        self.dashes
            .get(index)
            .is_some_and(|range| range.start <= at)
    }

    fn has_ruby(&self, at: usize) -> bool {
        let mut constructs = self.constructs.iter();
        constructs.any(|(range, kind)| matches!(kind, Construct::Ruby(_)) && range.contains(&at))
    }

    /// 1つの字形になった範囲の中で、傍点を打つ文字と、その中心。範囲の長さを1として測る。
    fn dots(&self, cluster: &Range<usize>) -> Vec<(usize, f32)> {
        if self.emphasis.is_empty() {
            return Vec::new();
        }
        let from = self.boundaries.partition_point(|at| *at < cluster.start);
        let to = self.boundaries.partition_point(|at| *at < cluster.end);
        let count = (to - from) as f32;
        let letters = self.boundaries[from..to].iter().enumerate();
        letters
            .filter(|(_, at)| {
                let dotted = self.emphasis.iter().any(|range| range.contains(*at));
                dotted && self.text[**at..].chars().next().is_some_and(takes_dot)
            })
            .map(|(index, at)| (*at, (index as f32 + 0.5) / count))
            .collect()
    }
}

/// `letter` が続いている範囲。
fn runs(text: &str, letter: char) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (at, found) in text.match_indices(letter) {
        let end = at + found.len();
        match out.last_mut() {
            Some(last) if last.end == at => last.end = end,
            _ => out.push(at..end),
        }
    }
    out
}

/// 傍点を打つ文字か。慣行として、空白・句読点・括弧には打たない（JLREQ 3.3.9）。
fn takes_dot(ch: char) -> bool {
    !ch.is_whitespace()
        && !"、。，．,.「」『』（）()〈〉《》【】〔〕［］[]｛｝{}〘〙〖〗“”‘’〝〟".contains(ch)
}

/// 2文字以上続く欧文。空白と、欧文の引用符やハイフンも含む。全角の空きにするタブは含まない。
fn western(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (at, ch) in text.char_indices() {
        if matches!(ch, '\0'..='\u{8}' | '\n'..'\u{2000}' | '\u{2010}'..='\u{2013}' | '\u{2018}'..='\u{201f}')
        {
            let end = at + ch.len_utf8();
            match out.last_mut() {
                Some(last) if last.end == at => last.end = end,
                _ => out.push(at..end),
            }
        }
    }
    out.retain(|range| text[range.clone()].chars().nth(1).is_some());
    out
}

/// 縦中横にする範囲：2桁までの半角の数字と、2つ続く `!`・`?`。
fn tate_chu_yoko(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let same = |test: fn(u8) -> bool| bytes[start..].iter().take_while(|b| test(**b)).count();
        let word = same(|b| b.is_ascii_graphic());
        if word == 0 {
            start += 1;
            continue;
        }
        let digits = same(|b| b.is_ascii_digit());
        let marks = same(|b| matches!(b, b'!' | b'?'));
        if word <= 2 && (digits == word || marks == word) {
            out.push(start..start + word);
        }
        start += word;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT: &[u8] =
        include_bytes!("../../../assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf");

    #[test]
    fn 最後の手段ではふつうの文字を残し位置も変えない() {
        let text = "\0あ漢\tア\u{300}é、שa😀\u{202e}葛\u{e0100}1𠮷。";
        let plan = Plan::bare(text);
        assert_eq!(plan.text.len(), text.len());
        let kept = plan.text.chars().filter(|ch| text.contains(*ch));
        assert_eq!(kept.collect::<String>(), "あ漢アé、a葛1𠮷。");
        for vertical in [true, false] {
            let metrics = Metrics {
                font_size: 20.,
                line_pitch: 34.,
                line_extent: 100.,
                vertical,
            };
            let mut typesetter = Typesetter::new(FONT.to_vec(), metrics).unwrap();
            let options = typesetter.options.clone();
            let text = typesetter.compose(&plan, options).unwrap();
            assert_eq!(text.glyphs().count(), plan.text.chars().count());
        }
    }
}
