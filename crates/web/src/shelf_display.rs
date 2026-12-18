//! 本棚の「表示」の窓（#412）。表示の形・表紙の大きさ・出す情報を選ぶ。
//!
//! パソコンは右から出る窓、スマホは下から出る窓。選んだものは `settings::change` で端末に残し、
//! 窓を開いたまま、後ろの本棚にすぐ出る（本棚は設定の変化を見て描き直す）。
//! 窓の後ろの幕は、押しを受け止めて窓を閉じる。後ろの本には届かない。

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use js_sys::Object;
use ui::{Density, Icon};
use wasm_bindgen::JsValue;

use crate::{
    settings::{self, ShelfForm},
    shelf_view::ShelfView,
};

/// 窓の幅（パソコン）。
const WIDTH: f32 = 360.;

/// 形の見本の絵の大きさ。
const PICTURE: (f32, f32) = (72., 54.);

/// 窓に出す形。形を足す issue（#394〜#397）が、ここに1つずつ足す。
const FORMS: [(ShelfForm, &str); 2] = [(ShelfForm::Cover, "表紙"), (ShelfForm::Spine, "背表紙")];

impl ShelfView {
    /// 窓を開く。
    pub(crate) fn open_display(&mut self, cx: &mut Context<Self>) {
        self.ops.display = true;
        cx.notify();
    }

    fn close_display(&mut self, cx: &mut Context<Self>) {
        self.ops.display = false;
        cx.notify();
    }

    /// 上の帯・探す欄の隣に置く「表示」のボタン。
    pub(crate) fn render_display_button(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = ui::palette(cx).clone();
        let narrow = ui::is_narrow(window);
        ui::quiet("display-open", window, cx)
            .on_click(cx.listener(|view, _, _, cx| view.open_display(cx)))
            .child(self.ops.spot("display-open"))
            .when(!narrow, |this| {
                this.child(Icon::Shelf.shown(colors.text, 16., cx))
            })
            .child("表示")
            .into_any_element()
    }

    /// 窓。開いていなければ `None`。
    pub(crate) fn render_display(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.ops.display {
            return None;
        }
        let colors = ui::palette(cx).clone();
        let narrow = ui::is_narrow(window);
        let now = settings::get(cx);
        let form = now.shelf_form();

        let close = ui::button("display-close", window, cx)
            .on_click(cx.listener(|view, _, _, cx| view.close_display(cx)))
            .child(self.ops.spot("display-close"))
            .child("閉じる");
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .text_size(ui::TITLE)
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("表示"),
            )
            .child(close);

        let label = |text: &'static str| {
            div()
                .mt(px(14.))
                .mb(px(6.))
                .text_size(ui::SMALL)
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(colors.muted)
                .child(text)
        };

        let forms = div()
            .flex()
            .flex_wrap()
            .gap(px(10.))
            .children(FORMS.map(|(one, name)| self.form_tile(one, name, one == form, cx)));

        let mut card = ui::menu(cx)
            .flex()
            .flex_col()
            .child(head)
            .child(label("表示の形"))
            .child(forms);
        // 表紙の格子だけが、大きさと出す情報で変わる。動かない項目は出さない
        if form == ShelfForm::Cover {
            let choices = Density::ALL.map(|density| (density, density.name()));
            let size = ui::segments(
                "display-size",
                &choices,
                now.shelf_size,
                |density, _, cx| settings::change(cx, |settings| settings.shelf_size = density),
                window,
                cx,
            );
            // 3つの区切りは同じ幅。押す所は、全体の場所から数える
            let sizes = div()
                .relative()
                .child(size)
                .child(self.ops.spot("display-size"));
            let info = now.shelf_info;
            let rows = [
                ("count", "字数", info.count),
                ("date", "最後に書いた日", info.date),
                ("excerpt", "文の続き", info.excerpt),
            ]
            .map(|(key, name, on)| self.info_row(key, name, on, window, cx));
            card = card
                .child(label("大きさ"))
                .child(sizes)
                .child(label("出す情報"))
                .children(rows);
        }

        let card = if narrow {
            card.w_full()
                .rounded_t(px(20.))
                .rounded_b(px(0.))
                .pb(px(24.))
        } else {
            card.w(px(WIDTH)).h_full().rounded(px(0.))
        };
        // 窓の上の押しは、後ろに通さない
        let card = card
            .relative()
            .child(self.ops.spot("display-card"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        Some(
            div()
                .id("display-sheet")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .when(narrow, |this| this.items_end().bg(colors.shade))
                .when(!narrow, |this| this.justify_end())
                .block_mouse_except_scroll()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _, _, cx| view.close_display(cx)),
                )
                .child(card)
                .into_any_element(),
        )
    }

    /// 形の見本の1つ。小さな図と名前。
    fn form_tile(
        &self,
        form: ShelfForm,
        name: &'static str,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = ui::palette(cx).clone();
        let rect = || div().flex_1().bg(colors.line).rounded(px(1.));
        let picture = match form {
            // 表紙：3列×2段
            ShelfForm::Cover => {
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .children((0..2).map(|_| {
                        div()
                            .flex_1()
                            .flex()
                            .gap(px(3.))
                            .children((0..3).map(|_| rect()))
                    }))
            }
            // 背表紙：縦長の背を横に並べる
            ShelfForm::Spine => {
                div()
                    .size_full()
                    .flex()
                    .gap(px(2.))
                    .children([6., 9., 5., 8., 6., 9.].map(|w| {
                        div()
                            .w(px(w))
                            .h_full()
                            .flex_none()
                            .bg(colors.line)
                            .rounded(px(1.))
                    }))
            }
        };
        let frame = div()
            .w(px(PICTURE.0))
            .h(px(PICTURE.1))
            .p(px(5.))
            .rounded(px(6.))
            .bg(colors.background)
            .border(px(if selected { 2. } else { 1. }))
            .border_color(if selected { colors.accent } else { colors.line })
            .child(picture);
        div()
            .id(format!("display-form-{}", form.id()))
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .text_size(ui::SMALL)
            .font_weight(gpui::FontWeight::BOLD)
            .on_click(move |_, _, cx| {
                settings::change(cx, |settings| settings.shelf = Some(form));
            })
            .child(frame)
            .child(name)
            .child(self.ops.spot(format!("display-form:{}", form.id())))
            .into_any_element()
    }

    /// 出す情報の1行。名前と、入り切りのスイッチ。
    fn info_row(
        &self,
        key: &'static str,
        name: &'static str,
        on: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id: &'static str = match key {
            "count" => "display-info-count",
            "date" => "display-info-date",
            _ => "display-info-excerpt",
        };
        let toggle = ui::switch(id, on, window, cx);
        let toggle = toggle.on_click(move |_, _, cx| {
            settings::change(cx, |settings| {
                let info = &mut settings.shelf_info;
                match key {
                    "count" => info.count = !info.count,
                    "date" => info.date = !info.date,
                    _ => info.excerpt = !info.excerpt,
                }
            });
        });
        div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .py(px(5.))
            .child(name)
            .child(
                div()
                    .relative()
                    .child(toggle)
                    .child(self.ops.spot(format!("display-info:{key}"))),
            )
            .into_any_element()
    }

    /// 試験のための状態：窓、並べ方が使っている大きさと出す情報、列の数。押す所は `spots`（`probe_ops`）に出る。
    pub(crate) fn probe_display(&self, set: &dyn Fn(&str, JsValue)) {
        let item = Object::new();
        let put = |key: &str, value: JsValue| {
            let _ = js_sys::Reflect::set(&item, &key.into(), &value);
        };
        put("open", self.ops.display.into());
        if let Some(plan) = &self.plan {
            put("size", plan.key.size.id().into());
            put("count", plan.key.info.count.into());
            put("date", plan.key.info.date.into());
            put("excerpt", plan.key.info.excerpt.into());
            put("cols", (plan.grid.cols as f64).into());
            put("gap", f64::from(plan.grid.gap).into());
            put("coverWidth", f64::from(plan.grid.width).into());
        }
        set("display", item.into());
    }
}
