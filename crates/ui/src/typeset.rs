//! 短い文を、本文と同じ組版（`tategaki`）で、縦書きか横書きに組んで描く。本棚の背の題名（縦書き）と、
//! 開いた本の文の続き（作品の書き方に合わせる）に使う。
//!
//! 字形は、「ー」や「…」の向きも禁則も、本文と同じになる。組んだ結果は、書体・文字・書き方・大きさ・
//! 送り・長さ・行の数・切り方ごとに覚えるので、本棚を送るたびに組み直さない。

use std::{cell::Cell, cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{App, GlyphId, Hsla, IntoElement, Styled as _, Window, canvas, font, px, radians};
use model::Content;
use tategaki::{Glyph, GlyphKind, Metrics, Typesetter};

use crate::{
    BODY, Titling,
    fontset::{body_core, title_bytes, title_font},
    look::Kind,
    shelf::shown_title,
};

/// 組む書体。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// 本文の明朝
    Body,
    /// 見た目の題名用。その書体が届いていて、字が全部入っているときだけ使い、ほかは明朝
    /// （1つの題名の中で、書体が混ざらないようにする。決め方は [`crate::title_font`]）
    Title(Kind),
}

/// 書き方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flow {
    Vertical,
    Horizontal,
}

impl Flow {
    /// 作品が横書きか、から。
    pub fn of(horizontal: bool) -> Self {
        if horizontal {
            Flow::Horizontal
        } else {
            Flow::Vertical
        }
    }
}

/// 組み方。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    pub flow: Flow,
    pub size: f32,
    /// 行から行への送り
    pub pitch: f32,
    /// 1行の長さ（縦書きでは高さ、横書きでは幅）
    pub extent: f32,
    /// 入らなければ、`keep` に従って切る行の数
    pub max_lines: usize,
}

impl From<Titling> for Spec {
    /// 背の題名は、いつも縦書き。
    fn from(titling: Titling) -> Self {
        Spec {
            flow: Flow::Vertical,
            size: titling.size,
            pitch: titling.pitch,
            extent: titling.extent,
            max_lines: titling.max_lines,
        }
    }
}

/// 入らないときに、どちらを残すか。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Keep {
    /// 頭を残し、「…」で終える（題名）
    Head,
    /// 終わりを残し、頭を落とす。「…」は付けない（文の続き）
    Tail,
}

/// 覚えておく組んだ結果の数。超えたら、全部捨てて覚え直す。
const REMEMBERED: usize = 512;

/// 入らなかった題名の終わりに付ける字。
const ELLIPSIS: char = '…';

/// 組んだ結果。
#[derive(Debug)]
pub struct Fitted {
    text: String,
    lines: usize,
    flow: Flow,
    size: f32,
    pitch: f32,
    extent: f32,
    family: &'static str,
    glyphs: Vec<Glyph>,
}

impl Fitted {
    /// 実際に出す文字。入らなくて切ったときは、切ったあと（題名なら「…」付き）。
    pub fn text(&self) -> &str {
        &self.text
    }

    /// 行（縦書きでは列）の数。
    pub fn lines(&self) -> usize {
        self.lines
    }

    pub fn flow(&self) -> Flow {
        self.flow
    }

    /// 行をまたぐ向きの大きさ（行の数 × 送り）。縦書きでは幅、横書きでは高さ。
    pub fn breadth(&self) -> f32 {
        self.lines as f32 * self.pitch
    }

    /// 幅。
    pub fn width(&self) -> f32 {
        match self.flow {
            Flow::Vertical => self.breadth(),
            Flow::Horizontal => self.extent,
        }
    }

    /// 高さ。
    pub fn height(&self) -> f32 {
        match self.flow {
            Flow::Vertical => self.extent,
            Flow::Horizontal => self.breadth(),
        }
    }

    pub fn size(&self) -> f32 {
        self.size
    }

    /// 行の長さ（縦書きでは高さ、横書きでは幅）。
    pub fn extent(&self) -> f32 {
        self.extent
    }

    pub fn glyphs(&self) -> &[Glyph] {
        &self.glyphs
    }

    /// 組んだ書体の名前（gpui に登録した名前）。
    pub fn family(&self) -> &'static str {
        self.family
    }
}

type Key = (&'static str, String, Flow, [u32; 3], usize, Keep);

struct Library {
    /// 書体ごとの組版。書体の名前で引く
    typesetters: HashMap<&'static str, Typesetter>,
    remembered: HashMap<Key, Rc<Fitted>>,
}

thread_local! {
    static LIBRARY: RefCell<Library> = RefCell::new(Library {
        typesetters: HashMap::new(),
        remembered: HashMap::new(),
    });
    static LAID: Cell<usize> = const { Cell::new(0) };
}

/// 組んだ回数の通算。覚えていた結果を使ったときは増えない。
pub fn laid() -> usize {
    LAID.get()
}

/// 覚えた結果を全部捨てる。書体が届いたときなど、組み直したいときに使う。
pub fn forget() {
    LIBRARY.with_borrow_mut(|library| library.remembered.clear());
}

/// 書体の名前と、そのバイト列。題名用が使えなければ、明朝。
fn pick(face: Face, text: &str) -> Option<(&'static str, &'static [u8])> {
    if let Face::Title(kind) = face {
        // 切ったあとに付ける「…」も入っている書体だけを使う
        let probe = format!("{text}{ELLIPSIS}");
        let family = title_font(kind, &probe);
        if family != BODY
            && let Some(bytes) = title_bytes(kind)
        {
            return Some((family, bytes));
        }
    }
    Some((BODY, body_core()?))
}

fn chars_of(text: &str, range: std::ops::Range<usize>) -> String {
    text.chars().skip(range.start).take(range.len()).collect()
}

/// 組む。本文の核が無いか組めなければ、何も出さない（行0）。
fn lay(
    typesetter: &mut Typesetter,
    metrics: Metrics,
    text: &str,
    with_glyphs: bool,
) -> Option<(usize, Vec<Glyph>)> {
    if typesetter.metrics() != metrics {
        typesetter.set_metrics(metrics).ok()?;
    }
    let layout = typesetter.layout(&Content::plain(text)).ok()?;
    let glyphs = if with_glyphs {
        layout.glyphs()
    } else {
        Vec::new()
    };
    Some((layout.line_count(), glyphs))
}

/// `text` を `spec` に組む。行は `spec.max_lines` までで、1行の長さは `extent`、行の送りは `pitch`。
///
/// 入らなければ `keep` に従って切る。頭を残すときは、頭から n 字と「…」が `max_lines` 行に入る最大の n を、
/// 終わりを残すときは、頭を落として入る最小の開始位置を、二分探索で探す。空の文字は行0。
pub fn fit(text: &str, face: Face, spec: Spec, keep: Keep) -> Rc<Fitted> {
    let Spec {
        flow,
        size,
        pitch,
        extent,
        max_lines,
    } = spec;
    let Some((family, bytes)) = pick(face, text) else {
        return Rc::new(Fitted {
            text: String::new(),
            lines: 0,
            flow,
            size,
            pitch,
            extent,
            family: BODY,
            glyphs: Vec::new(),
        });
    };
    let key: Key = (
        family,
        text.to_owned(),
        flow,
        [size.to_bits(), pitch.to_bits(), extent.to_bits()],
        max_lines,
        keep,
    );
    LIBRARY.with_borrow_mut(|library| {
        if let Some(found) = library.remembered.get(&key) {
            return found.clone();
        }
        if library.remembered.len() >= REMEMBERED {
            library.remembered.clear();
        }
        LAID.set(LAID.get() + 1);
        let metrics = Metrics {
            font_size: size,
            line_pitch: pitch,
            line_extent: extent,
            vertical: flow == Flow::Vertical,
        };
        let typesetter = library.typesetters.entry(family).or_insert_with(|| {
            // 組版は書体の写しを持つ。同じ書体では1つだけ作る
            Typesetter::new(bytes.to_vec(), metrics).expect("書体を読める")
        });
        let (shown, lines, glyphs) =
            cut(typesetter, metrics, text, max_lines, keep).unwrap_or_default();
        let fitted = Rc::new(Fitted {
            text: shown,
            lines,
            flow,
            size,
            pitch,
            extent,
            family,
            glyphs,
        });
        library.remembered.insert(key, fitted.clone());
        fitted
    })
}

/// 切った文字と、行の数と、字形。
fn cut(
    typesetter: &mut Typesetter,
    metrics: Metrics,
    text: &str,
    max_lines: usize,
    keep: Keep,
) -> Option<(String, usize, Vec<Glyph>)> {
    if text.is_empty() || max_lines == 0 {
        return Some((String::new(), 0, Vec::new()));
    }
    let (lines, glyphs) = lay(typesetter, metrics, text, true)?;
    if lines <= max_lines {
        return Some((text.to_owned(), lines, glyphs));
    }
    let total = text.chars().count();
    let fits = |typesetter: &mut Typesetter, shown: &str| {
        lay(typesetter, metrics, shown, false).is_some_and(|(lines, _)| lines <= max_lines)
    };
    let shown = match keep {
        Keep::Head => {
            // 頭から n 字と「…」が入る最大の n。0字（「…」だけ）は入るものとする
            let head = |n: usize| {
                let head = chars_of(text, 0..n);
                format!("{}{ELLIPSIS}", head.trim_end())
            };
            let (mut fit, mut over) = (0, total);
            while over - fit > 1 {
                let middle = fit + (over - fit) / 2;
                if fits(typesetter, &head(middle)) {
                    fit = middle;
                } else {
                    over = middle;
                }
            }
            head(fit)
        }
        Keep::Tail => {
            // 頭を n 字落として入る最小の n。全部落とした（空）は入るものとする
            let tail = |n: usize| chars_of(text, n..total);
            let (mut over, mut fit) = (0, total);
            while fit - over > 1 {
                let middle = over + (fit - over) / 2;
                if fits(typesetter, &tail(middle)) {
                    fit = middle;
                } else {
                    over = middle;
                }
            }
            tail(fit).trim_start().to_owned()
        }
    };
    if shown.is_empty() {
        return Some((shown, 0, Vec::new()));
    }
    let (lines, glyphs) = lay(typesetter, metrics, &shown, true)?;
    Some((shown, lines, glyphs))
}

/// 題名を組む。空の題名は [`crate::UNTITLED`]。入らなければ、頭を残して「…」で終える。
pub fn fit_title(title: &str, face: Face, titling: Titling) -> Rc<Fitted> {
    fit(shown_title(title), face, titling.into(), Keep::Head)
}

/// 組んだ結果を描く要素。大きさは [`Fitted::width`]・[`Fitted::height`]。
/// 字形は、本文（`editor-view`）と同じ向きで置く。縦書きは、行を右から左へ、字を上から下へ。
/// 横書きは、行を上から下へ、字を左から右へ。
pub fn draw(fitted: &Rc<Fitted>, color: Hsla) -> impl IntoElement + use<> {
    let fitted = fitted.clone();
    let (width, height) = (fitted.width(), fitted.height());
    canvas(
        |_, _, _| (),
        move |bounds, (), window: &mut Window, _: &mut App| {
            let font_id = window.text_system().resolve_font(&font(fitted.family));
            for glyph in &fitted.glyphs {
                let rotation = match glyph.kind {
                    GlyphKind::Upright => 0.,
                    GlyphKind::Rotated => std::f32::consts::FRAC_PI_2,
                };
                let origin = match fitted.flow {
                    Flow::Vertical => gpui::point(
                        bounds.right() - px(glyph.block),
                        bounds.top() + px(glyph.inline),
                    ),
                    Flow::Horizontal => gpui::point(
                        bounds.left() + px(glyph.inline),
                        bounds.top() + px(glyph.block),
                    ),
                };
                let painted = window.paint_glyph_rotated(
                    origin,
                    font_id,
                    GlyphId(glyph.id),
                    px(glyph.size),
                    color,
                    radians(rotation),
                );
                if let Err(error) = painted {
                    log::error!("文字を描けません：{error:#}");
                }
            }
        },
    )
    .w(px(width))
    .h(px(height))
}
