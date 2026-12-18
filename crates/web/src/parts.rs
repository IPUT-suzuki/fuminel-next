//! 部品の見本ページ（`?parts`）。見た目・明暗・調整を切り替えながら、全部の部品を並べて見る。
//!
//! 切り替えは、このページの中だけで効く。端末に残した設定は変えない。本文の部品と保存は開かない。

use std::cell::{Cell, RefCell};

use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled,
    Window, canvas, div, px,
};
use ui::{Corner, Entry, Icon, InputState, Kind, Motion, Part, Size, State, Tuning, hex, palette};

/// 選べる色。左から順に、見た目の色のほか7色。
const ACCENTS: [u32; 7] = [
    0xff5a1f, 0x2438ff, 0x00d296, 0x24508c, 0xd42f3c, 0xf5b800, 0x8a4dff,
];

const LOOKS: [(Kind, &str); 5] = [
    (Kind::Machine, "機材"),
    (Kind::Morph, "変形"),
    (Kind::Cursor, "動くカーソル"),
    (Kind::Margin, "余白"),
    (Kind::Dot, "ドット"),
];

/// 部品の呼び名。
fn part_name(part: Part) -> &'static str {
    match part {
        Part::Button => "ボタン",
        Part::Rail => "左の帯",
        Part::Segments => "切り替え",
        Part::Row => "一覧の行",
        Part::Field => "入力欄",
        Part::Switch => "スイッチ",
        Part::Swatch => "色",
        Part::Status => "保存の札",
        Part::Notice => "知らせ",
        Part::Tools => "選んだ文の道具",
        Part::Menu => "メニュー",
        Part::Dialog => "窓",
        Part::Book => "本の背",
    }
}

pub struct PartsPage {
    kind: Kind,
    dark: bool,
    tuning: Tuning,
    /// 差し替える部品の番号。差し替え先は、`tuning.parts` に入る
    part: usize,
    rail: usize,
    row: usize,
    choice: u8,
    on: bool,
    swatch: usize,
    field: Entity<InputState>,
    dialog: bool,
    /// 札の「進んでいる」を動かしているか。動かすと、描き続ける
    busy: bool,
}

thread_local! {
    /// 画面を描いた回数（試験用）。何もしていないとき、増えない
    static PAINTS: Cell<u32> = const { Cell::new(0) };
    /// JavaScript から見る、開いている見本ページ
    static OPENED: RefCell<Option<(gpui::AsyncApp, gpui::WeakEntity<PartsPage>)>> = const { RefCell::new(None) };
}

pub fn remember(app: gpui::AsyncApp, page: gpui::WeakEntity<PartsPage>) {
    OPENED.set(Some((app, page)));
}

/// 画面を描いた回数。
pub fn paints() -> u32 {
    PAINTS.get()
}

/// 今の状態（`kind`・`dark`・`tuning`）を「見た目 明暗 調整」の形で返す。
pub fn state() -> String {
    let Some((app, page)) = OPENED.with_borrow(Clone::clone) else {
        return String::new();
    };
    let Some(page) = page.upgrade() else {
        return String::new();
    };
    app.update(|cx| {
        let page = page.read(cx);
        format!(
            "{} {} {}",
            page.kind.id(),
            if page.dark { "dark" } else { "light" },
            page.tuning.encode()
        )
    })
}

impl PartsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let kind = ui::look(cx).kind;
        crate::looks::load_used(cx);
        let field = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder("題名を入れる");
            input.set_value("夜の図書館", window, cx);
            input
        });
        Self {
            kind,
            dark: ui::palette(cx).dark,
            tuning: Tuning::default(),
            part: 0,
            rail: 1,
            row: 1,
            choice: 1,
            on: true,
            swatch: 0,
            field,
            dialog: false,
            busy: false,
        }
    }

    fn apply(&self, cx: &mut App) {
        ui::set_look(self.kind, self.tuning, self.dark, cx);
        crate::looks::load_used(cx);
    }

    /// 切り替えを受ける関数。値を入れたあと、見た目を当て直す。
    fn change<T: 'static>(
        &self,
        cx: &Context<Self>,
        set: fn(&mut Self, T),
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let page = cx.weak_entity();
        move |value, _, cx| {
            let _ = page.update(cx, |page, cx| {
                set(page, value);
                page.apply(cx);
                cx.notify();
            });
        }
    }

    fn section(&self, title: &'static str, cx: &App, body: AnyElement) -> AnyElement {
        let colors = palette(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .text_color(colors.muted)
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(body)
            .into_any_element()
    }

    fn controls(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let looks = LOOKS.map(|(kind, name)| (kind, name));
        let look = ui::segments(
            "pick-look",
            &looks,
            self.kind,
            self.change(cx, |page, kind| page.kind = kind),
            window,
            cx,
        );
        let dark = ui::segments(
            "pick-dark",
            &[(false, "明るい"), (true, "暗い")],
            self.dark,
            self.change(cx, |page, dark| page.dark = dark),
            window,
            cx,
        );
        let corner = ui::segments(
            "pick-corner",
            &[
                (Corner::Sharp, "角ばる"),
                (Corner::Normal, "ふつう"),
                (Corner::Round, "丸い"),
            ],
            self.tuning.corner,
            self.change(cx, |page, corner| page.tuning.corner = corner),
            window,
            cx,
        );
        let motion = ui::segments(
            "pick-motion",
            &[
                (Motion::Off, "なし"),
                (Motion::Normal, "ふつう"),
                (Motion::Slow, "ゆっくり"),
            ],
            self.tuning.motion,
            self.change(cx, |page, motion| page.tuning.motion = motion),
            window,
            cx,
        );
        let size = ui::segments(
            "pick-size",
            &[
                (Size::Small, "小さい"),
                (Size::Normal, "ふつう"),
                (Size::Large, "大きい"),
            ],
            self.tuning.size,
            self.change(cx, |page, size| page.tuning.size = size),
            window,
            cx,
        );
        let accents = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                ui::outlined("accent-none", window, cx)
                    .on_click(self.reset_accent(cx))
                    .child("もとの色"),
            )
            .children(ACCENTS.into_iter().enumerate().map(|(index, color)| {
                let id: &'static str = ["a0", "a1", "a2", "a3", "a4", "a5", "a6"][index];
                let page = cx.weak_entity();
                ui::swatch(
                    id,
                    hex(color),
                    self.tuning.accent == Some(color),
                    window,
                    cx,
                )
                .on_click(move |_, _, cx| {
                    let _ = page.update(cx, |page, cx| {
                        page.tuning.accent = Some(color);
                        page.apply(cx);
                        cx.notify();
                    });
                })
            }));
        let parts: Vec<(usize, &'static str)> = Part::ALL
            .into_iter()
            .enumerate()
            .map(|(index, part)| (index, part_name(part)))
            .collect();
        let pick_part = self.chips(&parts, self.part, |page, part| page.part = part, window, cx);
        let own = self.tuning.parts[self.part];
        let mut kinds: Vec<(Option<Kind>, &'static str)> = vec![(None, "全体と同じ")];
        kinds.extend(LOOKS.map(|(kind, name)| (Some(kind), name)));
        let swap = self.chips(
            &kinds,
            own,
            |page, own| page.tuning.parts[page.part] = own,
            window,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(look)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(12.))
                    .child(dark)
                    .child(corner)
                    .child(motion)
                    .child(size),
            )
            .child(accents)
            .child(
                self.section(
                    "部品ごとの差し替え",
                    cx,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(pick_part)
                        .child(swap)
                        .into_any_element(),
                ),
            )
            .into_any_element()
    }

    /// 選ぶ項目を、折り返して並べる。選んでいるものは濃く、ほかは枠だけで出す。
    fn chips<T: Copy + PartialEq + 'static>(
        &self,
        choices: &[(T, &'static str)],
        current: T,
        set: fn(&mut Self, T),
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(choices.iter().map(|&(value, label)| {
                let button = if value == current {
                    ui::filled(label, window, cx)
                } else {
                    ui::outlined(label, window, cx)
                };
                let change = self.change(cx, set);
                button
                    .on_click(move |_, window, cx| change(value, window, cx))
                    .child(label)
            }))
    }

    fn reset_accent(
        &self,
        cx: &Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let page = cx.weak_entity();
        move |_, _, cx| {
            let _ = page.update(cx, |page, cx| {
                page.tuning.accent = None;
                page.apply(cx);
                cx.notify();
            });
        }
    }

    fn buttons(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let row = |items: Vec<AnyElement>| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(10.))
                .children(items)
        };
        let make = |id: &'static str,
                    make: fn(&'static str, &Window, &App) -> ui::Button,
                    label: &'static str,
                    off: bool| {
            make(id, window, cx)
                .disabled(off)
                .child(label)
                .into_any_element()
        };
        let all = |suffix: &'static str, ids: [&'static str; 8], off: bool, label: &'static str| {
            row(vec![
                make(ids[0], ui::button, label, off),
                make(ids[1], ui::outlined, label, off),
                make(ids[2], ui::filled, label, off),
                make(ids[3], ui::danger, label, off),
                ui::button(ids[4], window, cx)
                    .disabled(off)
                    .child(Icon::Undo.shown(ui::ink(false, cx), 16., cx))
                    .child(suffix)
                    .into_any_element(),
                ui::outlined(ids[5], window, cx)
                    .disabled(off)
                    .child(Icon::Plus.shown(ui::ink(false, cx), 16., cx))
                    .child(suffix)
                    .into_any_element(),
                ui::filled(ids[6], window, cx)
                    .disabled(off)
                    .child(Icon::Search.shown(ui::ink(true, cx), 16., cx))
                    .child(suffix)
                    .into_any_element(),
                ui::button(ids[7], window, cx)
                    .disabled(off)
                    .child(Icon::More.shown(ui::ink(false, cx), 16., cx))
                    .into_any_element(),
            ])
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(all(
                "元に戻す",
                ["b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8"],
                false,
                "ふつう",
            ))
            .child(all(
                "押せない",
                ["c1", "c2", "c3", "c4", "c5", "c6", "c7", "c8"],
                true,
                "押せない",
            ))
            .child(row(vec![
                ui::filled("long", window, cx)
                    .max_w(px(260.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child("とても長い題名の作品をひらいて、続きを書きはじめる"),
                    )
                    .into_any_element(),
            ]))
            .into_any_element()
    }

    fn lists(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let rail = ui::rail("rail", Some(self.rail), cx);
        let icons = [
            ("r0", Icon::Shelf, "本棚"),
            ("r1", Icon::Contents, "目次"),
            ("r2", Icon::Search, "探す"),
            ("r3", Icon::Trash, "ゴミ箱"),
            ("r4", Icon::Settings, "設定"),
        ];
        let items = icons
            .into_iter()
            .enumerate()
            .map(|(index, (id, icon, label))| {
                let page = cx.weak_entity();
                let item = rail.item(index, id, icon, label, window, cx);
                div()
                    .id(("rail-item", index))
                    .on_click(move |_, _, cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.rail = index;
                            cx.notify();
                        });
                    })
                    .child(item)
                    .into_any_element()
            })
            .collect();
        let rail = rail.view(items, window, cx).h_auto();
        let entries = [
            ("e0", "はじまり", Some("1,204字"), false, Some(0.3)),
            (
                "e1",
                "第一章　夜の図書館",
                Some("12,480字"),
                false,
                Some(0.8),
            ),
            ("e2", "書庫の奥で", Some("8,031字"), true, Some(0.5)),
            (
                "e3",
                "とても長い章の題名で、一覧の幅を超えてしまう場合の見え方を確かめる",
                Some("120,000字"),
                true,
                Some(1.0),
            ),
            ("e4", "資料", None, false, None),
        ];
        let table = ui::rows("rows", Some(self.row), cx);
        let list = entries
            .into_iter()
            .enumerate()
            .map(|(index, (id, label, count, indent, fill))| {
                let page = cx.weak_entity();
                let row = table.row(
                    index,
                    Entry {
                        id: id.into(),
                        dim: false,
                        locked: false,
                        label: SharedString::from(label),
                        count: count.map(SharedString::from),
                        indent,
                        fill,
                        trailing: None,
                    },
                    window,
                    cx,
                );
                div()
                    .id(("row", index))
                    .on_click(move |_, _, cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.row = index;
                            cx.notify();
                        });
                    })
                    .child(row)
                    .into_any_element()
            })
            .collect();
        let list = table.view(list);
        div()
            .flex()
            .flex_wrap()
            .gap(px(24.))
            .items_start()
            .child(div().w(px(120.)).flex_none().child(rail))
            .child(div().w(px(360.)).max_w_full().p(px(8.)).child(list))
            .into_any_element()
    }

    fn switches(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let page = cx.weak_entity();
        let on = self.on;
        let toggle = ui::switch("sw-a", on, window, cx).on_click(move |_, _, cx| {
            let _ = page.update(cx, |page, cx| {
                page.on = !page.on;
                cx.notify();
            });
        });
        let off = ui::switch("sw-b", false, window, cx);
        let locked = ui::switch("sw-c", true, window, cx).disabled(true);
        let choices = ui::segments(
            "sg",
            &[(0u8, "縦書き"), (1, "横書き"), (2, "長い名前の項目")],
            self.choice,
            self.change(cx, |page, choice| page.choice = choice),
            window,
            cx,
        );
        let swatches = div().flex().gap(px(8.)).children(
            [0xff5a1f, 0x2438ff, 0x00d296, 0xf5b800]
                .into_iter()
                .enumerate()
                .map(|(index, color)| {
                    let id: &'static str = ["s0", "s1", "s2", "s3"][index];
                    let page = cx.weak_entity();
                    ui::swatch(id, hex(color), self.swatch == index, window, cx).on_click(
                        move |_, _, cx| {
                            let _ = page.update(cx, |page, cx| {
                                page.swatch = index;
                                cx.notify();
                            });
                        },
                    )
                }),
        );
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(16.))
            .child(toggle)
            .child(off)
            .child(locked)
            .child(choices)
            .child(swatches)
            .into_any_element()
    }

    fn popups(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let tools = ui::tools(cx)
            .child(ui::tools_button("t0", "ルビ", window, cx))
            .child(ui::tools_button("t1", "傍点", window, cx))
            .child(ui::tools_button("t2", "縦中横", window, cx));
        let menu = ui::menu(cx)
            .w(px(260.))
            .flex()
            .flex_col()
            .child(ui::menu_item("元に戻す", "Ctrl+Z", true, true, window, cx))
            .child(ui::menu_item(
                "やり直す",
                "Ctrl+Y",
                false,
                false,
                window,
                cx,
            ))
            .child(ui::menu_item(
                "すべてを選ぶ",
                "Ctrl+A",
                false,
                true,
                window,
                cx,
            ));
        let notice = ui::notice("この作品は、ほかのタブで開いています", cx)
            .child(ui::outlined("n0", window, cx).child("このタブで開く"));
        let page = cx.weak_entity();
        let open = ui::outlined("open-dialog", window, cx)
            .on_click(move |_, _, cx| {
                let _ = page.update(cx, |page, cx| {
                    page.dialog = true;
                    cx.notify();
                });
            })
            .child(Icon::Close.shown(ui::ink(false, cx), 16., cx))
            .child("窓を開く");
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(24.))
                    .child(tools)
                    .child(menu),
            )
            .child(notice)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.))
                    .child(ui::toast("保存しました", cx))
                    .child(open),
            )
            .into_any_element()
    }

    fn marks(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let colors = palette(cx).clone();
        let row = div().flex().flex_wrap().items_center().gap(px(12.));
        row.child(ui::status("st0", "保存しました", State::Idle, cx))
            .child(ui::status(
                "st1",
                "保存しています",
                if self.busy { State::Busy } else { State::Idle },
                cx,
            ))
            .child(
                ui::outlined("busy", window, cx)
                    .on_click({
                        let change = self.change(cx, |page, ()| page.busy = !page.busy);
                        move |_, window, cx| change((), window, cx)
                    })
                    .child(if self.busy { "止める" } else { "動かす" }),
            )
            .child(ui::status("st2", "保存できません", State::Bad, cx))
            .children(
                Icon::ALL
                    .into_iter()
                    .map(|icon| icon.shown(colors.text, 20., cx)),
            )
            .into_any_element()
    }

    /// 本棚の本。短い題名から50字、空の題名、0字から100万字、開いた本。
    fn books(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let kind = ui::book_kind(cx);
        let narrow = ui::is_narrow(window);
        let long = "遠い港の古い灯台で、毎晩あかりをともし続けた見張り番と、一匹の猫と、海から届いた手紙のはなし、その後の物語";
        let samples: [(&str, usize); 9] = [
            ("星の庭", 540),
            ("夏の標本", 3210),
            ("雨の降る駅で、来ないはずの手紙を", 61_000),
            ("わたしが魔王になるまでの七日間", 8400),
            (long, 1_000_000),
            ("", 800),
            ("字のない作品", 0),
            ("百万字の大作", 1_000_000),
            ("月を売る店", 150_300),
        ];
        let spines = samples
            .into_iter()
            .enumerate()
            .map(|(index, (title, count))| {
                let (fitted, width) = ui::spine_fit(title, Some(count), kind, narrow);
                let spec = ui::Spine {
                    name: format!("sample{index}"),
                    title: fitted,
                    untitled: ui::is_untitled(title),
                    width,
                    count: ui::count_label(Some(count)),
                    date: Some("12月8日".to_owned()),
                    marks: ui::Marks::default(),
                };
                ui::spine(format!("sample-spine-{index}"), spec, window, cx).into_any_element()
            });
        let open = |id: &'static str, excerpt: &str, count: usize, horizontal: bool| {
            let spec = ui::Open {
                title: "海辺の町".to_owned(),
                excerpt: excerpt.to_owned(),
                horizontal,
                blank: count == 0,
                place: if excerpt.is_empty() {
                    String::new()
                } else {
                    "待合室".to_owned()
                },
                detail: format!("{}・今日", ui::count_label(Some(count)).unwrap_or_default()),
                width: 336.,
                marks: ui::Marks::default(),
                more: None,
            };
            div()
                .id(id)
                .child(ui::open_book(spec, |_, _, _| {}, window, cx))
        };
        let text = "改札を抜けると、雨はもう上がっていた。待合室の長椅子には、誰かの傘が一本だけ残されている。「まだ来ないね」時計の針は、約束の時刻を少しだけ過ぎていた。";
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(9.))
                    .children(spines),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(16.))
                    .child(open("open-written", text, 84_210, false))
                    .child(open("open-horizontal", text, 84_210, true))
                    .child(open("open-blank", "", 0, false)),
            )
            .into_any_element()
    }

    /// 表紙のカード。短い題名、折り返す題名、4行を超える題名、空の題名、字数と日付なし。
    fn covers(&self, cx: &Context<Self>) -> AnyElement {
        // 題名は作品の中身で、画面の文言ではない。フォントの字の確認（`crates/ui/tests/font.rs`）に
        // 入らないよう、ソースの外に置く。1行が「題名<TAB>字数<TAB>日付の有無」
        let samples = include_str!("parts_covers.tsv").lines().map(|line| {
            let mut cells = line.split('\t');
            let title = cells.next().unwrap_or_default();
            let count = cells.next().and_then(|count| count.parse::<usize>().ok());
            (title, count, cells.next() == Some("1"))
        });
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(px(12.))
            .children(
                samples
                    .into_iter()
                    .enumerate()
                    .map(|(index, (title, count, meta))| {
                        let spec = ui::Cover {
                            name: format!("cover{index}"),
                            title: title.to_owned(),
                            count: ui::count_label(count),
                            date: meta.then(|| "12月8日".to_owned()),
                            excerpt: None,
                            width: 156.,
                            marks: ui::Marks::default(),
                        };
                        ui::cover(spec, cx)
                    }),
            )
            .into_any_element()
    }

    fn dialog(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.dialog {
            return None;
        }
        let page = cx.weak_entity();
        let close = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                page.dialog = false;
                cx.notify();
            });
        };
        let buttons = vec![
            ui::outlined("dialog-first", window, cx)
                .on_click(close.clone())
                .child("戻る")
                .into_any_element(),
            ui::danger("dialog-second", window, cx)
                .on_click(close)
                .child("消す")
                .into_any_element(),
        ];
        Some(
            ui::dialog(
                "この章を消しますか",
                "消した章は、ゴミ箱から戻せます。",
                Some(SharedString::from("本文は 12,480字 あります")),
                buttons,
                cx,
            )
            .into_any_element(),
        )
    }
}

impl Render for PartsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = palette(cx).clone();
        let field = ui::field(&self.field, window, cx).w(px(320.));
        let sections: Vec<AnyElement> = vec![
            self.section("切り替え", cx, self.controls(window, cx)),
            self.section("ボタン", cx, self.buttons(window, cx)),
            self.section("帯と一覧", cx, self.lists(window, cx)),
            self.section("入力欄", cx, field.into_any_element()),
            self.section("切り替えとスイッチと色", cx, self.switches(window, cx)),
            self.section("道具・メニュー・知らせ", cx, self.popups(window, cx)),
            self.section("札と絵", cx, self.marks(window, cx)),
            self.section("本の背と開いた本", cx, self.books(window, cx)),
            self.section("表紙のカード", cx, self.covers(cx)),
        ];
        let page = div()
            .id("parts")
            .size_full()
            .overflow_y_scroll()
            .bg(colors.background)
            .text_color(colors.text)
            .font_family(ui::font(cx))
            .text_size(ui::TEXT)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(28.))
                    .p(px(20.))
                    .max_w(px(900.))
                    .children(sections),
            );
        div()
            .size_full()
            .child(page)
            // 描くたびに数える。見えない
            .child(
                canvas(
                    |_, _, _| (),
                    |_, (), _, _| PAINTS.set(PAINTS.get().wrapping_add(1)),
                )
                .absolute()
                .size_0(),
            )
            .children(self.dialog(window, cx))
    }
}
