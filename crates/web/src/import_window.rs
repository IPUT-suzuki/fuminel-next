//! 読み込みの窓（#426）。`Desk` が持ち、本棚・作品の画面と左の帯の上に重ねる。
//!
//! テキストのファイルを選ぶか、貼り付けると、話と場面の分かれ方と字数を見せ、「作品にする」で新しい作品を作る。
//! 分け方は `app::Importer` が決める。ここでは、窓と、ブラウザのファイルとクリップボード、そして
//! 大きなテキストでも画面を固めないための「少しずつ進めて、合間に画面へ返す」ことを扱う。
//! 読んでいる間と見せている間は、やめられる（やめたら捨てるだけで、何も作らない）。
//! 作品を作り始めたら、できあがるまでやめられない（途中のものを残さないため）。

use std::{cell::Cell, rc::Rc, time::Duration};

use app::{Access, Episode, ImportOptions, Importer, title_of_file};
use gpui::{
    AnyElement, App, Bounds, ClipboardReadError, Context, EventEmitter, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Pixels,
    Render, SharedString, Styled as _, Window, div, px, relative,
};
use js_sys::{Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_time::Instant;

use crate::{
    book::{Book, Library},
    shelf_ops::{Spots, measured},
};

/// 作品を開いて書けるようになるのと、保存が済むのを待つ上限と、見る間隔。
const WAIT: Duration = Duration::from_secs(10);
const SETTLE: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(40);
/// 1回に続けて働く時間。これを超えたら、画面に返す。
const SLICE: Duration = Duration::from_millis(8);
/// 画面に返している間。
const BREATH: Duration = Duration::from_millis(1);
/// 1度に読む・書く量の目安。時間の見張りの間に、これだけは続けて進める。
const CHUNK_BYTES: usize = 8 * 1024;
const CHUNK_PARAGRAPHS: usize = 64;
/// 読めるファイルの大きさの上限（バイト）。文字のファイルとしては十分に大きい。
const MAX_BYTES: f64 = 32.0 * 1024.0 * 1024.0;
/// 見せる話の行の数。これより多いときは「ほか○話」。
const SHOWN_EPISODES: usize = 6;

pub enum ImportEvent {
    /// 窓が閉じた
    Closed,
    /// 作品ができた。名前を渡すので、開く
    Imported(String),
}

/// 窓の段階。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// ファイルか貼り付けを待っている
    Choose,
    /// ファイルを読んでいる
    Reading,
    /// 分け方を調べている
    Splitting,
    /// 分け方を見せている
    Preview,
    /// 作品を作っている
    Creating,
}

impl Phase {
    fn id(self) -> &'static str {
        match self {
            Self::Choose => "choose",
            Self::Reading => "reading",
            Self::Splitting => "splitting",
            Self::Preview => "preview",
            Self::Creating => "creating",
        }
    }
}

pub struct ImportWindow {
    open: bool,
    phase: Phase,
    library: Option<Library>,
    /// 選び直しを促す知らせ（読めなかったときなど）
    notice: Option<SharedString>,
    /// 読んだテキスト。分け方を選び直すときに使う
    source: Option<Rc<String>>,
    /// 作品の題名にする、ファイルの名前
    title: String,
    options: ImportOptions,
    /// 読んでいる・作っている進み具合（0〜1）
    progress: f32,
    episodes: Option<Rc<Vec<Episode>>>,
    /// 仕事の世代。やめる・選び直すたびに進め、古い仕事は、自分が古いと気づいたら止まる
    job: u64,
    focus: FocusHandle,
    /// 開いた時刻。開いた直後の押しは、外を押したことにしない
    opened_at: Option<Instant>,
    spots: Spots,
    close_spot: Rc<Cell<Bounds<Pixels>>>,
}

impl EventEmitter<ImportEvent> for ImportWindow {}

impl ImportWindow {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            open: false,
            phase: Phase::Choose,
            library: None,
            notice: None,
            source: None,
            title: String::new(),
            options: Self::default_options(),
            progress: 0.,
            episodes: None,
            job: 0,
            focus: cx.focus_handle(),
            opened_at: None,
            spots: Spots::default(),
            close_spot: Rc::default(),
        }
    }

    fn default_options() -> ImportOptions {
        ImportOptions {
            split_scenes: true,
            split_episodes: true,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// 窓を開く。新しい作品を作るので、どこから開いても同じ。
    pub fn open(&mut self, library: Library, window: &mut Window, cx: &mut Context<Self>) {
        self.reset();
        self.open = true;
        self.library = Some(library);
        self.opened_at = Some(Instant::now());
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// 読んだものと選んだものを捨てて、最初の段階に戻す。動いている仕事は止まる。
    fn reset(&mut self) {
        self.job += 1;
        self.phase = Phase::Choose;
        self.notice = None;
        self.source = None;
        self.title.clear();
        self.options = Self::default_options();
        self.progress = 0.;
        self.episodes = None;
    }

    /// 閉じる。読んだものは捨てる。作っている間は閉じない。
    pub fn close(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.open || self.phase == Phase::Creating {
            return;
        }
        self.reset();
        self.open = false;
        self.library = None;
        self.spots
            .borrow()
            .values()
            .for_each(|at| at.set(Bounds::default()));
        cx.emit(ImportEvent::Closed);
        cx.notify();
    }

    /// 読んでいる間と見せている間に、やめて最初に戻る。何も作らない。
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.phase == Phase::Creating {
            return;
        }
        self.reset();
        cx.notify();
    }

    // --- 選ぶ ---

    /// ファイルを選ぶ。選ぶ窓は、押した処理の中で開く（ブラウザは、押したときの操作としてしか許さない）。
    fn choose_file(&mut self, cx: &mut Context<Self>) {
        if self.phase != Phase::Choose {
            return;
        }
        let Some(picked) = pick_file() else {
            self.notice = Some("ファイルを選ぶ窓を開けませんでした。貼り付けてください。".into());
            cx.notify();
            return;
        };
        self.notice = None;
        let job = self.job;
        cx.spawn(async move |this, cx| {
            let file = JsFuture::from(picked).await.ok();
            let Some(file) = file.and_then(|file| file.dyn_into::<web_sys::File>().ok()) else {
                // 選ばずに閉じた
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.job == job && this.open {
                    this.read_file(file, cx);
                }
            });
        })
        .detach();
    }

    fn read_file(&mut self, file: web_sys::File, cx: &mut Context<Self>) {
        self.job += 1;
        let job = self.job;
        self.phase = Phase::Reading;
        self.progress = 0.;
        let name = file.name();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let text = read_text(&file).await;
            let _ = this.update(cx, |this, cx| {
                if this.job != job || !this.open {
                    return;
                }
                match text {
                    Ok(text) => this.begin(text, title_of_file(&name), cx),
                    Err(notice) => {
                        this.phase = Phase::Choose;
                        this.notice = Some(notice.into());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// クリップボードの文字を読む。読む頼みは、押した処理の中で出す。
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Choose {
            return;
        }
        self.notice = None;
        let read = cx.read_from_clipboard_async();
        let job = self.job;
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.job != job || !this.open {
                    return;
                }
                match read.map(|item| item.and_then(|item| item.text())) {
                    Ok(Some(text)) if !text.trim().is_empty() => {
                        this.begin(text, String::new(), cx);
                    }
                    Ok(_) | Err(ClipboardReadError::UnsupportedContent) => {
                        this.notice = Some("貼り付けるテキストがありません。".into());
                        cx.notify();
                    }
                    Err(_) => {
                        this.notice =
                            Some("貼り付けを読めませんでした。ファイルを選んでください。".into());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// 読んだテキストを受け取り、分け方を調べ始める。
    fn begin(&mut self, text: String, title: String, cx: &mut Context<Self>) {
        self.source = Some(Rc::new(text));
        self.title = title;
        self.options = Self::default_options();
        self.split(cx);
    }

    /// 選んだ分け方で、テキストを分ける。大きなテキストでも固めないよう、少しずつ進めて合間に画面へ返す。
    fn split(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        self.job += 1;
        let job = self.job;
        self.phase = Phase::Splitting;
        self.progress = 0.;
        self.episodes = None;
        let options = self.options;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut importer = Importer::new(source.as_str().to_owned(), options);
            loop {
                let began = Instant::now();
                let mut done = false;
                while !done && began.elapsed() < SLICE {
                    done = importer.step(CHUNK_BYTES);
                }
                let (at, total) = importer.progress();
                let alive = this
                    .update(cx, |this, cx| {
                        if this.job != job || !this.open {
                            return false;
                        }
                        this.progress = if total == 0 {
                            0.
                        } else {
                            at as f32 / total as f32
                        };
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    // やめられた。読んだものは捨てる
                    return;
                }
                if done {
                    break;
                }
                cx.background_executor().timer(BREATH).await;
            }
            let episodes = Rc::new(importer.into_episodes());
            let _ = this.update(cx, |this, cx| {
                if this.job == job && this.open {
                    this.episodes = Some(episodes);
                    this.progress = 1.;
                    this.phase = Phase::Preview;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn set_options(&mut self, options: ImportOptions, cx: &mut Context<Self>) {
        if self.phase != Phase::Preview || options == self.options {
            return;
        }
        self.options = options;
        self.split(cx);
    }

    // --- 作る ---

    /// 見せた分け方のとおりに、新しい作品を作る。できあがったら、作品を開く。
    fn create(&mut self, cx: &mut Context<Self>) {
        let (Some(episodes), Some(library)) = (self.episodes.clone(), self.library.clone()) else {
            return;
        };
        if self.phase != Phase::Preview {
            return;
        }
        self.job += 1;
        let job = self.job;
        self.phase = Phase::Creating;
        self.progress = 0.;
        let title = self.title.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let report = |cx: &mut gpui::AsyncApp, progress: f32| {
                let _ = this.update(cx, |this, cx| {
                    this.progress = progress;
                    cx.notify();
                });
            };
            let made = Self::build(&library, &title, &episodes, cx, &report).await;
            let _ = this.update(cx, |this, cx| {
                if this.job != job {
                    return;
                }
                match made {
                    Ok(name) => {
                        this.reset();
                        this.open = false;
                        this.library = None;
                        cx.emit(ImportEvent::Imported(name));
                    }
                    Err(notice) => {
                        this.phase = Phase::Preview;
                        this.notice = Some(notice.into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 作品を作って、本文を少しずつ書き、保存が済んで本棚に載るまで待つ。作品の名前を返す。
    async fn build(
        library: &Library,
        title: &str,
        episodes: &[Episode],
        cx: &mut gpui::AsyncApp,
        report: &dyn Fn(&mut gpui::AsyncApp, f32),
    ) -> Result<String, &'static str> {
        const FAILED: &str = "作品を作れませんでした。もう一度お試しください。";
        let name = (library.session())
            .map(|session| session.update(|shelf, _| shelf.create()))
            .ok_or(FAILED)?;
        let book = Book::open(
            library.worker(),
            name.clone(),
            library.clone(),
            || {},
            |_| {},
        );
        let mut waited = Duration::ZERO;
        while !book.is_opened() {
            if book.access() == Access::Stopped || waited >= WAIT {
                return Err(FAILED);
            }
            cx.background_executor().timer(STEP).await;
            waited += STEP;
        }
        if !title.is_empty() && !book.set_title(title.to_owned()) {
            return Err(FAILED);
        }
        let total: usize = (episodes.iter())
            .map(|episode| episode.scenes.iter().map(Vec::len).sum::<usize>())
            .sum();
        let (mut written, mut slice) = (0usize, Instant::now());
        for episode in episodes {
            let (_, homes) = book
                .begin_episode(&episode.title, episode.scenes.len())
                .ok_or(FAILED)?;
            for (home, scene) in homes.into_iter().zip(&episode.scenes) {
                for part in scene.chunks(CHUNK_PARAGRAPHS) {
                    if !book.append_paragraphs(home, part.to_vec()) {
                        return Err(FAILED);
                    }
                    written += part.len();
                    if slice.elapsed() >= SLICE {
                        report(cx, written as f32 / total.max(1) as f32);
                        cx.background_executor().timer(BREATH).await;
                        slice = Instant::now();
                    }
                }
            }
        }
        report(cx, 1.);
        // 保存が済み、本棚に載るまで待つ。手放すのは、そのあと
        let mut waited = Duration::ZERO;
        loop {
            let listed = library.session().is_some_and(|session| {
                session.read(|shelf| shelf.rows().iter().any(|row| row.name == name))
            });
            if book.is_saved() && listed && library.is_saved() {
                return Ok(name);
            }
            if waited >= SETTLE || book.access() == Access::Stopped {
                return Err("保存できませんでした。もう一度お試しください。");
            }
            cx.background_executor().timer(STEP).await;
            waited += STEP;
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.close(window, cx);
            cx.stop_propagation();
        }
    }

    fn spot(&self, key: &str) -> AnyElement {
        let cell = self
            .spots
            .borrow_mut()
            .entry(key.to_owned())
            .or_default()
            .clone();
        measured(cell)
    }

    // --- 描く ---

    fn note(&self, text: &str, cx: &App) -> AnyElement {
        div()
            .text_size(ui::SMALL)
            .text_color(ui::palette(cx).muted)
            .child(text.to_owned())
            .into_any_element()
    }

    fn row(&self, label: &'static str, control: AnyElement, cx: &App) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_size(ui::SMALL)
                    .text_color(ui::palette(cx).muted)
                    .child(label),
            )
            .child(control)
            .into_any_element()
    }

    /// 進み具合の細い線。
    fn bar(&self, cx: &App) -> AnyElement {
        let colors = ui::palette(cx);
        div()
            .id("import-progress")
            .h(px(4.))
            .w_full()
            .rounded(px(2.))
            .bg(colors.line)
            .child(
                div()
                    .h_full()
                    .w(relative(self.progress.clamp(0., 1.)))
                    .rounded(px(2.))
                    .bg(colors.text),
            )
            .into_any_element()
    }

    fn render_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = ui::palette(cx).clone();
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(ui::TITLE)
                    .font_weight(FontWeight::BOLD)
                    .child("読み込む"),
            )
            .child(
                ui::button("import-close", window, cx)
                    .relative()
                    .disabled(self.phase == Phase::Creating)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
                    .child(measured(self.close_spot.clone()))
                    .child("閉じる"),
            );
        let mut card = ui::menu(cx)
            .w(px(440.))
            .max_w(relative(1.))
            .max_h(relative(1.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(head);
        match self.phase {
            Phase::Choose => {
                card = card.child(self.note(
                    "ほかで書いたテキストを、新しい作品にします。読み込む前に、話と場面の分かれ方と字数を見られます。\
                     文字コードは UTF-8 と Shift_JIS を見分けます。",
                    cx,
                ));
                if let Some(notice) = self.notice.clone() {
                    card = card.child(div().id("import-notice").text_size(ui::SMALL).child(notice));
                }
                let file = ui::filled("import-file", window, cx)
                    .relative()
                    .on_click(cx.listener(|this, _, _, cx| this.choose_file(cx)))
                    .child(self.spot("import:file"))
                    .child("ファイルを選ぶ");
                let paste = ui::outlined("import-paste", window, cx)
                    .relative()
                    .on_click(cx.listener(|this, _, window, cx| this.paste(window, cx)))
                    .child(self.spot("import:paste"))
                    .child("貼り付ける");
                card = card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap(px(8.))
                        .child(paste)
                        .child(file),
                );
            }
            Phase::Reading | Phase::Splitting | Phase::Creating => {
                let (text, stoppable) = match self.phase {
                    Phase::Reading => ("ファイルを読んでいます。".to_owned(), true),
                    Phase::Splitting => (
                        format!("分け方を調べています（{}%）。", self.percent()),
                        true,
                    ),
                    _ => (
                        format!("作品を作っています（{}%）。", self.percent()),
                        false,
                    ),
                };
                card = card.child(self.note(&text, cx)).child(self.bar(cx));
                if stoppable {
                    card = card.child(
                        div().flex().justify_end().child(
                            ui::outlined("import-stop", window, cx)
                                .relative()
                                .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
                                .child(self.spot("import:stop"))
                                .child("やめる"),
                        ),
                    );
                }
            }
            Phase::Preview => card = self.render_preview(card, window, cx, &colors),
        }
        card.into_any_element()
    }

    fn percent(&self) -> u32 {
        (self.progress.clamp(0., 1.) * 100.).floor() as u32
    }

    fn render_preview(
        &mut self,
        mut card: gpui::Div,
        window: &mut Window,
        cx: &mut Context<Self>,
        colors: &ui::Palette,
    ) -> gpui::Div {
        let episodes = self.episodes.clone().unwrap_or_default();
        let (scenes, chars) = totals(&episodes);
        let lead = if self.title.is_empty() {
            "新しい作品にします。題名は、あとで決められます。".to_owned()
        } else {
            format!(
                "「{}」という新しい作品にします。",
                ui::shown_title(&self.title)
            )
        };
        card = card.child(self.note(&lead, cx));
        card = card.child(
            div()
                .id("import-summary")
                .text_size(ui::TEXT)
                .font_weight(FontWeight::BOLD)
                .child(format!(
                    "{}話・{}場面・{}字",
                    episodes.len(),
                    scenes,
                    group(chars)
                )),
        );
        let view = cx.weak_entity();
        let options = self.options;
        let episode_choice = ui::segments(
            "import-episodes",
            &[(false, "分けない"), (true, "「第1話」などの見出しで分ける")],
            options.split_episodes,
            {
                let view = view.clone();
                move |value, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        let options = ImportOptions {
                            split_episodes: value,
                            ..this.options
                        };
                        this.set_options(options, cx);
                    });
                }
            },
            window,
            cx,
        );
        let scene_choice = ui::segments(
            "import-scenes",
            &[(false, "分けない"), (true, "「＊」だけの行で分ける")],
            options.split_scenes,
            {
                let view = view.clone();
                move |value, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        let options = ImportOptions {
                            split_scenes: value,
                            ..this.options
                        };
                        this.set_options(options, cx);
                    });
                }
            },
            window,
            cx,
        );
        card = card
            .child(
                self.row(
                    "話の分け方",
                    div()
                        .relative()
                        .child(episode_choice)
                        .child(self.spot("import:episodes"))
                        .into_any_element(),
                    cx,
                ),
            )
            .child(
                self.row(
                    "場面の分け方",
                    div()
                        .relative()
                        .child(scene_choice)
                        .child(self.spot("import:scenes"))
                        .into_any_element(),
                    cx,
                ),
            );
        // 話ごとの場面の数と字数
        let mut list = div().id("import-list").flex().flex_col().gap(px(2.));
        for (index, episode) in episodes.iter().take(SHOWN_EPISODES).enumerate() {
            let name = if episode.title.is_empty() {
                "（題名なし）".to_owned()
            } else {
                ui::shown_title(&episode.title).to_owned()
            };
            list = list.child(
                div()
                    .id(("import-episode", index))
                    .flex()
                    .justify_between()
                    .gap(px(12.))
                    .text_size(ui::SMALL)
                    .child(div().min_w_0().truncate().child(name))
                    .child(div().flex_none().text_color(colors.muted).child(format!(
                        "{}場面・{}字",
                        episode.scenes.len(),
                        group(episode.chars)
                    ))),
            );
        }
        if episodes.len() > SHOWN_EPISODES {
            list = list.child(self.note(&format!("ほか{}話", episodes.len() - SHOWN_EPISODES), cx));
        }
        card = card.child(list);
        if let Some(notice) = self.notice.clone() {
            card = card.child(div().id("import-notice").text_size(ui::SMALL).child(notice));
        }
        let empty = chars == 0;
        if empty {
            card = card.child(self.note("読み込める本文がありません。", cx));
        }
        let stop = ui::outlined("import-stop", window, cx)
            .relative()
            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
            .child(self.spot("import:stop"))
            .child("やめる");
        let make = ui::filled("import-make", window, cx)
            .relative()
            .disabled(empty)
            .on_click(cx.listener(|this, _, _, cx| this.create(cx)))
            .child(self.spot("import:make"))
            .child("作品にする");
        card.child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(px(8.))
                .child(stop)
                .child(make),
        )
    }

    // --- 試験 ---

    pub fn probe(&self, set: &dyn Fn(&str, JsValue)) {
        set("importOpen", self.open.into());
        if !self.open {
            return;
        }
        set("importPhase", self.phase.id().into());
        set("importProgress", f64::from(self.progress).into());
        set(
            "importNotice",
            self.notice.as_ref().map(SharedString::to_string).into(),
        );
        set("importTitle", self.title.clone().into());
        let put = |item: &Object, key: &str, value: JsValue| {
            let _ = Reflect::set(item, &key.into(), &value);
        };
        let options = Object::new();
        put(&options, "scenes", self.options.split_scenes.into());
        put(&options, "episodes", self.options.split_episodes.into());
        set("importOptions", options.into());
        if let Some(episodes) = self
            .episodes
            .as_ref()
            .filter(|_| self.phase == Phase::Preview)
        {
            let (scenes, chars) = totals(episodes);
            let summary = Object::new();
            put(&summary, "episodes", (episodes.len() as f64).into());
            put(&summary, "scenes", (scenes as f64).into());
            put(&summary, "chars", (chars as f64).into());
            set("importSummary", summary.into());
            let rows = js_sys::Array::new();
            for episode in episodes.iter().take(SHOWN_EPISODES) {
                let row = Object::new();
                put(&row, "title", episode.title.clone().into());
                put(&row, "scenes", (episode.scenes.len() as f64).into());
                put(&row, "chars", (episode.chars as f64).into());
                rows.push(&row);
            }
            set("importEpisodes", rows.into());
        }
        let spots = Object::new();
        let add = |key: &str, at: Bounds<Pixels>| {
            let item = Object::new();
            put(&item, "x", f32::from(at.center().x).into());
            put(&item, "y", f32::from(at.center().y).into());
            put(&item, "w", f32::from(at.size.width).into());
            put(&item, "h", f32::from(at.size.height).into());
            put(&spots, key, item.into());
        };
        for (key, cell) in self.spots.borrow().iter() {
            let at = cell.get();
            if at.size.width > px(0.) {
                add(key, at);
            }
        }
        let close = self.close_spot.get();
        if close.size.width > px(0.) {
            add("import:close", close);
        }
        // 選択肢ごとの場所は、部品の幅を等分して出す
        for id in ["episodes", "scenes"] {
            let cell = self.spots.borrow().get(&format!("import:{id}")).cloned();
            if let Some(at) = cell
                .map(|cell| cell.get())
                .filter(|at| at.size.width > px(0.))
            {
                for (index, value) in ["off", "on"].iter().enumerate() {
                    let part = Bounds::new(
                        gpui::point(at.origin.x + at.size.width / 2. * index as f32, at.origin.y),
                        gpui::size(at.size.width / 2., at.size.height),
                    );
                    add(&format!("import:{id}:{value}"), part);
                }
            }
        }
        set("importSpots", spots.into());
    }
}

impl Render for ImportWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        // 窓が出ている間は、焦点を窓の中に置く（Esc を受けるため）
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        // もう出ていない所を、試験が押さないようにする
        self.spots
            .borrow()
            .values()
            .for_each(|at| at.set(Bounds::default()));
        self.close_spot.set(Bounds::default());
        let colors = ui::palette(cx).clone();
        let card = self.render_card(window, cx);
        let view = cx.weak_entity();
        div()
            .id("import-window")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event, window, cx| this.on_key(event, window, cx)))
            .child(
                div()
                    .id("import-shade")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(12.))
                    .bg(colors.shade)
                    .text_color(colors.text)
                    .font_family(ui::font(cx))
                    .text_size(ui::TEXT)
                    .block_mouse_except_scroll()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        let _ = view.update(cx, |this, cx| {
                            let early = this
                                .opened_at
                                .is_some_and(|at| at.elapsed() < Duration::from_millis(400));
                            if !early {
                                this.close(window, cx);
                            }
                        });
                    })
                    .child(
                        div()
                            .max_w(relative(1.))
                            .max_h(relative(1.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(card),
                    ),
            )
            .into_any_element()
    }
}

/// 場面の数と字数の合計。
fn totals(episodes: &[Episode]) -> (usize, usize) {
    (
        episodes.iter().map(|episode| episode.scenes.len()).sum(),
        episodes.iter().map(|episode| episode.chars).sum(),
    )
}

/// 3桁ごとに「,」を入れた数。
fn group(number: usize) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// ファイルを選ぶ窓を開き、選んだ `File`（選ばなければ `undefined`）で応える約束を返す。
///
/// 押した処理の中で呼ぶ。見えない入力欄を作って押し、答えが出たら取り除く。
fn pick_file() -> Option<Promise> {
    let document = web_sys::window()?.document()?;
    let input: web_sys::HtmlInputElement =
        document.create_element("input").ok()?.dyn_into().ok()?;
    input.set_type("file");
    input.set_accept(".txt,.text,text/plain");
    input.set_attribute("hidden", "").ok()?;
    let body = document.body()?;
    body.append_child(&input).ok()?;
    let target = input.clone();
    let promise = Promise::new(&mut |resolve, _| {
        let done = {
            let input = target.clone();
            let resolve = resolve.clone();
            Closure::once_into_js(move || {
                let file = input.files().and_then(|files| files.get(0));
                input.remove();
                let _ = resolve.call1(&JsValue::NULL, &file.map_or(JsValue::UNDEFINED, Into::into));
            })
        };
        let _ = target.add_event_listener_with_callback("change", done.unchecked_ref());
        let _ = target.add_event_listener_with_callback("cancel", done.unchecked_ref());
    });
    input.click();
    Some(promise)
}

/// ファイルを文字にする。読めなければ、利用者に見せる知らせ。
async fn read_text(file: &web_sys::File) -> Result<String, &'static str> {
    const UNREADABLE: &str =
        "このファイルは、文字として読めません。UTF-8 か Shift_JIS のテキストを選んでください。";
    if file.size() > MAX_BYTES {
        return Err("ファイルが大きすぎます。32MB までのテキストを選んでください。");
    }
    let buffer = JsFuture::from(file.array_buffer())
        .await
        .map_err(|_| "ファイルを読めませんでした。もう一度お試しください。")?;
    let bytes = Uint8Array::new(&buffer).to_vec();
    platform_web::decode::decode(&bytes).map_err(|_| UNREADABLE)
}

#[cfg(test)]
mod tests {
    use super::group;

    #[test]
    fn numbers_are_grouped_by_three_digits() {
        assert_eq!(group(0), "0");
        assert_eq!(group(999), "999");
        assert_eq!(group(1_000), "1,000");
        assert_eq!(group(1_234_567), "1,234,567");
    }
}
