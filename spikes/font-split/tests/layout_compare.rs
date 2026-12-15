//! 分ける前（元のフォント）と後（核だけで組む）で、字形番号・位置・行が同じかを比べる。
//!
//! 先に `tools/fonts/split.py` で分けたフォントを作る。`cargo test -p font-split --release -- --ignored` で回す。
//! 環境変数：`FONT_SPLIT_OUT`（分けたフォントの場所）、`FONT_SPLIT_CORPUS`（青空文庫の本文の場所）。

use std::{fs, path::PathBuf};

use font_split::split::{Manifest, Owner};
use tategaki::{Affinity, GlyphKind, Metrics, Typesetter, parse};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn out_dir() -> PathBuf {
    std::env::var_os("FONT_SPLIT_OUT")
        .map_or_else(|| root().join("tools/fonts/out/default"), PathBuf::from)
}

fn read(path: PathBuf) -> Vec<u8> {
    fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "{} を読めません（{e}）。先に tools/fonts/split.py で分けたフォントを作る",
            path.display()
        )
    })
}

fn full() -> Vec<u8> {
    read(root().join("assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf"))
}

const METRICS: [Metrics; 2] = [
    Metrics {
        font_size: 22.,
        line_pitch: 40.,
        line_extent: 572.,
        vertical: true,
    },
    Metrics {
        font_size: 22.,
        line_pitch: 40.,
        line_extent: 440.,
        vertical: false,
    },
];

/// 比べる字形。位置はビットで比べる（誤差を許さない）
type Record = (u32, u32, u32, u32, bool);

/// 字形の位置（インライン・ブロック・回転）、行数、カーソルの位置。字形番号は含まない
type Placement = (Vec<(u32, u32, bool)>, usize, Vec<(usize, u32)>);

/// 組めなかった段落は、エラーの名前を持つ（どちらのフォントでも同じエラーになるはず）
#[derive(Debug, PartialEq)]
enum Shape {
    Failed(String),
    Laid(Laid),
}

#[derive(Debug, PartialEq)]
struct Laid {
    glyphs: Vec<Record>,
    lines: usize,
    /// 1文字ごとの、カーソルの行と位置
    carets: Vec<(usize, u32)>,
}

fn shapes(font: Vec<u8>, metrics: Metrics, source: &str) -> Vec<Shape> {
    let mut typesetter = Typesetter::new(font, metrics).expect("フォントを読める");
    let document = parse(source);
    document
        .paragraphs()
        .iter()
        .map(|paragraph| {
            let layout = match typesetter.layout(paragraph) {
                Ok(layout) => layout,
                Err(error) => return Shape::Failed(format!("{error:?}")),
            };
            let mut carets = Vec::new();
            let text = paragraph.text();
            for (byte, _) in text.char_indices().chain([(text.len(), ' ')]) {
                let span = layout.caret(byte, Affinity::Downstream);
                carets.push((span.line, span.start.to_bits()));
            }
            Shape::Laid(Laid {
                glyphs: layout
                    .glyphs()
                    .iter()
                    .map(|g| {
                        (
                            g.id,
                            g.inline.to_bits(),
                            g.block.to_bits(),
                            g.size.to_bits(),
                            g.kind == GlyphKind::Rotated,
                        )
                    })
                    .collect(),
                lines: layout.line_count(),
                carets,
            })
        })
        .collect()
}

/// 小説に出る崩れやすい並び。1行が1段落。
const LINES: &[(&str, &str)] = &[
    (
        "約物の連続",
        "「あ」。『い』、（う）！？「「えお」」。」、。（（",
    ),
    (
        "約物の連続2",
        "……」。——」！？」。、、。。「『（［｛〈《》〉｝］）』」",
    ),
    (
        "三点リーダーと罫線",
        "そう言って……。——それでも、彼は——いや、……",
    ),
    (
        "ルビ",
        "｜吾輩《わがはい》は猫《ねこ》である。｜見当《けんとう》がつかぬ。",
    ),
    (
        "ルビと約物",
        "「｜俺《おれ》は、｜彼《かれ》を……！」と｜叫《さけ》んだ。",
    ),
    (
        "傍点",
        "何でも《《薄暗い》》所で《《ニャーニャー》》泣いていた。",
    ),
    (
        "縦中横",
        "12月25日の午後3時、2人は!!と叫び、??と返した。2024年、100人、7?",
    ),
    (
        "回転した英字",
        "Rust と gpui で書かれた Editor を、ゆっくり開いた。ABC abc xyz",
    ),
    (
        "半角の欧文と数字",
        "He said, \"Hello, world.\" 1234567890 (a) [b] {c} a-b_c/d.e",
    ),
    ("全角の英数", "ＡＢＣＤ　ａｂｃｄ　１２３４　ＵＳＢ"),
    (
        "第2水準と異体字",
        "𠮷野家の𠮷。髙橋と高橋、﨑と崎、唖然、鯵、鴎、竈、凜、蠱、饅頭、齲",
    ),
    (
        "第2水準の連続",
        "丼丿乂乖乘亂亅豫亊舒弍于亞亟亠亢亰亳亶从仍仄仆仂仗仞仭仟价伉佚估",
    ),
    (
        "先に読まない漢字の中にある約物",
        "「鬱」、『鬱蒼』。（罅）！鬨？",
    ),
    (
        "ひらがなかな記号",
        "あいうえおぁぃぅぇぉっゃゅょゎ、アイウエオァィゥェォッャュョヮヴヵヶー〜・／",
    ),
    ("丸数字と単位", "①②③⑳㈱㌔㍻㊤℃Å‰№℡"),
    (
        "ギリシャ・キリル・拡張ラテン",
        "αβγΩ ДЖЩ éèêëñçüöä ÀÉÎÕÜ ﬁﬂ",
    ),
    ("絵文字の組み合わせ", "#⃣ 1⃣ ☝️ ✌️ ☺️ ❤️"),
    (
        "長い一続きの文",
        "それからというもの私は毎日のように先生の家へ出掛けて行った。先生は例の通り静かに本を読んでいた。奥さんは台所で何かを刻んでいる音がした。私は黙って縁側に腰を掛け、庭の木々を眺めていた。",
    ),
    (
        "行頭禁則と行末禁則",
        "あああああああああああああああああああああああああ。」あああああああああああああああああああああああ「あ",
    ),
    (
        "段落の始めの字下げ",
        "　　　　字下げが多い。　　全角の空白が続く。",
    ),
    ("空行と空白", ""),
];

fn texts() -> Vec<(String, String)> {
    let mut out: Vec<_> = LINES
        .iter()
        .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
        .collect();
    let dir = std::env::var_os("FONT_SPLIT_CORPUS")
        .map_or_else(|| root().join("tools/fonts/corpus"), PathBuf::from);
    if let Ok(entries) = fs::read_dir(&dir) {
        let mut files: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "txt"))
            .collect();
        files.sort();
        for path in files {
            let text = fs::read_to_string(&path).unwrap();
            let paragraphs: Vec<_> = text.lines().filter(|l| l.chars().count() > 20).collect();
            // 作品の全体から、等間隔に取る
            let step = (paragraphs.len() / 150).max(1);
            for line in paragraphs.iter().step_by(step) {
                out.push((
                    path.file_stem().unwrap().to_string_lossy().into_owned(),
                    (*line).to_owned(),
                ));
            }
        }
    }
    out
}

fn compare(label: &str, base: &[u8], other: &[u8]) -> usize {
    let mut differing = 0;
    for metrics in METRICS {
        for (name, text) in texts() {
            let a = shapes(base.to_vec(), metrics, &text);
            let b = shapes(other.to_vec(), metrics, &text);
            if a != b {
                differing += 1;
                if differing <= 12 {
                    let shown: String = text.chars().take(24).collect();
                    eprintln!(
                        "{label} 違い：{name}（{}）{shown}…",
                        if metrics.vertical { "縦" } else { "横" }
                    );
                }
            }
        }
    }
    differing
}

#[test]
#[ignore = "tools/fonts/split.py の出力が要る"]
fn split_core_lays_out_exactly_like_the_full_font() {
    let core = read(out_dir().join("core-layout.otf"));
    let differing = compare("核", &full(), &core);
    assert_eq!(differing, 0, "{differing} 段落で、字形番号か位置か行が違う");
}

/// 比べる相手：全部の字の幅を持たず、核の字の分だけを持つフォント（設計書の「幅は全角に固定」の案）。
/// 違いを数えるだけで、落とさない。
#[test]
#[ignore = "tools/fonts/split.py --control の出力が要る"]
fn report_core_only_font_differences() {
    let core_only = read(out_dir().join("core-only.otf"));
    let mut total = 0;
    let mut differing = 0;
    for metrics in METRICS {
        for (name, text) in texts() {
            total += 1;
            let a = shapes(full(), metrics, &text);
            let b = shapes(core_only.clone(), metrics, &text);
            // 核に無い字は字形番号が変わるので、位置と行だけで比べる
            let strip = |s: Vec<Shape>| -> Vec<Placement> {
                s.into_iter()
                    .map(|s| match s {
                        Shape::Laid(s) => (
                            s.glyphs.iter().map(|g| (g.1, g.2, g.4)).collect(),
                            s.lines,
                            s.carets,
                        ),
                        Shape::Failed(_) => (Vec::new(), usize::MAX, Vec::new()),
                    })
                    .collect()
            };
            if strip(a) != strip(b) {
                differing += 1;
                if differing <= 12 {
                    let shown: String = text.chars().take(24).collect();
                    eprintln!(
                        "核だけ 違い：{name}（{}）{shown}…",
                        if metrics.vertical { "縦" } else { "横" }
                    );
                }
            }
        }
    }
    eprintln!("核だけで組んだとき、位置か行が違った段落：{differing} / {total}");
}

#[test]
#[ignore = "tools/fonts/split.py の出力が要る"]
fn every_glyph_the_layout_returns_has_an_owner() {
    let manifest =
        Manifest::parse(&String::from_utf8(read(out_dir().join("manifest.json"))).unwrap())
            .expect("manifest を読める");
    let core = read(out_dir().join("core-layout.otf"));
    let mut unowned = Vec::new();
    for metrics in METRICS {
        for (name, text) in texts() {
            for shape in shapes(core.clone(), metrics, &text) {
                let Shape::Laid(shape) = shape else { continue };
                for (id, ..) in shape.glyphs {
                    if id != 0 && manifest.owner(id) == Owner::None {
                        unowned.push((name.clone(), id));
                    }
                }
            }
        }
    }
    assert!(unowned.is_empty(), "持ち主の無い字形：{unowned:?}");
}
