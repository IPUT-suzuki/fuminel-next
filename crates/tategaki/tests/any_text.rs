//! どんな文字が並んでいても、段落を組めて文字が出ること（#91）。

mod support;

use model::{Content, Mark, MarkKind};
use support::{FONT, Random};
use tategaki::{Affinity, Metrics, ParagraphLayout, Typesetter};

fn typesetter(vertical: bool, columns: f32) -> Typesetter {
    let metrics = Metrics {
        font_size: 20.,
        line_pitch: 34.,
        line_extent: 20. * columns,
        vertical,
    };
    Typesetter::new(FONT.to_vec(), metrics).unwrap()
}

/// 組めて、空白でない文字には字形があり、端から端までカーソルを動かせること。
#[track_caller]
fn check(typesetter: &mut Typesetter, content: &Content) -> ParagraphLayout {
    let text = &*content.text;
    let layout = typesetter
        .layout(content)
        .unwrap_or_else(|error| panic!("{content:?}：{error:?}"));
    let letters = text.chars().filter(|ch| ch.is_alphanumeric()).count();
    assert!(letters == 0 || !layout.glyphs().is_empty(), "{content:?}");
    let mut byte = 0;
    while byte < text.len() {
        layout.caret(byte, Affinity::Downstream);
        let next = layout.next_grapheme(byte).unwrap_or(0);
        assert!(next > byte, "{byte} バイト目から先へ進めない：{content:?}");
        byte = next;
    }
    layout
}

#[test]
fn タブは全角の空き1つになる() {
    for vertical in [true, false] {
        let mut typesetter = typesetter(vertical, 20.);
        for (text, tabs, after) in [
            ("\tあ", 1, 20.),
            ("\t\t\t\t\t\tあ", 6, 120.),
            ("あいうえお\tか", 1, 120.),
            ("あ\t\tab", 2, 60.),
        ] {
            let layout = check(&mut typesetter, &plain(text));
            let first = text.find('\t').unwrap();
            let spans = layout.selection(first..first + tabs);
            let width: f32 = spans.iter().map(|span| span.end - span.start).sum();
            assert!(
                (width - 20. * tabs as f32).abs() < 0.1,
                "{text:?} {spans:?}"
            );
            let caret = layout.caret(first + tabs, Affinity::Downstream);
            assert!((caret.start - after).abs() < 0.1, "{text:?} {caret:?}");
        }
        // 全角の空白と同じ所で折り返す
        let tabs = check(&mut typesetter, &plain(&"あいうえお\t".repeat(30)));
        let spaces = check(&mut typesetter, &plain(&"あいうえお　".repeat(30)));
        assert_eq!(tabs.line_count(), spaces.line_count());
        let places = |layout: &ParagraphLayout| -> Vec<_> {
            let glyphs = layout.glyphs().into_iter();
            glyphs
                .map(|glyph| (glyph.inline.round(), glyph.block.round()))
                .collect()
        };
        assert_eq!(places(&tabs), places(&spaces));
    }
}

fn plain(text: &str) -> Content {
    Content {
        text: text.to_owned(),
        marks: Vec::new(),
    }
}

#[test]
fn 制御文字はどの文字の後ろでも組める() {
    let controls = ('\0'..='\u{1f}').chain('\u{7f}'..='\u{9f}');
    let mut typesetters = [typesetter(true, 20.), typesetter(false, 20.)];
    for control in controls.chain(['\u{2028}', '\u{2029}', '\u{feff}', '\u{fffd}']) {
        let text = format!("あ{control}a{control}、{control} {control}{control}12{control}");
        for typesetter in &mut typesetters {
            check(typesetter, &plain(&text));
        }
    }
}

#[test]
fn でたらめな文字と飾りでも組める() {
    // かなと約物、制御文字、結合文字、向きを変える文字、右から左に書く字、つながる字、絵文字、未定義の文字
    let letters: Vec<char> =
        "あいっー、。「」（）…—―々　 a1Wfi-!?\t\r\0\u{1}\u{8}\u{b}\u{1b}\u{7f}\u{85}\
        \u{a0}\u{ad}\u{300}\u{301}\u{3099}\u{309a}\u{20dd}\u{20e3}\u{fe0e}\u{fe0f}\u{e0100}\
        \u{200b}\u{200c}\u{200d}\u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\
        \u{2028}\u{2029}\u{2060}\u{2066}\u{2067}\u{2068}\u{2069}\u{feff}\u{fffc}\u{fffd}\
        אבשלום\u{5b0}عربيسلام\u{64b}١٢नमस्तेไทยกำ한ᄀ\u{1161}\u{11a8}\
        😀👨👩👧🏽🇯🇵❤🏴\u{e0067}\u{e007f}𠮷葛\u{e000}\u{10ffff}\u{fdd0}"
            .chars()
            .collect();
    let mut typesetters = [
        typesetter(true, 20.),
        typesetter(false, 20.),
        typesetter(true, 1.),
        typesetter(false, 5.),
    ];
    let mut random = Random(91);
    for round in 0..3000 {
        // 少ない種類の文字を繰り返すほうが、組み合わせが当たりやすい
        let few: Vec<char> = (0..1 + random.below(8))
            .map(|_| *random.pick(&letters))
            .collect();
        let pool = if round % 3 == 0 { &letters } else { &few };
        let length = 1 + random.below(if round % 10 == 0 { 100 } else { 12 });
        let text: String = (0..length).map(|_| *random.pick(pool)).collect();
        let mut ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
        ends.push(text.len());
        let mut marks = Vec::new();
        for _ in 0..random.below(4) {
            let (one, other) = (*random.pick(&ends), *random.pick(&ends));
            let reading = (0..random.below(5))
                .map(|_| *random.pick(&letters))
                .collect();
            let kind = match random.below(3) {
                0 => MarkKind::Ruby(reading),
                1 => MarkKind::Emphasis,
                _ => MarkKind::Upright,
            };
            if one != other {
                let range = one.min(other)..one.max(other);
                marks.push(Mark { range, kind });
            }
        }
        check(&mut typesetters[round % 4], &Content { text, marks });
    }
}

/// 写しの jlreq は、ふつうは大きすぎる入力を断る。行を分ける文字は6万5536個までしか受け取らない。
#[test]
fn 写しの上限を超える段落も組める() {
    let text = "あ\r".repeat(66_000);
    let layout = typesetter(true, 40.).layout(&plain(&text)).unwrap();
    assert_eq!(layout.glyphs().len(), 66_000);
}
