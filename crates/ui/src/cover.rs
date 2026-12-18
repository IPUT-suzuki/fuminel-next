//! 表紙のカード。表紙の格子（#391）の1枚。縦横 3:4 の面に、横書きの題名（4行まで）と、字数・最後に書いた日を出す。
//!
//! 地の色は、見た目ごとの色の組から本の名前で決める（[`crate::Skin::cover`]）。題名の折り返しは、辞書を使わず、
//! 字の種類の切り替わりと助詞を目印にした文節の近似（[`phrases`]）で決める。折った行は1行ずつ、本文と同じ組版で組む。

use gpui::{
    App, ClickEvent, Div, ElementId, Hsla, InteractiveElement as _, ParentElement as _,
    Styled as _, Window, div, hsla, px,
};
use gpui_base::Button;

use crate::{
    book::{Marks, mark},
    grid::lead_height,
    kit::{black, frame, shadow},
    look::{Kind, Part, Skin, skin},
    shelf::UNTITLED,
    theme::is_narrow,
    typeset::{self, Face, Flow, Keep, Spec},
};

/// 題名の最大の行数。
pub const COVER_LINES: usize = 4;

/// 表紙の余白。
const PAD: f32 = 14.;

/// 文の続きの字の大きさ・行の送り・行の数。
const EXCERPT_SIZE: f32 = 11.;
const EXCERPT_PITCH: f32 = 16.;
const EXCERPT_LINES: usize = 3;

/// 表紙の中身。
pub struct Cover {
    /// 作品の名前。表紙の色を決める
    pub name: String,
    pub title: String,
    /// 字数（「3,210字」）
    pub count: Option<String>,
    /// 最後に書いた日（「12月8日」）
    pub date: Option<String>,
    /// 文の続き（本文の頭）。題名の下に、3行まで薄く出す
    pub excerpt: Option<String>,
    /// 幅。高さは 4/3 倍
    pub width: f32,
    /// 描いた場所を書き込む入れ物（試験の `probe` が読む）。`book` は表紙の全体、`title` は題名の行の欄
    pub marks: Marks,
}

/// 表紙の高さ（幅の 4/3）。
pub fn cover_height(width: f32) -> f32 {
    (width * 4. / 3.).round()
}

/// 題名の字の大きさ。
fn title_size(width: f32) -> f32 {
    (width * 0.11).clamp(13., 18.)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// ひらがな
    Hira,
    /// カタカナ・長音
    Kata,
    /// 漢字・々
    Kanji,
    /// 英数
    Alnum,
    /// 開く括弧
    Open,
    /// 閉じる括弧・句読点
    Close,
    Space,
    Other,
}

fn class(c: char) -> Class {
    match c {
        '\u{3041}'..='\u{309f}' => Class::Hira,
        '\u{30a1}'..='\u{30ff}' => Class::Kata,
        '\u{4e00}'..='\u{9fff}' | '々' | '〆' | '\u{3400}'..='\u{4dbf}' => Class::Kanji,
        'a'..='z'
        | 'A'..='Z'
        | '0'..='9'
        | '\u{ff10}'..='\u{ff19}'
        | '\u{ff21}'..='\u{ff3a}'
        | '\u{ff41}'..='\u{ff5a}' => Class::Alnum,
        '「' | '『' | '（' | '(' | '\u{ff3b}' | '【' | '〈' | '《' => Class::Open,
        '」' | '』' | '）' | ')' | '\u{ff3d}' | '】' | '〉' | '》' | '、' | '。' | '\u{ff0c}'
        | '\u{ff0e}' | '\u{ff01}' | '\u{ff1f}' | '!' | '?' | ',' | '.' | '…' | '\u{ff1a}'
        | '\u{ff1b}' => Class::Close,
        ' ' | '\u{3000}' => Class::Space,
        _ => Class::Other,
    }
}

/// 名詞のあとに付く、1字の助詞。
fn particle(c: char) -> bool {
    matches!(
        c,
        'は' | 'が' | 'を' | 'に' | 'で' | 'と' | 'も' | 'の' | 'へ' | 'や'
    )
}

/// 文節の切れ目の近似。辞書は使わない。切れ目は、次のところだけ。
///
/// - 句読点・閉じる括弧の直後、開く括弧の直前、空白の直後
/// - ひらがなから、漢字・カタカナ・英数に変わるところ（「お」「ご」が頭に付くときは切らない）
/// - 漢字・カタカナ・英数どうしが変わるところ（漢字からひらがなは切らない。送りがな・助詞が離れるため）
/// - 漢字・カタカナ・英数・括弧のあとの1字の助詞（は・が・を・に・で・と・も・の・へ・や）の直後。
///   次がひらがなで、助詞でないときだけ
pub fn phrases(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut now = String::new();
    for (at, &c) in chars.iter().enumerate() {
        if at > 0 && breaks(&chars, at) {
            out.push(std::mem::take(&mut now));
        }
        now.push(c);
    }
    if !now.is_empty() {
        out.push(now);
    }
    out
}

/// `at` の直前で切るか。
fn breaks(chars: &[char], at: usize) -> bool {
    let (prev, next) = (chars[at - 1], chars[at]);
    let (a, b) = (class(prev), class(next));
    match (a, b) {
        (Class::Close | Class::Space, _) => true,
        (_, Class::Open) => true,
        (Class::Hira, Class::Kanji | Class::Kata | Class::Alnum) => {
            // 頭の「お」「ご」は、あとの語にくっつける
            let prefix =
                matches!(prev, 'お' | 'ご') && (at == 1 || class(chars[at - 2]) != Class::Hira);
            !prefix
        }
        (Class::Hira, Class::Hira) => {
            // 名詞のあとの1字の助詞のあと
            at >= 2 && particle(prev) && class(chars[at - 2]) != Class::Hira && !particle(next)
        }
        (Class::Kanji, Class::Kata | Class::Alnum)
        | (Class::Kata, Class::Kanji | Class::Alnum)
        | (Class::Alnum, Class::Kanji | Class::Kata) => true,
        _ => false,
    }
}

/// 字の幅（半角を1、全角を2とする）。
fn units(c: char) -> usize {
    if c.is_ascii() { 1 } else { 2 }
}

fn width_of(text: &str) -> usize {
    text.chars().map(units).sum()
}

/// 行頭に置かない字。
fn not_at_start(c: char) -> bool {
    matches!(class(c), Class::Close)
        || matches!(
            c,
            'ー' | 'ゃ'
                | 'ゅ'
                | 'ょ'
                | 'っ'
                | 'ぁ'
                | 'ぃ'
                | 'ぅ'
                | 'ぇ'
                | 'ぉ'
                | 'ゎ'
                | 'ャ'
                | 'ュ'
                | 'ョ'
                | 'ッ'
                | 'ァ'
                | 'ィ'
                | 'ゥ'
                | 'ェ'
                | 'ォ'
                | 'ヮ'
                | '々'
        )
}

/// 長い文節を、`limit`（半角の数）に入る所で字ごとに切る。行頭に置かない字は次の行に送らず、前の字を道連れにする。
fn split_long(text: &str, limit: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let mut end = start;
        let mut used = 0;
        while end < chars.len() && used + units(chars[end]) <= limit {
            used += units(chars[end]);
            end += 1;
        }
        if end >= chars.len() {
            end = chars.len();
        } else {
            // 次の行頭が行頭に置かない字なら、前の字を連れていく。開く括弧で行を終えない
            while end > start + 1
                && (not_at_start(chars[end]) || class(chars[end - 1]) == Class::Open)
            {
                end -= 1;
            }
            if end == start {
                end = start + 1;
            }
        }
        out.push(chars[start..end].iter().collect());
        start = end;
    }
    out
}

/// 題名を、1行に半角 `limit` 字分まで入るように、文節で折る。文節が1行に入らなければ字で切る。
/// 行は `max_lines` まで。超えたときは、最後の行の終わりを「…」にする。行頭と行末の空白は落とす。
pub fn wrap(text: &str, limit: usize, max_lines: usize) -> Vec<String> {
    if limit < 2 || max_lines == 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for phrase in phrases(text) {
        let fits = |line: &str| width_of(line.trim_end()) + width_of(phrase.trim_end()) <= limit;
        if !line.is_empty() && !fits(&line) {
            lines.push(std::mem::take(&mut line));
        }
        if width_of(phrase.trim_end()) > limit {
            let mut pieces = split_long(phrase.trim_end(), limit).into_iter();
            if let Some(first) = pieces.next() {
                line.push_str(&first);
            }
            for piece in pieces {
                lines.push(std::mem::take(&mut line));
                line = piece;
            }
        } else {
            line.push_str(&phrase);
        }
    }
    if !line.trim().is_empty() {
        lines.push(line);
    }
    let mut lines: Vec<String> = lines
        .into_iter()
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        let last = lines.last_mut().expect("1行はある");
        while width_of(last) + 2 > limit && !last.is_empty() {
            last.pop();
        }
        while last.ends_with(|c: char| class(c) == Class::Open || class(c) == Class::Space) {
            last.pop();
        }
        last.push('…');
    }
    lines
}

fn faded(color: Hsla, by: f32) -> Hsla {
    hsla(color.h, color.s, color.l, color.a * by)
}

/// 表紙のカード。見た目は `Part::Book` に選ばれた見た目。押す動きは持たない（並べる側が足す）。
pub fn cover(spec: Cover, cx: &App) -> Div {
    let skin = skin(Part::Book, cx);
    let kind = skin.kind;
    let (ground, ink) = skin.cover(&spec.name);
    let size = title_size(spec.width);
    let pitch = (size * 1.35).round();
    let extent = spec.width - 2. * PAD;
    let limit = (extent / size * 2.).floor() as usize;
    let title = if spec.title.trim().is_empty() {
        UNTITLED
    } else {
        spec.title.trim()
    };
    let lines = wrap(title, limit, COVER_LINES).into_iter().map(|line| {
        let line_spec = Spec {
            flow: Flow::Horizontal,
            size,
            pitch,
            // 見積もりより少し広く組み、ここで勝手に折らない
            extent: extent + size,
            max_lines: 1,
        };
        let fitted = typeset::fit(&line, Face::Title(kind), line_spec, Keep::Head);
        div()
            .flex_none()
            .h(px(pitch))
            .child(typeset::draw(&fitted, ink))
    });
    let excerpt = spec
        .excerpt
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| {
            let line_spec = Spec {
                flow: Flow::Horizontal,
                size: EXCERPT_SIZE,
                pitch: EXCERPT_PITCH,
                extent,
                max_lines: EXCERPT_LINES,
            };
            let fitted = typeset::fit(text, Face::Body, line_spec, Keep::Head);
            div()
                .flex_none()
                .relative()
                .mt(px(6.))
                .child(typeset::draw(&fitted, faded(ink, 0.7)))
                .child(mark(&spec.marks.excerpt))
        });
    let meta = div()
        .flex_none()
        .flex()
        .flex_col()
        .font_family(kind.family())
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(faded(ink, 0.9))
        .children(spec.count.map(|text| div().child(text)))
        .children(spec.date.map(|text| div().child(text)));
    let base = div()
        .flex_none()
        .relative()
        .w(px(spec.width))
        .h(px(cover_height(spec.width)))
        .p(px(PAD))
        .flex()
        .flex_col()
        .justify_between()
        .overflow_hidden()
        .bg(ground)
        .child(mark(&spec.marks.book))
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .overflow_hidden()
                .children(lines)
                .child(mark(&spec.marks.title))
                .children(excerpt),
        )
        .child(meta);
    dressed(base, &skin)
}

/// 押せる表紙。押したときの動きは、呼ぶ側が `on_click` で足す。
pub fn cover_button(id: impl Into<ElementId>, spec: Cover, cx: &App) -> Button {
    let width = spec.width;
    Button::new(id)
        .flex_none()
        .relative()
        .w(px(width))
        .h(px(cover_height(width)))
        .cursor_pointer()
        .hover(|style| style.opacity(0.93))
        .child(cover(spec, cx))
}

/// 表紙の枠・角・影。見た目ごとに替える。
fn dressed(base: Div, skin: &Skin<'_>) -> Div {
    let c = skin.c;
    match skin.kind {
        Kind::Machine => base
            .rounded(skin.r(4.))
            .shadow(vec![shadow(0., 3., 0., 0., black(0.14))]),
        Kind::Morph => base.rounded(skin.r(22.)),
        Kind::Cursor => base.rounded(skin.r(6.)).border_1().border_color(c.line),
        Kind::Margin => base.rounded(skin.r(3.)).border_1().border_color(c.line),
        Kind::Dot => base.shadow(frame(c.line, 2.)),
    }
}

/// 「続きを書く」のボタンのために空ける幅。
const RESUME_RESERVE: f32 = 136.;

/// 最後に書いた本の、横長の1枚の中身。格子の前に1枚だけ置く。
pub struct Lead {
    /// 作品の名前。地の色を決める（格子の表紙と同じ色）
    pub name: String,
    pub title: String,
    pub count: Option<String>,
    pub date: Option<String>,
    /// 幅。高さは [`lead_height`]
    pub width: f32,
    pub marks: Marks,
}

/// 最後に書いた本の、横長の1枚。題名・字数・最後に書いた日と、「続きを書く」。
/// 題名の側と「続きを書く」のどちらを押しても、`on_open` が呼ばれる。
pub fn lead(
    spec: Lead,
    on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + Clone + 'static,
    window: &Window,
    cx: &App,
) -> Div {
    let skin = skin(Part::Book, cx);
    let kind = skin.kind;
    let narrow = is_narrow(window);
    let (ground, ink) = skin.cover(&spec.name);
    let size = if narrow { 18. } else { 22. };
    let extent = spec.width - 2. * LEAD_PAD - RESUME_RESERVE;
    let title = if spec.title.trim().is_empty() {
        UNTITLED
    } else {
        spec.title.trim()
    };
    let line_spec = Spec {
        flow: Flow::Horizontal,
        size,
        pitch: (size * 1.35).round(),
        extent,
        max_lines: 1,
    };
    let fitted = typeset::fit(title, Face::Title(kind), line_spec, Keep::Head);
    let meta = [spec.count, spec.date]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("・");
    let go = Button::new("lead-go")
        .flex_1()
        .min_w_0()
        .h_full()
        .flex_col()
        .items_start()
        .justify_center()
        .gap(px(4.))
        .overflow_hidden()
        .cursor_pointer()
        .font_family(kind.family())
        .text_color(ink)
        .on_click({
            let on_open = on_open.clone();
            move |event, window, cx| on_open(event, window, cx)
        })
        .child(
            div()
                .relative()
                .flex_none()
                .child(typeset::draw(&fitted, ink))
                .child(mark(&spec.marks.title)),
        )
        .children((!meta.is_empty()).then(|| {
            div()
                .flex_none()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(faded(ink, 0.9))
                .child(meta)
        }));
    let resume = crate::filled("resume", window, cx)
        .on_click(move |event, window, cx| on_open(event, window, cx))
        .child(mark(&spec.marks.resume))
        .child("続きを書く");
    let base = div()
        .flex_none()
        .relative()
        .w(px(spec.width))
        .h(px(lead_height(narrow)))
        .px(px(LEAD_PAD))
        .flex()
        .items_center()
        .gap(px(12.))
        .overflow_hidden()
        .bg(ground)
        .child(mark(&spec.marks.book))
        .child(go)
        .child(resume);
    dressed(base, &skin)
}

/// 横長の1枚の左右の余白。
const LEAD_PAD: f32 = 16.;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        color::{contrast, hex, on},
        look::{Tuning, apply},
    };

    const LONG: &str = "今日も魚をさばいていたら竜になつかれました";

    #[test]
    fn splits_at_phrase_boundaries() {
        assert_eq!(
            phrases(LONG),
            ["今日も", "魚を", "さばいていたら", "竜に", "なつかれました"]
        );
        // 漢字からひらがなは切らない（送りがな・助詞）
        assert_eq!(phrases("書く"), ["書く"]);
        // 「には」の途中で切らない
        assert_eq!(phrases("駅にはカフェ"), ["駅には", "カフェ"]);
        assert_eq!(phrases("お金をためる"), ["お金を", "ためる"]);
    }

    #[test]
    fn wraps_at_phrases_in_four_lines() {
        assert_eq!(
            wrap(LONG, 14, COVER_LINES),
            ["今日も魚を", "さばいていたら", "竜に", "なつかれました"]
        );
    }

    #[test]
    fn ends_the_fourth_line_with_an_ellipsis() {
        let lines = wrap(
            "辺境の港町に追放された元宮廷料理人は、ひとりで店を開くことにしました",
            14,
            COVER_LINES,
        );
        assert_eq!(lines.len(), 4);
        assert!(lines[3].ends_with('…'), "{lines:?}");
        assert!(lines.iter().all(|line| width_of(line) <= 14), "{lines:?}");
        // 入るなら「…」は付けない
        assert!(
            wrap("星の庭", 14, COVER_LINES)
                .iter()
                .all(|l| !l.contains('…'))
        );
    }

    #[test]
    fn splits_a_long_phrase_by_characters_without_line_start_marks() {
        let lines = wrap("あああああああ、いいい", 14, COVER_LINES);
        assert!(
            lines.iter().all(|line| !line.starts_with('、')),
            "{lines:?}"
        );
        let lines = wrap("あああああああああああああああ。", 14, COVER_LINES);
        assert!(
            lines.iter().all(|line| !line.starts_with('。')),
            "{lines:?}"
        );
        assert!(lines.iter().all(|line| width_of(line) <= 14), "{lines:?}");
    }

    #[test]
    fn every_cover_is_readable() {
        for kind in Kind::ALL {
            for dark in [false, true] {
                let look = apply(kind, &Tuning::default(), dark);
                for index in 0..4 {
                    let (ground, ink) = look.main().cover_of(index);
                    assert!(
                        contrast(ink, ground) >= 4.5,
                        "{kind:?} dark={dark} {index}: {}",
                        contrast(ink, ground)
                    );
                    assert!(contrast(faded(ink, 0.9), ground) >= 4.5);
                    assert_eq!(ink, on(ground));
                    assert!(ink == hex(0xffffff) || ink == hex(crate::color::INK));
                }
            }
        }
    }

    #[test]
    fn the_same_book_gets_the_same_color() {
        let look = apply(Kind::Dot, &Tuning::default(), false);
        let skin = look.main();
        assert_eq!(skin.cover("海辺の町"), skin.cover("海辺の町"));
        // 4色とも使われる
        let used: std::collections::HashSet<usize> = (0..60)
            .map(|n| crate::shelf::spine_color(&format!("作品{n}")))
            .collect();
        assert_eq!(used.len(), 4);
    }
}
