//! 本棚の計算：字数の書き方、題名の長さの段、背の幅、段の組み方、縦書きの題名の組み方（#219）。

use std::{fs, path::PathBuf, rc::Rc};

use tategaki::GlyphKind;
use ui::Length;
use ui::{
    Kind, Part, Tuning, UNTITLED, count_label, dims, length, pack, rail_width, shown_title,
    spine_color, spine_title, spine_width,
    typeset::{Face, Fitted, Flow, Keep, Spec, fit, fit_title, laid},
};

/// 本文の明朝の核。核のファイル名は、`files.txt` の1行目。
fn core() -> &'static [u8] {
    let folder =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/noto-serif-jp/split");
    let files = fs::read_to_string(folder.join("files.txt")).expect("表を読める");
    let name = files.lines().next().expect("核の行がある");
    fs::read(folder.join(name)).expect("核を読める").leak()
}

/// 本文の明朝で組む。`flow` は縦書きか横書き。
fn fit_in(
    text: &str,
    flow: Flow,
    (size, pitch, extent): (f32, f32, f32),
    max_lines: usize,
    keep: Keep,
) -> Rc<Fitted> {
    let spec = Spec {
        flow,
        size,
        pitch,
        extent,
        max_lines,
    };
    fit(text, Face::Body, spec, keep)
}

fn fit_down(text: &str, shape: (f32, f32, f32), max_lines: usize, keep: Keep) -> Rc<Fitted> {
    fit_in(text, Flow::Vertical, shape, max_lines, keep)
}

fn body() {
    ui::set_body_font(core());
}

// --- 字数 ---

#[test]
fn count_labels() {
    assert_eq!(count_label(Some(0)).as_deref(), Some("0字"));
    assert_eq!(count_label(Some(999)).as_deref(), Some("999字"));
    assert_eq!(count_label(Some(1_000)).as_deref(), Some("1,000字"));
    assert_eq!(count_label(Some(3_210)).as_deref(), Some("3,210字"));
    assert_eq!(count_label(Some(9_999)).as_deref(), Some("9,999字"));
    assert_eq!(count_label(Some(10_000)).as_deref(), Some("1万字"));
    assert_eq!(count_label(Some(10_999)).as_deref(), Some("1万字"));
    assert_eq!(count_label(Some(11_000)).as_deref(), Some("1.1万字"));
    assert_eq!(count_label(Some(61_999)).as_deref(), Some("6.1万字"));
    assert_eq!(count_label(Some(99_999)).as_deref(), Some("9.9万字"));
    assert_eq!(count_label(Some(100_000)).as_deref(), Some("10万字"));
    assert_eq!(count_label(Some(1_000_000)).as_deref(), Some("100万字"));
    assert_eq!(count_label(Some(1_234_567)).as_deref(), Some("123.4万字"));
    assert_eq!(count_label(None), None);
}

// --- 題名の長さ ---

#[test]
fn length_steps_change_at_10_and_16_chars() {
    let of = |n: usize| length(&"あ".repeat(n));
    assert_eq!(of(1), Length::Short);
    assert_eq!(of(9), Length::Short);
    assert_eq!(of(10), Length::Medium);
    assert_eq!(of(15), Length::Medium);
    assert_eq!(of(16), Length::Long);
    assert_eq!(of(50), Length::Long);
    // 字数は `char` の数。長い字も1字
    assert_eq!(length("😀😀😀😀😀😀😀😀😀"), Length::Short);
    assert_eq!(length("😀😀😀😀😀😀😀😀😀😀"), Length::Medium);
}

#[test]
fn an_empty_title_counts_as_the_five_chars_of_the_untitled_name() {
    assert_eq!(UNTITLED.chars().count(), 5);
    assert_eq!(shown_title(""), UNTITLED);
    assert_eq!(shown_title("  　"), UNTITLED);
    assert_eq!(shown_title("星の庭"), "星の庭");
    assert_eq!(length(""), Length::Short);
}

// --- 背の幅 ---

#[test]
fn spine_width_grows_with_the_count_and_stops_at_150000() {
    let width = |count, narrow| spine_width(count, 1, Length::Short, Kind::Margin, narrow);
    assert_eq!(width(Some(0), false), 50.);
    assert_eq!(width(None, false), 50.);
    assert_eq!(width(Some(0), true), 50.);
    assert_eq!(width(Some(150_000), false), 94.);
    assert_eq!(width(Some(150_000), true), 76.);
    assert_eq!(width(Some(1_000_000), false), 94.);
    assert_eq!(width(Some(1_000_000), true), 76.);
    // 増える途中は、四捨五入した整数
    let middle = width(Some(37_500), false);
    assert_eq!(middle, (50. + 0.5 * 44.0_f32).round());
    let mut last = 0.;
    for count in (0..=160_000).step_by(1_000) {
        let now = width(Some(count), false);
        assert!(now >= last && now.fract() == 0., "{count}字で {now}");
        last = now;
    }
}

#[test]
fn spine_width_takes_the_title_columns_when_they_are_wider() {
    // 3列の題名：列の数 × 大きさ × 1.3 + 余白
    let columns = |kind, narrow| spine_width(Some(0), 3, Length::Short, kind, narrow);
    assert_eq!(
        columns(Kind::Margin, false),
        (3. * 18. * 1.3 + 12.0_f32).round()
    );
    assert_eq!(
        columns(Kind::Machine, false),
        (3. * 18. * 1.3 + 22.0_f32).round()
    );
    assert_eq!(
        columns(Kind::Dot, false),
        (3. * 18. * 1.3 + 20.0_f32).round()
    );
    assert_eq!(
        columns(Kind::Margin, true),
        (3. * 17. * 1.3 + 12.0_f32).round()
    );
    // 長い題名は大きさが小さい
    let long = spine_width(Some(0), 3, Length::Long, Kind::Margin, false);
    assert_eq!(long, (3. * 14. * 1.3 + 12.0_f32).round());
    // 字数が多い本は、字数のほうを取る
    let thick = spine_width(Some(1_000_000), 3, Length::Short, Kind::Margin, false);
    assert_eq!(thick, 94.);
}

#[test]
fn spine_title_follows_the_table() {
    let at = |kind, narrow, length| {
        let t = spine_title(kind, narrow, length);
        (t.size, t.extent, t.max_lines)
    };
    assert_eq!(at(Kind::Margin, false, Length::Short), (18., 154., 3));
    assert_eq!(at(Kind::Margin, false, Length::Medium), (15.5, 154., 3));
    assert_eq!(at(Kind::Margin, false, Length::Long), (14., 154., 3));
    assert_eq!(at(Kind::Machine, false, Length::Short), (18., 132., 3));
    assert_eq!(at(Kind::Morph, false, Length::Short), (18., 142., 3));
    assert_eq!(at(Kind::Dot, false, Length::Short), (18., 134., 3));
    assert_eq!(at(Kind::Cursor, false, Length::Short), (18., 154., 3));
    assert_eq!(at(Kind::Margin, true, Length::Short), (17., 112., 3));
    assert_eq!(at(Kind::Margin, true, Length::Medium), (14.5, 112., 3));
    assert_eq!(at(Kind::Margin, true, Length::Long), (13., 112., 3));
    assert_eq!(at(Kind::Dot, true, Length::Short), (17., 92., 3));
    let pitch = spine_title(Kind::Margin, false, Length::Short).pitch;
    assert!((pitch - 18. * 1.3).abs() < 1e-4);
}

#[test]
fn spine_color_is_stable_and_between_0_and_3() {
    for name in ["cat", "seed0", "0123456789abcdef0123456789abcdef", ""] {
        let color = spine_color(name);
        assert!(color < 4);
        assert_eq!(color, spine_color(name));
    }
    // FNV-1a（32bit）の既知の値：空は 0x811c9dc5、「a」は 0xe40c292c
    assert_eq!(spine_color(""), 0x811c_9dc5_u32 as usize % 4);
    assert_eq!(spine_color("a"), 0xe40c_292c_u32 as usize % 4);
    // 4色とも使われる
    let used: std::collections::BTreeSet<usize> =
        (0..40).map(|n| spine_color(&format!("seed{n}"))).collect();
    assert_eq!(used.len(), 4);
}

#[test]
fn the_book_part_round_trips_through_the_tuning() {
    let mut tuning = Tuning::default();
    tuning.parts[Part::ALL
        .iter()
        .position(|part| *part == Part::Book)
        .unwrap()] = Some(Kind::Dot);
    assert_eq!(tuning.encode(), "book=dot");
    assert_eq!(Tuning::decode("book=dot"), tuning);
    assert_eq!((Part::Book.id(), Part::Book.name()), ("book", "本"));
    assert_eq!(Part::ALL.len(), 13);
    assert_eq!(tuning.parts.len(), 13);
}

// --- 段の組み方 ---

#[test]
fn pack_fills_a_row_before_the_next() {
    // 336 + 9 + 50 + 9 + 50 = 454
    let widths = [336., 50., 50., 94., 94.];
    let rows = pack(&widths, 454., 9.);
    assert_eq!(rows, [0..3, 3..5]);
    // 1px 足りなければ、3冊目は次の段
    assert_eq!(pack(&widths, 453., 9.), [0..2, 2..5]);
    assert_eq!(pack(&[], 500., 9.), Vec::<std::ops::Range<usize>>::new());
    // 棚より広い本は、それだけで1段。止まらずに進む
    assert_eq!(pack(&[600., 50., 50.], 500., 9.), [0..1, 1..3]);
    // 幅のない棚でも、1冊ずつ並べて終わる
    assert_eq!(pack(&[50., 50.], 0., 9.), [0..1, 1..2]);
}

#[test]
fn on_a_phone_the_open_book_takes_a_row_alone() {
    // 開いた本の幅は棚の幅いっぱい
    let shelf = 362.;
    let widths = [shelf, 50., 50.];
    assert_eq!(pack(&widths, shelf, 7.), [0..1, 1..3]);
}

// --- 縦書きの題名 ---

/// 本文の明朝で組んで、行が入る数に収まるか。
fn lines(fitted: &Rc<Fitted>) -> usize {
    fitted.lines()
}

#[test]
fn a_50_char_title_fits_in_three_lines_and_ends_with_an_ellipsis() {
    body();
    let title: String = "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをん一二三四五六七八九十"
        .chars()
        .take(50)
        .collect();
    let title = title.as_str();
    assert_eq!(title.chars().count(), 50);
    let titling = spine_title(Kind::Margin, false, length(title));
    let fitted = fit_title(title, Face::Body, titling);
    assert!(lines(&fitted) <= 3 && lines(&fitted) >= 1);
    assert!(fitted.text().ends_with('…'), "{:?}", fitted.text());
    assert!(fitted.text().chars().count() < 50);
    assert!(title.starts_with(fitted.text().trim_end_matches('…')));
    // 字形は、出した字の数ぶんある（空白は無い）
    assert_eq!(fitted.glyphs().len(), fitted.text().chars().count());
    assert_eq!(fitted.width(), fitted.lines() as f32 * titling.pitch);
}

#[test]
fn an_empty_title_shows_the_untitled_name() {
    body();
    let titling = spine_title(Kind::Margin, false, length(""));
    let fitted = fit_title("", Face::Body, titling);
    assert_eq!(fitted.text(), UNTITLED);
    assert!(fitted.lines() >= 1);
    let space = fit_title("　 ", Face::Body, titling);
    assert_eq!(space.text(), UNTITLED);
}

#[test]
fn a_title_that_fits_in_three_lines_gets_no_ellipsis() {
    body();
    for title in [
        "星の庭",
        "海辺の町",
        "雨の降る駅で、来ないはずの手紙を待っていた",
    ] {
        let titling = spine_title(Kind::Margin, false, length(title));
        let fitted = fit_title(title, Face::Body, titling);
        assert_eq!(fitted.text(), title, "{title}");
        assert!(!fitted.text().ends_with('…'));
        assert!(fitted.lines() >= 1 && fitted.lines() <= 3);
    }
}

#[test]
fn the_cut_title_is_the_longest_one_that_fits() {
    body();
    let title = "あ".repeat(80);
    let titling = spine_title(Kind::Margin, false, length(&title));
    let fitted = fit_title(&title, Face::Body, titling);
    let shown = fitted.text().to_owned();
    let n = shown.chars().count() - 1;
    // 1字足すと3行に入らない
    let more = format!("{}…", "あ".repeat(n + 1));
    let shape = (titling.size, titling.pitch, titling.extent);
    let longer = fit_down(&more, shape, 100, Keep::Head);
    assert!(longer.lines() > 3, "{n}字で止めたが、{}字でも入る", n + 1);
    // 切っていないものと、同じ数の字形
    assert_eq!(fitted.glyphs().len(), n + 1);
}

#[test]
fn the_tail_of_an_excerpt_keeps_its_last_char() {
    body();
    let text: String = ('あ'..='ん').chain('ア'..='ン').collect();
    let (size, pitch) = (14.5, 14.5 * 1.95);
    let fitted = fit_down(&text, (size, pitch, 120.), 3, Keep::Tail);
    assert!(fitted.lines() <= 3);
    assert!(text.ends_with(fitted.text()), "{:?}", fitted.text());
    assert!(fitted.text().chars().count() < text.chars().count());
    assert!(!fitted.text().contains('…'));
    assert_eq!(fitted.text().chars().last(), text.chars().last());
    // 1字多く残すと入らない
    let one_more: String = text
        .chars()
        .skip(text.chars().count() - fitted.text().chars().count() - 1)
        .collect();
    let longer = fit_down(&one_more, (size, pitch, 120.), 100, Keep::Tail);
    assert!(longer.lines() > 3);
    // 入る文は、そのまま
    let short = fit_down(
        "改札を抜けると、雨はもう上がっていた。",
        (size, pitch, 400.),
        3,
        Keep::Tail,
    );
    assert_eq!(short.text(), "改札を抜けると、雨はもう上がっていた。");
}

#[test]
fn nothing_to_fit_gives_no_lines() {
    body();
    let empty = fit_down("", (14.5, 28., 100.), 3, Keep::Tail);
    assert_eq!((empty.lines(), empty.text()), (0, ""));
    let none = fit_down("あ", (14.5, 28., 100.), 0, Keep::Head);
    assert_eq!(none.lines(), 0);
    // 1行しか入らない所でも、止まらない
    let one = fit_down(&"あ".repeat(30), (14.5, 28., 100.), 1, Keep::Head);
    assert!(one.lines() <= 1 && one.text().ends_with('…'));
}

#[test]
fn vertical_forms_are_used_for_the_prolonged_mark_ellipsis_and_brackets() {
    body();
    let face = ttf_parser::Face::parse(core(), 0).expect("核を読める");
    let fitted = fit_down("ー…（あ）", (18., 23.4, 154.), 3, Keep::Head);
    assert_eq!(fitted.glyphs().len(), 5);
    for (glyph, char) in fitted.glyphs().iter().zip(['ー', '…', '（']) {
        let nominal = face.glyph_index(char).expect("核に入っている").0;
        // 縦の形の字形に替わるか、横の形を90度回して縦に置く
        let vertical = glyph.id != u32::from(nominal) || glyph.kind == GlyphKind::Rotated;
        assert!(vertical, "「{char}」が、横書きの形のまま");
    }
}

#[test]
fn laid_titles_are_remembered() {
    body();
    let before = laid();
    let titling = spine_title(Kind::Margin, false, Length::Short);
    let first = fit_title("覚えておく題", Face::Body, titling);
    assert_eq!(laid(), before + 1);
    let second = fit_title("覚えておく題", Face::Body, titling);
    assert_eq!(laid(), before + 1);
    assert!(Rc::ptr_eq(&first, &second));
    // 大きさが違えば、組み直す
    let other = fit_title(
        "覚えておく題",
        Face::Body,
        spine_title(Kind::Margin, true, Length::Short),
    );
    assert_eq!(laid(), before + 2);
    assert!(!Rc::ptr_eq(&first, &other));
}

#[test]
fn more_than_512_results_are_dropped_and_laid_again() {
    body();
    let titling = spine_title(Kind::Margin, false, Length::Short);
    let name = |n: usize| format!("題{n}");
    for n in 0..520 {
        fit_title(&name(n), Face::Body, titling);
    }
    // 最初のものは、捨てたので組み直す。直近のものは覚えている
    let before = laid();
    fit_title(&name(519), Face::Body, titling);
    assert_eq!(laid(), before);
    fit_title(&name(0), Face::Body, titling);
    assert_eq!(laid(), before + 1);
}

// --- 40冊 ---

const FIRST: [(&str, usize); 4] = [
    ("海辺の町", 84_210),
    ("港の灯り", 12_003),
    ("雨の降る駅で、来ないはずの手紙を待っていた", 3_210),
    ("星の庭", 540),
];

const REST: [&str; 36] = [
    "夏の標本",
    "月を売る店",
    "辺境の港町に追放された元宮廷料理人",
    "今日も魚をさばいていたら竜になつかれました",
    "眠る都市の地図",
    "三番線の幽霊",
    "青い電話",
    "無人島で拾った",
    "宛名のない百通の手紙",
    "塩の道",
    "硝子の犬",
    "最後の授業",
    "夜の図書館",
    "遠い雷",
    "わたしが魔王になるまでの七日間",
    "花と歯車",
    "砂の時計",
    "七階の住人",
    "北へ行く船",
    "窓辺の猫は何を見たか",
    "線香花火",
    "古い鍵",
    "終点のひとつ前",
    "水の記憶",
    "偽物の王女と本物の竜",
    "朝焼けの約束",
    "影踏み",
    "転校生は嘘をつく",
    "百年後の天気予報",
    "つばめの帰る家",
    "紙の城",
    "空き地の王様",
    "真夜中の食堂車",
    "海鳴り",
    "雪の匂い",
    "言葉の薬屋",
];

/// 試験に使う40冊（新しい順）。設計の一覧は38題あって42冊になるので、5冊目からは初めの36題を使う。
fn forty() -> Vec<(String, usize)> {
    let counts = [
        61_200, 8_400, 150_300, 22_700, 4_100, 96_800, 1_300, 33_000, 540, 71_200,
    ];
    let mut books: Vec<(String, usize)> =
        FIRST.iter().map(|(t, c)| ((*t).to_owned(), *c)).collect();
    for (k, title) in REST.iter().enumerate() {
        books.push(((*title).to_owned(), counts[k % 10] + k * 37));
    }
    assert_eq!(books.len(), 40);
    books
}

/// 開いた本（1冊目）を先頭に、背の幅を並べて段に分ける。段ごとの冊数を返す。
fn rows(kind: Kind, narrow: bool) -> Vec<usize> {
    let size = dims(kind, narrow);
    let shelf = if narrow {
        390. - 2. * size.pad_side
    } else {
        1000. - rail_width(kind) - 2. * size.pad_side
    };
    let mut widths = vec![size.open_width.unwrap_or(shelf)];
    for (title, count) in forty().iter().skip(1) {
        let titling = spine_title(kind, narrow, length(title));
        let fitted = fit_title(title, Face::Body, titling);
        widths.push(spine_width(
            Some(*count),
            fitted.lines(),
            length(title),
            kind,
            narrow,
        ));
    }
    pack(&widths, shelf, size.book_gap)
        .iter()
        .map(|row| row.len())
        .collect()
}

#[test]
fn forty_books_show_enough_titles_without_scrolling_in_every_look() {
    body();
    for kind in Kind::ALL {
        // パソコン：1・2段目の合計（開いた本を含む）
        let pc = rows(kind, false);
        let shown: usize = pc.iter().take(2).sum();
        assert!(
            shown >= 16,
            "{}：パソコンで {shown}冊（段ごと {pc:?}）",
            kind.name()
        );
        // スマホ：開いた本と、2・3段目の合計
        let phone = rows(kind, true);
        assert_eq!(phone[0], 1, "{}：スマホの1段目は開いた本だけ", kind.name());
        let shown: usize = phone.iter().take(3).sum();
        assert!(
            shown >= 10,
            "{}：スマホで {shown}冊（段ごと {phone:?}）",
            kind.name()
        );
    }
}

#[test]
fn glyph_origins_stay_inside_the_box_of_the_fitted_text() {
    body();
    let titling = spine_title(Kind::Margin, false, Length::Long);
    let title = "わたしが魔王になるまでの七日間のお話ー（試し）";
    let fitted = fit_title(title, Face::Body, titling);
    assert!(fitted.lines() >= 2);
    for glyph in fitted.glyphs() {
        let (block, inline) = (glyph.block, glyph.inline);
        // 行は右から左へ数える。字形の原点は、箱の幅と高さの中にある
        assert!(
            (0. ..=fitted.width()).contains(&block),
            "block {block} が、幅 {} の外",
            fitted.width()
        );
        assert!(
            (0. ..=fitted.extent() + titling.size).contains(&inline),
            "inline {inline} が、長さ {} の外",
            fitted.extent()
        );
    }
}

// --- 横書き（作品の書き方に合わせる文の続き） ---

#[test]
fn horizontal_text_is_laid_across_and_fits_the_rows() {
    body();
    let text: String = ('あ'..='ん').chain('ア'..='ン').collect();
    let shape = (14.5, 14.5 * 1.95, 150.);
    let flat = fit_in(&text, Flow::Horizontal, shape, 3, Keep::Tail);
    assert_eq!(flat.flow(), Flow::Horizontal);
    assert!(flat.lines() >= 1 && flat.lines() <= 3);
    // 終わりを残す。「…」は付けない
    assert!(text.ends_with(flat.text()), "{:?}", flat.text());
    assert!(flat.text().chars().count() < text.chars().count());
    assert!(!flat.text().contains('…'));
    // 1字多く残すと、3行に入らない
    let one_more: String = text
        .chars()
        .skip(text.chars().count() - flat.text().chars().count() - 1)
        .collect();
    assert!(fit_in(&one_more, Flow::Horizontal, shape, 100, Keep::Tail).lines() > 3);
    // 大きさ：幅は行の長さ、高さは行の数 × 送り
    assert_eq!(flat.width(), 150.);
    assert!((flat.height() - flat.lines() as f32 * shape.1).abs() < 1e-3);
    assert_eq!(flat.height(), flat.breadth());
}

#[test]
fn horizontal_glyphs_run_left_to_right_and_down() {
    body();
    let shape = (14.5, 28., 150.);
    let flat = fit_in(
        "あいうえおかきくけこ",
        Flow::Horizontal,
        shape,
        5,
        Keep::Head,
    );
    assert_eq!(flat.glyphs().len(), 10);
    assert_eq!(flat.lines(), 1);
    let inlines: Vec<f32> = flat.glyphs().iter().map(|glyph| glyph.inline).collect();
    assert!(
        inlines.windows(2).all(|pair| pair[0] < pair[1]),
        "{inlines:?}"
    );
    for glyph in flat.glyphs() {
        assert_eq!(glyph.kind, GlyphKind::Upright);
        assert!((0. ..=flat.width()).contains(&glyph.inline));
        assert!(
            (0. ..=flat.height() + 1.).contains(&glyph.block),
            "block {}",
            glyph.block
        );
    }
    // 折り返すと、次の行は下にある
    let wrapped = fit_in(&"あ".repeat(30), Flow::Horizontal, shape, 5, Keep::Head);
    assert!(wrapped.lines() >= 2);
    let blocks: Vec<f32> = wrapped.glyphs().iter().map(|glyph| glyph.block).collect();
    assert!(blocks.windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(blocks.last().unwrap() > blocks.first().unwrap());
    // 縦書きの同じ文は、行が右から左へ進む（block が増える）。字は上から下へ（inline が増える）
    let down = fit_in(
        "あいうえおかきくけこ",
        Flow::Vertical,
        (14.5, 28., 200.),
        5,
        Keep::Head,
    );
    let inlines: Vec<f32> = down.glyphs().iter().map(|glyph| glyph.inline).collect();
    assert!(
        inlines.windows(2).all(|pair| pair[0] < pair[1]),
        "{inlines:?}"
    );
}

#[test]
fn the_same_text_is_remembered_per_flow() {
    body();
    let shape = (14.5, 28., 150.);
    let before = laid();
    let down = fit_in("書き方ごとに覚える文", Flow::Vertical, shape, 3, Keep::Tail);
    let flat = fit_in(
        "書き方ごとに覚える文",
        Flow::Horizontal,
        shape,
        3,
        Keep::Tail,
    );
    assert_eq!(laid(), before + 2);
    assert!(!Rc::ptr_eq(&down, &flat));
    assert_eq!(
        (down.flow(), flat.flow()),
        (Flow::Vertical, Flow::Horizontal)
    );
    let again = fit_in(
        "書き方ごとに覚える文",
        Flow::Horizontal,
        shape,
        3,
        Keep::Tail,
    );
    assert_eq!(laid(), before + 2);
    assert!(Rc::ptr_eq(&flat, &again));
    // 横書きの形は、縦書きの形と同じ字数・同じ字形で、位置が違う
    assert_eq!(down.glyphs().len(), flat.glyphs().len());
}

#[test]
fn flow_follows_the_works_setting() {
    assert_eq!(Flow::of(false), Flow::Vertical);
    assert_eq!(Flow::of(true), Flow::Horizontal);
}

const LONG_TEXT: &str = "改札を抜けると、雨はもう上がっていた。待合室の長椅子には、誰かの傘が一本だけ残されている。「まだ来ないね」時計の針は、約束の時刻を少しだけ過ぎていた。駅前の時計台は、いつもより少し遅れている。誰もいない広場に、水たまりだけが光っていた。";

#[test]
fn an_open_book_excerpt_keeps_the_end_and_stays_inside_the_book() {
    ui::set_body_font(core());
    for kind in Kind::ALL {
        for (narrow, width) in [(false, 336.), (true, 362.)] {
            let title = ui::open_title(kind, narrow, "海辺の町");
            let height = dims(kind, narrow).height;
            for horizontal in [false, true] {
                let fitted = ui::open_excerpt(kind, narrow, width, &title, LONG_TEXT, horizontal);
                let name = format!("{} {} {}", kind.name(), narrow, horizontal);
                assert!(fitted.lines() > 0, "{name}：何も出ない");
                assert!(
                    LONG_TEXT.ends_with(fitted.text()) && fitted.text().ends_with('。'),
                    "{name}：終わりが残っていない：{}",
                    fitted.text()
                );
                assert!(fitted.width() <= width, "{name}：幅 {}", fitted.width());
                assert!(
                    fitted.height() <= height,
                    "{name}：高さ {}",
                    fitted.height()
                );
                assert_eq!(
                    fitted.flow(),
                    if horizontal {
                        Flow::Horizontal
                    } else {
                        Flow::Vertical
                    }
                );
            }
        }
    }
}

#[test]
fn a_short_excerpt_is_shown_whole() {
    ui::set_body_font(core());
    let title = ui::open_title(Kind::Margin, false, "星の庭");
    let fitted = ui::open_excerpt(Kind::Margin, false, 336., &title, "一行目です。", false);
    assert_eq!(fitted.text(), "一行目です。");
    // 空の文は、何も出さない
    let none = ui::open_excerpt(Kind::Margin, false, 336., &title, "", false);
    assert_eq!(none.lines(), 0);
}

#[test]
fn an_open_book_title_takes_at_most_three_lines_and_ends_with_an_ellipsis() {
    ui::set_body_font(core());
    let long: String =
        "遠い港の古い灯台で毎晩あかりをともし続けた見張り番と一匹の猫と海から届いた手紙のはなし"
            .chars()
            .take(50)
            .collect();
    for kind in Kind::ALL {
        for narrow in [false, true] {
            let fitted = ui::open_title(kind, narrow, &long);
            assert!(
                fitted.lines() <= 3,
                "{} {narrow}：{}行",
                kind.name(),
                fitted.lines()
            );
            assert!(fitted.text().ends_with('…'), "{} {narrow}", kind.name());
            let height = dims(kind, narrow).height;
            assert!(
                fitted.height() < height,
                "{} {narrow}：題名が本より高い",
                kind.name()
            );
        }
    }
    assert_eq!(ui::open_title(Kind::Margin, false, "").text(), UNTITLED);
}
