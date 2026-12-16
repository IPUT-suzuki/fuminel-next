//! 長い段落を切れに分けて組んでも、まるごと組んだときと結果が同じか（#61）。

mod support;

use model::{Content, Mark, MarkKind};
use support::{FONT, Random};
use tategaki::{Affinity, Glyph, Metrics, ParagraphLayout, Span, Typesetter, parse};

const AFFINITIES: [Affinity; 2] = [Affinity::Upstream, Affinity::Downstream];

fn typesetter(vertical: bool, columns: f32, window: usize) -> Typesetter {
    let metrics = Metrics {
        font_size: 20.,
        line_pitch: 34.,
        line_extent: 20. * columns,
        vertical,
    };
    let mut typesetter = Typesetter::new(FONT.to_vec(), metrics).unwrap();
    typesetter.set_window(window);
    typesetter
}

/// 切れごとに座標の原点が違うので、小数の丸めで、最後の桁が違うことがある。
fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn same_glyphs(a: &[Glyph], b: &[Glyph]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            (std::env::var("EXOTIC").is_ok() || a.id == b.id)
                && a.kind == b.kind
                && close(a.inline, b.inline)
                && close(a.block, b.block)
                && close(a.size, b.size)
        })
}

fn same_spans(a: &[Span], b: &[Span]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| a.line == b.line && close(a.start, b.start) && close(a.end, b.end))
}

/// 字形・行・位置が、まるごと組んだものと同じか。違えば、見つけた違いを返す。
fn difference(
    whole: &ParagraphLayout,
    chunked: &ParagraphLayout,
    text: &str,
    every: usize,
) -> Option<String> {
    if whole.line_count() != chunked.line_count() {
        return Some(format!(
            "行の数 {} と {}",
            whole.line_count(),
            chunked.line_count()
        ));
    }
    let (a, b) = (whole.glyphs(), chunked.glyphs());
    if !same_glyphs(&a, &b) {
        let at = a
            .iter()
            .zip(&b)
            .position(|(a, b)| !same_glyphs(&[*a], &[*b]));
        return Some(format!(
            "字形 {} と {} 個。最初の違い {at:?}：{:?} と {:?}",
            a.len(),
            b.len(),
            at.map(|at| a[at]),
            at.map(|at| b[at])
        ));
    }
    // 長い本文は、すべての位置を比べると終わらないので、`every` 字ほどおきの書記素の境目だけを比べる
    let mut at = 0;
    loop {
        for affinity in AFFINITIES {
            let (x, y) = (whole.caret(at, affinity), chunked.caret(at, affinity));
            if !same_spans(&[x], &[y]) {
                return Some(format!(
                    "{at} バイト目のカーソル {affinity:?} {x:?} と {y:?}"
                ));
            }
        }
        if whole.next_grapheme(at) != chunked.next_grapheme(at) {
            return Some(format!("{at} バイト目の次の書記素"));
        }
        if whole.prev_grapheme(at) != chunked.prev_grapheme(at) {
            return Some(format!("{at} バイト目の前の書記素"));
        }
        let Some(next) = whole.next_grapheme(at) else {
            break;
        };
        let (x, y) = (whole.selection(at..next), chunked.selection(at..next));
        if !same_spans(&x, &y) {
            return Some(format!("{at}..{next} の選択 {x:?} と {y:?}"));
        }
        at = next;
        if every > 1 {
            // 書記素を数えながら進むと、長い本文で終わらない。字の数で飛び、次の境目に寄せる
            let mut jump = (at + every * 3).min(text.len());
            while !text.is_char_boundary(jump) {
                jump += 1;
            }
            match whole.next_grapheme(jump) {
                Some(skip) if jump < text.len() => at = skip,
                _ => break,
            }
        }
    }
    let all = 0..text.len();
    if !same_spans(&whole.selection(all.clone()), &chunked.selection(all)) {
        return Some("全体の選択".to_owned());
    }
    for line in (0..whole.line_count()).step_by(every) {
        for inline in [0., 7., 33., 61., 155., 1000.] {
            let (x, y) = (whole.hit(line, inline), chunked.hit(line, inline));
            if x != y {
                return Some(format!("{line} 行目の {inline} の字 {x:?} と {y:?}"));
            }
        }
    }
    None
}

/// 比べた数を返す。組めなくて外した段落は比べない（#91）。
#[track_caller]
fn check(content: &Content, vertical: bool, columns: f32, window: usize) -> bool {
    check_every(content, vertical, columns, window, 1)
}

/// `every` 個おきの位置だけを細かく比べる。
#[track_caller]
fn check_every(
    content: &Content,
    vertical: bool,
    columns: f32,
    window: usize,
    every: usize,
) -> bool {
    let started = std::time::Instant::now();
    let whole = typesetter(vertical, columns, usize::MAX / 4)
        .layout(content)
        .unwrap();
    let whole_time = started.elapsed();
    let chunked = typesetter(vertical, columns, window)
        .layout(content)
        .unwrap();
    if every > 1 {
        eprintln!(
            "　まるごと {whole_time:?}（飾りを外した {}）、切れ {:?}（飾りを外した {}）",
            whole.degraded(),
            started.elapsed() - whole_time,
            chunked.degraded()
        );
    }
    // 組めなくて飾りや字を外した所は、外す範囲が切れごとになるので、結果が違ってよい（#91）
    if whole.degraded() || chunked.degraded() {
        return false;
    }
    if let Some(found) = difference(&whole, &chunked, &content.text, every) {
        let shown: String = format!("{content:?}").chars().take(400).collect();
        panic!("{found}\n縦書き {vertical}、{columns} 字、窓 {window} 字\n{shown}");
    }
    true
}

fn plain(text: &str) -> Content {
    Content::plain(text)
}

#[test]
fn 和文の長い段落はどこで切っても同じになる() {
    let sentence = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。";
    let text = sentence.repeat(12);
    for vertical in [true, false] {
        for columns in [3., 7., 20.] {
            for window in [10, 30, 100] {
                check(&plain(&text), vertical, columns, window);
            }
        }
    }
}

#[test]
fn 切れに分けた段落は終わりまで組むと切れが2つ以上になる() {
    let mut typesetter = typesetter(true, 10., 50);
    let text = "あいうえおかきくけこ".repeat(100);
    let mut layout = typesetter.begin(std::sync::Arc::new(plain(&text)));
    typesetter.lay_chunk(&mut layout).unwrap();
    assert!(!layout.is_complete());
    assert!(layout.laid_bytes() > 0 && layout.laid_bytes() < text.len());
    assert!(layout.laid_lines() > 0 && layout.line_count() > layout.laid_lines());
}

const LETTERS: &str = "あいうえおかきくけこ漢字本文吾輩猫っゃー、。「」（）…—―々　 abcWfi-!?12\t\
    \u{300}\u{3099}\u{fe0f}\u{200d}é😀👨👩🏽🇯🇵𠮷葛〜・；：";

fn random_content(random: &mut Random, length: usize) -> Content {
    let mut letters: Vec<char> = LETTERS.chars().collect();
    if std::env::var("EXOTIC").is_ok() {
        letters.extend([
            '\u{20e3}',
            '\u{200b}',
            '\u{2060}',
            '\u{ad}',
            '\u{a0}',
            '\u{fffc}',
            '\u{e0100}',
        ]);
    }
    // 少ない種類の文字を繰り返すほうが、組み合わせが当たりやすい
    let few: Vec<char> = (0..2 + random.below(10))
        .map(|_| *random.pick(&letters))
        .collect();
    let pool = if random.below(3) == 0 { &letters } else { &few };
    let text: String = (0..length).map(|_| *random.pick(pool)).collect();
    let mut ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    ends.push(text.len());
    let mut marks: Vec<Mark> = Vec::new();
    for _ in 0..random.below(1 + length / 20) {
        let (one, other) = (*random.pick(&ends), *random.pick(&ends));
        let (start, end) = (one.min(other), one.max(other));
        // 長いルビや傍点は、行をまたぐ
        if start == end || end - start > 60 {
            continue;
        }
        let kind = match random.below(4) {
            0 | 1 => {
                let reading = ["よみ", "ルビ", "ながいよみがなです", "a"][random.below(4)];
                MarkKind::Ruby(reading.to_owned())
            }
            2 => MarkKind::Emphasis,
            _ => MarkKind::Upright,
        };
        // 同じ種類で重ならないものだけ
        let apart = marks.iter().all(|mark| {
            let same = std::mem::discriminant(&mark.kind) == std::mem::discriminant(&kind);
            !same || mark.range.end <= start || end <= mark.range.start
        });
        if apart {
            marks.push(Mark {
                range: start..end,
                kind,
            });
        }
    }
    marks.sort_by(|a, b| (a.range.start, &a.kind).cmp(&(b.range.start, &b.kind)));
    Content { text, marks }
}

#[test]
fn でたらめな長い段落はどこで切っても同じになる() {
    let seed = std::env::var("SEED")
        .ok()
        .and_then(|seed| seed.parse().ok());
    let rounds = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok());
    let mut random = Random(seed.unwrap_or(61));
    let mut compared = 0;
    for round in 0..rounds.unwrap_or(150) {
        let length = 60 + random.below(300);
        let content = random_content(&mut random, length);
        let vertical = round % 2 == 0;
        let columns = [3., 4., 7., 13., 40.][random.below(5)];
        let window = [6, 12, 25, 60][random.below(4)];
        compared += usize::from(check(&content, vertical, columns, window));
    }
    // ほとんどは、外さずに組めている
    assert!(compared * 2 > rounds.unwrap_or(150), "比べた数 {compared}");
}

/// 青空文庫の長編を、改行を全部取って1段落にして、切れに分けても同じになるか。
/// 作品は、手元の `AOZORA_DIR` に置いたときだけ使う。`AOZORA_CHARS` で、先頭から使う字数を変える。
#[test]
fn 青空文庫の長編を1段落にしても切れに分けて同じになる() {
    let Some(dir) = std::env::var_os("AOZORA_DIR") else {
        eprintln!("AOZORA_DIR が無いので、飛ばす");
        return;
    };
    let limit: usize = std::env::var("AOZORA_CHARS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(100_000);
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "作品が無い");
    for path in files {
        let source = std::fs::read_to_string(&path).unwrap();
        let source: String = source
            .chars()
            .filter(|ch| !matches!(ch, '\n' | '\r'))
            .collect();
        // ルビの途中で切らないよう、句点で終える
        let head: String = source.chars().take(limit).collect();
        let head = &head[..head
            .rfind('。')
            .map_or(head.len(), |at| at + '。'.len_utf8())];
        let paragraphs = parse(head);
        assert_eq!(paragraphs.len(), 1);
        let content = &paragraphs[0];
        let mut compared = 0;
        for (vertical, columns) in [(true, 20.), (true, 31.), (false, 30.), (false, 45.)] {
            compared += usize::from(check_every(content, vertical, columns, 400, 997));
        }
        eprintln!(
            "{}：{} 字、{} 通りを比べた",
            path.display(),
            content.text.chars().count(),
            compared
        );
        assert!(
            compared > 0,
            "{}：組めなくて、比べられなかった",
            path.display()
        );
    }
}
