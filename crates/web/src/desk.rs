//! 机。画面の根元。フォントと本棚の記録を持ち、今いる場所（本棚か、開いている作品）の画面を1つ出す。
//!
//! 作品の画面（[`Screen`]）は、開いている間だけ持つ。行き来はページを読み直さず、アドレスだけを替える。
//! 作品を閉じるときは、書いたものが全部端末に残ってから手放す（[`Screen::leave`]）。

use std::{cell::Cell, rc::Rc};

use fonts::Fonts;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, MouseDownEvent, ParentElement as _, Pixels, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, canvas, div,
    prelude::FluentBuilder as _, px,
};
use js_sys::Function;
use wasm_bindgen::JsValue;

use app::{Carry, History, Step, Travel};
use ui::Icon;

use crate::{
    address::{self, Mode},
    book::Library,
    export_window::{ExportEvent, ExportWindow},
    import_window::{ImportEvent, ImportWindow},
    screen::{Screen, ScreenEvent},
    settings_window::{SettingsEvent, SettingsWindow},
    shelf_view::{ShelfEvent, ShelfView},
};

thread_local! {
    /// 窓を描いた回数（試験用）。何もしていないとき、増えない
    static DRAWS: Cell<u32> = const { Cell::new(0) };
    /// 最後に描いたとき、焦点のあった部品の名前（試験用）
    static HELD: Cell<Option<&'static str>> = const { Cell::new(None) };
    /// 焦点のあった絵のあとに、焦点がどこにも無い絵を描いた回数（試験用）。焦点が外れたことを表す
    static LOST: Cell<u32> = const { Cell::new(0) };
}

enum Place {
    Shelf {
        view: Entity<ShelfView>,
        _events: Subscription,
    },
    Work {
        screen: Entity<Screen>,
        _events: Subscription,
    },
}

pub struct Desk {
    fonts: Fonts,
    library: Library,
    place: Place,
    /// 設定の窓。開け閉めは中の印で行い、閉じても作ったまま持つ
    settings: Entity<SettingsWindow>,
    _settings_events: Subscription,
    /// 書き出しの窓。設定の窓と同じく、開け閉めは中の印で行う
    export: Entity<ExportWindow>,
    _export_events: Subscription,
    import: Entity<ImportWindow>,
    _import_events: Subscription,
    /// 行き来の判断。画面を動かすのは、これが返す動作を当てる `Desk`
    travel: Travel,
    /// 場所を替えた直後に、前の画面から続く連打の押しを断る（#319）
    carry: Carry,
    /// 本棚か作品か、開けない理由を描けたら1度だけ呼ぶ
    ready: Option<Function>,
    /// 左の帯の「本棚へ」「本棚」の場所（試験用）
    rail_item: Rc<Cell<Bounds<Pixels>>>,
    rail_trash: Rc<Cell<Bounds<Pixels>>>,
    /// 作品の中の「目次」の場所（試験用）
    rail_toc: Rc<Cell<Bounds<Pixels>>>,
    rail_settings: Rc<Cell<Bounds<Pixels>>>,
    /// 左の帯の幅（試験用）
    rail_width: Rc<Cell<Pixels>>,
    _history: address::Listener,
    _system: crate::settings::SystemWatch,
}

/// gpui の外から届く知らせを、画面を借りてから渡す。
pub(crate) fn outside<V: 'static, T: 'static>(
    window: &Window,
    cx: &Context<V>,
    run: fn(&mut V, T, &mut Window, &mut Context<V>),
) -> impl Fn(T) + use<V, T> {
    let (app, window, view) = (cx.to_async(), window.window_handle(), cx.weak_entity());
    move |value| {
        let ran = app.update(|cx| {
            window.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| run(view, value, window, cx))
            })
        });
        let _ = ran;
    }
}

impl Desk {
    pub fn new(
        fonts: Fonts,
        worker: String,
        ready: Function,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        crate::mark("screen");
        // 本棚から始めたときも、選んだ見た目で出す
        let settings = crate::settings::Settings::load();
        ui::set_look(settings.look, settings.tuning, settings.dark(), cx);
        cx.set_global(settings);
        crate::looks::load_used(cx);
        let changed = outside(window, cx, |desk: &mut Self, (), window, cx| {
            desk.on_shelf_changed(window, cx);
        });
        let system = outside(window, cx, |_: &mut Self, (), _, cx| {
            crate::settings::follow_system(cx);
        });
        let system = crate::settings::watch_system(move || system(()));
        let library = Library::new(worker, move || changed(()));
        let history = outside(window, cx, |desk: &mut Self, work, window, cx| {
            desk.go(work, false, window, cx);
        });
        let history = address::listen(history);
        // 本棚の記録は、本棚を出すときに開く。作品を直接開いたときは、作品が書けるようになってから開く
        let at = address::current();
        let travel = Travel::new(at.clone());
        let (place, ready) = match at {
            Some(name) => (
                Self::work_place(&fonts, &library, name, Some(ready), window, cx),
                None,
            ),
            None => (Self::shelf_place(&library, &fonts, window, cx), Some(ready)),
        };
        let settings = cx.new(|cx| SettingsWindow::new(window, cx));
        let settings_events = cx.subscribe_in(&settings, window, Self::on_settings_event);
        let export = cx.new(ExportWindow::new);
        let export_events = cx.subscribe_in(&export, window, Self::on_export_event);
        let import = cx.new(ImportWindow::new);
        let import_events = cx.subscribe_in(&import, window, Self::on_import_event);
        let mut desk = Self {
            fonts,
            library,
            place,
            settings,
            _settings_events: settings_events,
            export,
            _export_events: export_events,
            import,
            _import_events: import_events,
            travel,
            carry: Carry::new(),
            ready,
            rail_item: Rc::default(),
            rail_trash: Rc::default(),
            rail_toc: Rc::default(),
            rail_settings: Rc::default(),
            rail_width: Rc::default(),
            _history: history,
            _system: system,
        };
        desk.show_when_ready(window, cx);
        desk
    }

    // --- 場所 ---

    fn shelf_place(
        library: &Library,
        fonts: &Fonts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Place {
        library.open();
        let view = cx.new(|cx| {
            let mut view = ShelfView::new(library.clone(), fonts.clone());
            view._settings =
                Some(cx.observe_global::<crate::settings::Settings>(|_, cx| cx.notify()));
            view
        });
        let subscription = cx.subscribe_in(&view, window, Self::on_shelf_event);
        Place::Shelf {
            view,
            _events: subscription,
        }
    }

    fn work_place(
        fonts: &Fonts,
        library: &Library,
        name: String,
        ready: Option<Function>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Place {
        let (fonts, library) = (fonts.clone(), library.clone());
        let screen = cx.new(|cx| Screen::new(fonts, library, name, ready, window, cx));
        let subscription = cx.subscribe_in(&screen, window, Self::on_screen_event);
        Place::Work {
            screen,
            _events: subscription,
        }
    }

    /// 本棚を出し終えたら、読み込み中の画面を外してよいと知らせる。
    fn show_when_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Place::Shelf { view, .. } = &self.place else {
            return;
        };
        if !view.read(cx).can_draw() {
            return;
        }
        if let Some(ready) = self.ready.take() {
            // 描いた画面を見せてから、読み込み中の画面を外す
            cx.on_next_frame(window, move |_, window, cx| {
                cx.on_next_frame(window, move |_, _, _| {
                    crate::mark("opened");
                    let _ = ready.call0(&JsValue::NULL);
                });
                cx.notify();
            });
        }
    }

    fn on_shelf_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Place::Shelf { view, .. } = &self.place {
            view.update(cx, |view, cx| {
                view.collect_outcomes(cx);
                cx.notify();
            });
        }
        self.renew(cx);
        self.show_when_ready(window, cx);
    }

    // --- 行き来 ---

    /// `target` へ行く。何をするかは [`Travel`] が決める。
    fn go(
        &mut self,
        target: Option<String>,
        pushes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let steps = self.travel.go(target, pushes);
        self.apply(steps, window, cx);
    }

    /// [`Travel`] が返した動作を、画面・履歴に順に当てる。
    fn apply(&mut self, steps: Vec<Step>, window: &mut Window, cx: &mut Context<Self>) {
        // 場所が替わるときは、窓を閉じる（ブラウザの「戻る」でも替わる）
        if !steps.is_empty() && self.settings.read(cx).is_open() {
            self.settings
                .update(cx, |settings, cx| settings.close(window, cx));
        }
        if !steps.is_empty() && self.export.read(cx).is_open() {
            self.export
                .update(cx, |export, cx| export.close(window, cx));
        }
        if !steps.is_empty() && self.import.read(cx).is_open() {
            self.import
                .update(cx, |import, cx| import.close(window, cx));
        }
        for step in steps {
            match step {
                Step::Stay => {
                    if let Place::Work { screen, .. } = &self.place {
                        let screen = screen.clone();
                        screen.update(cx, |screen, cx| screen.stay(cx));
                    }
                }
                Step::Leave => {
                    if let Place::Work { screen, .. } = &self.place {
                        let screen = screen.clone();
                        screen.update(cx, |screen, cx| screen.leave(window, cx));
                    }
                }
                Step::Address { target, history } => {
                    let mode = match history {
                        History::Push => Mode::Push,
                        History::Replace => Mode::Replace,
                    };
                    address::go(target.as_deref(), mode);
                }
                Step::Open { target } => self.open(target, window, cx),
            }
        }
    }

    /// 行き先の画面を出す。作品の画面を手放したあと、または本棚から作品を開くとき。
    fn open(&mut self, target: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        // 本文の入力欄から焦点を外し、スマホのキーボードを閉じる
        window.blur(cx);
        window.dismiss_virtual_keyboard();
        self.carry.moved();
        self.place = match target {
            Some(name) => Self::work_place(&self.fonts, &self.library, name, None, window, cx),
            None => Self::shelf_place(&self.library, &self.fonts, window, cx),
        };
        self.show_when_ready(window, cx);
        cx.notify();
    }

    fn on_screen_event(
        &mut self,
        screen: &Entity<Screen>,
        event: &ScreenEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ScreenEvent::ToShelf => self.go(None, true, window, cx),
            ScreenEvent::OpenSettings => self.open_settings(window, cx),
            ScreenEvent::OpenExport => {
                let book = screen.read(cx).book.clone();
                self.export
                    .update(cx, |export, cx| export.open_with(book, window, cx));
            }
            ScreenEvent::OpenImport => self.open_import(window, cx),
            ScreenEvent::Left => {
                // 作品の窓口は、その知らせの中で手放さない。次の処理に送ってから手放す
                let screen = screen.downgrade();
                cx.spawn_in(window, async move |desk, cx| {
                    let _ = desk.update_in(cx, |desk, window, cx| {
                        desk.release(&screen, window, cx);
                    });
                })
                .detach();
            }
            ScreenEvent::Stayed => {
                // 作品に残る。「戻る」で替わったアドレスは、作品に戻す
                let steps = self.travel.stayed();
                self.apply(steps, window, cx);
                cx.notify();
            }
        }
    }

    /// 閉じる流れが済んだ作品の画面を手放し、最後に頼まれた行き先へ行く。
    fn release(
        &mut self,
        screen: &gpui::WeakEntity<Screen>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Place::Work { screen: shown, .. } = &self.place else {
            return;
        };
        let screen = screen.upgrade().filter(|screen| screen == shown);
        let can_release = screen
            .as_ref()
            .is_some_and(|screen| screen.read(cx).can_release(cx));
        let steps = self.travel.release(screen.is_some(), can_release);
        self.apply(steps, window, cx);
    }

    fn on_shelf_event(
        &mut self,
        _: &Entity<ShelfView>,
        event: &ShelfEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ShelfEvent::Open(name) => self.go(Some(name.clone()), true, window, cx),
            ShelfEvent::OpenSettings => self.open_settings(window, cx),
            ShelfEvent::Export(name) => {
                let library = self.library.clone();
                let name = name.clone();
                self.export.update(cx, |export, cx| {
                    export.open_named(name, &library, window, cx);
                });
            }
            ShelfEvent::Import => self.open_import(window, cx),
            ShelfEvent::Renew => {
                self.travel.renew_asked();
                self.renew(cx);
            }
            ShelfEvent::New => {
                let name = self
                    .library
                    .session()
                    .map(|session| session.update(|shelf, _| shelf.create()));
                if let Some(name) = name {
                    self.go(Some(name), true, window, cx);
                }
            }
        }
    }

    fn open_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.clone();
        self.import
            .update(cx, |import, cx| import.open(library, window, cx));
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let in_work = matches!(self.place, Place::Work { .. });
        let works = self
            .library
            .session()
            .map(|session| session.read(|shelf| shelf.rows().len()));
        self.settings.update(cx, |settings, cx| {
            settings.set_in_work(in_work);
            settings.set_works(works);
            settings.open(window, cx)
        });
    }

    /// 窓が閉じたら、作品の中なら本文に焦点を戻す。
    fn on_settings_event(
        &mut self,
        _: &Entity<SettingsWindow>,
        event: &SettingsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SettingsEvent::Closed => {
                if let Place::Work { screen, .. } = &self.place {
                    screen.update(cx, |screen, cx| screen.focus_after_settings(window, cx));
                }
                cx.notify();
            }
        }
    }

    /// 窓が閉じたら、作品の中なら本文に焦点を戻す。
    fn on_export_event(
        &mut self,
        _: &Entity<ExportWindow>,
        event: &ExportEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ExportEvent::Closed => {
                if let Place::Work { screen, .. } = &self.place {
                    screen.update(cx, |screen, cx| screen.focus_editor(window, cx));
                }
                cx.notify();
            }
        }
    }

    /// 窓が閉じたら、作品の中なら本文に焦点を戻す。作品ができたら、開く。
    fn on_import_event(
        &mut self,
        _: &Entity<ImportWindow>,
        event: &ImportEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ImportEvent::Closed => {
                if let Place::Work { screen, .. } = &self.place {
                    screen.update(cx, |screen, cx| screen.focus_editor(window, cx));
                }
                cx.notify();
            }
            ImportEvent::Imported(name) => self.go(Some(name.clone()), true, window, cx),
        }
    }

    pub fn settings_window(&self) -> Entity<SettingsWindow> {
        self.settings.clone()
    }

    /// 新しい版を開くと決めていれば、本棚の記録が保存し終えるのを待って、読み直す。
    fn renew(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.place, Place::Shelf { .. }) {
            return;
        }
        let settled = self.library.is_stopped() || self.library.is_saved();
        if self.travel.should_reload(settled) {
            // 離れる前の確認がこの中で呼ばれても画面を見られるよう、gpui から出てから開き直す
            cx.spawn(async move |_, _| {
                if let Some(window) = web_sys::window() {
                    let _ = window.location().reload();
                }
            })
            .detach();
        }
    }

    // --- 試験と、JavaScript からの口 ---

    /// 本棚の記録。
    pub fn library(&self) -> &Library {
        &self.library
    }

    pub fn screen(&self) -> Option<&Entity<Screen>> {
        match &self.place {
            Place::Work { screen, .. } => Some(screen),
            Place::Shelf { .. } => None,
        }
    }

    pub fn text_length(&self, cx: &App) -> usize {
        self.screen()
            .map_or(0, |screen| screen.read(cx).text_length(cx))
    }

    pub fn has_unsaved(&self, cx: &App) -> bool {
        self.screen()
            .is_some_and(|screen| screen.read(cx).has_unsaved(cx))
    }

    pub fn room_text(&self, cx: &App) -> Option<String> {
        self.screen()?.read(cx).room_text()
    }

    pub fn probe(&self, cx: &App, set: &dyn Fn(&str, JsValue)) {
        match &self.place {
            Place::Work { screen, .. } => {
                set("place", "work".into());
                screen.read(cx).probe(cx, set);
            }
            Place::Shelf { view, .. } => {
                set("place", "shelf".into());
                view.read(cx).probe(set);
            }
        }
        set("pending", self.travel.is_pending().into());
        set("draws", f64::from(DRAWS.get()).into());
        set("focus", HELD.get().into());
        set("focusLost", f64::from(LOST.get()).into());
        let item = self.rail_item.get();
        if item.size.width > px(0.) {
            set("railX", f32::from(item.center().x).into());
            set("railY", f32::from(item.center().y).into());
        }
        let trash = self.rail_trash.get();
        if trash.size.width > px(0.) && matches!(self.place, Place::Shelf { .. }) {
            set("railTrashX", f32::from(trash.center().x).into());
            set("railTrashY", f32::from(trash.center().y).into());
        }
        let toc = self.rail_toc.get();
        if toc.size.width > px(0.) && matches!(self.place, Place::Work { .. }) {
            set("railTocX", f32::from(toc.center().x).into());
            set("railTocY", f32::from(toc.center().y).into());
        }
        set("railW", f32::from(self.rail_width.get()).into());
        let settings = self.rail_settings.get();
        if settings.size.width > px(0.) {
            set("railSettingsX", f32::from(settings.center().x).into());
            set("railSettingsY", f32::from(settings.center().y).into());
        }
        // 本棚でも作品の中でも、見た目の値を見られるようにする
        let now = crate::settings::get(cx);
        set("look", now.look.id().into());
        set("tuning", now.tuning.encode().into());
        set("dark", ui::palette(cx).dark.into());
        set("theme", now.theme.id().into());
        self.settings.read(cx).probe(cx, set);
        self.export.read(cx).probe(set);
        self.import.read(cx).probe(set);
    }

    /// 左の帯。作品の中では「本棚へ」、本棚では「本棚」を出す。形と幅は、選んだ見た目の帯（`ui::rail`）による。
    fn render_rail(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let here = matches!(self.place, Place::Shelf { .. });
        let toc_open = match &self.place {
            Place::Work { screen, .. } => screen.read(cx).side_open(),
            Place::Shelf { .. } => false,
        };
        let selected = if here { Some(0) } else { toc_open.then_some(1) };
        let rail = ui::rail("rail", selected, cx);
        let item = rail.item(
            0,
            if here { "rail-here" } else { "rail-shelf" },
            Icon::Shelf,
            if here { "本棚" } else { "本棚へ" },
            window,
            cx,
        );
        let bounds = self.rail_item.clone();
        let item = div()
            .id("rail-shelf-item")
            .w_full()
            .relative()
            // 押しても、本文から焦点を取らない。保存を待つ間も、打った字を受けられる
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .when(!here, |this| {
                this.on_click(cx.listener(|desk, _, window, cx| desk.go(None, true, window, cx)))
            })
            .child(item)
            .child(
                canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .into_any_element();
        // 本棚では、作品のゴミ箱を開く（作品の中のゴミ箱は、別の子 issue）
        let trash = match &self.place {
            Place::Shelf { view, .. } => {
                let view = view.clone();
                let bounds = self.rail_trash.clone();
                let icon = rail.item(1, "rail-trash", Icon::Trash, "ゴミ箱", window, cx);
                Some(
                    div()
                        .id("rail-trash-item")
                        .w_full()
                        .relative()
                        .on_click(move |_, _, cx| {
                            view.update(cx, |view, cx| view.open_trash(cx));
                        })
                        .child(icon)
                        .child(
                            canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
                                .absolute()
                                .inset_0(),
                        )
                        .into_any_element(),
                )
            }
            // 作品の中では「目次」で、左の面を開け閉めする（ゴミ箱は、別の子 issue）
            Place::Work { screen, .. } => {
                let screen = screen.clone();
                let bounds = self.rail_toc.clone();
                let icon = rail.item(1, "rail-toc", Icon::Contents, "目次", window, cx);
                Some(
                    div()
                        .id("rail-toc-item")
                        .w_full()
                        .relative()
                        // 押しても、本文から焦点を取らない
                        .capture_any_mouse_down(|_, window, _| window.prevent_default())
                        .on_click(move |_, window, cx| {
                            screen.update(cx, |screen, cx| screen.toggle_toc(window, cx));
                        })
                        .child(icon)
                        .child(
                            canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
                                .absolute()
                                .inset_0(),
                        )
                        .into_any_element(),
                )
            }
        };
        let items: Vec<AnyElement> = std::iter::once(item).chain(trash).collect();
        let width = self.rail_width.clone();
        let foot = crate::settings_window::rail_foot(
            &rail,
            self.rail_settings.clone(),
            cx.listener(|desk, _, window, cx| desk.open_settings(window, cx)),
            window,
            cx,
        );
        rail.view_with_foot(items, foot, window, cx)
            .child(
                canvas(move |at, _, _| width.set(at.size.width), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .into_any_element()
    }
}

impl Render for Desk {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = ui::palette(cx).clone();
        let wide = !ui::is_narrow(window);
        let content: AnyElement = match &self.place {
            Place::Shelf { view, .. } => view.clone().into_any_element(),
            Place::Work { screen, .. } => {
                let shown = screen.read(cx).is_shown();
                div()
                    .size_full()
                    .child(screen.clone())
                    // 開けるまでの間は、地の色だけを出す
                    .when(!shown, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .occlude()
                                .bg(colors.background),
                        )
                    })
                    .into_any_element()
            }
        };
        let rail = wide.then(|| self.render_rail(window, cx));
        // 試験用：設定の窓が開いている間だけ、描くたびに数え、そのとき焦点のある部品の名前を控える。
        // 閉じている間は、毎コマの計測も、焦点の持ち主の一覧を作ることもしない
        let measure = self.settings.read(cx).is_open().then(|| {
            let mut holders = self.settings.read(cx).focus_holders(cx);
            if let Place::Work { screen, .. } = &self.place {
                holders.push(("editor", screen.read(cx).editor_focus(cx)));
            }
            canvas(
                |_, _, _| (),
                move |_, (), window, cx| {
                    DRAWS.set(DRAWS.get().wrapping_add(1));
                    let held = holders
                        .iter()
                        .find(|(_, handle)| handle.contains_focused(window, cx))
                        .map(|(name, _)| *name);
                    // どれでもない焦点は「other」、焦点が無ければ空
                    let held = held.or_else(|| window.focused(cx).map(|_| "other"));
                    if held.is_none() && HELD.get().is_some() {
                        LOST.set(LOST.get().wrapping_add(1));
                    }
                    HELD.set(held);
                },
            )
            .absolute()
            .size_0()
        });
        if measure.is_none() {
            HELD.set(None);
        }
        div()
            .relative()
            .size_full()
            .bg(colors.background)
            .flex()
            .children(measure)
            .font_weight(FontWeight::NORMAL)
            // 場所を替える前から続く連打の押しは、新しい画面に届けない。本棚の行を連打して作品を開くと、残りの押しが
            // 本文の単語・段落を選び、次に打った字がそれを置き換えてしまう（#319）。根元の capture で止めると、
            // 本棚・作品・左の帯のどれにも届かない
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if !this.carry.accepts(event.click_count) {
                    cx.stop_propagation();
                }
            }))
            .children(rail)
            .child(div().relative().flex_1().min_w_0().h_full().child(content))
            .when(self.settings.read(cx).is_open(), |this| {
                this.child(self.settings.clone())
            })
            .when(self.export.read(cx).is_open(), |this| {
                this.child(self.export.clone())
            })
            .when(self.import.read(cx).is_open(), |this| {
                this.child(self.import.clone())
            })
    }
}
