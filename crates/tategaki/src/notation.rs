use crate::document::{Document, Mark, MarkKind, Paragraph};

/// `｜漢字《かんじ》` をルビ、`《《文字》》` を傍点として読む。`｜` を省いたときは直前の漢字に付く。
pub fn parse(source: &str) -> Document {
    Document::new(source.lines().map(parse_paragraph).collect())
}

fn parse_paragraph(line: &str) -> Paragraph {
    let mut text = String::new();
    let mut marks = Vec::new();
    let mut base = None;
    let mut rest = line;
    while let Some(ch) = rest.chars().next() {
        if let Some((inside, after)) = rest
            .strip_prefix("《《")
            .and_then(|after| after.split_once("》》"))
            .filter(|(inside, _)| !inside.is_empty())
        {
            let start = text.len();
            text.push_str(inside);
            marks.push(Mark {
                range: start..text.len(),
                kind: MarkKind::Emphasis,
            });
            rest = after;
            continue;
        }
        if ch == '｜' && opens_ruby(&rest[ch.len_utf8()..]) {
            base = Some(text.len());
            rest = &rest[ch.len_utf8()..];
            continue;
        }
        if let Some((reading, after)) = rest
            .strip_prefix('《')
            .and_then(|after| after.split_once('》'))
        {
            let start = base.take().unwrap_or_else(|| kanji_start(&text));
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
    Paragraph::new(text, marks)
}

/// `｜` の後ろに、閉じたルビが続いているか。続いていなければ `｜` は本文の文字とみなす。
fn opens_ruby(after: &str) -> bool {
    after
        .split_once('《')
        .and_then(|(base, reading)| Some((base, reading.split_once('》')?.0)))
        .is_some_and(|(base, reading)| {
            !base.is_empty()
                && !base.contains('｜')
                && !reading.is_empty()
                && !reading.contains('《')
        })
}

fn kanji_start(text: &str) -> usize {
    text.char_indices()
        .rev()
        .take_while(|(_, ch)| matches!(ch, '\u{3400}'..='\u{9fff}' | '々' | '〆' | '\u{20000}'..='\u{3ffff}'))
        .last()
        .map_or(text.len(), |(byte, _)| byte)
}
