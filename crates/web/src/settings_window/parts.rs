//! 「部品ごとの見た目」の一段深い面。13の部品を、名前・小さな見本・今の見た目の名前で並べる。
//! 行を押すと「全体と同じ」と5つの見た目の札が開き、選ぶとすぐ見本と画面が替わる。

use super::*;

/// 札の押す所の id。見た目ごと。
const TILE_IDS: [&str; 5] = [
    "part-look-machine",
    "part-look-morph",
    "part-look-cursor",
    "part-look-margin",
    "part-look-dot",
];

/// 項目の右：差し替えが無ければ「›」、あれば「<数>個を差し替え ›」。
pub(super) fn parts_control(_: &SettingsWindow, _: &Window, cx: &App) -> AnyElement {
    let count = settings::get(cx).tuning.parts.iter().flatten().count();
    let text = if count == 0 {
        "›".to_owned()
    } else {
        format!("{count}個を差し替え ›")
    };
    div()
        .w_full()
        .flex()
        .justify_end()
        .text_color(ui::window_palette(cx).muted)
        .child(text)
        .into_any_element()
}

/// 部品の小さな見本。本物の部品を、そのまま小さく描く。部品は自分の見た目で描くので、差し替えた見た目で出る。
/// 押しても何も起きない（覆いが押しを受けて、行の開け閉めになる）。
fn part_sample(
    at: usize,
    part: Part,
    win: &SettingsWindow,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let sample: AnyElement = match part {
        Part::Button => ui::button("sample-button", window, cx)
            .focusable(false)
            .child("押す")
            .into_any_element(),
        Part::Rail => {
            let rail = ui::rail("sample-rail", Some(0), cx);
            let item = rail.item(0, "sample-rail-item", Icon::Shelf, "本棚", window, cx);
            rail.view(vec![item], window, cx)
                .h_auto()
                .into_any_element()
        }
        Part::Segments => ui::segments(
            "sample-segments",
            &[(0u8, "あ"), (1, "い")],
            0u8,
            |_, _, _| {},
            window,
            cx,
        )
        .into_any_element(),
        Part::Row => {
            // 行の見た目の色で描く（窓の色ではなく）。差し替えると、地・字・線・薄い字が替わる
            let c = ui::skin(Part::Row, cx).c;
            ui::item_row_in(
                "一覧の行",
                "保存済み",
                div().into_any_element(),
                false,
                c,
                cx,
            )
            .w(px(180.))
            .py(px(4.))
            .px(px(8.))
            .bg(c.lift)
            .text_color(c.text)
            .into_any_element()
        }
        Part::Field => ui::field(&win.sample, window, cx)
            .w(px(160.))
            .into_any_element(),
        Part::Switch => ui::switch("sample-switch", true, window, cx)
            .focusable(false)
            .into_any_element(),
        Part::Swatch => {
            let color = settings::get(cx).tuning.accent.unwrap_or(ui::ACCENTS[0].0);
            ui::swatch("sample-swatch", ui::hex(color), true, window, cx)
                .focusable(false)
                .into_any_element()
        }
        Part::Status => {
            ui::status("sample-status", "保存済み", ui::State::Idle, cx).into_any_element()
        }
        Part::Notice => ui::notice("短い知らせです", cx).into_any_element(),
        Part::Tools => ui::tools(cx)
            .child(ui::tools_button("sample-tools", "コピー", window, cx).focusable(false))
            .into_any_element(),
        Part::Menu => ui::menu(cx)
            .w(px(150.))
            .flex()
            .flex_col()
            // 見本は1項目だけ。2つ目を置くと、見本の高さで切れた欠片が下にはみ出す（#512）
            .child(ui::menu_item("開く", "", true, true, window, cx))
            .into_any_element(),
        Part::Dialog => ui::window_sample(cx).into_any_element(),
        Part::Book => {
            let kind = ui::skin(Part::Book, cx).kind;
            let (fitted, width) = ui::spine_fit("題名", Some(1200), kind, ui::is_narrow(window));
            let spec = ui::Spine {
                name: "sample".to_owned(),
                title: fitted,
                untitled: false,
                width,
                count: ui::count_label(Some(1200)),
                date: None,
                marks: ui::Marks::default(),
            };
            ui::spine("sample-spine", spec, window, cx)
                .focusable(false)
                .into_any_element()
        }
    };
    div()
        .relative()
        .flex_none()
        .max_w(px(200.))
        .max_h(px(56.))
        .overflow_hidden()
        .child(sample)
        // 見本は押しても動かない。覆いが押しを受けて、行の開け閉めにする
        .child(
            div()
                .id(("settings-part-cover", at))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .block_mouse_except_scroll()
                .on_click(toggle_part(win.me.clone(), at)),
        )
        .into_any_element()
}

/// 部品の行を押したときの動き。開いていれば閉じ、ほかの行が開いていれば、それを閉じて開く。
fn toggle_part(
    me: WeakEntity<SettingsWindow>,
    at: usize,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, _, cx| {
        me.update(cx, |this, cx| {
            this.parts_open = if this.parts_open == Some(at) {
                None
            } else {
                Some(at)
            };
            cx.notify();
        })
        .ok();
    }
}

/// 今の見た目の名前。差し替えが無ければ「全体と同じ」。
fn own_name(own: Option<Kind>) -> &'static str {
    own.map_or("全体と同じ", Kind::name)
}

/// 開いた行の下の札。「全体と同じ」と5つの見た目。
fn part_tiles(at: usize, window: &Window, cx: &App, win: &SettingsWindow) -> AnyElement {
    let own = settings::get(cx).tuning.parts[at];
    let tile = |label: &'static str, id: &'static str, choice: Option<Kind>, key: String| {
        let button = if own == choice {
            ui::filled(id, window, cx)
        } else {
            ui::outlined(id, window, cx)
        };
        button
            .relative()
            // 押しても焦点を移さない（#346）。焦点を受ける部品のままで、Tab で着き、Enter・Space で選べる
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, _, cx| {
                settings::change(cx, |settings| settings.tuning.parts[at] = choice);
            })
            .child(win.spot(key))
            .child(label)
    };
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .pb(px(12.))
        .child(tile(
            "全体と同じ",
            "part-look-same",
            None,
            format!("settings:part:{at}:same"),
        ))
        .children(Kind::ALL.into_iter().zip(TILE_IDS).map(|(kind, id)| {
            tile(
                kind.name(),
                id,
                Some(kind),
                format!("settings:part:{at}:{}", kind.id()),
            )
        }))
        .into_any_element()
}

/// 「部品ごとの見た目」の面。差し替えがあれば、上に「全部を全体と同じに戻す」。
pub(super) fn parts_face(win: &SettingsWindow, window: &Window, cx: &App) -> AnyElement {
    let colors = ui::window_palette(cx);
    let now = settings::get(cx).tuning;
    let changed = now.parts.iter().any(Option::is_some);
    let reset = changed.then(|| {
        let me = win.me.clone();
        div().w_full().py(px(10.)).child(
            ui::outlined("settings-parts-reset", window, cx)
                .relative()
                .on_click(move |_, _, cx| {
                    me.update(cx, |this, cx| {
                        this.parts_open = None;
                        cx.notify();
                    })
                    .ok();
                    settings::change(cx, |settings| settings.tuning.parts = [None; 13]);
                })
                .child(win.spot("settings:parts-reset"))
                .child("全部を全体と同じに戻す"),
        )
    });
    let rows = Part::ALL.into_iter().enumerate().map(|(at, part)| {
        let open = win.parts_open == Some(at);
        let row = div()
            .id(SharedString::from(format!("settings-part-{at}")))
            .relative()
            .w_full()
            .min_h(px(52.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(12.))
            .cursor_pointer()
            .on_click(toggle_part(win.me.clone(), at))
            .child(win.spot(format!("settings:part:{at}")))
            .child(
                div()
                    .flex_none()
                    // 「選んだ文の道具」が折れない幅。狭い画面では、見本の幅を取るため詰める
                    .w(px(if ui::is_narrow(window) { 96. } else { 124. }))
                    .child(part.name()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_center()
                    .child(part_sample(at, part, win, window, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(colors.muted)
                    .text_size(ui::SMALL)
                    .child(own_name(now.parts[at])),
            );
        div()
            .w_full()
            .border_b_1()
            .border_color(colors.line)
            .child(row)
            .when(open, |this| this.child(part_tiles(at, window, cx, win)))
    });
    div()
        .w_full()
        .flex()
        .flex_col()
        .children(reset)
        .children(rows)
        .into_any_element()
}

/// `settingsParts`：部品ごとの、差し替えた見た目と、見本が使っている見た目。
pub(super) fn probe_parts(cx: &App) -> JsValue {
    let tuning = settings::get(cx).tuning;
    let list = js_sys::Array::new();
    for (at, part) in Part::ALL.into_iter().enumerate() {
        let item = Object::new();
        let own = tuning.parts[at].map_or(JsValue::NULL, |kind| kind.id().into());
        let _ = Reflect::set(&item, &"id".into(), &part.id().into());
        let _ = Reflect::set(&item, &"own".into(), &own);
        let skin = ui::skin(part, cx);
        let _ = Reflect::set(&item, &"sample".into(), &skin.kind.id().into());
        // 見本の色。見た目の名前だけでなく、色が見本に届いているかを試験が見る
        let hex = |color: gpui::Hsla| {
            let gpui::Rgba { r, g, b, .. } = gpui::Rgba::from(color);
            let byte = |v: f32| (v * 255.0).round() as u32;
            format!("{:06x}", (byte(r) << 16) | (byte(g) << 8) | byte(b))
        };
        let _ = Reflect::set(&item, &"ground".into(), &hex(skin.c.lift).into());
        let _ = Reflect::set(&item, &"ink".into(), &hex(skin.c.text).into());
        let _ = Reflect::set(&item, &"line".into(), &hex(skin.c.line).into());
        list.push(&item);
    }
    list.into()
}
