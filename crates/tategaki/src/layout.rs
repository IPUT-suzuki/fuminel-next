use std::{collections::HashMap, ops::Range, sync::Arc};

use icu_segmenter::GraphemeClusterSegmenter;
use jlreq::{
    Alignment, DocumentBuilder, FontLibrary, GlyphTransform, LayoutEngine, LayoutError,
    LayoutOptions, MetricsFrame, OpenTypeFeature, OpenTypeTag, ResourceLimits, SpanStyle, Style,
    TextLayout, WritingMode,
    style::{HangingPunctuation, PunctuationSpacing},
};
use model::{Content, Mark, MarkKind};

use crate::paragraph::{Body, Laid, ParagraphLayout, mark_hash};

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
    /// 1回に組む字数
    window: usize,
    /// 窓を組んだ回数。測るときに使う
    composed: usize,
}

/// 1回に組む字数。長い段落は、この字数ほどずつ渡して組む（#61）。
const WINDOW: usize = 400;
/// 窓の終わりで、形が定まらないので捨てる行の数
const DROPPED: usize = 2;

/// どこまで組むか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    /// この行の番号まで。組み終えていれば、そこで止める
    Line(usize),
    /// このバイト位置の字まで。段落の終わりなら、終わりまで
    Byte(usize),
    /// 終わりまで
    All,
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
            window: WINDOW,
            composed: 0,
        })
    }

    /// 窓を組んだ回数。
    pub fn composed(&self) -> usize {
        self.composed
    }

    /// 1回に組む字数を変える。試験で、短い文でも切れに分けるために使う。
    pub fn set_window(&mut self, chars: usize) {
        self.window = chars.max(1);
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

    /// 段落を終わりまで組む。飾りがどんな範囲に付いていても組む。
    ///
    /// 1つの段落が組めないだけで画面の全部が出なくなるので、どんな文字が並んでいても組む（#91）。
    pub fn layout(&mut self, content: &Content) -> Result<ParagraphLayout, LayoutError> {
        let mut layout = self.begin(Arc::new(content.clone()));
        self.lay(&mut layout, Goal::All)?;
        Ok(layout)
    }

    /// まだ何も組んでいない段落。[`Self::lay`] で、必要な所まで組む。
    pub fn begin(&self, content: Arc<Content>) -> ParagraphLayout {
        ParagraphLayout::begin(content, self.metrics)
    }

    /// 本文が変わった段落を、前の組みから作り直す。変わった所より前の切れは、組み直さない。
    pub fn rebase(&self, layout: ParagraphLayout, content: Arc<Content>) -> ParagraphLayout {
        if layout.metrics == self.metrics {
            layout.rebase(content)
        } else {
            self.begin(content)
        }
    }

    /// `goal` まで組む。組み終えていれば何もしない。
    pub fn lay(&mut self, layout: &mut ParagraphLayout, goal: Goal) -> Result<(), LayoutError> {
        while !layout.is_complete() && !reached(layout, goal) {
            self.lay_chunk(layout)?;
        }
        Ok(())
    }

    /// 切れを1つ組む。前の組みの切れがそのまま使えるなら、続く切れをまとめて使う。
    pub fn lay_chunk(&mut self, layout: &mut ParagraphLayout) -> Result<(), LayoutError> {
        if layout.is_complete() || layout.adopt() {
            return Ok(());
        }
        let content = Arc::clone(&layout.content);
        let text = &content.text;
        let start = layout.laid_bytes();
        let mut width = self.window;
        loop {
            let end = if layout.chunkable {
                window_end(&content, start, width)
            } else {
                text.len()
            };
            let window = window_of(&content, start..end);
            let complete = end == text.len();
            self.composed += 1;
            let (laid, plan, degraded) = self.compose_window(&window)?;
            let lines = laid.lines().len();
            let kept = if complete {
                lines
            } else {
                cut(&window, &laid).unwrap_or(0)
            };
            if complete || kept > 0 {
                let len = if complete {
                    window.text.len()
                } else {
                    laid.lines()[kept].range().start
                };
                let glyphs = self.place(&laid, &plan, kept)?;
                let marks = window.marks.iter().fold(0u64, |sum, mark| {
                    sum.wrapping_add(mark_hash(mark.range.clone(), &mark.kind))
                });
                layout.push(Body {
                    id: Body::serial(),
                    glyphs,
                    lines: kept,
                    text: laid,
                    len,
                    window: window.text.len(),
                    complete,
                    degraded,
                    marks,
                });
                // 前の組みの切れと重なったら、その先は組まずに使う
                layout.adopt();
                return Ok(());
            }
            // 切れの始まりにできる行が無い。もっと長く組む
            width = width.saturating_mul(2);
        }
    }

    /// 窓の本文を組む。飾りと字形が合わなければ、飾りを外して組む。
    fn compose_window(
        &mut self,
        content: &Content,
    ) -> Result<(TextLayout, Plan, bool), LayoutError> {
        let mut plan = Plan::new(content, self.metrics);
        let mut text = self.compose(&plan, self.options.clone());
        let degraded = text.is_err();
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
        Ok((text?, plan, degraded))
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
    fn place(
        &mut self,
        text: &TextLayout,
        plan: &Plan,
        lines: usize,
    ) -> Result<Vec<Laid>, LayoutError> {
        let metrics = self.metrics;
        let descent = self
            .fonts
            .fonts()
            .first()
            .and_then(|font| font.metrics())
            .map_or(-0.12, |metrics| metrics.descent());
        let mut glyphs = Vec::new();
        for (index, line) in text.lines().iter().enumerate().take(lines) {
            // ルビの幅で行の送りが変わらないよう、行の位置は自分で決める。`block` は行の位置からのずれ
            let index = index as u32;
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
                    (y, line.origin().x() - x)
                } else {
                    (
                        cell.x() + glyph.offset_x(),
                        cell.y() + cell.height() + descent * size - line.origin().y(),
                    )
                };
                dashes = match dashes {
                    Some((start, count)) if dash => Some((start, count + 1)),
                    ended => {
                        self.connect(&mut glyphs, ended)?;
                        dash.then_some((glyphs.len(), 1))
                    }
                };
                glyphs.push(Laid {
                    glyph: Glyph {
                        id: glyph.glyph_id(),
                        inline,
                        block,
                        size,
                        kind: if rotated {
                            GlyphKind::Rotated
                        } else {
                            GlyphKind::Upright
                        },
                    },
                    line: index,
                });
                let (start, extent) = if metrics.vertical {
                    (cell.y(), cell.height())
                } else {
                    (cell.x(), cell.width())
                };
                if !base {
                    rubies.push(start..start + extent);
                } else {
                    let group = plan.upright(source.start).unwrap_or(source);
                    if last.as_ref() != Some(&group) {
                        let centers = plan.dots(&group).into_iter();
                        dots.extend(centers.map(|(at, center)| (at, start + extent * center)));
                        last = Some(group);
                    }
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
                glyphs.extend(dot.map(|dot| Laid {
                    glyph: Glyph {
                        inline: center + dot.inline,
                        block: dot.block,
                        ..dot
                    },
                    line: index,
                }));
            }
        }
        Ok(glyphs)
    }

    /// 続いているダッシュを、すき間のない1本の字形に替える。長さと位置は変えない。
    fn connect(
        &mut self,
        glyphs: &mut Vec<Laid>,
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
        glyphs.extend(self.dashes[&count].iter().map(|(id, offset)| Laid {
            glyph: Glyph {
                id: *id,
                inline: first.glyph.inline + offset,
                ..first.glyph
            },
            line: first.line,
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
        let dot = self.place(&text, &Plan::default(), usize::MAX)?[1].glyph;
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

fn reached(layout: &ParagraphLayout, goal: Goal) -> bool {
    match goal {
        Goal::Line(line) => layout.laid_lines() > line,
        Goal::Byte(byte) => layout.laid_bytes() > byte,
        Goal::All => false,
    }
}

/// 窓の終わり。`start` から `width` 字より後ろで、切っても形が変わらない所。残りが少なければ段落の終わり。
fn window_end(content: &Content, start: usize, width: usize) -> usize {
    let text = &content.text;
    let tail = &text[start..];
    // 残りが窓の1.5倍に満たなければ、まとめて組む
    if tail.chars().nth(width + width / 2).is_none() {
        return text.len();
    }
    let probe = tail
        .char_indices()
        .nth(width * 2)
        .map_or(text.len(), |(at, _)| start + at);
    let boundaries: Vec<usize> = GraphemeClusterSegmenter::new()
        .segment_str(&text[start..probe])
        .collect();
    let candidates = tail.char_indices().skip(width).take(width);
    for (at, _) in candidates {
        if boundaries.binary_search(&at).is_ok()
            && !joins(text, start + at)
            && !divides(&content.marks, start + at)
        {
            return start + at;
        }
    }
    text.len()
}

/// 本文の一部と、そこにかかる飾り。位置は範囲の始めから測る。
fn window_of(content: &Content, range: Range<usize>) -> Content {
    let Range { start, end } = range.clone();
    let marks = content
        .marks
        .iter()
        .take_while(|mark| mark.range.start < end);
    let marks = marks
        .filter(|mark| start < mark.range.end && !matches!(mark.kind, MarkKind::Anchor(_)))
        .map(|mark| Mark {
            range: mark.range.start.max(start) - start..mark.range.end.min(end) - start,
            kind: mark.kind.clone(),
        });
    Content {
        text: content.text[range].to_owned(),
        marks: marks.collect(),
    }
}

/// 窓の中で、次の切れの始まりにする行の番号。終わりの `DROPPED` 行は、形が定まらないので使わない。
fn cut(window: &Content, laid: &TextLayout) -> Option<usize> {
    let lines = laid.lines();
    let boundaries: Vec<usize> = GraphemeClusterSegmenter::new()
        .segment_str(&window.text)
        .collect();
    let last = lines.len().checked_sub(DROPPED)?;
    (1..=last).rev().find(|&index| {
        let at = lines[index].range().start;
        // 行どうしがつながっていて、まとまりの途中でない行だけ
        lines[index - 1].range().end == at
            && boundaries.binary_search(&at).is_ok()
            && !joins(&window.text, at)
            && !divides(&window.marks, at)
    })
}

/// `at` で切ると、ルビか縦中横の途中になるか。傍点は1字ずつ付くので、どこで切ってもよい。
fn divides(marks: &[Mark], at: usize) -> bool {
    marks.iter().any(|mark| {
        let whole = matches!(mark.kind, MarkKind::Ruby(_) | MarkKind::Upright);
        whole && mark.range.start < at && at < mark.range.end
    })
}

/// `at` で切ると、続いている欧文・ダッシュ・タブ・数字の途中になるか。
fn joins(text: &str, at: usize) -> bool {
    let before = text[..at].chars().next_back();
    let after = text[at..].chars().next();
    let (Some(before), Some(after)) = (before, after) else {
        return false;
    };
    let western = |ch: char| matches!(ch, '\0'..='\u{8}' | '\n'..'\u{2000}' | '\u{2010}'..='\u{2013}' | '\u{2018}'..='\u{201f}');
    let dash = |ch: char| matches!(ch, '—' | '―');
    western(before) && western(after)
        || dash(before) && dash(after)
        || before == '\t' && after == '\t'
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
        // ルビと縦中横の数の上限（4096）は残す。時間が数の2乗で増えるため。短く分けて組むので、ふつうは届かない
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
                matches!(mark.kind, MarkKind::Ruby(_) | MarkKind::Upright)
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

    /// `at` を含む、傍点を1つだけ打つ縦中横の範囲。傍点が無ければ調べない。
    fn upright(&self, at: usize) -> Option<Range<usize>> {
        let mut constructs = self.constructs.iter().filter(|_| !self.emphasis.is_empty());
        let found = constructs
            .find(|(range, kind)| matches!(kind, Construct::TateChuYoko) && range.contains(&at));
        found.map(|(range, _)| range.clone())
    }

    /// 1つの字形か、1つの縦中横になった範囲の中で、傍点を打つ文字と、その中心。範囲の長さを1として測る。
    ///
    /// 縦中横の文字は横に並ぶので、どれかに付いていれば、真ん中に1つだけ打つ。
    fn dots(&self, cluster: &Range<usize>) -> Vec<(usize, f32)> {
        if self.emphasis.is_empty() {
            return Vec::new();
        }
        let from = self.boundaries.partition_point(|at| *at < cluster.start);
        let to = self.boundaries.partition_point(|at| *at < cluster.end);
        let count = (to - from) as f32;
        let letters = self.boundaries[from..to].iter().enumerate();
        let mut found: Vec<_> = letters
            .filter(|(_, at)| {
                let dotted = self.emphasis.iter().any(|range| range.contains(*at));
                dotted && self.text[**at..].chars().next().is_some_and(takes_dot)
            })
            .map(|(index, at)| (*at, (index as f32 + 0.5) / count))
            .collect();
        if self.upright(cluster.start).is_some() {
            found.truncate(1);
            found.iter_mut().for_each(|(_, center)| *center = 0.5);
        }
        found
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
