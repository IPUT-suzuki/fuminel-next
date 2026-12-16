//! 組んだ段落。長い段落は「切れ」に分けて持ち、変わった所の切れだけを組み直す（#61）。
//!
//! 切れは、行の始まりで区切った本文の一部。行は前から1行ずつ、行の始まりより後ろの字だけで決まるので
//! （#90・#112）、行の始まりで区切って別々に組んでも、まるごと組んだのと同じ行・字形・位置になる。
//! 切れの中の位置は、どれも切れの始めから測る。前の切れが変わっても、中身は作り直さずに、始まりの位置と
//! 行の番号だけをずらして使う。

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash as _, Hasher as _},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use jlreq::{Affinity, Point, TextLayout};
use model::{Content, Mark, MarkKind};

use crate::layout::{Glyph, Metrics, Span};

/// 1つの字形と、乗っている行（切れの中での番号）。`glyph.block` は、行の始まりからのずれ。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Laid {
    pub glyph: Glyph,
    pub line: u32,
}

/// 切れを作るたびに増やす通し番号。試験で、同じ切れかどうかを見分けるのに使う
static NEXT_BODY: AtomicUsize = AtomicUsize::new(0);

/// 組んだ1つの切れ。中身は変えず、いくつもの `ParagraphLayout` で分け合う。
pub(crate) struct Body {
    /// 通し番号。`Body::serial` で振る
    pub id: usize,
    /// 行の順。行の中では、本文の字形のあとに傍点
    pub glyphs: Vec<Laid>,
    /// 残した行の数。`text` には、捨てた行が続く
    pub lines: usize,
    /// 切れの始めからのバイト位置で答える。本文は、捨てた行の分まで入っている
    pub text: TextLayout,
    /// 切れの本文の長さ（次の切れの始めまで）
    pub len: usize,
    /// 組むために渡した本文の長さ。`len` 以上
    pub window: usize,
    /// 段落の終わりまで組んだか。終わりまで組んだ切れは、終わりの形に左右される
    pub complete: bool,
    /// 組めなかったので、飾りや字を外して組み直したか
    pub degraded: bool,
    /// 組むために渡した飾りの印。切れの始めから測る
    pub marks: u64,
}

#[derive(Clone)]
pub(crate) struct Chunk {
    /// 段落の中の始まり（バイト）
    pub start: usize,
    /// 段落の中の、始まりの行の番号
    pub first_line: usize,
    pub body: Arc<Body>,
}

impl Chunk {
    pub fn end(&self) -> usize {
        self.start + self.body.len
    }

    pub fn window_end(&self) -> usize {
        self.start + self.body.window
    }
}

/// 組んだ段落。切れの並びで持ち、終わりまで組んでいないことがある。
#[derive(Clone)]
pub struct ParagraphLayout {
    pub(crate) content: Arc<Content>,
    pub(crate) metrics: Metrics,
    /// 前から続けて組んだ切れ
    pub(crate) chunks: Vec<Chunk>,
    /// 前の本文で組んであった、後ろの切れ。始まりは今の本文の位置にずらしてある。行の番号は使わない
    pub(crate) spares: Vec<Chunk>,
    /// 切れに分けてよい本文か。右から左へ書く字などがあると、分けずにまるごと組む
    pub(crate) chunkable: bool,
    /// 1バイトあたりの行の数。まだ組んでいない所の長さの見積もりに使う
    pub(crate) density: f32,
}

impl ParagraphLayout {
    pub(crate) fn begin(content: Arc<Content>, metrics: Metrics) -> Self {
        let columns = (metrics.line_extent / metrics.font_size).max(1.);
        Self {
            chunkable: chunkable(&content.text),
            content,
            metrics,
            chunks: Vec::new(),
            spares: Vec::new(),
            // 日本語は1字3バイト
            density: 1. / (columns * 3.),
        }
    }

    /// 組んである所の終わり（バイト）。
    pub fn laid_bytes(&self) -> usize {
        self.chunks.last().map_or(0, Chunk::end)
    }

    /// 組んである行の数。
    pub fn laid_lines(&self) -> usize {
        self.chunks
            .last()
            .map_or(0, |chunk| chunk.first_line + chunk.body.lines)
    }

    /// 組んだ切れのどれかが、組めなくて飾りや字を外して組み直したものか（#91）。
    pub fn degraded(&self) -> bool {
        self.chunks.iter().any(|chunk| chunk.body.degraded)
    }

    /// 段落の終わりまで組んだか。
    pub fn is_complete(&self) -> bool {
        self.content.text.is_empty() || self.chunks.last().is_some_and(|c| c.body.complete)
    }

    /// 行の数。まだ組んでいない所があれば、組んである所の密度から見積もる。組んだ行より少なくはならない。
    pub fn line_count(&self) -> usize {
        let laid = self.laid_lines();
        if self.is_complete() {
            return laid.max(1);
        }
        let rest = (self.content.text.len() - self.laid_bytes()) as f32;
        (laid + (rest * self.density).ceil() as usize).max(laid + 1)
    }

    pub(crate) fn push(&mut self, body: Body) {
        let (start, first_line) = (self.laid_bytes(), self.laid_lines());
        self.chunks.push(Chunk {
            start,
            first_line,
            body: Arc::new(body),
        });
        let laid = self.laid_bytes();
        if laid > 0 {
            self.density = self.laid_lines() as f32 / laid as f32;
        }
    }

    /// 組み終えた所の次から、前の本文で組んであった切れが使えれば、そのまま使う。使えたら `true`。
    pub(crate) fn adopt(&mut self) -> bool {
        let laid = self.laid_bytes();
        let skip = self.spares.partition_point(|chunk| chunk.start < laid);
        self.spares.drain(..skip);
        if self.spares.first().map(|chunk| chunk.start) != Some(laid) {
            return false;
        }
        let hashes = mark_hashes(&self.spares, &self.content.marks);
        let mut end = laid;
        let mut adopted = 0;
        for (chunk, hash) in self.spares.iter().zip(hashes) {
            if chunk.start != end || chunk.body.marks != hash {
                break;
            }
            end = chunk.end();
            adopted += 1;
        }
        if adopted == 0 {
            // この切れは、飾りが変わっていて使えない
            self.spares.remove(0);
            return false;
        }
        let rest = self.spares.split_off(adopted);
        let mut first_line = self.laid_lines();
        for mut chunk in std::mem::replace(&mut self.spares, rest) {
            chunk.first_line = first_line;
            first_line += chunk.body.lines;
            self.chunks.push(chunk);
        }
        let laid = self.laid_bytes();
        if laid > 0 {
            self.density = self.laid_lines() as f32 / laid as f32;
        }
        true
    }

    /// 本文が変わったあとの組みを、使える切れを残して作る。使えない所は、あとから組む。
    ///
    /// 切れを使えるのは、組むために渡した本文と飾りが、新しい本文でも同じときだけ。変わった所より前の
    /// 切れは、そのまま残す。後ろの切れは、始まりを今の位置にずらしてとっておき、組み直した切れの
    /// 終わりと始まりが重なったら [`Self::adopt`] が使う。終わりまで組んだ切れは終わりの形に左右される
    /// ので、本文の終わりが変わったら使えない。
    pub(crate) fn rebase(self, new: Arc<Content>) -> Self {
        let old = &self.content;
        let (old_len, new_len) = (old.text.len(), new.text.len());
        let prefix = common_prefix(&old.text, &new.text);
        let suffix = common_suffix(&old.text, &new.text);
        // 飾りだけが変わったときは、本文はまるごと同じ
        let same_text = prefix == old_len && old_len == new_len;

        let text_ok =
            |chunk: &Chunk| chunk.window_end() <= prefix && (!chunk.body.complete || same_text);
        let candidates = self
            .chunks
            .iter()
            .take_while(|chunk| text_ok(chunk))
            .count();
        let hashes = mark_hashes(&self.chunks[..candidates], &new.marks);
        let kept = self.chunks[..candidates]
            .iter()
            .zip(hashes)
            .take_while(|(chunk, hash)| chunk.body.marks == *hash)
            .count();

        // 変わった所より前の切れだけを、そのまま残す
        let mut chunks = self.chunks;
        let behind: Vec<Chunk> = chunks.drain(kept..).collect();
        let mut spares = Vec::new();
        for mut chunk in behind.into_iter().chain(self.spares) {
            if chunk.start + suffix >= old_len {
                chunk.start = chunk.start + new_len - old_len;
                spares.push(chunk);
            } else if text_ok(&chunk) {
                spares.push(chunk);
            }
        }
        let chunkable = if self.chunkable {
            chunkable(&new.text[prefix..new_len.saturating_sub(suffix).max(prefix)])
        } else {
            chunkable(&new.text)
        };
        if !chunkable {
            chunks.clear();
            spares.clear();
        }
        Self {
            content: new,
            metrics: self.metrics,
            chunks,
            spares,
            chunkable,
            density: self.density,
        }
    }
}

/// 切れに分けてよい本文か。右から左へ書く字や向きを変える制御文字は、離れた所の字で並びが決まるので、
/// そういう字があれば分けない。
pub(crate) fn chunkable(text: &str) -> bool {
    !text.chars().any(bidirectional)
}

fn bidirectional(ch: char) -> bool {
    matches!(ch,
        '\u{590}'..='\u{8ff}'
        | '\u{200e}' | '\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2066}'..='\u{2069}'
        | '\u{fb1d}'..='\u{fdff}'
        | '\u{fe70}'..='\u{feff}'
        | '\u{10800}'..='\u{10fff}'
        | '\u{1e800}'..='\u{1efff}')
}

/// 先頭から同じバイト数。8バイトずつ見る。
fn same_head(a: &[u8], b: &[u8]) -> usize {
    let len = a.len().min(b.len());
    let mut at = 0;
    while at + 8 <= len && a[at..at + 8] == b[at..at + 8] {
        at += 8;
    }
    while at < len && a[at] == b[at] {
        at += 1;
    }
    at
}

/// 終わりから同じバイト数。8バイトずつ見る。
fn same_tail(a: &[u8], b: &[u8]) -> usize {
    let len = a.len().min(b.len());
    let mut at = 0;
    while at + 8 <= len && a[a.len() - at - 8..a.len() - at] == b[b.len() - at - 8..b.len() - at] {
        at += 8;
    }
    while at < len && a[a.len() - at - 1] == b[b.len() - at - 1] {
        at += 1;
    }
    at
}

/// 先頭から同じ長さ。文字の境目で止める。
pub(crate) fn common_prefix(a: &str, b: &str) -> usize {
    let same = same_head(a.as_bytes(), b.as_bytes());
    (0..=same)
        .rev()
        .find(|at| a.is_char_boundary(*at) && b.is_char_boundary(*at))
        .unwrap_or(0)
}

/// 終わりから同じ長さ。文字の境目で止める。
pub(crate) fn common_suffix(a: &str, b: &str) -> usize {
    let same = same_tail(a.as_bytes(), b.as_bytes());
    (0..=same)
        .rev()
        .find(|len| a.is_char_boundary(a.len() - len) && b.is_char_boundary(b.len() - len))
        .unwrap_or(0)
}

/// 飾り1つの印。範囲は切れの始めから測る。
pub(crate) fn mark_hash(range: Range<usize>, kind: &MarkKind) -> u64 {
    let mut hasher = DefaultHasher::new();
    (range.start, range.end).hash(&mut hasher);
    match kind {
        MarkKind::Ruby(reading) => (0u8, reading).hash(&mut hasher),
        MarkKind::Emphasis => 1u8.hash(&mut hasher),
        MarkKind::Upright => 2u8.hash(&mut hasher),
        MarkKind::Anchor(_) => return 0,
    }
    hasher.finish()
}

/// 切れごとに、組むために渡す飾りの印を作る。`marks` は本文の位置で、`chunks` の位置と同じものさし。
pub(crate) fn mark_hashes(chunks: &[Chunk], marks: &[Mark]) -> Vec<u64> {
    let mut out = vec![0u64; chunks.len()];
    // 切れの窓の終わりは、前から後ろへ増えるとは限らないので、先頭からの最大を使う
    let mut reach = 0;
    let reaches: Vec<usize> = chunks
        .iter()
        .map(|chunk| {
            reach = reach.max(chunk.window_end());
            reach
        })
        .collect();
    for mark in marks {
        if matches!(mark.kind, MarkKind::Anchor(_)) {
            continue;
        }
        let Range { start, end } = mark.range;
        let from = reaches.partition_point(|reach| *reach <= start);
        let to = chunks.partition_point(|chunk| chunk.start < end);
        for index in from..to.max(from) {
            let chunk = &chunks[index];
            if chunk.window_end() <= start {
                continue;
            }
            let local =
                start.max(chunk.start) - chunk.start..end.min(chunk.window_end()) - chunk.start;
            out[index] = out[index].wrapping_add(mark_hash(local, &mark.kind));
        }
    }
    out
}

impl ParagraphLayout {
    /// 組んである切れの中身の印。組み直していない切れは、同じ印のまま。
    #[doc(hidden)]
    pub fn chunk_ids(&self) -> Vec<usize> {
        self.chunks.iter().map(|chunk| chunk.body.id).collect()
    }

    /// 組んである字形すべて。位置は段落の始めから測る。
    pub fn glyphs(&self) -> Vec<Glyph> {
        self.glyphs_between(f32::MIN, f32::MAX).collect()
    }

    /// `block` が `from..to` の近くにある字形。切れと行の単位で絞るので、外れたものも入る。
    /// 描く側が、範囲に入るかを確かめる。
    pub fn glyphs_between(&self, from: f32, to: f32) -> impl Iterator<Item = Glyph> + '_ {
        let pitch = self.metrics.line_pitch;
        // ルビや傍点は、行の位置から1行ぶん手前まで出る
        let (low, high) = (from / pitch - 2., to / pitch + 2.);
        self.chunks.iter().flat_map(move |chunk| {
            let first = chunk.first_line as f32;
            let lines = chunk.body.lines as f32;
            let outside = first + lines < low || high < first;
            let (lo, hi) = if outside {
                (0, 0)
            } else {
                let local = |line: f32| (line - first).clamp(0., lines + 1.) as u32;
                (local(low.floor()), local(high.ceil()))
            };
            let glyphs = &chunk.body.glyphs;
            let begin = glyphs.partition_point(|laid| laid.line < lo);
            let finish = glyphs.partition_point(|laid| laid.line <= hi);
            glyphs[begin..finish.max(begin)]
                .iter()
                .map(move |laid| Glyph {
                    block: (chunk.first_line + laid.line as usize) as f32 * pitch
                        + laid.glyph.block,
                    ..laid.glyph
                })
        })
    }

    fn line_center(&self, line: &jlreq::TextLine) -> f32 {
        let half = self.metrics.font_size / 2.;
        if self.metrics.vertical {
            line.origin().x() - half
        } else {
            line.origin().y() + half
        }
    }

    /// 切れの中で、`inline`・`block` の点がある行の番号。捨てた行は数えない。
    ///
    /// 縦中横のように行より幅の広い字形は、中心が隣の行の中心のほうに近いことがあるので、まず点を含む
    /// 行を探す。無ければ、`block` に一番近い行にする。
    fn line_at(&self, body: &Body, inline: f32, block: f32) -> usize {
        let lines = || body.text.lines().iter().take(body.lines).enumerate();
        let distance = |line: &jlreq::TextLine| (self.line_center(line) - block).abs();
        let point = if self.metrics.vertical {
            Point::try_new(block, inline)
        } else {
            Point::try_new(inline, block)
        };
        let containing = point.ok().and_then(|point| {
            lines()
                .filter(|(_, line)| line.bounds().contains(point))
                .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))
        });
        containing
            .or_else(|| lines().min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b))))
            .map_or(0, |(index, _)| index)
    }

    /// カーソルを置く切れと、切れの中の位置。切れの境目では、`Downstream` は前の切れの終わり、
    /// `Upstream` は後ろの切れの始まり。
    fn locate(&self, byte: usize, affinity: Affinity) -> Option<(&Chunk, usize)> {
        let at = self.chunks.partition_point(|chunk| chunk.start <= byte);
        let chunk = self.chunks.get(at.checked_sub(1)?)?;
        if byte == chunk.start && affinity == Affinity::Downstream && at >= 2 {
            let before = &self.chunks[at - 2];
            return Some((before, before.body.len));
        }
        Some((chunk, (byte - chunk.start).min(chunk.body.len)))
    }

    /// 行の番号と、行の中の位置。`Upstream` は後ろの文字の始まり、`Downstream` は前の文字の終わり。
    ///
    /// 段落の始めと終わりには片側の文字しかないので、その文字の側に置く。組んでいない所は、組んである
    /// 最後の位置に置く。
    pub fn caret(&self, byte: usize, affinity: Affinity) -> Span {
        let other = if affinity == Affinity::Upstream {
            Affinity::Downstream
        } else {
            Affinity::Upstream
        };
        let found = [affinity, other].into_iter().find_map(|affinity| {
            let (chunk, local) = self.locate(byte, affinity)?;
            let text = &chunk.body.text;
            let rect = text.caret_rect(local, affinity)?;
            let (inline, block) = if self.metrics.vertical {
                (rect.y(), rect.x() + rect.width() / 2.)
            } else {
                (rect.x(), rect.y() + rect.height() / 2.)
            };
            // 「——」のように複数の文字で1つの字形になるときは、字形を文字数で割った所に置く
            let joined = text.glyphs().find(|glyph| {
                let range = glyph.source_range();
                glyph.annotation().is_none() && range.start < local && local < range.end
            });
            let inline = joined.map_or(inline, |glyph| {
                let (cell, range) = (glyph.cell_bounds(), glyph.source_range());
                let (start, extent) = if self.metrics.vertical {
                    (cell.y(), cell.height())
                } else {
                    (cell.x(), cell.width())
                };
                start + extent * (local - range.start) as f32 / range.len() as f32
            });
            Some((
                chunk.first_line + self.line_at(&chunk.body, inline, block),
                inline,
            ))
        });
        let (line, inline) = found.unwrap_or((0, 0.));
        Span {
            line,
            start: inline,
            end: inline,
        }
    }

    pub fn selection(&self, range: Range<usize>) -> Vec<Span> {
        let mut spans = Vec::new();
        let first = self
            .chunks
            .partition_point(|chunk| chunk.end() <= range.start);
        for chunk in self.chunks.iter().skip(first) {
            if chunk.start > range.end || chunk.start == range.end && !range.is_empty() {
                break;
            }
            let from = range.start.max(chunk.start) - chunk.start;
            let to = range
                .end
                .min(chunk.end())
                .saturating_sub(chunk.start)
                .max(from);
            for rect in chunk.body.text.selection_rects(from..to) {
                let (start, extent, block) = if self.metrics.vertical {
                    (rect.y(), rect.height(), rect.x() + rect.width() / 2.)
                } else {
                    (rect.x(), rect.width(), rect.y() + rect.height() / 2.)
                };
                spans.push(Span {
                    line: chunk.first_line + self.line_at(&chunk.body, start + extent / 2., block),
                    start,
                    end: start + extent,
                });
            }
            if range.is_empty() {
                break;
            }
        }
        spans
    }

    /// 行の番号と行の中の位置にある字の、バイト位置と向き。組んである最後の行より後ろなら、その行を使う。
    pub fn hit(&self, line: usize, inline: f32) -> (usize, Affinity) {
        let at = self
            .chunks
            .partition_point(|chunk| chunk.first_line <= line);
        let Some(chunk) = self.chunks.get(at.wrapping_sub(1)) else {
            return (0, Affinity::Downstream);
        };
        let text = &chunk.body.text;
        let local = (line - chunk.first_line).min(chunk.body.lines.saturating_sub(1));
        let Some(found) = text.lines().get(local) else {
            return (chunk.start, Affinity::Downstream);
        };
        let block = self.line_center(found);
        // 行の外を指すと、jlreq は一番近い行を、行の長さの差で選ぶ。ぶら下げた句読点で長くなった別の行が
        // 選ばれるので、行の中に収める
        let bounds = found.bounds();
        let (start, extent) = if self.metrics.vertical {
            (bounds.y(), bounds.height())
        } else {
            (bounds.x(), bounds.width())
        };
        let inline = inline.clamp(start.max(0.), (start + extent).max(0.));
        let (x, y) = if self.metrics.vertical {
            (block, inline)
        } else {
            (inline, block)
        };
        Point::try_new(x, y).map_or((0, Affinity::Downstream), |point| {
            let hit = text.hit_test(point);
            (
                chunk.start + hit.byte_offset().min(chunk.body.len),
                hit.affinity(),
            )
        })
    }

    pub fn next_grapheme(&self, byte: usize) -> Option<usize> {
        let at = self.chunks.partition_point(|chunk| chunk.start <= byte);
        let chunk = self.chunks.get(at.checked_sub(1)?)?;
        if byte >= chunk.end() {
            return None;
        }
        let next = chunk.body.text.next_grapheme_boundary(byte - chunk.start)?;
        Some(chunk.start + next.min(chunk.body.len))
    }

    pub fn prev_grapheme(&self, byte: usize) -> Option<usize> {
        if byte == 0 {
            return None;
        }
        let at = self.chunks.partition_point(|chunk| chunk.end() < byte);
        let Some(chunk) = self.chunks.get(at) else {
            return (byte > self.content.text.len() && self.is_complete())
                .then_some(self.content.text.len());
        };
        let previous = chunk.body.text.prev_grapheme_boundary(byte - chunk.start)?;
        Some(chunk.start + previous)
    }

    /// `byte` の文字を含む単語。`boundaries` は単語の切れ目で、無ければ文字の種類で区切る。
    pub fn word(&self, byte: usize, boundaries: Option<&[usize]>) -> Option<Range<usize>> {
        let at = self.chunks.partition_point(|chunk| chunk.start <= byte);
        let index = at.checked_sub(1)?;
        let chunk = &self.chunks[index];
        if byte >= chunk.end() {
            return None;
        }
        let in_chunk = |chunk: &Chunk, local: usize| {
            let text = &chunk.body.text;
            let found = match boundaries {
                Some(boundaries) => {
                    let shifted = boundaries
                        .iter()
                        .filter_map(|at| at.checked_sub(chunk.start));
                    text.word_range_in(local, shifted)
                }
                None => text.word_range_at(local),
            }?;
            Some(chunk.start + found.start..chunk.start + found.end.min(chunk.body.len))
        };
        let mut word = in_chunk(chunk, byte - chunk.start)?;
        // 切れの境目は、単語の切れ目とは限らない
        let mut before = index;
        while word.start == self.chunks[before].start && before > 0 {
            before -= 1;
            let previous = &self.chunks[before];
            match in_chunk(previous, previous.body.len.saturating_sub(1)) {
                Some(found) if found.end == previous.end() => word.start = found.start,
                _ => break,
            }
        }
        let mut after = index;
        while word.end == self.chunks[after].end() && after + 1 < self.chunks.len() {
            after += 1;
            match in_chunk(&self.chunks[after], 0) {
                Some(found) if found.start == self.chunks[after].start => word.end = found.end,
                _ => break,
            }
        }
        Some(word)
    }
}

impl Body {
    /// 新しい切れの通し番号。
    pub fn serial() -> usize {
        NEXT_BODY.fetch_add(1, Ordering::Relaxed)
    }
}
