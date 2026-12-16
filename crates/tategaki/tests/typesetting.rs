//! 組んだ結果の、字形の位置と空き。

mod support;

use model::{Content, Mark, MarkKind, OpId};
use support::{FONT, METRICS, Page, Random, page};
use tategaki::{Affinity, Glyph, GlyphKind, Metrics, ParagraphLayout, Span, Typesetter, parse};

fn typeset(source: &str, vertical: bool) -> ParagraphLayout {
    let metrics = Metrics {
        vertical,
        ..METRICS
    };
    let mut typesetter = Typesetter::new(FONT.to_vec(), metrics).unwrap();
    typesetter.layout(&parse(source)[0]).unwrap()
}

/// `byte` の文字の、行の中での始まりと終わり。
fn cell(layout: &ParagraphLayout, byte: usize) -> (f32, f32) {
    let next = layout.next_grapheme(byte).unwrap();
    let span = layout.selection(byte..next)[0];
    (span.start, span.end)
}

#[track_caller]
fn near(left: f32, right: f32) {
    assert!((left - right).abs() < 0.1, "{left} と {right}");
}

#[test]
fn 英単語は回し2桁の数字は縦中横にする() {
    let mut page = page("12月のhello");
    let kinds: Vec<_> = page
        .layout(0)
        .unwrap()
        .glyphs()
        .iter()
        .map(|glyph| (glyph.kind, glyph.inline))
        .collect();
    assert!(
        kinds[..4]
            .iter()
            .all(|(kind, _)| *kind == GlyphKind::Upright)
    );
    assert_eq!(kinds[0].1, kinds[1].1, "縦中横の2文字は同じ高さに並ぶ");
    assert!(
        kinds[4..]
            .iter()
            .all(|(kind, _)| *kind == GlyphKind::Rotated)
    );
}

#[test]
fn ルビがあっても行の送りは変わらない() {
    let mut plain = page("漢字漢字漢字漢字漢字漢字漢字漢字");
    let mut ruby = page("漢字《かんじ》漢字漢字漢字漢字漢字漢字漢字");
    let last = |page: &mut Page| {
        let layout = page.layout(0).unwrap();
        layout
            .glyphs()
            .iter()
            .rfind(|g| g.size > 15.)
            .unwrap()
            .block
    };
    assert!((last(&mut plain) - last(&mut ruby)).abs() < 0.1);
}

#[test]
fn 約物はどこでも1文字分の幅になる() {
    // 前後に空きを足さず、続いても行の頭でも、書体の1文字分のまま置く（#112）
    for vertical in [true, false] {
        let text = "る。名（あ）「」、。・い";
        let metrics = Metrics {
            vertical,
            line_extent: 1000.,
            ..METRICS
        };
        let layout = Typesetter::new(FONT.to_vec(), metrics)
            .unwrap()
            .layout(&parse(text)[0])
            .unwrap();
        let mut previous_end = None;
        for (byte, _) in text.char_indices() {
            let (start, end) = cell(&layout, byte);
            near(end - start, 20.);
            if let Some(previous_end) = previous_end {
                near(start, previous_end);
            }
            previous_end = Some(end);
        }
    }
}

#[test]
fn カーソルはどの位置でも文字の境目に出る() {
    let source = "　彼は Rust と《《傍点》》のあるエディタを、ゆっくりと開いた。「速い……」そう呟《つぶや》いた。終";
    let mut page = page(source);
    let source_text = page.document().paragraphs()[0].text().to_owned();
    let length = source_text.len();
    let layout = page.layout(0).unwrap();
    let near = |caret: Span, line: usize, inline: f32, name: &str| {
        assert!(
            caret.line == line && (caret.start - inline).abs() < 0.2,
            "{name}：{caret:?} は {line}行目の {inline} のはず"
        );
    };
    let mut byte = 0;
    while byte < length {
        let next = layout.next_grapheme(byte).unwrap();
        let span = layout.selection(byte..next)[0];
        let name = &source_text[byte..next];
        near(
            layout.caret(byte, Affinity::Upstream),
            span.line,
            span.start,
            name,
        );
        near(
            layout.caret(next, Affinity::Downstream),
            span.line,
            span.end,
            name,
        );
        byte = next;
    }
    let first = layout.caret(0, Affinity::Downstream);
    near(first, 0, 0., "段落の始め");
    let last = layout.caret(length, Affinity::Downstream);
    near(
        layout.caret(length, Affinity::Upstream),
        last.line,
        last.start,
        "段落の終わり",
    );
    assert!(last.line > 0);
}

#[test]
fn つながったダッシュの途中にもカーソルを置ける() {
    let mut page = page("あ——い");
    let layout = page.layout(0).unwrap();
    let at = |byte| layout.caret(byte, Affinity::Upstream).start;
    assert!(at(3) < at(6) && at(6) < at(9));
}

// --- 字のまとまり（#39） ---

#[test]
fn 囲みの付いた数字を割らずに組む() {
    for source in [
        "1⃣",
        "手順1⃣を見る",
        "12⃣",
        "1⃣2",
        "!⃣",
        "1\u{301}",
        "1️⃣と2️⃣",
        "《《1⃣》》",
    ] {
        for vertical in [true, false] {
            let layout = typeset(source, vertical);
            assert!(!layout.glyphs().is_empty(), "{source}");
        }
    }
    // まとまりを割らない数字は、今までどおり縦中横にする
    let layout = typeset("12あ1⃣", true);
    let glyphs = layout.glyphs();
    assert_eq!(glyphs[0].inline, glyphs[1].inline);
}

/// 飾りがどんな範囲に付いていても、字の途中に境目があっても組める。
#[test]
fn でたらめな飾りでも組める() {
    let mut random = Random(5);
    let pieces = [
        "あ",
        "漢",
        "1",
        "12",
        "1⃣",
        "!",
        "!?",
        "——",
        "―",
        "。",
        "「",
        "」",
        "か\u{3099}",
        "fi",
        "ffi",
        "e\u{301}",
        "👨‍👩‍👧",
        "🇯🇵",
        "𠮷",
        " ",
        "　",
        "Rust",
        "葛\u{e0100}",
        "\u{301}",
        "…",
        "\t",
    ];
    let mut typesetters = [true, false].map(|vertical| {
        let metrics = Metrics {
            vertical,
            ..METRICS
        };
        Typesetter::new(FONT.to_vec(), metrics).unwrap()
    });
    for _ in 0..1500 {
        let text: String = (0..=random.below(7))
            .map(|_| *random.pick(&pieces))
            .collect();
        let mut content = Content::plain(text);
        let ends: Vec<_> = content.text.char_indices().map(|(at, _)| at).collect();
        for _ in 0..random.below(4) {
            let from = random.below(ends.len());
            let to = from + random.below(ends.len() - from);
            let end = ends.get(to + 1).copied().unwrap_or(content.text.len());
            let kind = match random.below(5) {
                0 => MarkKind::Ruby("よみ".into()),
                1 => MarkKind::Ruby(String::new()),
                2 => MarkKind::Emphasis,
                3 => MarkKind::Upright,
                _ => MarkKind::Anchor(OpId::default()),
            };
            let range = ends[from]..end;
            assert!(content.change(&model::Change::Mark(Mark { range, kind })));
        }
        for typesetter in &mut typesetters {
            let layout = typesetter.layout(&content).unwrap();
            let visible = content.text.chars().any(|ch| ch > '!' && ch != '　');
            assert!(!visible || !layout.glyphs().is_empty(), "{content:?}");
            for byte in ends.iter().copied() {
                let caret = layout.caret(byte, Affinity::Downstream);
                assert!(caret.line < layout.line_count() && caret.start.is_finite());
            }
        }
    }
}

/// 組めない飾りだけを外し、本文はそのまま組む。
#[test]
fn 飾りが組めなくても文字の数は変わらない() {
    let mut typesetter = Typesetter::new(FONT.to_vec(), METRICS).unwrap();
    let kind = MarkKind::Ruby("よみ".into());
    let mut crossing = Content::plain("あいうえ");
    for (range, kind) in [(0..6, kind), (3..9, MarkKind::Upright)] {
        crossing.marks.push(Mark { range, kind });
    }
    assert!(crossing.is_valid());
    let layout = typesetter.layout(&crossing).unwrap();
    let base = |glyph: &&Glyph| glyph.size == METRICS.font_size;
    assert_eq!(layout.glyphs().iter().filter(base).count(), 4);
}

// --- 「——」（#8） ---

#[test]
fn ダッシュは1つで1文字ぶんになり前後に空きが無い() {
    // （文字、ダッシュの数、ダッシュの前の長さ。1文字を1として）
    for (source, count, before) in [
        ("あ——い", 2, 1.),
        ("あ―――い", 3, 1.),
        ("漢——字", 2, 1.),
        ("ア—イ", 1, 1.),
        ("——。「い", 2, 0.),
        ("「——」い", 2, 1.),
        ("、——・", 2, 1.),
    ] {
        for vertical in [true, false] {
            let layout = typeset(source, vertical);
            let first = source.find(['—', '―']).unwrap();
            for index in 0..count {
                let (start, end) = cell(&layout, first + index * 3);
                near(start, (before + index as f32) * 20.);
                near(end - start, 20.);
            }
            let last = first + count * 3;
            let next = layout.caret(last, Affinity::Downstream);
            near(next.start, (before + count as f32) * 20.);
        }
    }
}

#[test]
fn ダッシュの後ろの文字はすぐに続く() {
    for source in ["あ——い", "あ——漢", "あ——ア", "あ——、", "あ——1つ"]
    {
        for vertical in [true, false] {
            let layout = typeset(source, vertical);
            near(cell(&layout, 9).0, 60.);
        }
    }
}

#[test]
fn 続いたダッシュは1本につながる() {
    for vertical in [true, false] {
        let layout = typeset("あ——い", vertical);
        let [_, dash, _] = layout.glyphs()[..] else {
            panic!("ダッシュは1つの字形になる");
        };
        let kind = if vertical {
            GlyphKind::Rotated
        } else {
            GlyphKind::Upright
        };
        assert_eq!(dash.kind, kind);
        near(dash.inline, 20.);
    }
}

#[test]
fn ダッシュは行の途中で切れず行の終わりにちょうど収まる() {
    for vertical in [true, false] {
        // 1行は10文字。8文字のあとの「——」は収まり、9文字のあとでは次の行へ送る
        let fits = typeset("ああああああああ——いい", vertical);
        assert_eq!(fits.caret(24, Affinity::Upstream).line, 0);
        assert_eq!(fits.caret(30, Affinity::Upstream).line, 1);
        let moved = typeset("あああああああああ——いい", vertical);
        for byte in [27, 30] {
            assert_eq!(moved.caret(byte, Affinity::Upstream).line, 1);
        }
    }
}

// --- 傍点（#8） ---

#[test]
fn 傍点を付けても字の間は変わらない() {
    for text in [
        "漢字で読みを《《強調》》した",
        "あ《《い》》う",
        "「《《ああ》》」、《《漢》》字",
    ] {
        for vertical in [true, false] {
            let dotted = typeset(text, vertical);
            let plain = text.replace("《《", "").replace("》》", "");
            let expected = typeset(&plain, vertical);
            let mut byte = 0;
            while let Some(next) = expected.next_grapheme(byte) {
                assert_eq!(cell(&dotted, byte), cell(&expected, byte), "{text} {byte}");
                byte = next;
                if byte == plain.len() {
                    break;
                }
            }
        }
    }
}

#[test]
fn 傍点は文字ごとに中心をそろえて打つ() {
    for vertical in [true, false] {
        let plain = typeset("あいうえ。", vertical);
        let dotted = typeset("あ《《いうえ。》》", vertical);
        let glyphs = dotted.glyphs();
        let (letters, dots) = glyphs.split_at(plain.glyphs().len());
        assert!(letters.iter().all(|glyph| glyph.size == 20.));
        // 句点には打たない
        assert_eq!(dots.len(), 3);
        let shift = |index: usize| {
            let (start, end) = cell(&dotted, 3 + index * 3);
            dots[index].inline - (start + end) / 2.
        };
        for index in 1..3 {
            near(shift(index), shift(0));
            assert_eq!(dots[index].block, dots[0].block);
        }
        // 縦書きでは行の右、横書きでは行の上。どちらも文字の枠の外
        let line = letters[1].block;
        assert!(dots[0].block < line, "{} {line}", dots[0].block);
        assert!(dots.iter().all(|dot| dot.size < 20.));
    }
}

#[test]
fn 縦中横は傍点を付けても立ったままで真ん中に1つ打つ() {
    let plain = typeset("は12あ!?", true);
    let count = plain.glyphs().len();
    for source in ["《《は12あ!?》》", "は《《12》》あ!?", "は1《《2》》あ!?"] {
        let dotted = typeset(source, true);
        let glyphs = dotted.glyphs();
        let (letters, dots) = glyphs.split_at(count);
        for (found, expected) in letters.iter().zip(&plain.glyphs()) {
            assert_eq!(
                (found.id, found.kind),
                (expected.id, expected.kind),
                "{source}"
            );
            near(found.inline, expected.inline);
            near(found.block, expected.block);
        }
        // 「12」と「!?」には、まとまりに1つずつ
        let expected = if source.starts_with('《') { 4 } else { 1 };
        assert_eq!(dots.len(), expected, "{source}");
        let dot = dots[if expected == 4 { 1 } else { 0 }];
        let alone = typeset("は《《漢》》あ", true).glyphs()[3];
        near(dot.inline, alone.inline);
        near(dot.block, alone.block);
    }
}

// --- ルビと傍点（#51） ---

/// ルビの字と傍点の、行から離れる向きの範囲。傍点は、枠の中央にある墨の分だけにする。
fn beside(content: &Content, vertical: bool, line_pitch: f32) -> (Vec<[f32; 2]>, Vec<[f32; 2]>) {
    let metrics = Metrics {
        vertical,
        line_pitch,
        ..METRICS
    };
    let mut typesetter = Typesetter::new(FONT.to_vec(), metrics).unwrap();
    let dot = typesetter.layout(&parse("《《あ》》")[0]).unwrap().glyphs()[1].id;
    let layout = typesetter.layout(content).unwrap();
    let glyphs = layout.glyphs();
    let small = glyphs.iter().filter(|glyph| glyph.size < 20.);
    // 枠の端は、縦書きでは `block`、横書きではベースラインの 0.12 字ぶん下
    let cell = |glyph: &Glyph, ink: f32| {
        let near = if vertical {
            -glyph.block
        } else {
            -glyph.block - glyph.size * 0.12
        };
        let margin = glyph.size * (1. - ink) / 2.;
        [near + margin, near + glyph.size - margin]
    };
    let (dots, rubies): (Vec<_>, Vec<_>) = small.partition(|glyph| glyph.id == dot);
    (
        rubies.into_iter().map(|glyph| cell(glyph, 1.)).collect(),
        dots.into_iter().map(|glyph| cell(glyph, 0.7)).collect(),
    )
}

/// 記法の文章の、始めから `end` バイトまでに傍点を付けたもの。
fn dotted(source: &str, end: usize) -> Content {
    let mut content = parse(source)[0].clone();
    assert!(content.emphasize(0..end, true));
    content
}

#[test]
fn ルビの付いた文字の傍点はルビの外側に重ならずに収まる() {
    let content = dotted("｜漢字《かんじ》", 6);
    for vertical in [true, false] {
        for line_pitch in [34., 36.4, 40., 50.] {
            let (rubies, dots) = beside(&content, vertical, line_pitch);
            assert_eq!((rubies.len(), dots.len()), (3, 2));
            let edge = rubies.iter().map(|ruby| ruby[1]).fold(0., f32::max);
            for [near, far] in dots {
                assert!(edge - 0.1 <= near, "ルビの端 {edge}、傍点 {near}");
                assert!(far <= line_pitch - 20. + 0.1, "隣の行に重なる：{far}");
            }
        }
        // 行の間が狭すぎれば、ルビだけを出す
        let (rubies, dots) = beside(&content, vertical, 32.);
        assert_eq!((rubies.len(), dots.len()), (3, 0));
    }
}

/// ルビの無い文字の傍点は、文字に接したまま。長いルビのかかる隣の文字では、外側へよける。
#[test]
fn 傍点はルビのかかる所だけ外側に出る() {
    for vertical in [true, false] {
        let outside = |source, end| {
            let (_, dots) = beside(&dotted(source, end), vertical, 40.);
            dots.iter().map(|dot| dot[0] > 10.).collect::<Vec<_>>()
        };
        assert_eq!(
            outside("あ｜漢字《かんじ》いう", 15),
            [false, true, true, false, false]
        );
        // ルビの字の間が空いていても、同じ語の傍点はそろえる
        assert_eq!(outside("｜東京都《とう》", 9), [true; 3]);
        assert_eq!(
            outside("あい｜志《こころざし》うえ", 15),
            [false, true, true, true, false]
        );
    }
}

// --- 字詰め（#52） ---

#[test]
fn 横書きでも和文の字の間はそろう() {
    for text in [
        "え。ア、アートヨタ、ァーん",
        "ルビ（い）「う」ー・ッタ。",
        "漢字とかなとカナ",
    ] {
        let cells = |vertical| {
            let layout = typeset(text, vertical);
            let letters = text.char_indices();
            letters.map(|(at, _)| cell(&layout, at)).collect::<Vec<_>>()
        };
        assert_eq!(cells(false), cells(true), "{text}");
    }
    // ルビの字も詰めない
    let layout = typeset("｜漢字漢字《アーヨタ》", false);
    let ruby: Vec<_> = layout.glyphs()[4..].iter().map(|g| g.inline).collect();
    assert!(
        ruby.windows(2)
            .all(|pair| (pair[1] - pair[0] - (ruby[1] - ruby[0])).abs() < 0.1)
    );
}

#[test]
fn 横書きの欧文は字詰めをする() {
    let width = |text: &str| {
        let layout = typeset(text, false);
        let spans = layout.selection(0..text.len());
        spans[0].end - spans[0].start
    };
    for (pair, letters) in [("AV", ["A", "V"]), ("To", ["T", "o"])] {
        assert!(
            width(pair) < letters.map(width).iter().sum::<f32>() - 0.5,
            "{pair}"
        );
    }
    let alone = typeset("AVATo", false);
    let mixed = typeset("日AVATo日", false);
    for at in 0..5 {
        near(
            cell(&mixed, at + 3).0 - cell(&mixed, 3).0,
            cell(&alone, at).0,
        );
    }
}

// --- 縦書きの字の向き（#56） ---

#[test]
fn 記号は縦書きで立ち前後に空きが無い() {
    for symbol in "①⑳℃℉№℡Ⅳⅰ©®§±×÷½○●◎△■◆※㈱㎝㎡㌔†∞♪★☆〒〇々Ａ！".chars()
    {
        let layout = typeset(&format!("日{symbol}日"), true);
        let kinds: Vec<_> = layout.glyphs().iter().map(|glyph| glyph.kind).collect();
        assert_eq!(kinds, [GlyphKind::Upright; 3], "{symbol}");
        let after = 3 + symbol.len_utf8();
        assert_eq!(cell(&layout, 3), (20., 40.), "{symbol}");
        assert_eq!(cell(&layout, after), (40., 60.), "{symbol}");
    }
}

#[test]
fn 英字と3桁の数字と矢印は縦書きで倒れる() {
    for rotated in [
        "A", "Rust", "100", "2026", "→", "➡", "…", "α", "＝", "－", "＜",
    ] {
        let layout = typeset(&format!("日{rotated}日"), true);
        let glyphs = layout.glyphs();
        let [first, inside @ .., last] = &glyphs[..] else {
            panic!("{rotated}");
        };
        assert_eq!([first.kind, last.kind], [GlyphKind::Upright; 2]);
        assert!(!inside.is_empty());
        let mut kinds = inside.iter().map(|glyph| glyph.kind);
        assert!(kinds.all(|kind| kind == GlyphKind::Rotated), "{rotated}");
    }
}

#[test]
fn 幅の狭い記号も縦書きの行の中央にそろえる() {
    for symbol in ["®", "©", "½", "№", "※"] {
        let (start, end) = cell(&typeset(symbol, false), 0);
        let layout = typeset(&format!("日{symbol}"), true);
        let [kanji, narrow] = layout.glyphs()[..] else {
            panic!("{symbol}");
        };
        // 字形の幅が足りない分の半分だけ、左端から離れる
        near(kanji.block - narrow.block, (20. - (end - start)) / 2.);
    }
}

// --- 長い段落（#57） ---

#[test]
fn ルビのある2万字の段落を組める() {
    let sentence = "どこで生《うま》れたかとんと見当がつかぬ。何でも薄暗いじめじめした所で泣いていた事だけは記憶している。";
    let source = sentence.repeat(426);
    let content = &parse(&source)[0];
    assert!(content.text.chars().count() > 20_000);
    for vertical in [true, false] {
        let metrics = Metrics {
            line_extent: 520.,
            vertical,
            ..METRICS
        };
        let mut typesetter = Typesetter::new(FONT.to_vec(), metrics).unwrap();
        let layout = typesetter.layout(content).unwrap();
        // 組めないと飾りを外すので、ルビの字が残っていることを確かめる
        let ruby = layout.glyphs().into_iter().filter(|glyph| glyph.size < 20.);
        assert_eq!(ruby.count(), 426 * 2);
    }
}

// --- 異体字と、行の切れ目（#60） ---

#[test]
fn 異体字や濁点の付いた字の間は元の字と同じ() {
    for (marked, base) in [
        ("葛\u{e0100}城", "葛城"),
        ("日は\u{3099}日", "日は日"),
        ("日か\u{309a}日", "日か日"),
    ] {
        for vertical in [true, false] {
            let cells = |text: &str| {
                let layout = typeset(text, vertical);
                let mut byte = 0;
                let mut cells = Vec::new();
                while byte < text.len() {
                    cells.push(cell(&layout, byte));
                    byte = layout.next_grapheme(byte).unwrap();
                }
                cells
            };
            assert_eq!(cells(marked), cells(base), "{marked}");
        }
    }
}

#[test]
fn 句読点と閉じ括弧の後ろは通貨記号の前でも行を分けられる() {
    for vertical in [true, false] {
        // 1行は10文字。「￥500」が収まらないので、その前で分ける
        for source in [
            "ああああ代金は、￥500だった。",
            "あああああ「は い」￥500だった。",
        ] {
            let layout = typeset(source, vertical);
            let first = (0..source.len())
                .filter(|at| source.is_char_boundary(*at))
                .find(|at| layout.caret(*at, Affinity::Upstream).line == 1)
                .unwrap();
            assert!(source[first..].starts_with('￥'), "{source} {first}");
        }
    }
}

// --- どの字も同じ幅（#112） ---

const AOZORA: &str = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニヤーニヤー泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。しかもあとで聞くとそれは書生という人間中で一番獰悪な種族であったそうだ。「この書生というのは、時々我々を捕えて煮て食うという話である。」（しかしその当時は何という考もなかったから別段恐しいとも思わなかった。）";

fn typeset_in(source: &str, vertical: bool, columns: f32) -> ParagraphLayout {
    let metrics = Metrics {
        vertical,
        line_extent: 20. * columns,
        ..METRICS
    };
    let mut typesetter = Typesetter::new(FONT.to_vec(), metrics).unwrap();
    typesetter.layout(&parse(source)[0]).unwrap()
}

#[test]
fn 和文はどの字の位置も文字の大きさの整数倍になる() {
    for vertical in [true, false] {
        for columns in [7., 10., 17.5, 25.] {
            let layout = typeset_in(AOZORA, vertical, columns);
            assert!(layout.line_count() > 1);
            let mut byte = 0;
            while byte < AOZORA.len() {
                let next = layout.next_grapheme(byte).unwrap();
                let (start, end) = cell(&layout, byte);
                let steps = start / 20.;
                assert!(
                    (steps - steps.round()).abs() < 0.01 && (end - start - 20.).abs() < 0.1,
                    "縦書き {vertical}　1行 {columns}字：{} は {start} から {end}",
                    &AOZORA[byte..next]
                );
                byte = next;
            }
            // 字形の原点は、縦書きでは書体の決める分だけ、どの字も同じようにずれている
            let origin = layout.glyphs()[0].inline;
            for glyph in layout.glyphs() {
                let steps = (glyph.inline - origin) / 20.;
                assert!(
                    (steps - steps.round()).abs() < 0.01,
                    "縦書き {vertical}　1行 {columns}字：字形が {} にある",
                    glyph.inline
                );
            }
        }
    }
}

/// 行ごとの文字列。
fn lines_of(layout: &ParagraphLayout, source: &str) -> Vec<String> {
    let mut lines = vec![String::new(); layout.line_count()];
    let mut byte = 0;
    while byte < source.len() {
        let next = layout.next_grapheme(byte).unwrap();
        lines[layout.selection(byte..next)[0].line].push_str(&source[byte..next]);
        byte = next;
    }
    lines
}

#[test]
fn 行の字数ちょうどの次の句読点は枠の外にぶら下がる() {
    for vertical in [true, false] {
        for mark in ["、", "。"] {
            let source = format!("あいうえお{mark}かきくけこ{mark}さしすせそ{mark}たち{mark}");
            let layout = typeset_in(&source, vertical, 5.);
            assert_eq!(
                lines_of(&layout, &source),
                [
                    format!("あいうえお{mark}"),
                    format!("かきくけこ{mark}"),
                    format!("さしすせそ{mark}"),
                    format!("たち{mark}"),
                ],
                "縦書き {vertical}"
            );
            // ぶら下がった字は、行の字数の次の位置に置かれ、1文字分の幅がある
            let (start, end) = cell(&layout, "あいうえお".len());
            near(start, 100.);
            near(end, 120.);
            // 段落の終わりの句点でも同じ
            let source = format!("あいうえお{mark}");
            let layout = typeset_in(&source, vertical, 5.);
            assert_eq!(layout.line_count(), 1, "縦書き {vertical}");
        }
    }
}

#[test]
fn 終わり括弧と二つ続いた句点はぶら下げずに送る() {
    for vertical in [true, false] {
        // 「。」」は「。」の後ろに「」」が続くので、ぶら下げず、前の字ごと次の行へ送る
        let source = "あいうえお。」かきくけこ";
        let layout = typeset_in(source, vertical, 5.);
        let lines = lines_of(&layout, source);
        assert_eq!(lines[0], "あいうえ", "縦書き {vertical}");
        assert!(
            lines[1].starts_with("お。」"),
            "縦書き {vertical}：{lines:?}"
        );
        // 終わり括弧だけが行の外に出ることはない
        let source = "あいうえお」かきくけこ";
        let layout = typeset_in(source, vertical, 5.);
        let lines = lines_of(&layout, source);
        assert_eq!(lines[0], "あいうえ", "縦書き {vertical}");
        for line in lines {
            assert!(!line.starts_with(['、', '。', '」']), "{line}");
        }
    }
}
