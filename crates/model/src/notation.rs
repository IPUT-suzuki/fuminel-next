//! ルビと傍点の記法。文字列を段落に読み、段落を文字列に書く。
//!
//! 読む側は `｜漢字《かんじ》` をルビ、`《《文字》》` を傍点とする。書く側は [`Style`] で、投稿サイトごとの
//! 書き方を選ぶ。本文の「《」「｜」は、前に「｜」を付けて `｜《`・`｜｜` と書き、読む側も同じ決まりで戻す。

use crate::{Content, Mark, MarkKind};

const BAR: char = '｜';
const OPEN: char = '《';

/// `｜漢字《かんじ》` をルビ、`《《文字》》` を傍点として読む。`｜` を省いたときは直前の漢字に付く。
/// 本文の `《` と `｜` は `｜《`・`｜｜` と書く。
/// 1行を1段落にする。
pub fn parse(source: &str) -> Vec<Content> {
    source.lines().map(parse_paragraph).collect()
}

fn parse_paragraph(line: &str) -> Content {
    let mut text = String::new();
    let mut marks = Vec::new();
    let mut rest = line;
    while let Some(ch) = rest.chars().next() {
        if let Some((inside, after)) = rest
            .strip_prefix("《《")
            .and_then(|after| after.split_once("》》"))
            .filter(|(inside, _)| !inside.is_empty())
        {
            let start = text.len();
            text.push_str(&unescape(inside));
            marks.push(Mark {
                range: start..text.len(),
                kind: MarkKind::Emphasis,
            });
            rest = after;
            continue;
        }
        if ch == BAR {
            let after = &rest[ch.len_utf8()..];
            if let Some(next) = after.strip_prefix([BAR, OPEN]) {
                text.push(after.chars().next().unwrap_or(BAR));
                rest = next;
                continue;
            }
            if let Some((base, reading, after)) = bar_ruby(after) {
                let start = text.len();
                text.push_str(&base);
                marks.push(Mark {
                    range: start..text.len(),
                    kind: MarkKind::Ruby(reading.to_owned()),
                });
                rest = after;
                continue;
            }
        } else if let Some((reading, after)) = rest
            .strip_prefix(OPEN)
            .and_then(|after| after.split_once('》'))
        {
            let start = kanji_start(&text);
            if start < text.len() && !reading.is_empty() {
                marks.push(Mark {
                    range: start..text.len(),
                    kind: MarkKind::Ruby(reading.to_owned()),
                });
                rest = after;
                continue;
            }
        }
        text.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    Content { text, marks }
}

/// `｜` の後ろから、親文字・読み・残りを取る。閉じたルビが続いていなければ `None`（`｜` は本文の文字とみなす）。
///
/// 親文字の中の `｜《`・`｜｜` は、本文の `《`・`｜` に戻す。ほかの `｜` があれば、そこから新しいルビが始まる。
fn bar_ruby(after: &str) -> Option<(String, &str, &str)> {
    let mut base = String::new();
    let mut rest = after;
    loop {
        let ch = rest.chars().next()?;
        rest = &rest[ch.len_utf8()..];
        match ch {
            BAR => {
                let escaped = rest
                    .chars()
                    .next()
                    .filter(|next| [BAR, OPEN].contains(next))?;
                base.push(escaped);
                rest = &rest[escaped.len_utf8()..];
            }
            OPEN => break,
            _ => base.push(ch),
        }
    }
    let (reading, after) = rest.split_once('》')?;
    (!base.is_empty() && !reading.is_empty() && !reading.contains(OPEN))
        .then_some((base, reading, after))
}

/// `｜《`・`｜｜` を、本文の `《`・`｜` に戻す。
fn unescape(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == BAR
            && let Some(next) = chars.next_if(|next| [BAR, OPEN].contains(next))
        {
            out.push(next);
        } else {
            out.push(ch);
        }
    }
    out
}

fn kanji_start(text: &str) -> usize {
    text.char_indices()
        .rev()
        .take_while(|(_, ch)| matches!(ch, '\u{3400}'..='\u{9fff}' | '々' | '〆' | '\u{20000}'..='\u{3ffff}'))
        .last()
        .map_or(text.len(), |(byte, _)| byte)
}

/// 書き出し方。ルビと傍点の書き方が違う。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// カクヨムの形。ルビは `｜親文字《よみ》`、傍点は `《《文字》》`
    Kakuyomu,
    /// 青空文庫の形。ルビは `｜親文字《よみ》`、傍点は `［＃傍点］文字［＃傍点終わり］`。
    /// 記号は公式の注記で書く
    Aozora,
    /// 文字だけ。ルビも傍点も出さない
    Plain,
}

/// 青空文庫の記号の注記。面区点は、JIS X 0213 の面・区・点
/// （<https://www.aozora.gr.jp/annotation/external_character.html> の書き方）。
const AOZORA_SYMBOLS: [(char, &str); 6] = [
    ('《', "※［＃始め二重山括弧、1-1-52］"),
    ('》', "※［＃終わり二重山括弧、1-1-53］"),
    ('｜', "※［＃縦線、1-1-35］"),
    ('※', "※［＃米印、1-2-8］"),
    ('［', "※［＃始め角括弧、1-1-46］"),
    ('］', "※［＃終わり角括弧、1-1-47］"),
];

/// 書き出した1つの段落と、書けずに落とした飾りの数。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub line: String,
    /// 書けなくて、全部または一部を落とした飾り（ルビ・傍点）の数。0なら、読むと元に戻る（カクヨムの形）
    pub dropped: usize,
}

/// 段落を1行に書く。縦中横と目印は、どの書き方でも出さない。
///
/// 書けない飾りは落として数える。
/// - ルビの読みに `《` か `》` が入るとき。カクヨムの形では、親文字が `｜` か `《` で始まるときも（`｜｜` が
///   本文の `｜` と読まれ、親文字の始まりと区別できない）
/// - カクヨムの形で、傍点の字に `》》` が入るとき、傍点が `》` で終わるとき（終わりの印と区別できない）
/// - ルビと傍点が同じ字に付くとき。ルビを残す。青空文庫の形で、傍点の中にルビが収まるときは両方書く
///
/// 文字だけの書き方では、飾りを出さないのが決まりなので、落とした数には入れない。
pub fn write(content: &Content, style: Style) -> Written {
    let text = &content.text;
    let (mut rubies, mut emphases) = (Vec::new(), Vec::new());
    let mut dropped = 0;
    let marks = content.marks.iter().filter(|_| style != Style::Plain);
    for mark in marks {
        let range = mark.range.clone();
        let Some(inside) = text.get(range.clone()) else {
            continue;
        };
        match &mark.kind {
            MarkKind::Ruby(reading) => {
                // 親文字が `｜` か `《` で始まるのは、カクヨムの形では `｜｜` が本文の `｜` と読まれて区別できない
                let confusing = style == Style::Kakuyomu && inside.starts_with([BAR, OPEN]);
                if reading.is_empty() || reading.contains([OPEN, '》']) || confusing {
                    dropped += 1;
                } else {
                    rubies.push((range, reading.as_str()));
                }
            }
            MarkKind::Emphasis => emphases.push(range),
            MarkKind::Upright | MarkKind::Anchor(_) => {}
        }
    }
    // 傍点の字から、ルビの付いた字を除く。青空文庫の形では、傍点の中にすっかり収まるルビは残す
    let mut kept = Vec::new();
    for emphasis in emphases {
        let mut pieces = vec![emphasis.clone()];
        for (ruby, _) in &rubies {
            let nested =
                style == Style::Aozora && emphasis.start <= ruby.start && ruby.end <= emphasis.end;
            if nested {
                continue;
            }
            pieces = pieces
                .into_iter()
                .flat_map(|piece| {
                    if ruby.end <= piece.start || piece.end <= ruby.start {
                        return vec![piece];
                    }
                    vec![piece.start..ruby.start, ruby.end..piece.end]
                })
                .filter(|piece| piece.start < piece.end)
                .collect();
        }
        // カクヨムの形では、終わりの印 `》》` と区別できない字を含む傍点を書けない
        let pieces: Vec<_> = pieces
            .into_iter()
            .filter(|piece| {
                let inside = &text[piece.clone()];
                style != Style::Kakuyomu || !(inside.contains("》》") || inside.ends_with('》'))
            })
            .collect();
        if pieces != [emphasis] {
            dropped += 1;
        }
        kept.extend(pieces);
    }
    let mut cuts = vec![0, text.len()];
    cuts.extend(
        rubies
            .iter()
            .flat_map(|(range, _)| [range.start, range.end]),
    );
    cuts.extend(kept.iter().flat_map(|range| [range.start, range.end]));
    cuts.sort_unstable();
    cuts.dedup();
    let mut line = String::with_capacity(text.len() * 2);
    for pair in cuts.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let emphasis_opens = kept.iter().any(|range| range.start == start);
        let ruby = rubies.iter().find(|(range, _)| range.start == start);
        if emphasis_opens {
            line.push_str(match style {
                Style::Aozora => "［＃傍点］",
                _ => "《《",
            });
        }
        if ruby.is_some() {
            line.push(BAR);
        }
        escape(&text[start..end], style, &mut line);
        if let Some((_, reading)) = rubies.iter().find(|(range, _)| range.end == end) {
            line.push(OPEN);
            line.push_str(reading);
            line.push('》');
        }
        if kept.iter().any(|range| range.end == end) {
            line.push_str(match style {
                Style::Aozora => "［＃傍点終わり］",
                _ => "》》",
            });
        }
    }
    Written { line, dropped }
}

/// 本文の記号を、書き方に合わせて書く。
fn escape(text: &str, style: Style, out: &mut String) {
    for ch in text.chars() {
        match style {
            Style::Plain => out.push(ch),
            Style::Kakuyomu => {
                if ch == BAR || ch == OPEN {
                    out.push(BAR);
                }
                out.push(ch);
            }
            Style::Aozora => match AOZORA_SYMBOLS.iter().find(|(symbol, _)| *symbol == ch) {
                Some((_, note)) => out.push_str(note),
                None => out.push(ch),
            },
        }
    }
}
