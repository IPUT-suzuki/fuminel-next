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
use ui::{Group, Icon, InputEvent, InputState, Kind, Part, Saved, Setting, typeset};
use wasm_bindgen::JsValue;

use crate::{
    settings::{self, SIZES, Settings},
    sheet::{self, Rename, Titled, measured},
    typefaces,
};

mod parts;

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
/// 分類「この端末の保存」。
const STORAGE: &str = "この端末の保存";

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
            id: "parts",
            category: "見た目",
            name: "部品ごとの見た目",
            about: "ボタンや本の背などを、ほかの見た目にできます。",
            words: &[
                "差し替え",
                "ボタン",
                "帯の項目",
                "切り替え",
                "一覧の行",
                "入力欄",
                "スイッチ",
                "色の見本",
                "札",
                "知らせ",
                "選んだ文の道具",
                "メニュー",
                "窓",
                "本",
                "背",
            ],
        },
        place: Place::Side,
        build: parts::parts_control,
        values: Vec::new,
        peek: false,
        opens: Some(parts::parts_face),
    },
    Item {
        setting: Setting {
            id: "saved",
            category: "見た目",
            name: "組み合わせ",
            about: "今の見た目に名前を付けて残し、あとで呼び出せます。",
            words: &["保存", "プリセット", "お気に入り"],
        },
        place: Place::Under,
        build: saved_control,
        values: Vec::new,
        peek: false,
        opens: None,
    },
    Item {
        setting: Setting {
            id: "usage",
            category: STORAGE,
            name: "使っている量",
            about: "",
            words: &["容量", "ストレージ", "空き", "作品の数"],
        },
        place: Place::Side,
        build: usage_control,
        values: Vec::new,
        peek: false,
        opens: None,
    },
    Item {
        setting: Setting {
            id: "persist",
            category: STORAGE,
            name: "消えないように頼む",
            about: "ブラウザに、保存した原稿を残すよう頼みます。",
            words: &["永続", "persist"],
        },
        place: Place::Under,
        build: keep_control,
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
    let colors = ui::window_palette(cx);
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
        .text_color(ui::window_palette(cx).muted)
        .child("›")
        .into_any_element()
}

/// 「使っている書体」の面。書体ごとに名前・使う所・著作権の行・ライセンス、いちばん下にライセンスの全文。
fn fonts_face(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    let colors = ui::window_palette(cx);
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

/// 組み合わせ。「名前を付けて残す」と、残した組み合わせの一覧。
fn saved_control(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    let c = ui::window_palette(cx);
    let now = settings::get(cx);
    let full = win.saved.len() >= ui::SAVED_MAX;
    let me = win.me.clone();
    let save = ui::outlined("settings-save", window, cx)
        .relative()
        .disabled(full)
        .on_click(move |_, window, cx| {
            me.update(cx, |this, cx| this.start_naming(None, window, cx))
                .ok();
        })
        .child(win.spot("settings:save"))
        .child("名前を付けて残す");
    let narrow = ui::is_narrow(window);
    let rows = win.saved.iter().enumerate().map(|(at, item)| {
        let same = item.kind == now.look && item.tuning == now.tuning;
        let (kind, tuning) = (item.kind, item.tuning);
        let dot = ui::apply(kind, &tuning, c.dark).palette.accent;
        let view = win.me.clone();
        // 描く前に `render` が、行の数だけ用意してある
        let handle = win.saved_handles.borrow()[at].clone().tab_stop(true);
        let more = sheet::more_button_in(
            SharedString::from(format!("settings-saved-more-{at}")),
            format!("settings:saved-more:{at}"),
            move |cx| {
                view.update(cx, |this, cx| {
                    this.saved_menu = Some(at);
                    cx.notify();
                })
                .ok();
            },
            &win.spots,
            narrow,
            c.muted,
            c.hover,
            cx,
        );
        div()
            .id(("settings-saved", at))
            .relative()
            .w_full()
            .min_h(px(40.))
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            // Tab で着き、Enter・Space で呼べる。マウスで押したときは焦点を移さない（#346）
            .track_focus(&handle)
            .focus_visible(move |style| style.bg(c.tint))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, _, cx| {
                settings::change(cx, |settings| {
                    settings.look = kind;
                    settings.tuning = tuning;
                });
            })
            .child(win.spot(format!("settings:saved:{at}")))
            .child(
                // 今と同じ組み合わせの印（字でなく丸で描く）
                div().flex_none().w(px(14.)).flex().items_center().child(
                    div()
                        .size(px(8.))
                        .rounded_full()
                        .when(same, |this| this.bg(c.accent)),
                ),
            )
            .child(div().flex_1().min_w_0().truncate().child(item.name.clone()))
            .child(div().flex_none().size(px(10.)).rounded_full().bg(dot))
            .child(
                div()
                    .flex_none()
                    .text_size(ui::SMALL)
                    .text_color(c.muted)
                    .child(kind.name()),
            )
            .child(more)
    });
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().pb(px(6.)).child(save))
        .when(full, |this| {
            this.child(
                div()
                    .pb(px(6.))
                    .text_size(ui::SMALL)
                    .text_color(c.muted)
                    .child("20個まで残せます。使わないものを消してください。"),
            )
        })
        .children(rows)
        .into_any_element()
}

/// 「使っている量」：量の字と、その下に作品の数。
fn usage_control(win: &SettingsWindow, _: &Window, cx: &App) -> AnyElement {
    let c = ui::window_palette(cx);
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_end()
        .child(win.usage_text())
        .children(
            win.works_text()
                .map(|works| div().text_size(ui::SMALL).text_color(c.muted).child(works)),
        )
        .into_any_element()
}

/// 「消えないように頼む」：状態の字と、頼んでいなければ「頼む」ボタン。
fn keep_control(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    let c = ui::window_palette(cx);
    let me = win.me.clone();
    let ask = (win.kept == Read::Known(false)).then(|| {
        ui::outlined("settings-keep", window, cx)
            .relative()
            .on_click(move |_, _, cx| {
                // Firefox は、押した指の続きで頼まないと、許可の窓を出さない。その場で頼み、答えを待つ
                let answer = platform_web::ask_keep();
                me.update(cx, |this, cx| this.wait_keep(answer, cx)).ok();
            })
            .child(win.spot("settings:keep"))
            .child("頼む")
    });
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(8.))
        .child(win.kept_text())
        .children(ask)
        .when(win.refused, |this| {
            this.child(
                div()
                    .text_size(ui::SMALL)
                    .text_color(c.muted)
                    .child("空きが足りないとき、ブラウザが消すことがあります。"),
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
            .text_color(ui::window_palette(cx).muted)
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
                    .text_color(ui::window_palette(cx).muted)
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

/// ブラウザから読んだ答え。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Read<T> {
    /// 読んでいる
    Reading,
    Known(T),
    /// 読めないブラウザ
    Unknown,
}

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
    /// 焦点が着いている、残した組み合わせの行の番号（試験が読む）
    saved_focus: Cell<Option<usize>>,
    /// 残した組み合わせの行ごとの焦点（Tab で着く）
    saved_handles: RefCell<Vec<FocusHandle>>,
    /// 一段深い面「部品ごとの見た目」で、札を開いている部品の番号
    parts_open: Option<usize>,
    /// 部品の見本の「入力欄」。見本は押せない
    sample: Entity<InputState>,
    /// 名前を付けて残した組み合わせ
    saved: Vec<Saved>,
    /// 名前を付ける・変える窓（と、欄の変わりを見張るもの）
    naming: Option<(Rename<Option<usize>>, Subscription)>,
    /// 組み合わせの「…」の面を開いている行
    saved_menu: Option<usize>,
    /// 消す前の確かめを出している行
    confirm: Option<usize>,
    /// 使っている量と、頼んであるか。分類を開いたときに読む
    usage: Read<u64>,
    kept: Read<bool>,
    /// 「頼む」を断られた
    refused: bool,
    /// 本棚の作品の数（ゴミ箱を除く）。窓を開いたときに知らされる
    works: Option<usize>,
    /// 読み直しの番号。古い答えは捨てる
    reads: u32,
    /// 名前の欄を作った次の絵では、焦点を窓へ戻さない（欄は前の絵の木に無いので、外れたと見ない）
    fresh_focus: Cell<bool>,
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
                    // 探す結果に「使っている量」が出るので、まだ読んでいなければ読む
                    if !this.query.trim().is_empty() && this.reads == 0 {
                        this.refresh_storage(cx);
                    }
                    cx.notify();
                }
            }
        });
        let observed = cx.observe_global::<Settings>(|_, cx| cx.notify());
        let sample = cx.new(|cx| InputState::new(window, cx));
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
            saved_focus: Cell::new(None),
            saved_handles: RefCell::new(Vec::new()),
            parts_open: None,
            sample,
            saved: Vec::new(),
            naming: None,
            saved_menu: None,
            confirm: None,
            usage: Read::Reading,
            kept: Read::Reading,
            refused: false,
            works: None,
            reads: 0,
            fresh_focus: Cell::new(false),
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
        // 探す欄は窓の中にあるので、先に見る。窓の中の部品（札やボタン）に焦点があるときは「settings」
        vec![
            (
                "search",
                gpui::Focusable::focus_handle(self.input.read(cx), cx),
            ),
            ("settings", self.focus.clone()),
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
            self.parts_open = None;
            self.saved = settings::load_saved();
            // 前に選んだ分類が「この端末の保存」なら、開いたときに読む
            let items = self.items();
            if ui::categories(&items).get(self.category) == Some(&STORAGE) {
                self.refresh_storage(cx);
            }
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
        self.parts_open = None;
        self.naming = None;
        self.saved_menu = None;
        self.confirm = None;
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

    /// 本棚の作品の数（ゴミ箱を除く）を知らせる。窓を開く前に呼ぶ。
    pub fn set_works(&mut self, works: Option<usize>) {
        self.works = works;
    }

    /// 使っている量と、頼んであるかを読み直す。分類を開いたときと、開くときに呼ぶ。回し続けない。
    fn refresh_storage(&mut self, cx: &mut Context<Self>) {
        self.usage = Read::Reading;
        self.kept = Read::Reading;
        self.refused = false;
        self.reads = self.reads.wrapping_add(1);
        let id = self.reads;
        cx.spawn(async move |this, cx| {
            let usage = platform_web::usage().await;
            let kept = platform_web::is_kept().await;
            let _ = this.update(cx, |this, cx| {
                if this.reads == id {
                    this.usage = usage.map_or(Read::Unknown, Read::Known);
                    this.kept = kept.map_or(Read::Unknown, Read::Known);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// 「頼む」の答えを待ち、頼んだあとの状態を1度だけ読む。
    fn wait_keep(
        &mut self,
        answer: impl std::future::Future<Output = Option<bool>> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.reads = self.reads.wrapping_add(1);
        let id = self.reads;
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let kept = platform_web::is_kept().await;
            let _ = this.update(cx, |this, cx| {
                if this.reads != id {
                    return;
                }
                match answer {
                    Some(given) => {
                        this.refused = !given;
                        this.kept = Read::Known(kept.unwrap_or(given));
                    }
                    None => this.kept = Read::Unknown,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn usage_text(&self) -> String {
        match self.usage {
            Read::Reading => "調べています".to_owned(),
            Read::Known(bytes) => ui::used_text(bytes),
            Read::Unknown => "分かりません".to_owned(),
        }
    }

    fn works_text(&self) -> Option<String> {
        self.works.map(|works| format!("{works}作品"))
    }

    fn kept_text(&self) -> &'static str {
        match self.kept {
            Read::Reading => "調べています",
            Read::Known(true) => "頼んであります",
            Read::Known(false) if self.refused => "ブラウザが断りました",
            Read::Known(false) => "頼んでいません",
            Read::Unknown => "分かりません",
        }
    }

    /// 組み合わせの名前を付ける窓（`at` が無ければ新しく、あればその行の名前を変える）を開く。
    fn start_naming(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if at.is_none() && self.saved.len() >= ui::SAVED_MAX {
            return;
        }
        let before = match at.and_then(|at| self.saved.get(at)) {
            Some(item) => item.name.clone(),
            None => format!("{}の組み合わせ", settings::get(cx).look.name()),
        };
        let rename = Rename::open(
            at,
            before,
            "組み合わせの名前",
            window,
            cx,
            |this: &mut Self, cx| this.finish_naming(cx),
        );
        // 初めの字は全部を選んでおく。打てば置き換わる
        rename
            .input
            .update(cx, |input, cx| input.select_all(window, cx));
        let watch = cx.observe(&rename.input, |_, _, cx| cx.notify());
        self.saved_menu = None;
        self.naming = Some((rename, watch));
        self.fresh_focus.set(true);
        cx.notify();
    }

    /// 名前を決める。付けられない名前（空・同じ名前・20個）は、何もしない。
    fn finish_naming(&mut self, cx: &mut Context<Self>) {
        let Some((rename, _)) = &self.naming else {
            return;
        };
        let (name, key) = (ui::clean_name(&rename.value(cx)), rename.key);
        if ui::check_name(&self.saved, &name, key) != ui::Naming::Fine {
            return;
        }
        match key {
            None => {
                let now = settings::get(cx);
                self.saved.push(Saved {
                    name,
                    kind: now.look,
                    tuning: now.tuning,
                });
            }
            Some(at) => {
                if let Some(item) = self.saved.get_mut(at) {
                    item.name = name;
                }
            }
        }
        settings::store_saved(&self.saved);
        self.naming = None;
        cx.notify();
    }

    /// 重ねて出す窓：名前を付ける窓、「…」の面、消す前の確かめ。
    fn render_layers(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut layers = Vec::new();
        if let Some(at) = self.saved_menu.filter(|at| *at < self.saved.len()) {
            layers.push(self.render_saved_menu(at, window, cx));
        }
        if let Some((rename, _)) = &self.naming {
            layers.push(self.render_naming(rename, window, cx));
        }
        if let Some(at) = self.confirm.filter(|at| *at < self.saved.len()) {
            layers.push(self.render_confirm(at, window, cx));
        }
        layers
    }

    fn render_naming(
        &self,
        rename: &Rename<Option<usize>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let check = ui::check_name(&self.saved, &rename.value(cx), rename.key);
        let close = |this: &mut Self, cx: &mut Context<Self>| {
            this.naming = None;
            cx.notify();
        };
        let cancel: Rc<dyn Fn(&mut App)> = Rc::new(sheet::act(cx, close));
        let ok = sheet::act(cx, |this: &mut Self, cx| this.finish_naming(cx));
        let titled = if rename.key.is_some() {
            Titled {
                title: "組み合わせの名前を変える",
                ok: "変える",
                enabled: check == ui::Naming::Fine,
            }
        } else {
            Titled {
                title: "組み合わせの名前",
                ok: "残す",
                enabled: check == ui::Naming::Fine,
            }
        };
        let note = (check == ui::Naming::Taken).then_some("同じ名前があります");
        let card = sheet::rename_card_with(
            titled,
            &rename.input,
            cancel.clone(),
            ok,
            &self.spots,
            note,
            window,
            cx,
        );
        sheet::sheet("settings-naming", card, move |cx| cancel(cx), cx)
    }

    fn render_saved_menu(&self, at: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let close = |this: &mut Self, cx: &mut Context<Self>| {
            this.saved_menu = None;
            cx.notify();
        };
        let head = sheet::head(
            self.saved[at].name.clone(),
            "saved-menu-close",
            sheet::act(cx, close),
            &self.spots,
            window,
            cx,
        );
        let rename = ui::menu_item("名前を変える", "", false, true, window, cx)
            .relative()
            .child(self.spot("settings:saved-rename"))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.start_naming(Some(at), window, cx);
            }))
            .into_any_element();
        let erase = ui::menu_item("消す", "", false, true, window, cx)
            .relative()
            .child(self.spot("settings:saved-delete"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.saved_menu = None;
                this.confirm = Some(at);
                cx.notify();
            }))
            .into_any_element();
        let card = sheet::menu_card(head, vec![rename, erase], cx);
        sheet::sheet("saved-menu", card, sheet::act(cx, close), cx)
    }

    /// 消す前の確かめ。「今の見た目は変わりません」を添える。
    fn render_confirm(&self, at: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let cancel = ui::outlined("saved-delete-cancel", window, cx)
            .relative()
            .on_click(cx.listener(|this, _, _, cx| {
                this.confirm = None;
                cx.notify();
            }))
            .child(self.spot("settings:saved-delete-cancel"))
            .child("やめる")
            .into_any_element();
        let erase = ui::danger("saved-delete-ok", window, cx)
            .relative()
            .on_click(cx.listener(move |this, _, _, cx| {
                if at < this.saved.len() {
                    this.saved.remove(at);
                    settings::store_saved(&this.saved);
                }
                this.confirm = None;
                cx.notify();
            }))
            .child(self.spot("settings:saved-delete-ok"))
            .child("消す")
            .into_any_element();
        ui::dialog(
            "組み合わせを消しますか",
            self.confirm_text(at),
            None,
            vec![cancel, erase],
            cx,
        )
        .into_any_element()
    }

    fn confirm_text(&self, at: usize) -> String {
        let name = self.saved.get(at).map_or("", |item| item.name.as_str());
        format!("「{name}」を消しますか。今の見た目は変わりません。")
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
        if event.keystroke.key != "escape" {
            return;
        }
        // いちばん上の窓だけを閉じる。変換している間の Esc は、変換を取りやめるだけ
        if self.confirm.is_some() {
            self.confirm = None;
        } else if let Some((rename, _)) = &self.naming {
            if rename.composing(cx) {
                return;
            }
            self.naming = None;
        } else if self.saved_menu.is_some() {
            self.saved_menu = None;
        } else if self.input.read(cx).is_composing() {
            return;
        } else if self.peek {
            // たたんでいる間の Esc は、元の窓に戻るだけ
            self.unfold(window, cx);
        } else {
            self.close(window, cx);
        }
        cx.notify();
        cx.stop_propagation();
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
                .text_color(ui::window_palette(cx).muted)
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
        let colors = ui::window_palette(cx).clone();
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
        let muted = ui::window_palette(cx).muted;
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
                if name == STORAGE {
                    this.refresh_storage(cx);
                }
                cx.notify();
            }))
            .child(self.spot(format!("settings:cat:{name}")));
            column = column.child(row);
        }
        column.into_any_element()
    }

    fn close_button(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = ui::window_palette(cx).clone();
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
        let colors = ui::window_palette(cx).clone();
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
        let colors = ui::window_palette(cx).clone();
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

    /// 部品ごとの見た目・組み合わせ・この端末の保存の、試験が読む状態。
    fn probe_made(&self, cx: &App, set: &dyn Fn(&str, JsValue)) {
        let put = |item: &Object, key: &str, value: JsValue| {
            let _ = Reflect::set(item, &key.into(), &value);
        };
        set("settingsParts", parts::probe_parts(cx));
        let kinds = js_sys::Array::new();
        for part in Part::ALL {
            kinds.push(&ui::skin(part, cx).kind.id().into());
        }
        set("partKinds", kinds.into());
        let names = js_sys::Array::new();
        for item in &self.saved {
            names.push(&item.name.as_str().into());
        }
        set("settingsSaved", names.into());
        let now = settings::get(cx);
        let mark = self
            .saved
            .iter()
            .position(|item| item.kind == now.look && item.tuning == now.tuning);
        set(
            "settingsSavedMark",
            mark.map_or(JsValue::NULL, |at| (at as f64).into()),
        );
        set(
            "settingsSavedFocus",
            self.saved_focus
                .get()
                .map_or(JsValue::NULL, |at| (at as f64).into()),
        );
        let full = self.saved.len() >= ui::SAVED_MAX;
        set("settingsSaveFull", full.into());
        set(
            "settingsSaveNote",
            full.then_some("20個まで残せます。使わないものを消してください。")
                .into(),
        );
        match self.naming.as_ref().filter(|_| self.open) {
            Some((rename, _)) => {
                let item = Object::new();
                let check = ui::check_name(&self.saved, &rename.value(cx), rename.key);
                put(&item, "value", rename.value(cx).into());
                put(&item, "ok", (check == ui::Naming::Fine).into());
                let note = (check == ui::Naming::Taken).then_some("同じ名前があります");
                put(&item, "note", note.into());
                set("settingsNaming", item.into());
            }
            None => set("settingsNaming", JsValue::NULL),
        }
        let confirm = self
            .confirm
            .filter(|at| self.open && *at < self.saved.len())
            .map(|at| self.confirm_text(at));
        set("settingsConfirm", confirm.into());
        if self.open {
            let item = Object::new();
            put(&item, "usage", self.usage_text().into());
            put(&item, "works", self.works_text().into());
            put(&item, "kept", self.kept_text().into());
            let note = self
                .refused
                .then_some("空きが足りないとき、ブラウザが消すことがあります。");
            put(&item, "note", note.into());
            set("settingsStorage", item.into());
        } else {
            set("settingsStorage", JsValue::NULL);
        }
    }

    pub fn probe(&self, cx: &App, set: &dyn Fn(&str, JsValue)) {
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
        self.probe_made(cx, set);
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
        {
            let mut handles = self.saved_handles.borrow_mut();
            while handles.len() < self.saved.len() {
                handles.push(cx.focus_handle());
            }
            self.saved_focus
                .set(handles.iter().position(|handle| handle.is_focused(window)));
        }
        // 毎回の描画で下ろす。残すと、次に焦点が外れたときに窓へ戻せず、Esc で閉じられなくなる
        let fresh_focus = self.fresh_focus.take();
        if std::mem::take(&mut self.focus_input) {
            window.focus(&search, cx);
        } else if !self.focus.contains_focused(window, cx) && !fresh_focus {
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
        let layers = self.render_layers(window, cx);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event, window, cx| this.on_key(event, window, cx)))
            .child(body)
            .children(layers)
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
