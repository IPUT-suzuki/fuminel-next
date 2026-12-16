//! 分けたフォントで、行と字の位置が変わらないことと、核に入れる字の決まり。

use std::{fs, path::PathBuf};

use fonts::{Owner, PARTS, core_file, owner, part_files, parts_for};
use tategaki::{Affinity, Glyph, GlyphKind, Metrics, ParagraphLayout, Typesetter, parse};
use ttf_parser::Face;

fn read(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/fonts/noto-serif-jp")
        .join(name);
    fs::read(&path).unwrap_or_else(|error| panic!("{}：{error}", path.display()))
}

fn full() -> Vec<u8> {
    read("NotoSerifJP-Regular.otf")
}

fn core() -> Vec<u8> {
    read(&format!("split/{}", core_file()))
}

fn typesetters(font: &[u8]) -> [Typesetter; 2] {
    [(572., true), (440., false)].map(|(line_extent, vertical)| {
        let metrics = Metrics {
            font_size: 22.,
            line_pitch: 40.,
            line_extent,
            vertical,
        };
        Typesetter::new(font.to_vec(), metrics).expect("フォントを読める")
    })
}

/// 字形番号・位置・大きさ・向き、行の数、1文字ごとのカーソルの行と位置。誤差を許さず、ビットで比べる。
type Shape = (Vec<[u32; 5]>, usize, Vec<(usize, u32)>);

fn shape(text: &str, layout: &ParagraphLayout) -> Shape {
    let glyph = |glyph: &Glyph| {
        let rotated = glyph.kind == GlyphKind::Rotated;
        let place = [glyph.inline, glyph.block, glyph.size].map(f32::to_bits);
        [glyph.id, place[0], place[1], place[2], rotated.into()]
    };
    let ends = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()]);
    let caret = |byte| {
        let span = layout.caret(byte, Affinity::Downstream);
        (span.line, span.start.to_bits())
    };
    (
        layout.glyphs().iter().map(glyph).collect(),
        layout.line_count(),
        ends.map(caret).collect(),
    )
}

/// 元のフォントと核で組み、違いが1つも無いことと、出てくる字形のすべてに持ち主があることを確かめる。
fn compare<'a>(texts: impl Iterator<Item = (&'a str, &'a str)>) {
    let (mut before, mut after) = (typesetters(&full()), typesetters(&core()));
    for (name, text) in texts {
        for paragraph in parse(text) {
            for (before, after) in before.iter_mut().zip(&mut after) {
                let before = before.layout(&paragraph).expect("元のフォントで組める");
                let after = after.layout(&paragraph).expect("核で組める");
                assert!(
                    shape(&paragraph.text, &before) == shape(&paragraph.text, &after),
                    "{name}：{text}"
                );
                for glyph in after.glyphs() {
                    let found = glyph.id == 0 || owner(glyph.id) != Owner::Nobody;
                    assert!(found, "{name}：持ち主の無い字形 {}：{text}", glyph.id);
                }
            }
        }
    }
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
        "第2水準にも無い漢字",
        "𰻞𰻞麺、龘、简体字。鱻と𠀋と龠、㐀㐁㐂、𫠝𫠞、𬺰𭔥",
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

#[test]
fn the_core_lays_out_text_exactly_like_the_whole_font() {
    compare(LINES.iter().copied());
}

/// `tools/fonts/corpus.py` で取った青空文庫の作品の、全部の段落。
#[test]
#[ignore = "tools/fonts/corpus.py で取った本文が要る"]
fn the_core_lays_out_whole_novels_exactly_like_the_whole_font() {
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/fonts/corpus");
    let mut novels = 0;
    for entry in fs::read_dir(corpus).expect("先に corpus.py を動かす") {
        let path = entry.expect("一覧を読める").path();
        if path.extension().is_some_and(|extension| extension == "txt") {
            let text = fs::read_to_string(&path).expect("本文を読める");
            let name = path.display().to_string();
            compare(text.lines().map(|line| (&*name, line)));
            novels += 1;
        }
    }
    assert!(novels > 0);
}

fn layout_owners(text: &str) -> Vec<Owner> {
    let mut found = Vec::new();
    for typesetter in &mut typesetters(&core()) {
        for paragraph in parse(text) {
            let layout = typesetter.layout(&paragraph).expect("組める");
            found.extend(layout.glyphs().iter().map(|glyph| owner(glyph.id)));
        }
    }
    found
}

#[test]
fn glyphs_that_stand_in_for_core_characters_are_also_in_the_core() {
    let core = core();
    let face = Face::parse(&core, 0).expect("核を読める");
    let in_core = |char: &char| {
        let glyph = face.glyph_index(*char);
        glyph.is_some_and(|glyph| owner(glyph.0.into()) == Owner::Core)
    };
    // 1字ずつ別の段落にして、縦書きで替わる字形を出す
    let chars: Vec<char> = (' '..='\u{ffff}').filter(in_core).collect();
    assert!(chars.len() > 3_700);
    for chars in chars.chunks(500) {
        let text: String = chars.iter().flat_map(|char| [*char, '\n']).collect();
        assert!(
            layout_owners(&text)
                .iter()
                .all(|owner| *owner == Owner::Core)
        );
    }
}

#[test]
fn the_core_has_kana_punctuation_dots_and_joined_dashes() {
    let dashes: String = (1..12).map(|count| "—".repeat(count) + "あ―\n").collect();
    let text = "いろはにほへと　ちりぬるを。「ガギグゲゴ」『ァィゥェォッャュョ』、……！？（ヴー）・〝〟〜\n\
                《《傍点》》と《《ダッシュ》》、12月25日!!、??、亜唖娃阿哀愛挨姶逢葵　湾碗腕\n";
    for owner in layout_owners(&format!("{text}{dashes}")) {
        assert_eq!(owner, Owner::Core);
    }
}

#[test]
fn finds_the_parts_that_a_text_needs() {
    let core = core();
    let face = Face::parse(&core, 0).expect("核を読める");
    assert_eq!(parts_for("吾輩は猫である。", &face), []);
    let rare = parts_for("鬱蒼とした森で、𠮷田は髙橋と魑魅魍魎を見た。", &face);
    assert!(rare.len() > 1 && rare.iter().all(|part| *part < PARTS));
    assert_eq!(parts_for("鬱", &face), [0]);
}

/// 公式の全部入りの書体から持ってきた字（#105）。これまでは文字表に無く、四角（字形番号0）で出た。
#[test]
fn rare_kanji_are_laid_out_as_glyphs_and_come_from_the_parts() {
    let text = "𰻞𰻞麺\n龘\n简体字\n";
    let core = core();
    let face = Face::parse(&core, 0).expect("核を読める");
    let parts = parts_for(text, &face);
    assert!(!parts.is_empty() && parts.iter().all(|part| *part < PARTS));
    // 縦書きでも横書きでも、字形番号0（四角）にならず、持ち主がある。増えた字は、後ろの部品（16〜）から出る
    for typesetter in &mut typesetters(&core) {
        let mut added = 0;
        for paragraph in parse(text) {
            let layout = typesetter.layout(&paragraph).expect("組める");
            assert!(!layout.glyphs().is_empty());
            for glyph in layout.glyphs() {
                assert_ne!(glyph.id, 0, "{}", paragraph.text);
                assert_ne!(owner(glyph.id), Owner::Nobody, "{}", paragraph.text);
                added += usize::from(matches!(owner(glyph.id), Owner::Part(part) if part >= 16));
            }
        }
        // 「𰻞」2字と「龘」、「简」（「体」「字」は第1水準）
        assert!(added >= 4, "{added}");
    }
}

/// 異体字の指定で選んだ字形は、輪郭がどのファイルにも無く、空白になっていた（#111）。
#[test]
fn glyphs_chosen_by_a_variation_sequence_come_from_the_parts() {
    let core = core();
    let face = Face::parse(&core, 0).expect("核を読める");
    for (text, plain) in [("葛\u{e0100}", "葛"), ("辻\u{e0100}", "辻")] {
        assert_eq!(parts_for(plain, &face), []);
        let parts = parts_for(text, &face);
        assert_eq!(parts.len(), 1, "{plain}");
        for typesetter in &mut typesetters(&core) {
            let layout = typesetter.layout(&parse(text)[0]).expect("組める");
            let owners: Vec<_> = layout
                .glyphs()
                .iter()
                .map(|glyph| owner(glyph.id))
                .collect();
            assert!(owners.contains(&Owner::Part(parts[0])), "{plain}");
            assert!(!owners.contains(&Owner::Nobody), "{plain}");
        }
    }
}

/// 公式の書体には、中国と韓国の字形に替える決まりがある。言語を指定しない文章では、日本の字形のまま。
#[test]
fn text_without_a_language_keeps_the_japanese_forms() {
    let core = core();
    let face = Face::parse(&core, 0).expect("核を読める");
    // 日本と中国で字形が違う字。文字表が指す字形に、組んだ字形が一致する（縦書きの置き換えが無い字）
    let text = "直骨令海刃";
    let mut typesetter = typesetters(&core);
    let layout = typesetter[1].layout(&parse(text)[0]).expect("組める");
    let ids: Vec<u32> = layout.glyphs().iter().map(|glyph| glyph.id).collect();
    let expected: Vec<u32> = text
        .chars()
        .map(|char| face.glyph_index(char).expect("文字表にある").0.into())
        .collect();
    assert_eq!(ids, expected);
}

#[test]
fn every_listed_file_exists() {
    assert_eq!(part_files().count(), PARTS);
    for name in part_files() {
        assert!(Face::parse(&read(&format!("split/{name}")), 0).is_ok());
    }
}
