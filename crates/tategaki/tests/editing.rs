use tategaki::{
    Affinity, Document, Editor, GlyphKind, MarkKind, Metrics, Movement, Pos, Span, Typesetter,
    parse,
};

const FONT: &[u8] = include_bytes!("../../../assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf");
const METRICS: Metrics = Metrics {
    font_size: 20.,
    line_pitch: 34.,
    line_extent: 200.,
    vertical: true,
};

fn editor(source: &str) -> Editor {
    Editor::new(
        parse(source),
        Typesetter::new(FONT.to_vec(), METRICS).unwrap(),
    )
}

fn text(editor: &Editor) -> String {
    let document = editor.document();
    document.text_in(Pos::default()..document.end())
}

#[test]
fn ルビと傍点の記法を読む() {
    let document = parse("｜吾輩《わがはい》は猫《ねこ》で《《ある》》。");
    let paragraph = &document.paragraphs()[0];
    assert_eq!(paragraph.text(), "吾輩は猫である。");
    let marks: Vec<_> = paragraph
        .marks()
        .iter()
        .map(|mark| (&paragraph.text()[mark.range.clone()], mark.kind.clone()))
        .collect();
    assert_eq!(
        marks,
        [
            ("吾輩", MarkKind::Ruby("わがはい".into())),
            ("猫", MarkKind::Ruby("ねこ".into())),
            ("ある", MarkKind::Emphasis),
        ]
    );
}

#[test]
fn 閉じていない記法は本文に残す() {
    assert_eq!(parse("｜吾輩《わが").paragraphs()[0].text(), "｜吾輩《わが");
    assert_eq!(parse("《《》》").paragraphs()[0].text(), "《《》》");
}

#[test]
fn 書き換えても飾りは同じ文字に付く() {
    let mut document = parse("あ｜漢字《かんじ》い《《うえお》》");
    document.replace(Pos::new(0, 0)..Pos::new(0, 0), "前\n");
    let paragraph = &document.paragraphs()[1];
    assert_eq!(
        &paragraph.text()[paragraph.marks()[0].range.clone()],
        "漢字"
    );
    let start = paragraph.marks()[1].range.start + 3;
    document.replace(Pos::new(1, start)..Pos::new(1, start), "ん");
    let paragraph = &document.paragraphs()[1];
    assert_eq!(
        &paragraph.text()[paragraph.marks()[1].range.clone()],
        "うんえお"
    );
}

#[test]
fn utf16の位置を行き来できる() {
    let document = parse("a𠮷い\n\nう");
    assert_eq!(document.utf16_len(), 4 + 1 + 1 + 1);
    for (pos, offset) in [
        (Pos::new(0, 1), 1),
        (Pos::new(0, 5), 3),
        (Pos::new(1, 0), 5),
        (Pos::new(2, 3), 7),
    ] {
        assert_eq!(document.pos_to_utf16(pos), offset);
        assert_eq!(document.pos_from_utf16(offset), pos);
    }
    assert_eq!(document.pos_from_utf16(2), Pos::new(0, 1));
    assert_eq!(document.pos_from_utf16(99), document.end());
}

#[test]
fn 変換の途中と確定で文字が増えも減りもしない() {
    let mut editor = editor("前後");
    editor.select(Pos::new(0, 3)..Pos::new(0, 3));
    for step in ["k", "か", "かn", "かん", "かんじ", "漢字", "感じ"] {
        editor.compose(None, step, None);
        assert_eq!(text(&editor), format!("前{step}後"));
        assert_eq!(editor.head(), Pos::new(0, 3 + step.len()));
    }
    editor.insert(None, "漢字");
    editor.unmark();
    assert_eq!(text(&editor), "前漢字後");
    assert_eq!(editor.head(), Pos::new(0, 9));
}

#[test]
fn 変換を取り消すと元に戻る() {
    let mut editor = editor("前後");
    editor.select(Pos::new(0, 3)..Pos::new(0, 3));
    editor.compose(None, "かんじ", None);
    editor.compose(None, "", None);
    assert_eq!(text(&editor), "前後");
    assert_eq!(editor.marked(), None);
    assert_eq!(editor.head(), Pos::new(0, 3));
}

#[test]
fn 縦書きでは文字が下へ行が左へ進む() {
    let mut editor = editor("あいうえおかきくけこさしすせそ");
    let layout = editor.layout(0).unwrap();
    assert_eq!(layout.line_count(), 2);
    let glyphs = layout.glyphs();
    assert!(glyphs[1].inline > glyphs[0].inline);
    assert!((glyphs[0].block - 20.).abs() < 0.1);
    assert!(glyphs[10].block > glyphs[0].block + 30.);
    editor.select(Pos::new(0, 0)..Pos::new(0, 0));
    editor.move_by(Movement::NextCharacter, false).unwrap();
    assert_eq!(editor.head(), Pos::new(0, 3));
    editor.move_by(Movement::NextLine, false).unwrap();
    assert_eq!(editor.head(), Pos::new(0, 33));
    editor.move_by(Movement::PreviousLine, false).unwrap();
    assert_eq!(editor.head(), Pos::new(0, 3));
}

#[test]
fn 英単語は回し2桁の数字は縦中横にする() {
    let mut editor = editor("12月のhello");
    let kinds: Vec<_> = editor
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
    let mut plain = editor("漢字漢字漢字漢字漢字漢字漢字漢字");
    let mut ruby = editor("漢字《かんじ》漢字漢字漢字漢字漢字漢字漢字");
    let last = |editor: &mut Editor| {
        let layout = editor.layout(0).unwrap();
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
fn カーソルは段落をまたぎ空の段落も通る() {
    let mut editor = editor("あ\n\nい");
    for expected in [
        Pos::new(0, 3),
        Pos::new(1, 0),
        Pos::new(2, 0),
        Pos::new(2, 3),
        Pos::new(2, 3),
    ] {
        editor.move_by(Movement::NextCharacter, false).unwrap();
        assert_eq!(editor.head(), expected);
    }
    editor.select(Pos::new(2, 0)..Pos::new(2, 0));
    editor.delete(false).unwrap();
    assert_eq!(text(&editor), "あ\nい");
}

#[test]
fn 押した場所とカーソルの場所が合う() {
    let mut editor = editor("一行目の文章はここまで続きます。\n二つ目の段落。");
    for block in [10., 44., 78.] {
        for inline in [0., 41., 99.] {
            editor.click(block, inline, false).unwrap();
            let head = editor.head();
            let caret = editor.caret().unwrap();
            let start = editor
                .visible(400.)
                .unwrap()
                .iter()
                .find(|(p, _)| *p == head.paragraph)
                .unwrap()
                .1;
            let line = start + caret.line as f32 * METRICS.line_pitch;
            assert!((line..line + METRICS.line_pitch).contains(&block));
            assert!((caret.start - inline).abs() <= 20., "{inline} と {caret:?}");
        }
    }
}

#[test]
fn カーソルを見える位置に出す() {
    let source =
        vec!["この段落は見えるところまで動かすための文章です。"; 200].join("\n");
    let mut editor = editor(&source);
    editor.move_by(Movement::DocumentEnd, false).unwrap();
    editor.reveal_caret(300.).unwrap();
    let caret = editor.caret().unwrap();
    let start = editor
        .visible(300.)
        .unwrap()
        .iter()
        .find(|(p, _)| *p == 199)
        .unwrap()
        .1;
    let line = start + caret.line as f32 * METRICS.line_pitch;
    assert!(line >= 0. && line + METRICS.line_pitch <= 300.1, "{line}");
}

/// 決まった乱数の列で書き換えを続け、素の文字列に同じ書き換えをした結果と比べる。
#[test]
fn でたらめに書き換えても素の文字列と同じになる() {
    let mut editor = editor("吾輩《わがはい》は猫で《《ある》》。\n名前は12まだ無い。\n\nhello");
    let mut plain: Vec<char> = text(&editor).chars().collect();
    let mut seed = 7_u64;
    let mut next = |limit: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % limit
    };
    for _ in 0..600 {
        let from = next(plain.len() + 1);
        let to = (from + next(4)).min(plain.len());
        let added = ["", "あ", "𠮷", "\n", "か\nき", "ab", "、」"][next(7)];
        let units = |count: usize| plain[..count].iter().map(|ch| ch.len_utf16()).sum();
        let document: &Document = editor.document();
        let range = document.pos_from_utf16(units(from))..document.pos_from_utf16(units(to));
        if next(2) == 0 {
            editor.insert(Some(range), added);
        } else {
            editor.compose(Some(range), added, None);
            editor.unmark();
        }
        plain.splice(from..to, added.chars());
        assert_eq!(text(&editor), plain.iter().collect::<String>());
        editor.visible(400.).unwrap();
        editor.caret().unwrap();
        for paragraph in editor.document().paragraphs() {
            for mark in paragraph.marks() {
                assert!(!paragraph.text()[mark.range.clone()].is_empty());
            }
        }
    }
}

#[test]
fn 約物は空きを含めて全角になる() {
    for vertical in [true, false] {
        let metrics = Metrics {
            vertical,
            ..METRICS
        };
        let mut editor = Editor::new(
            parse("る。名（あ）"),
            Typesetter::new(FONT.to_vec(), metrics).unwrap(),
        );
        let layout = editor.layout(0).unwrap();
        let start = |byte: usize| layout.selection(byte..byte + 3)[0].start;
        assert_eq!(start(6) - start(3), 20., "句点と後ろの空きで全角");
        assert_eq!(start(12) - start(6), 40., "始め括弧と前の空きで全角");
        // 始め括弧の字形は、全角の枠の後ろ半分に描かれている。枠ごと半角だけ前へずらす
        let glyphs = layout.glyphs();
        assert!((glyphs[4].inline - glyphs[3].inline - 20.).abs() < 0.1);
    }
}

#[test]
fn カーソルはどの位置でも文字の境目に出る() {
    let source = "　彼は Rust と《《傍点》》のあるエディタを、ゆっくりと開いた。「速い……」そう呟《つぶや》いた。終";
    let mut editor = editor(source);
    let source_text = editor.document().paragraphs()[0].text().to_owned();
    let length = source_text.len();
    let layout = editor.layout(0).unwrap();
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
    let mut editor = editor("あ——い");
    let layout = editor.layout(0).unwrap();
    let at = |byte| layout.caret(byte, Affinity::Upstream).start;
    assert!(at(3) < at(6) && at(6) < at(9));
}
