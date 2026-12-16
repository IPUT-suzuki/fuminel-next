//! 決まりどおりに折れない並びの折り返し（#83）。

mod support;

use model::Content;
use support::{FONT, Random};
use tategaki::{Affinity, Metrics, ParagraphLayout, Typesetter, parse};

const SIZE: f32 = 20.;

fn metrics(vertical: bool, columns: f32) -> Metrics {
    Metrics {
        font_size: SIZE,
        line_pitch: 34.,
        line_extent: SIZE * columns,
        vertical,
    }
}

fn typeset(content: &Content, vertical: bool, columns: f32) -> ParagraphLayout {
    let mut typesetter = Typesetter::new(FONT.to_vec(), metrics(vertical, columns)).unwrap();
    typesetter.layout(content).unwrap()
}

fn plain(text: impl Into<String>) -> Content {
    Content {
        text: text.into(),
        marks: Vec::new(),
    }
}

struct Cell {
    byte: usize,
    line: usize,
    start: f32,
    end: f32,
}

fn cells(layout: &ParagraphLayout, text: &str) -> Vec<Cell> {
    let mut cells = Vec::new();
    let mut byte = 0;
    while byte < text.len() {
        let next = layout.next_grapheme(byte).unwrap();
        for span in layout.selection(byte..next) {
            cells.push(Cell {
                byte,
                line: span.line,
                start: span.start,
                end: span.end,
            });
        }
        byte = next;
    }
    cells
}

/// 行ごとの文字列。
fn lines(content: &Content, vertical: bool, columns: f32) -> Vec<String> {
    let layout = typeset(content, vertical, columns);
    let mut lines = vec![String::new(); layout.line_count()];
    for cell in cells(&layout, &content.text) {
        let next = layout.next_grapheme(cell.byte).unwrap();
        lines[cell.line].push_str(&content.text[cell.byte..next]);
    }
    lines
}

/// どの行も枠に収まり、字の間が広がりすぎていないこと。
///
/// 広げてよいのは、1か所につき、和文の字どうしで文字の半分まで、欧文や約物の隣で4分の3まで。
/// 行の終わりの半角の空白は、欧文の組版の決まりで幅に数えないので、枠の外に出てよい。
/// 行の終わりの「、」「。」は、1文字分まで枠の外にぶら下げてよい（#112）。
#[track_caller]
fn check(content: &Content, vertical: bool, columns: f32) {
    let text = &*content.text;
    let layout = typeset(content, vertical, columns);
    let cells = cells(&layout, text);
    let name = || format!("{text:?}　縦書き {vertical}　1行 {columns}字");
    for cell in &cells {
        let blank = cell.end - cell.start < 0.1 || text[cell.byte..].starts_with(' ');
        let hung =
            text[cell.byte..].starts_with(['、', '。']) && cell.end <= SIZE * (columns + 1.) + 0.1;
        assert!(
            blank || hung || cell.end <= SIZE * columns + 0.1,
            "{}：{}行目の {} バイト目が {} まで出る",
            name(),
            cell.line,
            cell.byte,
            cell.end
        );
    }
    // 長い1行に組んだときのすき間と比べて、どれだけ広げたか
    let natural = self::cells(&typeset(content, vertical, 10_000.), text);
    let gap = |cells: &[Cell], index: usize| cells[index + 1].start - cells[index].end;
    let japanese = |cell: &Cell| {
        let letter = text[cell.byte..].chars().next();
        letter.is_some_and(|ch| matches!(ch, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | '一'..='龠'))
    };
    for index in 0..cells.len().saturating_sub(1) {
        if cells[index].line != cells[index + 1].line {
            continue;
        }
        let wider = gap(&cells, index) - gap(&natural, index);
        let both = japanese(&cells[index]) && japanese(&cells[index + 1]);
        assert!(
            wider <= SIZE * if both { 0.5 } else { 0.75 } + 0.1,
            "{}：{} バイト目の後ろを {wider} 広げた",
            name(),
            cells[index].byte
        );
    }
}

#[test]
fn 折れない並びも枠に収める() {
    let cases = [
        "っ".repeat(60),
        "あ".repeat(5) + &"っ".repeat(60),
        "あ".repeat(10) + &"っ".repeat(25) + &"あ".repeat(30),
        "a".repeat(60),
        "あ".repeat(5) + &"a".repeat(60),
        "…".repeat(60),
        "—".repeat(60),
        "！".repeat(60),
        "（".repeat(60),
        "。".repeat(60),
        "1".repeat(90),
        "　".repeat(60),
        "\t".repeat(60),
        "あいうえお\t".repeat(8),
        "あ".repeat(15) + &" ".repeat(200) + "あ",
    ];
    for text in cases {
        for vertical in [true, false] {
            check(&plain(&*text), vertical, 20.);
        }
    }
}

#[test]
fn でたらめに混ぜた並びも枠に収める() {
    let pieces = [
        "っ",
        "ゃ",
        "ー",
        "々",
        "ゝ",
        "！",
        "？",
        "!",
        "?",
        "…",
        "‥",
        "—",
        "―",
        "（",
        "「",
        "）",
        "」",
        "、",
        "。",
        ",",
        ".",
        "・",
        "：",
        "％",
        "￥",
        "$",
        "%",
        "あ",
        "漢",
        "ア",
        "a",
        "W",
        "fi",
        "é",
        "1",
        "12",
        "-",
        "/",
        "'",
        "(",
        ")",
        " ",
        "　",
        "\t",
        "\u{a0}",
        "\u{2060}",
        "〳〵",
        "か゚",
        "葛󠄀",
        "👨‍👩‍👧",
        "🇯🇵",
        "→",
        "α",
    ];
    let mut random = Random(83);
    for _ in 0..400 {
        let mut text = String::new();
        for _ in 0..1 + random.below(8) {
            // ふつうの文、同じ字の続き、ばらばらの並びを混ぜる
            match random.below(4) {
                0 => text.push_str("と、彼は言った。"),
                1 => text.push_str(&random.pick(&pieces).repeat(1 + random.below(50))),
                _ => {
                    for _ in 0..random.below(30) {
                        text.push_str(random.pick(&pieces));
                    }
                }
            }
        }
        let columns = [5., 10.3, 20., 26.][random.below(4)];
        check(&plain(text), random.below(2) == 0, columns);
    }
}

#[test]
fn 手前の行はゆるめて折った分で埋める() {
    for vertical in [true, false] {
        let after = |text: &str| lines(&parse(text)[0], vertical, 10.);
        // 行をそろえないので、手前の行を埋めるために決まりをゆるめることはしない。
        // 割れない並びが1行に入らないときだけ、その並びの中で折る（#112）
        assert_eq!(
            after("ああああっっっっっっっっっっっっ"),
            ["あああ", "あっっっっっっっっっ", "っっっ"]
        );
        // 「っ」の前で折らなくても1行に入るなら、「っ」の前では折らない
        assert_eq!(
            after("ああああああっっっっっ"),
            ["あああああ", "あっっっっっ"]
        );
        // 1行に入る英単語は割らない。手前の行は、間を広げずに短く残す
        assert_eq!(
            after("ああああabcdefghijklmnopq"),
            ["ああああ", "abcdefghijklmnopq"]
        );
        let layout = typeset(&parse("ああああabcdefghijklmnopq")[0], vertical, 10.);
        assert_eq!(layout.selection(9..12)[0].end, 80.);
    }
}

#[test]
fn ゆるめる順は決まりの弱い所から() {
    // 始め括弧の後ろと、句読点・終わり括弧の前は、ほかに折れる所があるうちは使わない
    for line in lines(&plain("abcdefghij（klm、nop）".repeat(6)), true, 5.) {
        assert!(
            !line.starts_with(['、', '）']) && !line.ends_with('（'),
            "{line}"
        );
    }
}

#[test]
fn 一行に入るまとまりは割らない() {
    for vertical in [true, false] {
        for columns in [5., 6., 7.] {
            for mark in ["…", "—", "‥"] {
                let text = "っ".repeat(3) + &mark.repeat(30);
                for line in lines(&plain(text), vertical, columns) {
                    assert_eq!(line.matches(mark).count() % 2, 0, "{line}");
                }
            }
        }
    }
    // 縦中横の数字は、「っ」や「！」に挟まれても割れない
    for line in lines(&plain("！！！12".repeat(12)), true, 5.) {
        assert_eq!(
            line.matches('1').count(),
            line.matches('2').count(),
            "{line}"
        );
    }
    // ルビの付いた文字も割れない
    let ruby = &parse(&"っっっ漢字仮名《かんじかな》".repeat(8))[0];
    for line in lines(ruby, true, 5.) {
        assert_eq!(
            line.matches('漢').count(),
            line.matches('名').count(),
            "{line}"
        );
    }
    check(ruby, true, 5.);
}

#[test]
fn 一行を超えるルビは読みごと分ける() {
    for vertical in [true, false] {
        for columns in [5., 10.3, 20.] {
            let long = format!("ああ｜{}《{}》ああ", "漢".repeat(50), "か".repeat(90));
            let content = &parse(&long)[0];
            check(content, vertical, columns);
            let layout = typeset(content, vertical, columns);
            let kana = layout
                .glyphs()
                .into_iter()
                .filter(|glyph| glyph.size < SIZE);
            assert_eq!(kana.count(), 90);
        }
        // 1文字の読みが1行より長ければ、読みを出さずに文字だけを組む
        let content = &parse(&format!("ああ｜漢《{}》ああ", "か".repeat(90)))[0];
        check(content, vertical, 20.);
        assert_eq!(typeset(content, vertical, 20.).glyphs().len(), 5);
    }
}

#[test]
fn ゆるめて折った所でもカーソルと選択と押した所が合う() {
    let sources = [
        "あっ".to_owned() + &"っ".repeat(40),
        "あ".to_owned() + &"a".repeat(80),
        "…".repeat(40),
        "—".repeat(40),
        "（".repeat(40),
        "と、彼は、".to_owned() + &"！？".repeat(20),
    ];
    for text in sources {
        for vertical in [true, false] {
            let layout = typeset(&plain(&*text), vertical, 10.);
            assert!(layout.line_count() >= 2);
            let cells = cells(&layout, &text);
            let near = |left: f32, right: f32| (left - right).abs() < 0.2;
            for (index, cell) in cells.iter().enumerate() {
                let next = cells.get(index + 1).map_or(text.len(), |next| next.byte);
                let before = layout.caret(cell.byte, Affinity::Upstream);
                assert!(
                    before.line == cell.line && near(before.start, cell.start),
                    "{text} {}",
                    cell.byte
                );
                let after = layout.caret(next, Affinity::Downstream);
                assert!(
                    after.line == cell.line && near(after.start, cell.end),
                    "{text} {next}"
                );
                // 文字の前半を押すとその前、後半を押すとその後ろに入る
                let at = |rate: f32| cell.start + (cell.end - cell.start) * rate;
                assert_eq!(layout.hit(cell.line, at(0.2)).0, cell.byte, "{text}");
                let (byte, affinity) = layout.hit(cell.line, at(0.8));
                assert_eq!(byte, next, "{text}");
                assert_eq!(layout.caret(byte, affinity).line, cell.line, "{text}");
            }
            let whole = layout.selection(0..text.len());
            assert_eq!(whole.len(), layout.line_count(), "選択は行ごとに1つ");
        }
    }
}

/// 行ごとの文字列を、同じ組版器で求める。
fn lines_with(typesetter: &mut Typesetter, text: &str) -> Vec<String> {
    let layout = typesetter.layout(&plain(text)).unwrap();
    let mut lines = vec![String::new(); layout.line_count()];
    for cell in cells(&layout, text) {
        let next = layout.next_grapheme(cell.byte).unwrap();
        lines[cell.line].push_str(&text[cell.byte..next]);
    }
    lines
}

/// 段落の終わりに1文字ずつ打ち足して、最後の2行より前の行が動いた回数を返す。
///
/// 動いたときは、その並びと打った所を `moved` に足す。
fn moved_while_typing(text: &str, vertical: bool, columns: f32, moved: &mut Vec<String>) -> usize {
    let mut typesetter = Typesetter::new(FONT.to_vec(), metrics(vertical, columns)).unwrap();
    let mut before = Vec::new();
    let mut count = 0;
    for (end, letter) in text.char_indices() {
        let now = lines_with(&mut typesetter, &text[..end + letter.len_utf8()]);
        let settled = before.len().saturating_sub(2);
        if now.len() < settled || now[..settled] != before[..settled] {
            count += 1;
            moved.push(format!(
                "{:?}　縦書き {vertical}　1行 {columns}字　{end} バイト目で動いた：{before:?} から {now:?}",
                &text[..end + letter.len_utf8()]
            ));
        }
        before = now;
    }
    count
}

#[test]
fn 打ち足しても前の行は動かない() {
    let mut moved = Vec::new();
    let mut count = 0;
    let sentence = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。「吾輩」はここで始めて人間というものを見た……";
    for vertical in [true, false] {
        for columns in [5., 10.3, 20.] {
            count += moved_while_typing(sentence, vertical, columns, &mut moved);
            // 決まりをゆるめて折る行があっても、その前の行は動かない
            let text = "あいうえお".repeat(3) + &"a".repeat(30) + "かきくけこっっっっっっ、。）「";
            count += moved_while_typing(&text, vertical, columns, &mut moved);
        }
    }
    assert_eq!(count, 0, "{moved:#?}");
}

#[test]
fn でたらめに混ぜた並びでも打ち足しで前の行は動かない() {
    let pieces = [
        "っ",
        "ゃ",
        "ー",
        "々",
        "！",
        "…",
        "—",
        "（",
        "「",
        "）",
        "」",
        "、",
        "。",
        "・",
        "％",
        "あ",
        "漢",
        "ア",
        "a",
        "W",
        "fi",
        "1",
        "12",
        "-",
        "(",
        ")",
        " ",
        "　",
        "👨‍👩‍👧",
        "→",
    ];
    let mut random = Random(90);
    let mut moved = Vec::new();
    let mut count = 0;
    for _ in 0..40 {
        let mut text = String::new();
        for _ in 0..1 + random.below(5) {
            match random.below(3) {
                0 => text.push_str("と、彼は言った。"),
                1 => text.push_str(&random.pick(&pieces).repeat(1 + random.below(20))),
                _ => {
                    for _ in 0..random.below(20) {
                        text.push_str(random.pick(&pieces));
                    }
                }
            }
        }
        let columns = [5., 10.3, 20., 26.][random.below(4)];
        count += moved_while_typing(&text, random.below(2) == 0, columns, &mut moved);
    }
    assert_eq!(count, 0, "{moved:#?}");
}
