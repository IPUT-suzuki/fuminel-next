//! 窓の部品。本棚の作品の操作（#342）と、目次の行の操作（#406）が共通で使う。
//!
//! 幕、見出しと「閉じる」、題名を変える窓、押す所の場所（試験の `probe` が読む）、Esc と焦点の扱い。
//! 窓を出す側の型には依らない。閉じる・決めるの動きは、`Fn(&mut App)` で受ける（`act` で作る）。

use std::{cell::Cell, cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Div, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px, relative,
};
use ui::{InputEvent, InputState};

/// 押す所の場所。試験の `probe` が読む。
pub type Spots = Rc<RefCell<HashMap<String, Rc<Cell<Bounds<Pixels>>>>>>;

/// 描いた場所を `cell` に書く、見えない要素。
pub(crate) fn measured(cell: Rc<Cell<Bounds<Pixels>>>) -> AnyElement {
    gpui::canvas(move |at, _, _| cell.set(at), |_, (), _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
}

/// `key` の場所を書く見えない要素。
pub fn spot(spots: &Spots, key: impl Into<String>) -> AnyElement {
    measured(cell(spots, key))
}

/// `key` の場所の入れ物。
pub fn cell(spots: &Spots, key: impl Into<String>) -> Rc<Cell<Bounds<Pixels>>> {
    spots.borrow_mut().entry(key.into()).or_default().clone()
}

/// 描き直す前に、前の場所を忘れる。もう出ていないものを、試験が押さないようにする。
pub fn forget(spots: &Spots) {
    for cell in spots.borrow().values() {
        cell.set(Bounds::default());
    }
}

/// `view` の中で動く、閉じる・決めるの動きを作る。
pub fn act<T: 'static>(
    cx: &Context<T>,
    run: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> impl Fn(&mut App) + 'static {
    let view = cx.weak_entity();
    move |cx| {
        let _ = view.update(cx, |view, cx| run(view, cx));
    }
}

/// 押したときに、押しを後ろに渡さない。
pub fn catch(this: Div) -> Div {
    this.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// 窓の後ろの幕と、真ん中の面。外を押すと `close` を呼ぶ。
pub fn sheet(
    id: &'static str,
    card: Div,
    close: impl Fn(&mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let colors = ui::palette(cx).clone();
    div()
        .id(id)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .px(px(12.))
        .bg(colors.shade)
        .block_mouse_except_scroll()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| close(cx))
        .child(catch(card))
        .into_any_element()
}

/// 窓の見出しと「閉じる」。
pub fn head(
    title: impl Into<SharedString>,
    close_id: &'static str,
    close: impl Fn(&mut App) + 'static,
    spots: &Spots,
    window: &Window,
    cx: &App,
) -> Div {
    let button = ui::button(close_id, window, cx)
        .on_click(move |_, _, cx| close(cx))
        .child(spot(spots, close_id))
        .child("閉じる");
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .mb(px(8.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(ui::TITLE)
                .font_weight(gpui::FontWeight::BOLD)
                .child(title.into()),
        )
        .child(button)
}

/// 項目を縦に並べた窓の面。`head` は見出し。
pub fn menu_card(head: Div, items: Vec<AnyElement>, cx: &App) -> Div {
    ui::menu(cx)
        .w(px(360.))
        .max_w(relative(1.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(head)
        .children(items)
}

/// 押した所のそばに出す、項目だけの小さな面（パソコン）。`id` の一覧ごとに、面の場所を `card_key(id)` に控える
/// （一覧によって項目の数が違うので、高さを共有しない）。`menu:card` は試験が見る、今出ている面の場所。
pub fn menu_list(id: &'static str, items: Vec<AnyElement>, spots: &Spots, cx: &App) -> Div {
    ui::menu(cx)
        .relative()
        .w(px(POPOVER))
        .flex()
        .flex_col()
        .gap(px(2.))
        .children(items)
        .child(spot(spots, "menu:card"))
        .child(spot(spots, card_key(id)))
}

/// 一覧 `id` の面の場所の名前。
pub fn card_key(id: &str) -> String {
    format!("menu:card:{id}")
}

/// 小さな面の幅。
pub const POPOVER: f32 = 224.;

/// 押した所 `at`（「…」の場所。右クリックなら幅の無い点）のそばに `card` を出す。幕は暗くせず、外を押すと
/// `close` を呼ぶ。「…」の下に右端をそろえ、画面に入らなければ上に出す。`known` は前に描いた面の高さ
/// （分からなければ 0）で、無いときは項目の数 `count` から見積もる。
#[allow(clippy::too_many_arguments)]
pub fn popover(
    id: &'static str,
    card: Div,
    at: Bounds<Pixels>,
    known: Pixels,
    count: usize,
    close: impl Fn(&mut App) + 'static,
    window: &Window,
) -> AnyElement {
    let view = window.viewport_size();
    let margin = px(8.);
    let width = px(POPOVER);
    let height = if known > px(0.) {
        known
    } else {
        // 余白 12×2 と、項目の高さ 32 とすき間 2（`menu_item`・`menu_list`）
        px(24. + 34. * count as f32 - 2.)
    };
    let left = if at.size.width > px(0.) {
        at.right() - width
    } else {
        at.origin.x
    };
    let left = left.min(view.width - width - margin).max(margin);
    let below = at.bottom() + px(4.);
    let top = if below + height + margin <= view.height {
        below
    } else {
        (at.top() - px(4.) - height).max(margin)
    };
    div()
        .id(id)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .block_mouse_except_scroll()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| close(cx))
        .child(
            div()
                .absolute()
                .left(left)
                .top(top)
                .w(width)
                .child(catch(card)),
        )
        .into_any_element()
}

/// 題名を変える窓の状態。`key` は、題名を変える相手（作品の名前、節の番号など）。
pub struct Rename<K> {
    pub key: K,
    /// 直し始める前の題名
    pub before: String,
    pub input: Entity<InputState>,
    _events: Subscription,
}

impl<K> Rename<K> {
    /// 欄を作って焦点を置く。Enter（変換の確定ではないもの）で `decide` を呼ぶ。
    pub fn open<T: 'static>(
        key: K,
        before: String,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<T>,
        decide: impl Fn(&mut T, &mut Context<T>) + 'static,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder(placeholder);
            input.set_value(before.clone(), window, cx);
            input
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(&input, window, move |view, input, event, _, cx| {
            // 変換を確定する Enter では決めない
            if matches!(event, InputEvent::PressEnter { .. }) && !input.read(cx).is_composing() {
                decide(view, cx);
            }
        });
        Self {
            key,
            before,
            input,
            _events: events,
        }
    }

    /// 欄に今入っている題名（前後の空白は除く）。
    pub fn value(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_owned()
    }

    /// 変換の途中か。Esc で閉じず、変換を取りやめるだけにする。
    pub fn composing(&self, cx: &App) -> bool {
        self.input.read(cx).is_composing()
    }
}

/// 題名を変える窓の面。`cancel` は「閉じる」「やめる」、`ok` は「変える」。
pub fn rename_card(
    input: &Entity<InputState>,
    cancel: Rc<dyn Fn(&mut App)>,
    ok: impl Fn(&mut App) + 'static,
    spots: &Spots,
    window: &Window,
    cx: &App,
) -> Div {
    rename_card_note(input, cancel, ok, spots, None, window, cx)
}

/// [`rename_card`] に、欄の下の知らせを足す。
#[allow(clippy::too_many_arguments)]
pub fn rename_card_note(
    input: &Entity<InputState>,
    cancel: Rc<dyn Fn(&mut App)>,
    ok: impl Fn(&mut App) + 'static,
    spots: &Spots,
    note: Option<&'static str>,
    window: &Window,
    cx: &App,
) -> Div {
    rename_card_with(
        Titled {
            title: "題名を変える",
            ok: "変える",
            enabled: true,
        },
        input,
        cancel,
        ok,
        spots,
        note,
        window,
        cx,
    )
}

/// 名前を付ける窓の、見出し・決めるボタンの字・決められるか。
#[derive(Clone, Copy)]
pub struct Titled {
    pub title: &'static str,
    /// 決めるボタンの字
    pub ok: &'static str,
    /// 決められなければ、決めるボタンを押せなくする
    pub enabled: bool,
}

/// 見出しと決めるボタンを選べる [`rename_card_note`]。見出しは `Titled::title`。
#[allow(clippy::too_many_arguments)]
pub fn rename_card_with(
    titled: Titled,
    input: &Entity<InputState>,
    cancel: Rc<dyn Fn(&mut App)>,
    ok: impl Fn(&mut App) + 'static,
    spots: &Spots,
    note: Option<&'static str>,
    window: &Window,
    cx: &App,
) -> Div {
    let head = head(
        titled.title,
        "rename-close",
        {
            let cancel = cancel.clone();
            move |cx| cancel(cx)
        },
        spots,
        window,
        cx,
    );
    let field = ui::field(input, window, cx).w_full();
    let cancel_button = ui::outlined("rename-cancel", window, cx)
        .on_click(move |_, _, cx| cancel(cx))
        .child(spot(spots, "rename:cancel"))
        .child("やめる");
    let ok_button = ui::filled("rename-ok", window, cx)
        .disabled(!titled.enabled)
        .on_click(move |_, _, cx| ok(cx))
        .child(spot(spots, "rename:ok"))
        .child(titled.ok);
    ui::menu(cx)
        .w(px(400.))
        .max_w(relative(1.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(head)
        .child(
            div()
                .relative()
                .child(field)
                .child(spot(spots, "rename:field")),
        )
        .children(note.map(|note| {
            div()
                .text_size(px(13.))
                .text_color(ui::palette(cx).muted)
                .child(note)
        }))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(cancel_button)
                .child(ok_button),
        )
}

/// 窓が出ている間、窓の中に焦点を置いておく（Esc を受けるため）。題名の欄が焦点を持つ間（`field`）は、そのまま。
pub fn keep_focus<T: 'static>(
    slot: &mut Option<FocusHandle>,
    open: bool,
    field: bool,
    window: &mut Window,
    cx: &mut Context<T>,
) -> FocusHandle {
    let handle = slot.get_or_insert_with(|| cx.focus_handle()).clone();
    if open && !field && !handle.contains_focused(window, cx) {
        window.focus(&handle, cx);
    }
    handle
}

/// 「…」（行の操作）の押せる大きさ。高さはスマホで 28px 以上（#351）。
pub fn more_button(
    id: SharedString,
    key: String,
    press: impl Fn(&mut App) + 'static,
    spots: &Spots,
    narrow: bool,
    color: gpui::Hsla,
    cx: &App,
) -> AnyElement {
    more_button_in(
        id,
        key,
        press,
        spots,
        narrow,
        color,
        ui::palette(cx).hover,
        cx,
    )
}

/// `more_button`。押したときの下地の色を指定する（窓の中は、窓の色に合わせる）。
#[allow(clippy::too_many_arguments)]
pub fn more_button_in(
    id: SharedString,
    key: String,
    press: impl Fn(&mut App) + 'static,
    spots: &Spots,
    narrow: bool,
    color: gpui::Hsla,
    hover: gpui::Hsla,
    cx: &App,
) -> AnyElement {
    let square = ui::book_kind(cx) == ui::Kind::Dot;
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(px(40.))
        .h(px(ui::more_button_height(narrow)))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        // 下の行・背に重ねるので、押しを渡さない
        .block_mouse_except_scroll()
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .on_click(move |_, _, cx| press(cx))
        .child(ui::more_dots(color, square))
        .child(spot(spots, key))
        .into_any_element()
}
