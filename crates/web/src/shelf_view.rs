//! 本棚の画面。最後に書いた1冊を開いた本にして、ほかは背表紙を並べる（設計：#219）。
//!
//! 背と開いた本の形は `ui::book`。ここでは、並べ方（段に分ける・探す・並べ替える）と、押したときの
//! 動きを決める。段は仮想リスト（`uniform_list`）で、見えている段だけを描く。

use std::{cell::Cell, cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

use app::{Access, Row};
use fonts::Fonts;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, EventEmitter, FontWeight,
    InteractiveElement as _, IntoElement, ListState, ParentElement as _, Pixels, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    UniformListScrollHandle, Window, canvas, div, prelude::FluentBuilder as _, px, uniform_list,
};
use js_sys::{Array, Date, Function, Object, Reflect};
use ui::{Icon, InputEvent, InputState, Marks, typeset::Fitted};
use wasm_bindgen::JsValue;

use crate::{
    book::Library,
    messages,
    settings::{self, ShelfForm},
    sheet::Spots,
    shelf_ops::{Ops, more_button},
};

/// 根元（`Desk`）への知らせ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfEvent {
    /// この名前の作品を開く
    Open(String),
    /// 新しい作品を書き始める
    New,
    /// テキストを読み込んで、新しい作品にする
    Import,
    /// 設定の窓を開く
    OpenSettings,
    /// この名前の作品の、書き出しの窓を開く
    Export(String),
    /// 新しい版を開く。保存が済んでから読み直す
    Renew,
}

impl EventEmitter<ShelfEvent> for ShelfView {}

/// 並べ方。同じものは、最近書いた順のまま。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sort {
    Recent,
    Title,
    Count,
}

impl Sort {
    const ALL: [Sort; 3] = [Sort::Recent, Sort::Title, Sort::Count];

    fn name(self) -> &'static str {
        match self {
            Sort::Recent => "最近書いた順",
            Sort::Title => "題名の順",
            Sort::Count => "字数の多い順",
        }
    }
}

/// 棚に並べるもの。同じ入力なら作り直さない。
pub(crate) struct Plan {
    pub(crate) key: Key,
    /// 出している順の作品（探す・並べ替えのあと）
    pub(crate) shown: Vec<Row>,
    /// 先頭が、開いた本（背表紙の形）か、最後に書いた本の横長の1枚（表紙の格子）か
    pub(crate) open: bool,
    /// 背ごとの題名の組みと幅。開いた本のところは `None`。表紙の格子では空
    fits: Vec<Option<(Rc<Fitted>, f32)>>,
    /// 段ごとの、`shown` の範囲
    pub(crate) lines: Vec<Range<usize>>,
    /// 開いた本の幅
    open_width: f32,
    /// 表紙の格子の寸法
    pub(crate) grid: ui::Grid,
}

/// `Plan` を作り直すかどうかを決める入力。
#[derive(Clone, PartialEq)]
pub(crate) struct Key {
    pub(crate) rows: Vec<Row>,
    query: String,
    sort: Sort,
    /// 棚の幅
    width: u32,
    pub(crate) narrow: bool,
    pub(crate) kind: ui::Kind,
    /// 本棚の形
    pub(crate) form: ShelfForm,
    /// 表紙の大きさ
    pub(crate) size: ui::Density,
    /// 表紙に出す情報
    pub(crate) info: ui::ShelfInfo,
    /// 題名用の書体が届いたか（届くと題名を組み直す）
    titled: bool,
}

pub struct ShelfView {
    pub(crate) library: Library,
    fonts: Fonts,
    /// 「開き直す」を押した
    renewing: bool,
    /// 題名で探す欄。描くときに初めて作る（窓が要る）
    search: Option<(Entity<InputState>, Subscription)>,
    /// 確かめた探す言葉。変換の途中の字は入れない
    query: String,
    sort: Sort,
    menu_open: bool,
    scroll: UniformListScrollHandle,
    pub(crate) plan: Option<Rc<Plan>>,
    /// 前に `fonts.prepare` を頼んだときの作品
    prepared: Vec<Row>,
    /// 本ごとの、描いた場所（試験用）。表紙の格子の、最後に書いた本の1枚は `lead:<名前>`
    pub(crate) marks: Rc<RefCell<HashMap<String, Marks>>>,
    /// 表紙の格子の、縦に送る一覧と、それを合わせた並べ方
    pub(crate) cover: Option<(ListState, Rc<Plan>)>,
    /// 棚の見えている所（試験用）
    list_bounds: Rc<Cell<Bounds<Pixels>>>,
    new_button: Rc<Cell<Bounds<Pixels>>>,
    search_bounds: Rc<Cell<Bounds<Pixels>>>,
    sort_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// 並べ替えのメニューの各行（開いている間だけ場所がある）
    sort_items: [Rc<Cell<Bounds<Pixels>>>; 3],
    /// 「探す言葉を消す」
    clear_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// 作品の操作・作品のゴミ箱の窓と知らせ（#342）
    pub(crate) ops: Ops,
    /// 設定が変わったら描き直す（「表示」の窓で選んだ大きさ・形・出す情報を、すぐ本棚に出す）
    pub(crate) _settings: Option<Subscription>,
}

impl ShelfView {
    pub fn new(library: Library, fonts: Fonts) -> Self {
        Self {
            library,
            fonts,
            renewing: false,
            search: None,
            query: String::new(),
            sort: Sort::Recent,
            menu_open: false,
            scroll: UniformListScrollHandle::new(),
            plan: None,
            prepared: Vec::new(),
            marks: Rc::default(),
            cover: None,
            list_bounds: Rc::default(),
            new_button: Rc::default(),
            search_bounds: Rc::default(),
            sort_bounds: Rc::default(),
            sort_items: Default::default(),
            clear_bounds: Rc::default(),
            ops: Ops::default(),
            _settings: None,
        }
    }

    /// 本棚の記録を読めたか、開けないと分かったか。それまでは何も出さない。
    pub fn can_draw(&self) -> bool {
        self.library.is_stopped()
            || self
                .library
                .session()
                .is_some_and(|s| s.read(|s| s.is_loaded()))
    }

    /// 作品の一覧。最近書いた順。
    ///
    /// 端末にフォルダが無い印（`missing`）は見ない。フォルダの名前の一覧は、作品を作った直後には古いことがあり、
    /// 作ったばかりの作品を隠してしまう。
    fn rows(&self) -> Vec<Row> {
        let read = |shelf: &app::Shelf<_, _>| shelf.rows();
        let rows = self.library.session().map(|session| session.read(read));
        rows.unwrap_or_default()
    }

    /// 本棚が開けているか。
    fn is_usable(&self) -> bool {
        self.library
            .session()
            .is_some_and(|session| session.read(|shelf| shelf.access() != Access::Stopped))
    }

    /// 探す欄を作る。
    fn ensure_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some((input, _)) = &self.search {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("題名で探す"));
        let events = cx.subscribe_in(
            &input,
            window,
            |view, input, event, _window, cx| match event {
                // 変換の途中は、絞らない。確かめたら絞る
                InputEvent::Change | InputEvent::Blur if !input.read(cx).is_composing() => {
                    let text = input.read(cx).value().to_string();
                    if text != view.query {
                        view.query = text;
                        cx.notify();
                    }
                }
                _ => {}
            },
        );
        self.search = Some((input.clone(), events));
        input
    }

    /// 探す言葉と並べ方を、最初に戻す。
    fn reset_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sort = Sort::Recent;
        self.menu_open = false;
        self.query.clear();
        if let Some((input, _)) = &self.search {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    /// 棚の幅。左の帯の分を引く。
    fn shelf_width(window: &Window, cx: &App) -> f32 {
        let total = f32::from(window.viewport_size().width);
        if ui::is_narrow(window) {
            return total;
        }
        let rail = ui::skin(ui::Part::Rail, cx);
        total - f32::from(rail.s(ui::rail_width(rail.kind)))
    }

    /// 並べ方を決める。入力が前と同じなら、前のものを使う。
    fn plan(&mut self, rows: Vec<Row>, window: &Window, cx: &App) -> Rc<Plan> {
        let kind = ui::book_kind(cx);
        let narrow = ui::is_narrow(window);
        let width = Self::shelf_width(window, cx);
        let key = Key {
            rows,
            query: self.query.clone(),
            sort: self.sort,
            width: width.round() as u32,
            narrow,
            kind,
            form: settings::get(cx).shelf_form(),
            size: settings::get(cx).shelf_size,
            info: settings::get(cx).shelf_info,
            titled: kind
                .title_family()
                .is_some_and(|_| ui::is_loaded(kind, ui::Role::Title)),
        };
        if let Some(plan) = &self.plan
            && plan.key == key
        {
            return plan.clone();
        }
        let plan = Rc::new(build(key, width));
        self.plan = Some(plan.clone());
        plan
    }

    /// 試験のための状態。`rows` は `{ name, title, count, x, y }` の並び。
    pub fn probe(&self, set: &dyn Fn(&str, JsValue)) {
        let marks = self.marks.borrow();
        let plan = self.plan.as_ref();
        let rows = Array::new();
        let books = Array::new();
        let put = |item: &Object, key: &str, value: JsValue| {
            let _ = Reflect::set(item, &key.into(), &value);
        };
        let rect = |at: Bounds<Pixels>| {
            let item = Object::new();
            put(&item, "x", f32::from(at.origin.x).into());
            put(&item, "y", f32::from(at.origin.y).into());
            put(&item, "w", f32::from(at.size.width).into());
            put(&item, "h", f32::from(at.size.height).into());
            item
        };
        let shown = plan.map(|plan| plan.shown.as_slice()).unwrap_or_default();
        for (index, row) in shown.iter().enumerate() {
            let Some(plan) = plan else { break };
            let mark = marks.get(&row.name);
            let book = mark
                .map(|mark| mark.book.get())
                .filter(|at| at.size.width > px(0.));
            let item = Object::new();
            put(&item, "name", row.name.as_str().into());
            put(&item, "title", row.title.as_str().into());
            put(
                &item,
                "count",
                row.count.map_or(JsValue::NULL, |c| (c as f64).into()),
            );
            if let Some(at) = book {
                put(&item, "x", f32::from(at.center().x).into());
                put(&item, "y", f32::from(at.center().y).into());
            }
            rows.push(&item);

            let item = Object::new();
            put(&item, "name", row.name.as_str().into());
            let covers = plan.key.form == ShelfForm::Cover;
            let opened = plan.open && index == 0 && !covers;
            let kind = match (covers, opened) {
                (true, _) => "cover",
                (false, true) => "open",
                (false, false) => "spine",
            };
            put(&item, "kind", kind.into());
            if opened {
                put(&item, "excerpt", row.excerpt.as_deref().into());
                put(&item, "place", row.place.as_deref().into());
                put(&item, "horizontal", row.horizontal.into());
            }
            let fitted = match plan.fits.get(index) {
                Some(Some((fitted, _))) => Some(fitted.clone()),
                _ => None,
            };
            if let Some(fitted) = &fitted {
                put(&item, "label", fitted.text().into());
                put(&item, "lines", (fitted.lines() as f64).into());
            }
            if let Some(at) = book {
                put(&item, "x", f32::from(at.center().x).into());
                put(&item, "y", f32::from(at.center().y).into());
                put(&item, "box", rect(at).into());
                if let Some(title) = mark
                    .map(|mark| mark.title.get())
                    .filter(|at| at.size.width > px(0.))
                {
                    put(&item, "title", rect(title).into());
                }
                if let Some(excerpt) = mark
                    .map(|mark| mark.excerpt.get())
                    .filter(|at| at.size.width > px(0.))
                {
                    put(&item, "excerptBox", rect(excerpt).into());
                }
            }
            books.push(&item);
        }
        set("rows", rows.into());
        set("books", books.into());
        let view = self.list_bounds.get();
        let area = Object::new();
        put(&area, "top", f32::from(view.top()).into());
        put(&area, "bottom", f32::from(view.bottom()).into());
        put(&area, "left", f32::from(view.left()).into());
        put(&area, "right", f32::from(view.right()).into());
        set("shelfView", area.into());
        let scrolled = match &self.cover {
            Some((list, _)) if plan.is_some_and(|plan| plan.key.form == ShelfForm::Cover) => {
                list.scroll_px_offset_for_scrollbar().y
            }
            _ => self.scroll.0.borrow().base_handle.offset().y,
        };
        set("scroll", (-f32::from(scrolled)).into());
        set(
            "form",
            plan.map_or(settings::ShelfForm::DEFAULT, |plan| plan.key.form)
                .id()
                .into(),
        );
        if let Some(plan) = plan.filter(|plan| plan.key.form == ShelfForm::Cover && plan.open) {
            let name = &plan.shown[0].name;
            let lead = Object::new();
            put(&lead, "name", name.as_str().into());
            if let Some(mark) = marks.get(&format!("lead:{name}")) {
                let at = mark.book.get();
                if at.size.width > px(0.) {
                    put(&lead, "x", f32::from(at.center().x).into());
                    put(&lead, "y", f32::from(at.center().y).into());
                    put(&lead, "box", rect(at).into());
                }
                let title = mark.title.get();
                if title.size.width > px(0.) {
                    put(&lead, "title", rect(title).into());
                }
                let resume = mark.resume.get();
                if resume.size.width > px(0.) {
                    put(&lead, "resumeX", f32::from(resume.center().x).into());
                    put(&lead, "resumeY", f32::from(resume.center().y).into());
                }
            }
            set("lead", lead.into());
        }
        set("laid", (ui::typeset::laid() as f64).into());
        let button = self.new_button.get();
        if button.size.width > px(0.) {
            set("newX", f32::from(button.center().x).into());
            set("newY", f32::from(button.center().y).into());
        }
        let search = self.search_bounds.get();
        if search.size.width > px(0.) {
            set("searchX", f32::from(search.center().x).into());
            set("searchY", f32::from(search.center().y).into());
        }
        let sort = self.sort_bounds.get();
        if sort.size.width > px(0.) {
            set("sortX", f32::from(sort.center().x).into());
            set("sortY", f32::from(sort.center().y).into());
        }
        // 題名用の書体が届いたか（届くと題名を組み直し、背の幅が変わる）。余白は明朝だけなので、いつも真
        let titled =
            plan.is_none_or(|plan| plan.key.kind.title_family().is_none() || plan.key.titled);
        set("titleFont", titled.into());
        let menu = Array::new();
        for (sort, bounds) in Sort::ALL.iter().zip(&self.sort_items) {
            let at = bounds.get();
            if self.menu_open && at.size.width > px(0.) {
                let item = Object::new();
                put(&item, "name", sort.name().into());
                put(&item, "x", f32::from(at.center().x).into());
                put(&item, "y", f32::from(at.center().y).into());
                menu.push(&item);
            }
        }
        set("sortMenu", menu.into());
        let clear = self.clear_bounds.get();
        if clear.size.width > px(0.)
            && plan.is_some_and(|plan| plan.shown.is_empty() && !plan.key.rows.is_empty())
        {
            set("clearX", f32::from(clear.center().x).into());
            set("clearY", f32::from(clear.center().y).into());
        }
        self.probe_ops(set);
        self.probe_display(set);
        set("sort", self.sort.name().into());
        set("query", self.query.as_str().into());
        let none = plan.is_some_and(|plan| plan.shown.is_empty() && !plan.key.rows.is_empty());
        set("notFound", none.into());
        // 並べ方（`plan`）は描くときに作る。記録が変わって、まだ描き直していない間は、
        // `rows` と `books` が古いので、「使える」とは言わない
        let current = plan.is_some_and(|plan| plan.key.rows == self.rows());
        set("usable", (self.is_usable() && current).into());
        let outdated = self.fonts.is_outdated();
        set("notice", outdated.then_some(messages::NEW_VERSION).into());
    }
}

/// 背を並べる。
fn build(key: Key, width: f32) -> Plan {
    let mut shown = filter(&key.rows, &key.query);
    sort(&mut shown, key.sort);
    let open = key.query.is_empty() && key.sort == Sort::Recent && !shown.is_empty();
    let grid = ui::grid(width, key.narrow, key.size);
    if key.form == ShelfForm::Cover {
        // 表紙の格子：段ごとに、列の数だけ
        let lines = (0..grid.rows(shown.len()))
            .map(|row| row * grid.cols..((row + 1) * grid.cols).min(shown.len()))
            .collect();
        return Plan {
            key,
            shown,
            open,
            fits: Vec::new(),
            lines,
            open_width: width - 2. * grid.pad_side,
            grid,
        };
    }
    let dims = ui::dims(key.kind, key.narrow);
    let inner = (width - 2. * dims.pad_side).max(0.);
    let open_width = dims.open_width.unwrap_or(inner).min(inner.max(1.));
    let fits: Vec<_> = shown
        .iter()
        .enumerate()
        .map(|(index, row)| {
            if open && index == 0 {
                None
            } else {
                Some(ui::spine_fit(&row.title, row.count, key.kind, key.narrow))
            }
        })
        .collect();
    let widths: Vec<f32> = fits
        .iter()
        .map(|fit| fit.as_ref().map_or(open_width, |(_, width)| *width))
        .collect();
    let lines = ui::pack(&widths, inner, dims.book_gap);
    Plan {
        key,
        shown,
        open,
        fits,
        lines,
        open_width,
        grid,
    }
}

/// 出している題名（題名の無い作品は「無題の作品」）に、探す言葉が含まれる作品。英字の大文字と小文字は区別しない。
fn filter(rows: &[Row], query: &str) -> Vec<Row> {
    ui::filter_by(rows, query, |row| &row.title)
}

/// 並べ替える。同じものは、最近書いた順（元の並び）のまま。
fn sort(rows: &mut [Row], by: Sort) {
    match by {
        Sort::Recent => {}
        Sort::Title => {
            let compare = collator();
            ui::sort_by_title(
                rows,
                |row| &row.title,
                |a, b| match &compare {
                    Some(compare) => collate(compare, a, b),
                    None => a.cmp(b),
                },
            );
        }
        Sort::Count => ui::sort_by_count(rows, |row| row.count),
    }
}

/// 日本語の並び（`Intl.Collator('ja')`）。
fn collator() -> Option<Function> {
    let locales = Array::of1(&"ja".into());
    let collator = js_sys::Intl::Collator::new(&locales, &Object::new());
    Some(collator.compare())
}

fn collate(compare: &Function, a: &str, b: &str) -> std::cmp::Ordering {
    let result = compare.call2(&JsValue::NULL, &a.into(), &b.into());
    let number = result.ok().and_then(|value| value.as_f64()).unwrap_or(0.);
    number.partial_cmp(&0.).unwrap_or(std::cmp::Ordering::Equal)
}

/// 1970年からのマイクロ秒を、端末の暦で読みやすくする。今日・昨日・今年は月日、それより前は年も。
/// `full` なら、前の年より前は「2025年12月8日」、そうでなければ「2025年」。
pub(crate) fn day_label(micros: u64, full: bool) -> String {
    let date = Date::new(&JsValue::from_f64(micros as f64 / 1000.));
    let now = Date::new_0();
    let same = |other: &Date| {
        date.get_full_year() == other.get_full_year()
            && date.get_month() == other.get_month()
            && date.get_date() == other.get_date()
    };
    if same(&now) {
        return "今日".to_owned();
    }
    let yesterday = Date::new_with_year_month_day(
        now.get_full_year(),
        now.get_month() as i32,
        now.get_date() as i32 - 1,
    );
    if same(&yesterday) {
        return "昨日".to_owned();
    }
    let monthly = format!("{}月{}日", date.get_month() + 1, date.get_date());
    if date.get_full_year() == now.get_full_year() {
        monthly
    } else if full {
        format!("{}年{monthly}", date.get_full_year())
    } else {
        format!("{}年", date.get_full_year())
    }
}

fn measured(bounds: Rc<Cell<Bounds<Pixels>>>) -> AnyElement {
    canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
}

/// 描く前に、前の場所を忘れる。描かなかった本の場所が残らないようにする。
fn forgetting(marks: Rc<RefCell<HashMap<String, Marks>>>) -> AnyElement {
    canvas(
        move |_, _, _| {
            for mark in marks.borrow().values() {
                mark.book.set(Bounds::default());
                mark.title.set(Bounds::default());
                mark.excerpt.set(Bounds::default());
                mark.resume.set(Bounds::default());
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
    .into_any_element()
}

impl ShelfView {
    /// 上の帯。
    fn render_bar(
        &mut self,
        many: bool,
        usable: bool,
        has_works: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = ui::palette(cx).clone();
        let narrow = ui::is_narrow(window);
        let new = {
            let button = if narrow {
                ui::button("new-work", window, cx)
            } else {
                ui::filled("new-work", window, cx)
            };
            let ink = ui::ink(!narrow, cx);
            button
                .on_click(cx.listener(|_, _, _, cx| cx.emit(ShelfEvent::New)))
                .child(measured(self.new_button.clone()))
                .child(Icon::Plus.shown(ink, 16., cx))
                .child("新しい作品")
        };
        let import = ui::button("import-open", window, cx)
            .relative()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ShelfEvent::Import)))
            .child(self.ops.spot("import-open"))
            .child("読み込む");
        let tools = (many && !narrow).then(|| self.render_tools(window, cx));
        let display =
            (usable && has_works && !narrow).then(|| self.render_display_button(window, cx));
        // スマホの上の帯では、ゴミ箱と設定は印だけにする
        let trash = narrow.then(|| {
            ui::button("trash-open", window, cx)
                .w(px(44.))
                .on_click(cx.listener(|view, _, _, cx| view.open_trash(cx)))
                .child(self.ops.spot("trash-open"))
                .child(Icon::Trash.shown(colors.text, 18., cx))
        });
        let settings = narrow.then(|| {
            ui::button("settings-open", window, cx)
                .w(px(44.))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(ShelfEvent::OpenSettings)))
                .child(self.ops.spot("settings-open"))
                .child(Icon::Settings.shown(colors.text, 18., cx))
        });
        // 帯の下の線はドットだけ（見本 #149）。見出しは見た目ごとの大きさと書体
        let kind = ui::look(cx).kind;
        let (family, weight) = match kind {
            ui::Kind::Margin => (ui::BODY, 500.),
            _ => (kind.family(), kind.weight()),
        };
        let size = match kind {
            ui::Kind::Machine => 22.,
            ui::Kind::Morph => 30.,
            ui::Kind::Cursor | ui::Kind::Dot => 24.,
            ui::Kind::Margin => 20.,
        };
        div()
            .flex_none()
            .h(px(48.))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .when(kind == ui::Kind::Dot, |this| {
                this.border_b(px(3.)).border_color(colors.line)
            })
            .child(
                div()
                    .flex_1()
                    .font_family(family)
                    .font_weight(gpui::FontWeight(weight))
                    .text_size(px(size))
                    .child("本棚"),
            )
            .children(tools)
            .children(display)
            .children(trash)
            .children(settings)
            .when(usable && has_works, |this| this.child(import).child(new))
            .into_any_element()
    }

    /// 探す欄と、並べ替えのボタン。
    fn render_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let narrow = ui::is_narrow(window);
        let input = self.ensure_search(window, cx);
        let field = ui::field(&input, window, cx)
            .text_size(if narrow { px(16.) } else { ui::TITLE })
            .when(narrow, |this| this.flex_1().min_w_0())
            .when(!narrow, |this| this.w(px(190.)));
        let field = div()
            .relative()
            .when(narrow, |this| this.flex_1().min_w_0())
            .child(field)
            .child(measured(self.search_bounds.clone()))
            .into_any_element();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .when(narrow, |this| this.flex_1().min_w_0())
            .child(field)
            .child(self.render_sort(window, cx))
            .into_any_element()
    }

    fn render_sort(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let trigger = ui::quiet("sort", window, cx)
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .child(measured(self.sort_bounds.clone()))
            .child(self.sort.name())
            .child(div().text_size(px(8.)).child("▼"));
        let view = cx.weak_entity();
        let opened = view.clone();
        let current = self.sort;
        let items = self.sort_items.clone();
        if !self.menu_open {
            // 閉じたら、前の場所を忘れる
            items.iter().for_each(|at| at.set(Bounds::default()));
        }
        ui::Popover::new("sort-menu")
            .anchor(gpui::Anchor::TopRight)
            .offset(px(4.))
            .open(self.menu_open)
            .on_open_change(move |open, _, cx| {
                let open = *open;
                let _ = opened.update(cx, |view, cx| {
                    view.menu_open = open;
                    cx.notify();
                });
            })
            .trigger(trigger)
            .content(move |_, window, cx| {
                let rows = Sort::ALL.map(|sort| {
                    let view = view.clone();
                    let at =
                        items[Sort::ALL.iter().position(|one| *one == sort).unwrap_or(0)].clone();
                    ui::menu_item(sort.name(), "", sort == current, true, window, cx)
                        .relative()
                        .child(measured(at))
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| {
                                view.sort = sort;
                                view.menu_open = false;
                                cx.notify();
                            });
                        })
                });
                ui::menu(cx).w(px(180.)).children(rows)
            })
            .into_any_element()
    }

    /// 段。`range` は見えている段の番号。
    fn rows_for(
        plan: &Rc<Plan>,
        range: Range<usize>,
        marks: &Rc<RefCell<HashMap<String, Marks>>>,
        spots: &Spots,
        view: &gpui::WeakEntity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let kind = plan.key.kind;
        let dims = ui::dims(kind, plan.key.narrow);
        range
            .map(|at| {
                let members = plan.lines[at].clone();
                let books: Vec<AnyElement> = members
                    .map(|index| Self::book(plan, index, marks, spots, view, window, cx))
                    .collect();
                div()
                    .w_full()
                    .flex()
                    .flex_row_reverse()
                    .justify_end()
                    .items_start()
                    .gap(px(dims.book_gap))
                    .px(px(dims.pad_side))
                    .h(px(dims.height + dims.row_gap))
                    .children(books)
                    .into_any_element()
            })
            .collect()
    }

    fn book(
        plan: &Rc<Plan>,
        index: usize,
        marks: &Rc<RefCell<HashMap<String, Marks>>>,
        spots: &Spots,
        view: &gpui::WeakEntity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let row = &plan.shown[index];
        let mark = marks
            .borrow_mut()
            .entry(row.name.clone())
            .or_default()
            .clone();
        let name = row.name.clone();
        let open_it = {
            let view = view.clone();
            let name = name.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |_, cx| cx.emit(ShelfEvent::Open(name.clone())));
            }
        };
        let count = ui::count_label(row.count);
        let when = |full: bool| (row.changed > 0).then(|| day_label(row.changed, full));
        if plan.open && index == 0 {
            let detail = [count, when(true)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("・");
            let spec = ui::Open {
                title: row.title.clone(),
                excerpt: row.excerpt.clone().unwrap_or_default(),
                horizontal: row.horizontal.unwrap_or(false),
                blank: row.count == Some(0) && row.excerpt.as_deref().unwrap_or("").is_empty(),
                place: row.place.clone().unwrap_or_default(),
                detail,
                width: plan.open_width,
                marks: mark,
                more: Some(more_button(
                    &row.name,
                    view,
                    spots,
                    plan.key.narrow,
                    ui::open_more_text(cx),
                    cx,
                )),
            };
            return ui::open_book(spec, open_it, window, cx).into_any_element();
        }
        let Some(Some((fitted, width))) = plan.fits.get(index) else {
            return div().into_any_element();
        };
        let spec = ui::Spine {
            name: name.clone(),
            title: fitted.clone(),
            untitled: ui::is_untitled(&row.title),
            width: *width,
            count,
            date: when(false),
            marks: mark,
        };
        let id = SharedString::from(format!("book-{name}"));
        let book = ui::spine(id, spec, window, cx)
            .on_click(move |event, window, cx| open_it(event, window, cx))
            .into_any_element();
        // ボタンは背の下端の中に重ねる。背の字数・日付の下に、その高さを空けてある
        div()
            .relative()
            .flex_none()
            .w(px(*width))
            .child(book)
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(more_button(
                        &row.name,
                        view,
                        spots,
                        plan.key.narrow,
                        ui::spine_text(cx),
                        cx,
                    )),
            )
            .into_any_element()
    }
}

impl Render for ShelfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = ui::palette(cx).clone();
        let kind = ui::book_kind(cx);
        let narrow = ui::is_narrow(window);
        self.ops.forget();
        let usable = self.is_usable();
        let all = self.rows();
        let many = all.len() >= ui::MANY;
        // 作品が減って8冊未満になったら、探す言葉と並べ替えを戻して、欄を隠す
        if !many && (!self.query.is_empty() || self.sort != Sort::Recent) {
            self.reset_filters(window, cx);
        }
        if all != self.prepared {
            let text: String = all
                .iter()
                .flat_map(|row| {
                    [
                        row.title.as_str(),
                        row.excerpt.as_deref().unwrap_or(""),
                        row.place.as_deref().unwrap_or(""),
                    ]
                })
                .collect();
            self.fonts.prepare(&text);
            self.prepared = all.clone();
        }
        let has_works = !all.is_empty();
        let plan = self.plan(all, window, cx);
        let dims = ui::dims(kind, narrow);
        let renew = self.fonts.is_outdated().then(|| {
            let button = ui::outlined("renew", window, cx)
                .disabled(self.renewing)
                .on_click(cx.listener(|view, _, _, cx| {
                    view.renewing = true;
                    cx.emit(ShelfEvent::Renew);
                    cx.notify();
                }))
                .child("開き直す");
            ui::notice(messages::NEW_VERSION, cx).child(button)
        });
        let bar = self.render_bar(many, usable, has_works, window, cx);
        let narrow_tools = (narrow && usable && has_works).then(|| {
            let tools = many.then(|| self.render_tools(window, cx));
            let display = self.render_display_button(window, cx);
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .pt(px(2.))
                .px(px(14.))
                .pb(px(8.))
                .children(tools)
                .child(display)
        });
        let ground = match kind {
            ui::Kind::Machine | ui::Kind::Dot => colors.base,
            _ => colors.background,
        };
        let body = if !usable {
            div()
                .p(px(16.))
                .text_color(colors.danger)
                .child("本棚を開けませんでした。作品は、アドレスから開けば書けます。")
                .into_any_element()
        } else if !has_works {
            self.render_nothing(window, cx)
        } else if plan.shown.is_empty() {
            self.render_not_found(window, cx)
        } else {
            let marks = self.marks.clone();
            let spots = self.ops.spots();
            let view = cx.weak_entity();
            let plan_for = plan.clone();
            let list = if plan.key.form == ShelfForm::Cover {
                self.render_covers(&plan, window, cx)
            } else {
                uniform_list("shelf-rows", plan.lines.len(), move |range, window, cx| {
                    Self::rows_for(&plan_for, range, &marks, &spots, &view, window, cx)
                })
                .track_scroll(&self.scroll)
                .size_full()
                .pt(px(dims.pad_top))
                .pb(px((dims.pad_bottom - dims.row_gap).max(0.)))
                .into_any_element()
            };
            div()
                .relative()
                .size_full()
                .child(forgetting(self.marks.clone()))
                .child(list)
                .child(measured(self.list_bounds.clone()))
                .into_any_element()
        };
        let focus = self.keep_focus(window, cx);
        let mut overlays = self.render_ops(window, cx);
        overlays.extend(self.render_display(window, cx));
        div()
            .relative()
            .size_full()
            .track_focus(&focus)
            .on_key_down(cx.listener(|view, event, _, cx| view.on_key(event, cx)))
            .flex()
            .flex_col()
            .bg(ground)
            .text_color(colors.text)
            .font_family(ui::font(cx))
            .font_weight(FontWeight::NORMAL)
            .text_size(ui::TEXT)
            .child(bar)
            .children(renew)
            .children(narrow_tools)
            .child(div().flex_1().min_h_0().child(body))
            .children(overlays)
    }
}

impl ShelfView {
    /// 0冊のとき。
    fn render_nothing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let heading_weight = ui::look(cx).kind.weight().max(600.);
        let start = ui::filled("new-work", window, cx)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ShelfEvent::New)))
            .child(measured(self.new_button.clone()))
            .child("書き始める");
        let import = ui::outlined("import-open", window, cx)
            .relative()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ShelfEvent::Import)))
            .child(self.ops.spot("import-open"))
            .child("テキストを読み込む");
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .pt(px(40.))
            .text_center()
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(gpui::FontWeight(heading_weight))
                    .child("まだ作品がありません"),
            )
            .child(
                div()
                    .max_w(px(390.))
                    .mb(px(8.))
                    .text_size(px(15.))
                    .child("題名はあとで決められます。すぐに1行目から書けます。"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(8.))
                    .child(start)
                    .child(import),
            )
            .into_any_element()
    }

    /// 探して、当たりが無かったとき。
    fn render_not_found(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let clear = ui::outlined("clear-search", window, cx)
            .child(measured(self.clear_bounds.clone()))
            .on_click(cx.listener(|view, _, window, cx| {
                view.query.clear();
                if let Some((input, _)) = &view.search {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                }
                cx.notify();
            }))
            .child("探す言葉を消す");
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .px(px(16.))
            .text_center()
            .child(div().text_size(px(20.)).child("見つかりませんでした"))
            .child(clear)
            .into_any_element()
    }
}
