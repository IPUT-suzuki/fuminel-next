use std::ops::Range;

use jlreq::{
    Affinity, DocumentBuilder, FontLibrary, GlyphTransform, LayoutEngine, LayoutError,
    LayoutOptions, OpenTypeFeature, OpenTypeTag, Point, TextLayout, WritingMode,
};

use crate::document::{MarkKind, Paragraph};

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

    pub fn word(&self, byte: usize) -> Option<Range<usize>> {
        self.text.as_ref()?.word_range_at(byte)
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
        })
    }

    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    pub fn set_metrics(&mut self, metrics: Metrics) -> Result<(), LayoutError> {
        self.options = options(metrics)?;
        self.metrics = metrics;
        Ok(())
    }

    pub fn layout(&mut self, paragraph: &Paragraph) -> Result<ParagraphLayout, LayoutError> {
        if paragraph.text().is_empty() {
            return Ok(ParagraphLayout {
                glyphs: Vec::new(),
                lines: 1,
                text: None,
                metrics: self.metrics,
            });
        }
        let document = build(paragraph, self.metrics.vertical)?;
        let text = self
            .engine
            .layout_document(&document, &self.fonts, self.options.clone())?;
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
            for glyph in line.glyphs() {
                let cell = glyph.cell_bounds();
                let size = glyph.font_size();
                let ascent = (1. + descent) * size;
                let rotated = glyph.transform() == GlyphTransform::RotateClockwise;
                let (inline, block) = if metrics.vertical {
                    let x = if rotated {
                        cell.x() - descent * size
                    } else {
                        cell.x()
                    };
                    // 縦に組んだ字形は、原点までのずれをフォントから受け取る。縦中横と傍点は横に組まれるので0になる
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
            }
        }
        Ok(ParagraphLayout {
            glyphs,
            lines: text.lines().len().max(1),
            text: Some(text),
            metrics,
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
        // jlreq は約物の後ろの空きを別に足すので、約物そのものは半角の幅で受け取る
        .with_feature(OpenTypeFeature::new(
            OpenTypeTag::try_new(if metrics.vertical { "vhal" } else { "halt" })?,
            1,
        ))
        .with_line_gap(metrics.line_pitch - metrics.font_size)
}

fn build(paragraph: &Paragraph, vertical: bool) -> Result<jlreq::Document, LayoutError> {
    let mut document = DocumentBuilder::new(paragraph.text());
    for mark in paragraph.marks() {
        match &mark.kind {
            MarkKind::Ruby(reading) => document.group_ruby(mark.range.clone(), reading)?,
            MarkKind::Emphasis => document.emphasis_dots(mark.range.clone(), '﹅')?,
        };
    }
    if vertical {
        for range in tate_chu_yoko(paragraph.text()) {
            let marked = paragraph
                .marks()
                .iter()
                .any(|mark| mark.range.start < range.end && range.start < mark.range.end);
            if !marked {
                document.tate_chu_yoko(range)?;
            }
        }
    }
    document.build()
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
