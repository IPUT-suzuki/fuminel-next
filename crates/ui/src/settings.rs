//! 設定の窓の計算と部品。項目の表（分類・名前・説明・探す言葉）から、分類と検索の結果を出す。

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, FontWeight, InteractiveElement as _, MouseButton, ParentElement as _,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px, relative,
};
use gpui_base::Button;

use crate::{
    button::{ring, weight},
    dialog::card_style,
    kit::{self, height},
    look::{Kind, Part, skin},
    theme::Palette,
};

/// 項目の表の1行。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    pub id: &'static str,
    pub category: &'static str,
    pub name: &'static str,
    /// 空なら、説明は出さない
    pub about: &'static str,
    /// 名前に無い言い方。探すときにだけ使う
    pub words: &'static [&'static str],
}

/// 同じ分類の項目のまとまり。`items` は表の行の番号。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub category: &'static str,
    pub items: Vec<usize>,
}

/// 分類。表に出た順で、重ねない。
pub fn categories(items: &[Setting]) -> Vec<&'static str> {
    let mut found: Vec<&'static str> = Vec::new();
    for item in items {
        if !found.contains(&item.category) {
            found.push(item.category);
        }
    }
    found
}

/// 「部品ごとの見た目」の窓の見本。窓の外の地の上に、小さなカードを載せる。
pub fn window_sample(cx: &App) -> Div {
    let skin = skin(Part::Dialog, cx);
    let card = div()
        .w(px(110.))
        .h(px(34.))
        .bg(skin.c.lift)
        .text_color(skin.c.text)
        .text_size(kit::small_size(&skin))
        .flex()
        .items_center()
        .justify_center()
        .child("窓");
    // 窓の地（`lift`）の上に窓の見本を置くと、枠や影が地と溶けて、字だけに見える。窓の外の地（`background`）の上に載せる
    div()
        .p(px(8.))
        .bg(skin.c.background)
        .child(card_style(card, &skin))
}

/// 設定の窓の中の色。窓の中は、全体の見た目や行の差し替えの色を混ぜず、「窓」の見た目の色だけで描く。
/// 色が混ざると、地と字が別の見た目の色になり、読めない組ができる。
pub fn window_palette(cx: &App) -> &Palette {
    skin(Part::Dialog, cx).c
}

/// 窓の中で、字が地の上に載る組（名前と字の色と地の色）。どれも比が4.5以上になる。試験が全部の見た目・色で見る。
/// 選んだ分類（`tint`）の上に出る字は、分類の名前だけ。薄い字の「›」は、選んだ印の無いスマホの一覧にだけ出る。
pub fn window_pairs(look: &crate::look::Look) -> Vec<(&'static str, gpui::Hsla, gpui::Hsla)> {
    let c = look.skin(Part::Dialog).c;
    vec![
        ("text on lift", c.text, c.lift),
        // 見た目の札の名前と、選んだ札の枠（どちらも窓の地の上）
        ("look tile label on lift", c.text, c.lift),
        ("muted on lift", c.muted, c.lift),
        ("text on base", c.text, c.base),
        ("muted on base", c.muted, c.base),
        ("text on background", c.text, c.background),
        ("muted on background", c.muted, c.background),
        ("text on tint", c.text, c.tint),
        ("on_accent on accent", c.on_accent, c.accent),
    ]
}

/// 「この端末の保存」の使っている量の字。1MB（1,000,000バイト）未満は「1MB未満」、1,000MB 未満は小数1桁の「12.3MB」、
/// それ以上は小数1桁の「1.2GB」。丸めて 1,000.0MB になるときは「1.0GB」にする。
pub fn used_text(bytes: u64) -> String {
    const MB: u64 = 1_000_000;
    if bytes < MB {
        return "1MB未満".to_owned();
    }
    // 小数1桁に丸めた十分の一MB。丸めて 1,000.0MB になるなら GB にする
    let tenths = (bytes + MB / 20) / (MB / 10);
    if tenths < 10_000 {
        return format!("{}.{}MB", tenths / 10, tenths % 10);
    }
    let tenths = (bytes + 50 * MB) / (100 * MB);
    format!("{}.{}GB", tenths / 10, tenths % 10)
}

/// 比べる前にそろえる。全角の英数字と記号を半角に、英字を小文字に、カタカナをひらがなにする。
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(|char| {
            let char = match char {
                '\u{3000}' => ' ',
                '\u{ff01}'..='\u{ff5e}' => char::from_u32(u32::from(char) - 0xfee0).unwrap_or(char),
                // ァ〜ヶ → ぁ〜ゖ
                '\u{30a1}'..='\u{30f6}' => char::from_u32(u32::from(char) - 0x60).unwrap_or(char),
                other => other,
            };
            char.to_lowercase()
        })
        .collect()
}

/// 欄の字で項目を絞る。空白で分けた語を、どれも含む行だけを、分類ごとにまとめる。
/// 調べる字は「分類・名前・説明・探す言葉」。欄が空なら、何も出さない。
pub fn search(items: &[Setting], query: &str) -> Vec<Group> {
    let query = fold(query);
    let terms: Vec<&str> = query.split_whitespace().collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let found = |item: &Setting| {
        let text = fold(&format!(
            "{} {} {} {}",
            item.category,
            item.name,
            item.about,
            item.words.join(" ")
        ));
        terms.iter().all(|term| text.contains(term))
    };
    categories(items)
        .into_iter()
        .filter_map(|category| {
            let hits: Vec<usize> = items
                .iter()
                .enumerate()
                .filter(|(_, item)| item.category == category && found(item))
                .map(|(at, _)| at)
                .collect();
            (!hits.is_empty()).then_some(Group {
                category,
                items: hits,
            })
        })
        .collect()
}

// --- 部品 ---

/// 窓の後ろの幕。後ろに押しも長押しも送りも届けない。
pub fn settings_backdrop(cx: &App) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .bg(skin(Part::Dialog, cx).c.shade)
}

/// パソコンのカード。幅 `min(800px, 92%)`・高さ `min(520px, 92%)`。外寸には大きさの倍率を掛けない。
pub fn settings_card(cx: &App) -> Div {
    let skin = skin(Part::Dialog, cx);
    let card = div()
        .relative()
        .flex()
        .overflow_hidden()
        .w(px(800.))
        .max_w(relative(0.92))
        .h(px(520.))
        .max_h(relative(0.92))
        .bg(skin.c.lift)
        .text_color(skin.c.text)
        .font_family(skin.kind.family())
        .font_weight(weight(&skin))
        .text_size(kit::text_size(&skin))
        .line_height(relative(1.5));
    card_style(card, &skin)
}

/// 「画面で見る」でたたんだ帯。カードと同じ地・角・影。スマホは幅いっぱいで下端に付き（下の角は丸めない）、
/// パソコンは幅 `min(640px, 92%)`。高さは中身に合わせ、画面の 45% まで。
pub fn settings_strip(narrow: bool, cx: &App) -> Div {
    let skin = skin(Part::Dialog, cx);
    let strip = div()
        .relative()
        .flex()
        .flex_col()
        .overflow_hidden()
        .max_h(relative(0.45))
        .bg(skin.c.lift)
        .text_color(skin.c.text)
        .font_family(skin.kind.family())
        .font_weight(weight(&skin))
        .text_size(kit::text_size(&skin))
        .line_height(relative(1.5));
    let strip = card_style(strip, &skin);
    if narrow {
        strip.w_full().rounded_b(px(0.))
    } else {
        strip.w(px(640.)).max_w(relative(0.92))
    }
}

/// 分類の行。スマホでは、右に「›」を付ける。
pub fn category_row(
    id: SharedString,
    name: &'static str,
    selected: bool,
    chevron: bool,
    window: &Window,
    cx: &App,
) -> Button {
    let skin = skin(Part::Row, cx);
    let c = window_palette(cx);
    let accent = c.accent;
    Button::new(id)
        .relative()
        .w_full()
        .h(height(&skin, 38., window))
        .px(skin.s(10.))
        .gap(skin.s(8.))
        .justify_start()
        .cursor_pointer()
        .rounded(skin.r(8.))
        .font_family(skin.kind.family())
        .font_weight(weight(&skin))
        .text_size(kit::text_size(&skin))
        .text_color(c.text)
        .when(selected, |this| this.bg(c.tint))
        .hover(|style| style.bg(c.hover))
        .focus_visible(move |style| style.shadow(ring(accent)))
        .child(div().flex_1().min_w_0().truncate().child(name))
        .when(chevron, |this| {
            this.child(div().flex_none().text_color(c.muted).child("›"))
        })
}

/// 項目の行。左に名前と説明、右に部品。`below` なら、部品を名前の下に置く。行の高さは決め打ちにしない。
pub fn item_row(
    name: &'static str,
    about: &'static str,
    control: AnyElement,
    below: bool,
    cx: &App,
) -> Div {
    item_row_in(name, about, control, below, window_palette(cx), cx)
}

/// 項目の行を、与えた色で描く。窓の中は `item_row`（窓の色）。部品の見本は、行の見た目の色で描く。
pub fn item_row_in(
    name: &'static str,
    about: &'static str,
    control: AnyElement,
    below: bool,
    c: &Palette,
    cx: &App,
) -> Div {
    let skin = skin(Part::Row, cx);
    let text = div()
        .flex_1()
        .min_w_0()
        .child(div().font_weight(FontWeight::BOLD).child(name))
        .when(!about.is_empty(), |this| {
            this.child(
                div()
                    .text_color(c.muted)
                    .text_size(kit::small_size(&skin))
                    .child(about),
            )
        });
    div()
        .w_full()
        .py(skin.s(14.))
        .border_b_1()
        .border_color(c.line)
        .flex()
        .gap(skin.s(12.))
        .when(below, |this| this.flex_col())
        .when(!below, |this| this.items_center())
        .child(text)
        .child(div().flex_none().child(control))
}

/// 見た目の札。それぞれの見た目の地の色と、ボタンの形（色・角・影）を、今の明るさで描く。
/// 押す前に、押した結果の形が分かるようにするため。`spot` は、試験が押す場所を測る見えない要素を返す。
pub fn look_tiles(
    selected: Kind,
    on_pick: impl Fn(Kind, &mut Window, &mut App) + 'static,
    spot: impl Fn(Kind) -> AnyElement,
    wrap: bool,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    // 窓の中に出るので、窓の色で描く（行の差し替えの色を混ぜない）
    let c = window_palette(cx);
    let dark = c.dark;
    let accent = c.accent;
    let on_pick = Rc::new(on_pick);
    let tiles = Kind::ALL.into_iter().map(|kind| {
        let own = Palette::new(kind, dark, None);
        let on_pick = on_pick.clone();
        let chosen = kind == selected;
        let shape = div().w(px(44.)).h(px(20.)).flex_none();
        let shape = match kind {
            Kind::Machine => shape
                .bg(own.key)
                .rounded(px(5.))
                .border_1()
                .border_color(own.line)
                .shadow(vec![gpui::BoxShadow {
                    color: own.panel,
                    offset: gpui::point(px(0.), px(3.)),
                    blur_radius: px(0.),
                    spread_radius: px(0.),
                    inset: false,
                }]),
            Kind::Morph => shape.bg(own.accent).rounded(px(10.)),
            Kind::Cursor => shape
                .bg(own.base)
                .rounded(px(6.))
                .border_2()
                .border_color(own.accent),
            Kind::Margin => shape.rounded(px(2.)).border_b_2().border_color(own.accent),
            Kind::Dot => shape.bg(own.key).border_2().border_color(own.text),
        };
        Button::new(SharedString::from(format!("look-tile-{}", kind.id())))
            // 押しても焦点を移さない。見た目を替えたあとも、焦点は押す前の部品（探す欄など）に残り、続けてキーで操作できる（#346）。
            // 焦点を受ける部品のままにして、Tab で着き、Enter・Space で選べる
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .relative()
            .flex_col()
            .flex_none()
            .w(px(112.))
            .p(px(3.))
            .gap(px(0.))
            .cursor_pointer()
            .rounded(px(10.))
            .border_color(gpui::transparent_black())
            .when(chosen, |this| this.border_color(c.text))
            .border_3()
            .on_click(move |_, window, cx| on_pick(kind, window, cx))
            .child(
                div()
                    .w_full()
                    .h(px(46.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_t(px(7.))
                    .bg(own.background)
                    .child(shape),
            )
            .child(
                div()
                    .w_full()
                    .py(px(5.))
                    .flex()
                    .justify_center()
                    .rounded_b(px(7.))
                    .bg(c.lift)
                    .text_color(c.text)
                    .font_family(kind.family())
                    .font_weight(FontWeight(kind.weight()))
                    .text_size(px(13.))
                    .child(kind.name()),
            )
            .child(spot(kind))
    });
    let _ = (window, accent);
    // 「画面で見る」の帯のスマホは、1列に並べて横に送る
    div()
        .id("look-tiles")
        .w_full()
        .flex()
        .gap(px(8.))
        .when(wrap, |this| this.flex_wrap())
        .when(!wrap, |this| this.overflow_x_scroll())
        .children(tiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn item(
        id: &'static str,
        category: &'static str,
        name: &'static str,
        about: &'static str,
        words: &'static [&'static str],
    ) -> Setting {
        Setting {
            id,
            category,
            name,
            about,
            words,
        }
    }

    const ITEMS: [Setting; 4] = [
        item(
            "a",
            "書く画面",
            "書き方",
            "縦書きと横書き。",
            &["たてがき", "向き"],
        ),
        item("b", "見た目", "ABC の色", "", &["カラー"]),
        item("c", "書く画面", "文字の大きさ", "", &["フォント"]),
        item("d", "この端末", "保存", "ブラウザの容量", &[]),
    ];

    #[test]
    fn categories_keep_table_order_without_repeats() {
        assert_eq!(categories(&ITEMS), ["書く画面", "見た目", "この端末"]);
        assert!(categories(&[]).is_empty());
    }

    #[test]
    fn two_terms_need_both() {
        let hits = search(&ITEMS, "書き方　縦");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].items, [0]);
        assert!(search(&ITEMS, "書き方 色").is_empty());
    }

    #[test]
    fn a_category_name_lists_the_whole_category_grouped_in_order() {
        let hits = search(&ITEMS, "書く画面");
        assert_eq!(
            hits,
            [Group {
                category: "書く画面",
                items: vec![0, 2]
            }]
        );
        let hits = search(&ITEMS, "の");
        assert_eq!(
            hits.iter().map(|group| group.category).collect::<Vec<_>>(),
            ["書く画面", "見た目", "この端末"]
        );
    }

    #[test]
    fn about_and_words_are_searched() {
        assert_eq!(search(&ITEMS, "容量")[0].items, [3]);
        assert_eq!(search(&ITEMS, "向き")[0].items, [0]);
    }

    #[test]
    fn width_case_and_kana_are_ignored() {
        assert_eq!(search(&ITEMS, "ＡＢＣ")[0].items, [1]);
        assert_eq!(search(&ITEMS, "abc")[0].items, [1]);
        assert_eq!(search(&ITEMS, "タテガキ")[0].items, [0]);
        assert_eq!(search(&ITEMS, "からー")[0].items, [1]);
    }

    #[test]
    fn empty_and_missing_queries_find_nothing() {
        assert!(search(&ITEMS, "").is_empty());
        assert!(search(&ITEMS, " 　 ").is_empty());
        assert!(search(&ITEMS, "ありません").is_empty());
    }

    #[test]
    fn used_bytes_are_written_in_mb_and_gb() {
        assert_eq!(used_text(0), "1MB未満");
        assert_eq!(used_text(999_999), "1MB未満");
        assert_eq!(used_text(1_000_000), "1.0MB");
        assert_eq!(used_text(12_345_678), "12.3MB");
        assert_eq!(used_text(999_940_000), "999.9MB");
        assert_eq!(used_text(999_960_000), "1.0GB");
        assert_eq!(used_text(1_000_000_000), "1.0GB");
        assert_eq!(used_text(1_234_000_000), "1.2GB");
    }

    /// 項目60個・分類12個でも、分類は表の順に重ならず、検索は1つだけを見つける。
    #[test]
    fn sixty_items_in_twelve_categories_keep_working() {
        let names: Vec<&'static str> = (0..60)
            .map(|n| &*Box::leak(format!("仮の項目 {n}").into_boxed_str()))
            .collect();
        let groups: Vec<&'static str> = (0..12)
            .map(|n| &*Box::leak(format!("仮の分類 {n}").into_boxed_str()))
            .collect();
        let items: Vec<Setting> = names
            .iter()
            .enumerate()
            .map(|(n, name)| {
                let id: &'static str = Box::leak(format!("fake{n}").into_boxed_str());
                item(id, groups[n % 12], name, "", &[])
            })
            .collect();
        assert_eq!(categories(&items), groups);
        let hits = search(&items, "仮の項目 59");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].items, [59]);
        assert_eq!(search(&items, "仮の分類 11")[0].items.len(), 5);
        assert_eq!(
            search(&items, "仮の項目")
                .iter()
                .map(|g| g.items.len())
                .sum::<usize>(),
            60
        );
    }

    /// 設定の窓の字は、見た目・窓と行の差し替え・明るさ・色のどの組でも、使う地の上で読める（比が4.5以上）。
    /// 窓の中は「窓」の見た目の色だけで描くので、窓と一覧の行を別の見た目に差し替えた組も見る。
    #[test]
    fn the_window_text_is_readable_in_every_look_and_color() {
        use crate::{
            color::contrast,
            look::{ACCENTS, Part, Tuning, apply},
        };
        let mut worst = (f32::MAX, String::new());
        for kind in Kind::ALL {
            for dialog in std::iter::once(None).chain(Kind::ALL.map(Some)) {
                for row in std::iter::once(None).chain(Kind::ALL.map(Some)) {
                    for dark in [false, true] {
                        for accent in std::iter::once(None).chain(ACCENTS.map(|(c, _)| Some(c))) {
                            let mut tuning = Tuning {
                                accent,
                                ..Tuning::default()
                            };
                            tuning.parts[Part::Dialog.index()] = dialog;
                            tuning.parts[Part::Row.index()] = row;
                            for (name, front, ground) in window_pairs(&apply(kind, &tuning, dark)) {
                                let ratio = contrast(front, ground);
                                if ratio < worst.0 {
                                    worst = (
                                        ratio,
                                        format!(
                                            "{} 窓={} 行={} {} {:?} {name}",
                                            kind.name(),
                                            dialog.map_or("そのまま", Kind::name),
                                            row.map_or("そのまま", Kind::name),
                                            if dark { "暗い" } else { "明るい" },
                                            accent.map(|c| format!("{c:06x}"))
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(
            worst.0 >= 4.5,
            "読めない組がある。いちばん低い：{:.2} {}",
            worst.0,
            worst.1
        );
    }

    #[test]
    fn fold_edges() {
        assert_eq!(fold(""), "");
        assert_eq!(fold("😀"), "😀");
        assert_eq!(fold("ｱｲ"), "ｱｲ");
        assert_eq!(fold("ＡＢｃ１！　ア"), "abc1! あ");
    }
}
