//! 設定の窓。`Desk` が持ち、本棚・作品の画面と左の帯の上に重ねる。
//!
//! 項目は [`ITEMS`] の1行から作り、分類と検索の両方に出る。分類と検索の計算は `ui::settings` にある。

use std::{cell::Cell, cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, Entity, EventEmitter,
    FocusHandle, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, Pixels, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};
use js_sys::{Object, Reflect};
use ui::{Group, Icon, InputEvent, InputState, Setting, typeset};
use wasm_bindgen::JsValue;

use crate::{
    settings::{self, SIZES, Settings},
    sheet::measured,
    typefaces,
};

/// 部品を名前のどこに置くか。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// パソコンは名前の右、スマホは下
    Side,
    /// いつも名前の下。幅いっぱい
    Under,
    /// パソコンは名前の右（広め。折り返す）、スマホは下。キーの字のため
    Keys,
    /// 説明の1行だけ。名前を、太字にも下線にもせず、薄い字で出す
    Note,
}

type Face = fn(&SettingsWindow, &Window, &App) -> AnyElement;

/// 項目の表の1行。表の字（分類・名前・説明・探す言葉）と、部品を描く関数を1か所に持つ。
#[derive(Clone, Copy)]
pub struct Item {
    pub setting: Setting,
    place: Place,
    /// 部品を描く
    build: fn(&SettingsWindow, &Window, &App) -> AnyElement,
    /// 部品の幅を等分して押す所（`settings:<id>:<値>`）にする、選択肢の値。札のように自分で場所を測るものは空
    values: fn() -> Vec<String>,
    /// 「画面で見る」の帯に残す。画面を見ながら替えたい項目に付ける
    peek: bool,
    /// 押すと、同じ窓の中で一段深い面を開く項目の、その面。部品は「›」にする
    opens: Option<Face>,
}

/// 分類「キーの一覧」。
const KEYS: &str = "キーの一覧";

/// `editor_view::SHOWN` の n 行目を、項目の1行にする。
macro_rules! key_item {
    ($n:literal) => {
        Item {
            setting: Setting {
                id: concat!("key:", $n),
                category: KEYS,
                name: editor_view::SHOWN[$n].0,
                about: "",
                words: &["ショートカット", "キーボード", "キー"],
            },
            place: Place::Keys,
            build: |_, _, cx| keys_control($n, cx),
            values: Vec::new,
            peek: false,
            opens: None,
        }
    };
}

/// 項目の表。1行足すと、分類と検索と部品の三つに出る。ほかを直さなくてよい。
pub const ITEMS: &[Item] = &[
    Item {
        setting: Setting {
            id: "direction",
            category: "書く画面",
            name: "書き方",
            about: "縦書きと横書き。どの作品も同じになります。",
            words: &["たてがき", "よこがき", "向き"],
        },
        place: Place::Side,
        build: direction_control,
        values: || vec!["1".into(), "0".into()],
        peek: true,
        opens: None,
    },
    Item {
        setting: Setting {
            id: "size",
            category: "書く画面",
            name: "文字の大きさ",
            about: "",
            words: &["字", "フォント", "サイズ"],
        },
        place: Place::Side,
        build: size_control,
        values: || SIZES.iter().map(|(size, _)| size.to_string()).collect(),
        peek: true,
        opens: None,
    },
    Item {
        setting: Setting {
            id: "look",
            category: "見た目",
            name: "見た目の種類",
            about: "",
            words: &[
                "テーマ",
                "スタイル",
                "機材",
                "変形",
                "動くカーソル",
                "余白",
                "ドット",
            ],
        },
        place: Place::Under,
        build: look_control,
        values: Vec::new,
        peek: true,
        opens: None,
    },
    Item {
        setting: Setting {
            id: "theme",
            category: "見た目",
            name: "明るさ",
            about: "「端末に合わせる」では、端末の明暗が替わるとその場で替わります。",
            words: &["ダーク", "ライト", "暗い", "明るい", "夜"],
        },
        place: Place::Under,
        build: theme_control,
        values: || {
            settings::THEMES
                .iter()
                .map(|(value, _)| value.to_string())
                .collect()
        },
        peek: true,
        opens: None,
    },
    Item {
        setting: Setting {
            id: "accent",
            category: "見た目",
            name: "色",
            about: "色の上の字は、読みやすい白か黒に自動で替わります。",
            words: &[
                "アクセント",
                "カラー",
                "朱",
                "青",
                "緑",
                "黄",
                "桃",
                "紫",
                "墨",
            ],
        },
        place: Place::Under,
        build: accent_control,
        values: Vec::new,
        peek: true,
        opens: None,
    },
    Item {
        setting: Setting {
            id: "corner",
            category: "見た目",
            name: "角",
            about: "",
            words: &["丸み", "角丸"],
        },
        place: Place::Under,
        build: corner_control,
        values: Vec::new,
        peek: false,
        opens: None,
    },
    Item {
        setting: Setting {
            id: "motion",
            category: "見た目",
            name: "動き",
            about: "",
            words: &["アニメーション"],
        },
        place: Place::Under,
        build: motion_control,
        values: Vec::new,
        peek: false,
        opens: None,
    },
    Item {
        setting: Setting {
            id: "zoom",
            category: "見た目",
            name: "部品の大きさ",
            about: "",
            words: &["拡大", "ボタンの大きさ"],
        },
        place: Place::Under,
        build: zoom_control,
        values: Vec::new,
        peek: false,
        opens: None,
    },
    Item {
        setting: Setting {
            id: "key-note",
            category: KEYS,
            name: "Mac では、Ctrl の代わりに Command も使えます。",
            about: "",
            words: &[],
        },
        place: Place::Note,
        build: |_, _, _| div().into_any_element(),
        values: Vec::new,
        peek: false,
        opens: None,
    },
    key_item!(0),
    key_item!(1),
    key_item!(2),
    key_item!(3),
    key_item!(4),
    key_item!(5),
    key_item!(6),
    key_item!(7),
    key_item!(8),
    key_item!(9),
    key_item!(10),
    key_item!(11),
    Item {
        setting: Setting {
            id: "fonts",
            category: "このアプリ",
            name: "使っている書体",
            about: "",
            words: &["フォント", "ライセンス", "OFL", "著作権"],
        },
        place: Place::Side,
        build: chevron_control,
        values: Vec::new,
        peek: false,
        opens: Some(fonts_face),
    },
];

/// キーの字。1つずつ小さな枠に入れ、狭ければ折り返す。
fn keys_control(at: usize, cx: &App) -> AnyElement {
    let colors = ui::palette(cx);
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap(px(6.))
        .children(editor_view::SHOWN[at].1.iter().map(|key| {
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(5.))
                .border_1()
                .border_color(colors.line)
                .text_size(ui::SMALL)
                .child(*key)
        }))
        .into_any_element()
}

/// 押すと一段深い面を開く項目の部品。
fn chevron_control(_: &SettingsWindow, _: &Window, cx: &App) -> AnyElement {
    div()
        .w_full()
        .flex()
        .justify_end()
        .text_color(ui::palette(cx).muted)
        .child("›")
        .into_any_element()
}

/// 「使っている書体」の面。書体ごとに名前・使う所・著作権の行・ライセンス、いちばん下にライセンスの全文。
fn fonts_face(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    let colors = ui::palette(cx);
    let faces = typefaces::TYPEFACES.iter().map(|face| {
        div()
            .w_full()
            .py(px(14.))
            .border_b_1()
            .border_color(colors.line)
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().font_weight(FontWeight::BOLD).child(face.name))
            .child(div().text_color(colors.muted).child(face.used_for))
            .child(
                div()
                    .text_size(ui::SMALL)
                    .text_color(colors.muted)
                    .child(face.copyright),
            )
            .child(div().text_size(ui::SMALL).child(typefaces::LICENSE_NAME))
    });
    let me = win.me.clone();
    let toggle = ui::button("settings-license", window, cx)
        .on_click(move |_, _, cx| {
            me.update(cx, |this, cx| {
                this.license = !this.license;
                cx.notify();
            })
            .ok();
        })
        .child(win.spot("settings:license"))
        .child(if win.license {
            "ライセンスの全文を閉じる"
        } else {
            "ライセンスの全文"
        });
    div()
        .w_full()
        .flex()
        .flex_col()
        .children(faces)
        .child(div().py(px(14.)).child(toggle))
        .when(win.license, |this| {
            this.child(
                div()
                    .w_full()
                    .pb(px(16.))
                    .text_size(ui::SMALL)
                    .text_color(colors.muted)
                    .child(typefaces::LICENSE_TEXT),
            )
        })
        .into_any_element()
}

const CORNERS: [(ui::Corner, &str); 3] = [
    (ui::Corner::Sharp, "角ばる"),
    (ui::Corner::Normal, "ふつう"),
    (ui::Corner::Round, "丸い"),
];
const MOTIONS: [(ui::Motion, &str); 3] = [
    (ui::Motion::Off, "なし"),
    (ui::Motion::Normal, "ふつう"),
    (ui::Motion::Slow, "ゆっくり"),
];
const ZOOMS: [(ui::Size, &str); 3] = [
    (ui::Size::Small, "小さい"),
    (ui::Size::Normal, "ふつう"),
    (ui::Size::Large, "大きい"),
];
const SWATCH_IDS: [&str; 7] = [
    "accent-0", "accent-1", "accent-2", "accent-3", "accent-4", "accent-5", "accent-6",
];

fn accent_control(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    let now = settings::get(cx).tuning.accent;
    let on_reset = |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        settings::change(cx, |settings| settings.tuning.accent = None)
    };
    // 選んでいるときは、いちばん押してほしい形のボタンにする
    let reset = if now.is_none() {
        ui::filled("accent-none", window, cx).on_click(on_reset)
    } else {
        ui::outlined("accent-none", window, cx).on_click(on_reset)
    }
    .child(win.spot("settings:accent:none"))
    .child("もとの色");
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .child(reset)
        .children(
            ui::ACCENTS
                .iter()
                .zip(SWATCH_IDS)
                .map(|((color, name), id)| {
                    let color = *color;
                    ui::swatch(id, ui::hex(color), now == Some(color), window, cx)
                        .on_click(move |_, _, cx| {
                            settings::change(cx, |settings| settings.tuning.accent = Some(color))
                        })
                        .child(win.spot(format!("settings:accent:{name}")))
                }),
        )
        .into_any_element()
}

fn corner_control(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    if ui::look(cx).kind == ui::Kind::Dot {
        return div()
            .text_size(ui::SMALL)
            .text_color(ui::palette(cx).muted)
            .child("ドットは四角だけで描くので、変わりません")
            .into_any_element();
    }
    ui::segments_spotted(
        "set-corner",
        &CORNERS,
        settings::get(cx).tuning.corner,
        |value, _, cx| settings::change(cx, |settings| settings.tuning.corner = value),
        |index| Some(win.spot(format!("settings:corner:{}", CORNERS[index].1))),
        window,
        cx,
    )
    .into_any_element()
}

fn motion_control(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    let choose = ui::segments_spotted(
        "set-motion",
        &MOTIONS,
        settings::get(cx).tuning.motion,
        |value, _, cx| settings::change(cx, |settings| settings.tuning.motion = value),
        |index| Some(win.spot(format!("settings:motion:{}", MOTIONS[index].1))),
        window,
        cx,
    );
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(choose)
        .when(ui::reduced_motion(), |this| {
            this.child(
                div()
                    .text_size(ui::SMALL)
                    .text_color(ui::palette(cx).muted)
                    .child("端末の設定で動きを減らしているので、動きません"),
            )
        })
        .into_any_element()
}

fn zoom_control(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    ui::segments_spotted(
        "set-zoom",
        &ZOOMS,
        settings::get(cx).tuning.size,
        |value, _, cx| settings::change(cx, |settings| settings.tuning.size = value),
        |index| Some(win.spot(format!("settings:zoom:{}", ZOOMS[index].1))),
        window,
        cx,
    )
    .into_any_element()
}

fn direction_control(_: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    ui::segments(
        "set-direction",
        &[(1, "縦書き"), (0, "横書き")],
        u8::from(settings::get(cx).vertical),
        |value, _, cx| settings::change(cx, |settings| settings.vertical = value == 1),
        window,
        cx,
    )
    .into_any_element()
}

fn size_control(_: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    ui::segments(
        "set-size",
        &SIZES,
        settings::get(cx).size,
        |value, _, cx| settings::change(cx, |settings| settings.size = value),
        window,
        cx,
    )
    .into_any_element()
}

fn look_control(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    ui::look_tiles(
        settings::get(cx).look,
        |kind, _, cx| settings::change(cx, |settings| settings.look = kind),
        |kind| win.spot(format!("settings:look:{}", kind.id())),
        !(win.peek && ui::is_narrow(window)),
        window,
        cx,
    )
    .into_any_element()
}

fn theme_control(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    ui::segments_spotted(
        "set-theme",
        &settings::THEMES,
        settings::theme_value(settings::get(cx).theme),
        |value, _, cx| settings::change(cx, |settings| settings.theme = settings::theme_of(value)),
        |index| Some(win.spot(format!("settings:theme:{}", settings::THEMES[index].0))),
        window,
        cx,
    )
    .into_any_element()
}

/// 「書く画面」の見本の文。
const SAMPLE: &str = "今日は朝から静かに雨が降っていた。窓の外を見ながら、物語の続きを考える。";
const WRITING: &str = "書く画面";

/// 押す所の場所。試験の `probe` が読む。
type Spots = Rc<RefCell<HashMap<String, Rc<Cell<Bounds<Pixels>>>>>>;

pub enum SettingsEvent {
    /// 窓が閉じた
    Closed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Categories,
    Items,
}

pub struct SettingsWindow {
    open: bool,
    /// 選んだ分類。閉じても覚えておく
    category: usize,
    /// スマホの段
    level: Level,
    query: String,
    input: Entity<InputState>,
    focus: FocusHandle,
    /// 開いた時刻。開いた直後の押しは、外を押したことにしない（「設定」の連打で、開いてすぐ閉じないため）
    opened_at: Option<web_time::Instant>,
    /// 開いて最初に描くとき、検索欄へ焦点を置く（欄はまだ前の絵の木に無いので、置いた焦点が外れたと見ない）
    focus_input: bool,
    /// 試験のために足した仮の項目
    extra: Vec<Setting>,
    spots: Spots,
    /// 「画面で見る」で、窓を下の帯にたたんでいる
    peek: bool,
    /// たたんだ帯が着いた（下から上がる動きの始めを一度描くため）
    peek_settled: bool,
    /// 作品の中で開いている。「書く画面」の分類は、本文が後ろにあるときだけ画面で見られる
    in_work: bool,
    /// 見本を最後に組んだ結果：縦書きか、大きさ、行の数
    preview: Cell<Option<(bool, u8, usize)>>,
    /// 一段深い面を開いている項目の id
    deeper: Option<&'static str>,
    /// 書体の面で、ライセンスの全文を開いている
    license: bool,
    /// 一段深い面の送り
    deep_scroll: ScrollHandle,
    /// 探す欄に焦点があるまま描いた。変換を受ける仕組みは、焦点が着いた次の絵から効く
    search_focused: Cell<bool>,
    me: WeakEntity<Self>,
    _events: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsWindow {}

impl SettingsWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("設定を探す"));
        let typed = cx.subscribe_in(&input, window, |this, input, event, _, cx| {
            // 変換の途中の字でも絞る
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                if text != this.query {
                    this.query = text;
                    this.deeper = None;
                    cx.notify();
                }
            }
        });
        let observed = cx.observe_global::<Settings>(|_, cx| cx.notify());
        Self {
            open: false,
            category: 0,
            level: Level::Categories,
            query: String::new(),
            input,
            focus: cx.focus_handle(),
            opened_at: None,
            focus_input: false,
            extra: Vec::new(),
            spots: Rc::default(),
            peek: false,
            peek_settled: false,
            in_work: false,
            preview: Cell::new(None),
            deeper: None,
            license: false,
            deep_scroll: ScrollHandle::new(),
            search_focused: Cell::new(false),
            me: cx.weak_entity(),
            _events: vec![typed, observed],
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// 開く前に、作品の中かを知らせる。
    pub fn set_in_work(&mut self, in_work: bool) {
        self.in_work = in_work;
    }

    /// 今の分類に、「画面で見る」で帯に残す項目があるか。「書く画面」は作品の中だけ。探している間は無い。
    fn can_peek(&self) -> bool {
        if !self.open || !self.query.trim().is_empty() || self.deeper.is_some() {
            return false;
        }
        let items = self.items();
        let categories = ui::categories(&items);
        let Some(&category) = categories.get(self.category) else {
            return false;
        };
        (category != WRITING || self.in_work) && !self.peek_items(category).is_empty()
    }

    fn peek_items(&self, category: &str) -> Vec<Setting> {
        ITEMS
            .iter()
            .filter(|row| row.peek && row.setting.category == category)
            .map(|row| row.setting)
            .collect()
    }

    /// 窓を帯にたたむ。後ろの画面には焦点を移さない。
    fn fold(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_peek() {
            self.peek = true;
            self.peek_settled = false;
            self.focus_in(window, cx);
            cx.notify();
        }
    }

    /// 帯から元の窓に戻す。閉じはしない。
    fn unfold(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.peek {
            self.peek = false;
            self.opened_at = Some(web_time::Instant::now());
            self.focus_in(window, cx);
            cx.notify();
        }
    }

    /// 焦点を持ちうる部品。試験の `probe` が、どれに焦点があるかを読む。
    pub fn focus_holders(&self, cx: &App) -> Vec<(&'static str, FocusHandle)> {
        vec![
            ("settings", self.focus.clone()),
            (
                "search",
                gpui::Focusable::focus_handle(self.input.read(cx), cx),
            ),
        ]
    }

    /// 開く。開いていれば、焦点を置き直すだけ。
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            self.open = true;
            self.opened_at = Some(web_time::Instant::now());
            self.level = Level::Categories;
            self.peek = false;
            self.deeper = None;
        }
        self.focus_in(window, cx);
        cx.notify();
    }

    /// 閉じる。検索欄の字は消し、選んだ分類は覚えておく。
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.peek = false;
        self.deeper = None;
        self.query.clear();
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.spots
            .borrow()
            .values()
            .for_each(|at| at.set(Bounds::default()));
        cx.emit(SettingsEvent::Closed);
        cx.notify();
    }

    /// パソコンは検索欄に、スマホは窓そのものに焦点を置く（キーボードで分類が隠れないように）。
    fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if ui::is_narrow(window) {
            window.focus(&self.focus, cx);
        } else {
            self.focus_input = true;
            cx.notify();
        }
    }

    /// 試験のために、仮の項目を表の後ろに足す。
    pub fn seed(&mut self, items: usize, categories: usize, cx: &mut Context<Self>) {
        let leak = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
        self.extra = (0..items)
            .map(|n| Setting {
                id: leak(format!("fake{n}")),
                category: leak(format!("仮の分類 {}", n % categories.max(1))),
                name: leak(format!("仮の項目 {n}")),
                about: "",
                words: &[],
            })
            .collect();
        cx.notify();
    }

    fn items(&self) -> Vec<Setting> {
        ITEMS
            .iter()
            .map(|item| item.setting)
            .chain(self.extra.iter().copied())
            .collect()
    }

    fn spot(&self, key: impl Into<String>) -> AnyElement {
        let cell = self
            .spots
            .borrow_mut()
            .entry(key.into())
            .or_default()
            .clone();
        measured(cell)
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // 変換している間の Esc は、変換を取りやめるだけ
        if event.keystroke.key == "escape" && !self.input.read(cx).is_composing() {
            // たたんでいる間の Esc は、元の窓に戻るだけ
            if self.peek {
                self.unfold(window, cx);
            } else {
                self.close(window, cx);
            }
            cx.stop_propagation();
        }
    }

    // --- 項目の部品 ---

    /// 項目の部品。`below` は、名前の下に置くか。
    fn control(&self, item: &Setting, below: bool, window: &Window, cx: &App) -> AnyElement {
        let Some(row) = ITEMS.iter().find(|row| row.setting.id == item.id) else {
            // 試験のための仮の項目：効かないスイッチ
            let id: &'static str = item.id;
            return div()
                .relative()
                .child(ui::switch(id, false, window, cx))
                .child(self.spot(format!("settings:{}", item.id)))
                .into_any_element();
        };
        div()
            .relative()
            .when(below, |this| this.w_full())
            .when(!below, |this| {
                this.w(px(if row.place == Place::Keys { 300. } else { 190. }))
            })
            .child((row.build)(self, window, cx))
            .child(self.spot(format!("settings:{}", item.id)))
            .into_any_element()
    }

    fn item_row(&self, item: &Setting, window: &Window, cx: &App) -> AnyElement {
        let place = ITEMS
            .iter()
            .find(|row| row.setting.id == item.id)
            .map(|row| row.place);
        let below = match place {
            Some(Place::Under) => true,
            Some(Place::Side | Place::Keys) => ui::is_narrow(window),
            Some(Place::Note) => true,
            None => false,
        };
        if place == Some(Place::Note) {
            return div()
                .relative()
                .w_full()
                .py(px(14.))
                .text_size(ui::SMALL)
                .text_color(ui::palette(cx).muted)
                .child(item.name)
                .child(self.spot(format!("settings:item:{}", item.id)))
                .into_any_element();
        }
        let control = self.control(item, below, window, cx);
        let row = ui::item_row(item.name, item.about, control, below, cx)
            .relative()
            .child(self.spot(format!("settings:item:{}", item.id)));
        let opens = ITEMS
            .iter()
            .any(|row| row.setting.id == item.id && row.opens.is_some());
        if !opens {
            return row.into_any_element();
        }
        let (id, me) = (item.id, self.me.clone());
        row.id(SharedString::from(format!("settings-row-{id}")))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                me.update(cx, |this, cx| {
                    this.deeper = Some(id);
                    this.license = false;
                    cx.notify();
                })
                .ok();
            })
            .into_any_element()
    }

    /// 今開いている一段深い面の項目。
    fn deep_item(&self) -> Option<&'static Item> {
        let id = self.deeper?;
        ITEMS.iter().find(|row| row.setting.id == id)
    }

    /// 一段深い面の本体。
    fn render_deeper(&self, item: &Item, window: &Window, cx: &App) -> AnyElement {
        item.opens
            .map_or_else(|| div().into_any_element(), |face| face(self, window, cx))
    }

    /// 一段深い面の見出し。左に「戻る」、右に項目の名前。
    fn deeper_back(&self, with_label: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = ui::palette(cx).clone();
        ui::quiet("settings-back", window, cx)
            .on_click(cx.listener(|this, _, _, cx| {
                this.deeper = None;
                this.license = false;
                cx.notify();
            }))
            .child(self.spot("settings:back"))
            .child(Icon::Back.shown(colors.text, 16., cx))
            .when(with_label, |this| this.child("戻る"))
            .into_any_element()
    }

    /// 「書く画面」の項目の上の、本文の見本。選んだ書き方と大きさで組む。
    fn render_preview(&self, cx: &App) -> AnyElement {
        let settings = settings::get(cx);
        let colors = ui::palette(cx);
        let size = f32::from(settings.size);
        let flow = if settings.vertical {
            typeset::Flow::Vertical
        } else {
            typeset::Flow::Horizontal
        };
        let fitted = typeset::fit(
            SAMPLE,
            typeset::Face::Body,
            typeset::Spec {
                flow,
                size,
                pitch: size * 1.8,
                extent: if settings.vertical { 150. } else { 300. },
                max_lines: 6,
            },
            typeset::Keep::Head,
        );
        self.preview
            .set(Some((settings.vertical, settings.size, fitted.lines())));
        div()
            .w_full()
            .h(px(176.))
            .mb(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(10.))
            .bg(colors.background)
            .child(typeset::draw(&fitted, colors.text))
            .into_any_element()
    }

    fn rows_of(
        &self,
        items: &[Setting],
        indexes: &[usize],
        window: &Window,
        cx: &App,
    ) -> Vec<AnyElement> {
        indexes
            .iter()
            .map(|&at| self.item_row(&items[at], window, cx))
            .collect()
    }

    /// 探している間の結果。分類の名前を、まとまりの上に小さく薄い字で出す。
    fn render_hits(
        &self,
        items: &[Setting],
        groups: &[Group],
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let muted = ui::palette(cx).muted;
        if groups.is_empty() {
            return div()
                .py(px(16.))
                .text_color(muted)
                .child("見つかりませんでした。")
                .into_any_element();
        }
        let mut column = div().w_full().flex().flex_col();
        for group in groups {
            column = column
                .child(
                    div()
                        .pt(px(12.))
                        .text_size(ui::SMALL)
                        .text_color(muted)
                        .child(group.category),
                )
                .children(self.rows_of(items, &group.items, window, cx));
        }
        column.into_any_element()
    }

    /// 選んだ分類の項目。「書く画面」では、上に見本を出す。
    fn render_category_items(
        &self,
        items: &[Setting],
        category: &'static str,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let indexes: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.category == category)
            .map(|(at, _)| at)
            .collect();
        div()
            .w_full()
            .flex()
            .flex_col()
            .when(category == WRITING, |this| {
                this.child(self.render_preview(cx))
            })
            .children(self.rows_of(items, &indexes, window, cx))
            .into_any_element()
    }

    fn render_categories(
        &self,
        categories: &[&'static str],
        selected: Option<usize>,
        chevron: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut column = div().w_full().flex().flex_col().gap(px(2.));
        for (at, &name) in categories.iter().enumerate() {
            let row = ui::category_row(
                format!("settings-cat-{at}").into(),
                name,
                selected == Some(at),
                chevron,
                window,
                cx,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.category = at;
                this.deeper = None;
                this.level = Level::Items;
                cx.notify();
            }))
            .child(self.spot(format!("settings:cat:{name}")));
            column = column.child(row);
        }
        column.into_any_element()
    }

    fn close_button(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = ui::palette(cx).clone();
        ui::quiet("settings-close", window, cx)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
            .child(self.spot("settings:close"))
            .child(Icon::Close.shown(colors.text, 16., cx))
            .into_any_element()
    }

    /// 見出しの「閉じる」の左の「画面で見る」。出すのは、今の分類に帯に残す項目があるときだけ。
    fn peek_button(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.can_peek().then(|| {
            ui::button("settings-peek", window, cx)
                .on_click(cx.listener(|this, _, window, cx| this.fold(window, cx)))
                .child(self.spot("settings:peek"))
                .child("画面で見る")
                .into_any_element()
        })
    }

    /// たたんだ帯。後ろの画面は見えたまま、押しは覆いが受けて元の窓に戻す。
    fn render_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let narrow = ui::is_narrow(window);
        let items = self.items();
        let categories = ui::categories(&items);
        let category = categories.get(self.category).copied().unwrap_or(WRITING);
        let shown = self.peek_items(category);
        let rows: Vec<AnyElement> = shown
            .iter()
            .map(|item| self.item_row(item, window, cx))
            .collect();
        if !self.peek_settled {
            // 次の描きで「着いた」とし、下から上がる動きを始める
            cx.defer_in(window, |this, _, cx| {
                this.peek_settled = true;
                cx.notify();
            });
        }
        let skin = ui::skin(ui::Part::Dialog, cx);
        let ms = skin.ms(200.);
        let strip = ui::settings_strip(narrow, cx)
            // 中を押しても、覆いの「外を押す」に届けない
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(16.))
                    .pt(px(10.))
                    .pb(px(4.))
                    .child(self.heading(category, cx))
                    .child(
                        ui::button("settings-unpeek", window, cx)
                            .on_click(cx.listener(|this, _, window, cx| this.unfold(window, cx)))
                            .child(self.spot("settings:unpeek"))
                            .child("設定に戻る"),
                    ),
            )
            .child(
                div()
                    .id("settings-peek-items")
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(16.))
                    .pb(px(10.))
                    .children(rows),
            );
        let strip = ui::eased(
            "settings-peek-slide",
            strip,
            if self.peek_settled { 1. } else { 0. },
            ms,
            ui::Pace::Out,
            |strip, value| strip.mb(px(-(1. - value) * 360.)),
        );
        // 覆い：後ろの画面に押しも長押しも送りも届けず、押されたら元の窓に戻す
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .flex_col()
            .justify_end()
            .items_center()
            .when(!narrow, |this| this.pb(px(16.)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.unfold(window, cx)),
            )
            .child(strip)
            .into_any_element()
    }

    fn field(&self, window: &Window, cx: &App) -> AnyElement {
        div()
            .relative()
            .w_full()
            .child(ui::field(&self.input, window, cx).w_full().text_size(
                if ui::is_narrow(window) {
                    px(16.)
                } else {
                    ui::TITLE
                },
            ))
            .child(self.spot("settings:search"))
            .into_any_element()
    }

    fn heading(&self, text: &'static str, cx: &App) -> AnyElement {
        let kind = ui::look(cx).kind;
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .font_family(kind.family())
            .font_weight(FontWeight(kind.weight().max(600.)))
            .text_size(px(18.))
            .child(text)
            .into_any_element()
    }

    fn render_wide(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = ui::palette(cx).clone();
        let items = self.items();
        let categories = ui::categories(&items);
        let category = categories.get(self.category).copied().unwrap_or(WRITING);
        let searching = !self.query.trim().is_empty();
        let groups = if searching {
            ui::search(&items, &self.query)
        } else {
            Vec::new()
        };
        let heading = if searching {
            "見つけた設定"
        } else {
            category
        };
        let left = div()
            .flex_none()
            .w(px(208.))
            .h_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(12.))
            .bg(colors.base)
            .child(self.field(window, cx))
            .child(
                div()
                    .id("settings-categories")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(self.render_categories(
                        &categories,
                        (!searching).then_some(self.category),
                        false,
                        window,
                        cx,
                    )),
            );
        let deep = self.deep_item();
        let body = if let Some(item) = deep {
            self.render_deeper(item, window, cx)
        } else if searching {
            self.render_hits(&items, &groups, window, cx)
        } else {
            self.render_category_items(&items, category, window, cx)
        };
        let head = match deep {
            Some(item) => div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(self.deeper_back(true, window, cx))
                .child(self.heading(item.setting.name, cx))
                .into_any_element(),
            None => self.heading(heading, cx),
        };
        let right = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(20.))
                    .pt(px(14.))
                    .pb(px(6.))
                    .child(head)
                    .children(self.peek_button(window, cx))
                    .child(self.close_button(window, cx)),
            )
            .child(
                div()
                    .id(if deep.is_some() {
                        "settings-deep"
                    } else {
                        "settings-items"
                    })
                    .when(deep.is_some(), |this| this.track_scroll(&self.deep_scroll))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(20.))
                    .pb(px(16.))
                    .child(body),
            );
        let card = ui::settings_card(cx)
            // 中を押しても、幕の「外を押す」に届けない
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(left)
            .child(right);
        ui::settings_backdrop(cx)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    // 連打の続き（2回目以降の押し）と、開いた直後の押しは、外を押したことにしない
                    let early = event.click_count > 1
                        || this
                            .opened_at
                            .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(400));
                    if !early {
                        this.close(window, cx);
                    }
                }),
            )
            .child(card)
            .into_any_element()
    }

    fn render_narrow(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = ui::palette(cx).clone();
        let items = self.items();
        let categories = ui::categories(&items);
        let category = categories.get(self.category).copied().unwrap_or(WRITING);
        let searching = !self.query.trim().is_empty();
        let groups = if searching {
            ui::search(&items, &self.query)
        } else {
            Vec::new()
        };
        let deep = self.deep_item();
        let second = self.level == Level::Items && !searching;
        let bar = if let Some(item) = deep {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .h(px(52.))
                .child(self.deeper_back(false, window, cx))
                .child(self.heading(item.setting.name, cx))
                .child(self.close_button(window, cx))
        } else if second {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .h(px(52.))
                .child(
                    ui::quiet("settings-back", window, cx)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.level = Level::Categories;
                            cx.notify();
                        }))
                        .child(self.spot("settings:back"))
                        .child(Icon::Back.shown(colors.text, 16., cx)),
                )
                .child(self.heading(category, cx))
                .children(self.peek_button(window, cx))
                .child(self.close_button(window, cx))
        } else {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .pl(px(16.))
                .pr(px(12.))
                .h(px(52.))
                .child(self.heading("設定", cx))
                .child(self.close_button(window, cx))
        };
        let body: AnyElement = if let Some(item) = deep {
            div()
                .id("settings-deep")
                .track_scroll(&self.deep_scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(16.))
                .pb(px(16.))
                .child(self.render_deeper(item, window, cx))
                .into_any_element()
        } else if second {
            div()
                .id("settings-items")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(16.))
                .pb(px(16.))
                .child(self.render_category_items(&items, category, window, cx))
                .into_any_element()
        } else {
            let list = if searching {
                self.render_hits(&items, &groups, window, cx)
            } else {
                self.render_categories(&categories, None, true, window, cx)
            };
            div()
                .id("settings-first")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(16.))
                .pb(px(16.))
                .child(div().pb(px(10.)).child(self.field(window, cx)))
                .child(list)
                .into_any_element()
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .flex_col()
            .bg(colors.background)
            .text_color(colors.text)
            .font_family(ui::font(cx))
            .text_size(ui::TEXT)
            .child(bar)
            .child(body)
            .into_any_element()
    }

    // --- 試験 ---

    pub fn probe(&self, _cx: &App, set: &dyn Fn(&str, JsValue)) {
        set("settingsOpen", self.open.into());
        set("settingsPeek", (self.open && self.peek).into());
        let items = self.items();
        let categories = ui::categories(&items);
        set(
            "settingsCategory",
            categories.get(self.category).copied().into(),
        );
        set(
            "settingsLevel",
            if self.level == Level::Items {
                "items"
            } else {
                "categories"
            }
            .into(),
        );
        set(
            "settingsDepth",
            self.deep_item()
                .filter(|_| self.open)
                .map_or(JsValue::NULL, |item| item.setting.name.into()),
        );
        let scroll = Object::new();
        let offset = self.deep_scroll.offset();
        let max = self.deep_scroll.max_offset();
        let _ = Reflect::set(&scroll, &"top".into(), &f32::from(-offset.y).into());
        let _ = Reflect::set(&scroll, &"max".into(), &f32::from(max.y).into());
        set("settingsDeepScroll", scroll.into());
        set(
            "settingsSearchFocused",
            (self.open && self.search_focused.get()).into(),
        );
        set("settingsLicense", (self.open && self.license).into());
        set("settingsQuery", self.query.as_str().into());
        let searching = !self.query.trim().is_empty();
        set(
            "settingsHits",
            if searching {
                (ui::search(&items, &self.query)
                    .iter()
                    .map(|group| group.items.len())
                    .sum::<usize>() as f64)
                    .into()
            } else {
                JsValue::NULL
            },
        );
        let put = |item: &Object, key: &str, value: JsValue| {
            let _ = Reflect::set(item, &key.into(), &value);
        };
        let spots = Object::new();
        let add = |key: &str, at: Bounds<Pixels>| {
            let item = Object::new();
            put(&item, "x", f32::from(at.center().x).into());
            put(&item, "y", f32::from(at.center().y).into());
            put(&item, "w", f32::from(at.size.width).into());
            put(&item, "h", f32::from(at.size.height).into());
            put(&spots, key, item.into());
        };
        if self.open {
            for (key, cell) in self.spots.borrow().iter() {
                let at = cell.get();
                if at.size.width > px(0.) {
                    add(key, at);
                }
            }
            // 選択肢ごとの場所は、部品の幅を等分して出す
            let choices = ITEMS.iter().map(|row| (row.setting.id, (row.values)()));
            for (id, values) in choices {
                if values.is_empty() {
                    continue;
                }
                let cell = self.spots.borrow().get(&format!("settings:{id}")).cloned();
                if let Some(at) = cell
                    .map(|cell| cell.get())
                    .filter(|at| at.size.width > px(0.))
                {
                    let step = at.size.width / values.len() as f32;
                    for (index, value) in values.iter().enumerate() {
                        let part = Bounds::new(
                            gpui::point(at.origin.x + step * index as f32, at.origin.y),
                            gpui::size(step, at.size.height),
                        );
                        add(&format!("settings:{id}:{value}"), part);
                    }
                }
            }
        }
        set("settingsSpots", spots.into());
        let preview = Object::new();
        if let Some((vertical, size, lines)) = self.preview.get().filter(|_| self.open) {
            put(&preview, "vertical", vertical.into());
            put(&preview, "size", size.into());
            put(&preview, "lines", (lines as f64).into());
            set("settingsPreview", preview.into());
        } else {
            set("settingsPreview", JsValue::NULL);
        }
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        // 窓が出ている間は、焦点を窓の中に置く（Esc を受けるため）
        let search = gpui::Focusable::focus_handle(self.input.read(cx), cx);
        self.search_focused.set(search.is_focused(window));
        if std::mem::take(&mut self.focus_input) {
            window.focus(&search, cx);
        } else if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        // もう出ていない所を、試験が押さないようにする
        self.spots
            .borrow()
            .values()
            .for_each(|at| at.set(Bounds::default()));
        let body = if self.peek {
            self.render_strip(window, cx)
        } else if ui::is_narrow(window) {
            self.render_narrow(window, cx)
        } else {
            self.render_wide(window, cx)
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event, window, cx| this.on_key(event, window, cx)))
            .child(body)
            .into_any_element()
    }
}

/// 左の帯の下の「設定」。選んでいる印は付けず、押しても本文から焦点を取らない作りにはしない（焦点を窓へ移すため）。
pub fn rail_foot(
    rail: &ui::Rail,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let item = rail.item(2, "rail-settings", Icon::Settings, "設定", window, cx);
    vec![
        div()
            .id("rail-settings-item")
            .w_full()
            .relative()
            .on_click(open)
            .child(item)
            .child(measured(bounds))
            .into_any_element(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// キーの一覧の項目は、`SHOWN` の行と1つずつ対応する。
    #[test]
    fn key_items_follow_the_shown_table() {
        let keys: Vec<&Item> = ITEMS
            .iter()
            .filter(|row| row.setting.category == KEYS && row.setting.id.starts_with("key:"))
            .collect();
        assert_eq!(keys.len(), editor_view::SHOWN.len());
        for (row, (name, _)) in keys.iter().zip(editor_view::SHOWN) {
            assert_eq!(row.setting.name, *name);
        }
    }

    /// 本文の割り当てに無いキー（保存）は、Web 版の入口の割り当てにある。
    #[test]
    fn keys_outside_the_editor_are_bound_by_the_screen() {
        assert!(editor_view::ELSEWHERE.contains(&"Ctrl+S"));
        let bound = crate::screen::key_bindings();
        assert!(bound.iter().any(|binding| {
            matches!(binding.keystrokes(), [one] if one.key() == "s" && one.modifiers().control)
        }));
    }

    /// 項目の id は重ならない。
    #[test]
    fn item_ids_are_unique() {
        let mut ids: Vec<&str> = ITEMS.iter().map(|row| row.setting.id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len());
    }
}
