use std::{collections::VecDeque, ops::Range, sync::Arc, time::Duration};

use gpui::{
    App, Bounds, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, FontId,
    MouseDownEvent, Pixels, Point, ScrollEvent, ScrollSource, Subscription, Task, Window, px,
};
use model::clean;
use tategaki::{Affinity, Edit, Editor, Movement, Pos, Typesetter, Viewpoint};
use web_time::Instant;

use crate::{
    bar::Bar,
    geometry::{Follow, Page, Split, follow},
    menu::Menu,
    tools::{Copied, Tools},
    words,
};

/// 本文の持ち主。
pub trait Manuscript: 'static {
    /// 書き換えを記録にし、書いた文字の終わりの位置を返す。記録にできなければ `None`。
    fn write(&self, edit: &Edit) -> Option<Pos>;

    /// 今の本文を渡す。
    fn read(&self, read: &mut dyn FnMut(&[Arc<model::Paragraph>]));

    /// 開き直したときにカーソルを置く所。無ければ（空の本文など）先頭。
    fn resume(&self) -> Option<Pos> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Writable,
    /// すぐに書けるようになる見込み。打鍵はためておき、書けるようになったら順に入れる
    Waiting,
    ReadOnly,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub vertical: bool,
    pub font_size: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    Edited,
    CopyFailed,
    /// クリップボードを読めなかった。ブラウザか利用者が断ったときなど。`finger` は、指で押したか
    PasteFailed {
        finger: bool,
    },
    /// クリップボードに文字が無かった
    NothingToPaste,
}

/// 指で払う送りが、今どの段か。写しの gpui は、指を離したあとの勢いも、指の送りと同じ `on_scroll` に渡す。
///
/// 届く順は、指を置いて動かす間が `Started`・`Moved`、離すときが `Ended`、そのあとの勢いが `Moved`、
/// 勢いの最後が `Ended`。指で勢いを止めたときは、`Ended` のあとに `Started` が来る。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Flick {
    /// 指も勢いも無い
    #[default]
    Rest,
    /// 指が置かれている
    Finger,
    /// 指を離した。次に `Moved` が来れば、勢い
    Released,
    /// 離したあとの勢いで動いている
    Coasting,
    /// カーソルを見せる頼みが出たので、勢いの送りは捨てている。次に指が置かれるまで続く
    Dropped,
}

impl Flick {
    /// 次の送りの段。
    fn next(self, phase: gpui::TouchPhase) -> Self {
        use gpui::TouchPhase::{Cancelled, Ended, Moved, Started};
        match (phase, self) {
            (Started, _) => Self::Finger,
            (Moved, Self::Released) => Self::Coasting,
            (Moved, now) => now,
            (Ended, Self::Finger) => Self::Released,
            (Ended | Cancelled, _) => Self::Rest,
        }
    }

    /// カーソルを見せる頼みが出たあとの段。勢いが来る（かもしれない）間なら、捨てる。
    fn after_want(self) -> Self {
        match self {
            Self::Released | Self::Coasting => Self::Dropped,
            now => now,
        }
    }
}

/// 書き換える所。
enum Place {
    /// 変換中の文字か、選択
    Current,
    At(Range<Pos>),
    /// 選択を、前と後ろに広げた所（UTF-16 の長さ）。
    ///
    /// ブラウザは、ためてある文字も入ったつもりで、カーソルからの近さで指してくる
    Around(usize, usize),
}

/// [`Mode::Waiting`] の間の操作。
enum Waiting {
    Insert(Place, String),
    Compose(Place, String, Option<Range<usize>>),
    Unmark,
    Delete(bool),
    Emphasize(bool),
    Ruby(String),
    Undo,
    Redo,
}

/// 長い段落の組み残りを、1コマに組む時間の上限。1つ組むたびに測るので、少し超えることがある。
const REST_BUDGET: Duration = Duration::from_millis(4);

/// 自動の試験と計測が読む値。時間はミリ秒。
#[derive(Clone, Copy, Debug, Default)]
pub struct Probe {
    /// 打鍵を受けてから、記録にして組み直すまで
    pub handle: f64,
    /// 打鍵を受けてから、描き終えるまで
    pub edit: f64,
    pub paint: f64,
    /// 描く前に、送るのにかかった時間
    pub scroll: f64,
    /// 最後に面の大きさや組み方が変わったとき、組み直すのにかかった時間
    pub fit: f64,
    pub paints: u32,
    /// 右の拡大の面を、行に沿って動かした回数
    pub shifts: u32,
    /// 今描いた絵が、位置が決まったあとの所へ寄せている途中のもの
    pub gliding: bool,
    pub glyphs: usize,
    /// 描いた字形のうち、字形番号0（四角）のもの。文字表に無い字
    pub notdef: usize,
    /// 描いた字形の番号と位置から作る指紋。1つでも動くと変わる
    pub layout: u64,
    /// 描いたときの位置。カーソル、変換中の文字のはじめ、道具の帯の左上
    pub(crate) caret: Option<Point<Pixels>>,
    /// 左の引きの面に描いたカーソル
    pub(crate) pulled_caret: Option<Point<Pixels>>,
    /// 選択の帯と、変換中の線のはじめ。右の面、左の面の順
    pub(crate) bands: [Option<Point<Pixels>>; 2],
    pub(crate) lines: [Option<Point<Pixels>>; 2],
    pub(crate) marked: Option<Point<Pixels>>,
    pub(crate) tools: Option<Point<Pixels>>,
    pub(crate) bar: Option<Bounds<Pixels>>,
}

/// カーソルの位置が変わったとき、前に見えていた所から今の所へ寄せる動き。
///
/// `block` と `inline` は、動き始めの、今の位置からのずれ（本文の長さ）。時間とともに 0 へ寄る。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Glide {
    block: f32,
    inline: f32,
    since: Instant,
}

/// 動きの長さ（ミリ秒）
const GLIDE_MS: f64 = 120.;

impl Glide {
    /// いまの、ずれの残り（0 から 1 の割合をかけたもの）。
    fn left(&self) -> Option<(f32, f32)> {
        let t = (milliseconds(self.since) / GLIDE_MS).min(1.) as f32;
        if t >= 1. {
            return None;
        }
        let rest = (1. - t).powi(3);
        Some((self.block * rest, self.inline * rest))
    }
}

/// 答えが来るまで押し直しを断る時間。これを過ぎたら、答えが来なくても押し直せる
const ASKING: Duration = Duration::from_secs(3);

/// クリップボードへの頼み。番号と始めた時刻を持つ。
///
/// 始めてから [`ASKING`] 以内の押し直しは断る（連打で2回貼らない・切らないため）。
/// 過ぎたら、新しい番号で頼み直せる。前の番号の答えは、あとから来ても捨てる。
#[derive(Default)]
pub(crate) struct Asking {
    current: Option<(u64, Instant)>,
    last: u64,
}

impl Asking {
    /// 頼みを始める。まだ待っている頼みがあれば `None`。
    pub fn start(&mut self) -> Option<u64> {
        self.start_at(Instant::now())
    }

    fn start_at(&mut self, now: Instant) -> Option<u64> {
        if let Some((_, since)) = self.current
            && now.saturating_duration_since(since) < ASKING
        {
            return None;
        }
        self.last += 1;
        self.current = Some((self.last, now));
        Some(self.last)
    }

    /// 答えが来た。今の頼みの答えなら `true`（終わりにする）。押し直したあとの、前の頼みの答えは `false`。
    pub fn finish(&mut self, id: u64) -> bool {
        let current = self.current.is_some_and(|(now, _)| now == id);
        if current {
            self.current = None;
        }
        current
    }
}

pub struct EditorView {
    manuscript: Box<dyn Manuscript>,
    pub(crate) editor: Editor,
    mode: Mode,
    waiting: VecDeque<Waiting>,
    /// 改行と空白を除いた字数
    count: usize,
    pub(crate) focus: FocusHandle,
    _blurred: Subscription,
    style: Style,
    /// 本文を押して書く面。キーボードで分けているときは、右の拡大の面
    pub(crate) page: Option<Page>,
    /// キーボードに隠れた高さ。あれば、書ける縦書きを、左の引きと右の拡大に分ける
    split: Option<Pixels>,
    /// 分けているときの左の引きの面。`pull_base` は、描くときに位置を決める前のもの
    pub(crate) pull: Option<Page>,
    pull_base: Option<Page>,
    /// 本文を置く、左右を合わせた全体の面
    pub(crate) area: Bounds<Pixels>,
    /// 右の拡大の面が写している、行に沿う位置
    shift: f32,
    /// なぞって送った、まだ字の大きさに満たない長さ
    carry: f32,
    pub(crate) font: Option<FontId>,
    /// 次に描くとき、カーソルを見える位置へ、どの決まりで動かすか
    reveal: Option<Follow>,
    /// 位置が決まったあと、描くときだけ前の位置から寄せている動き
    glide: Option<Glide>,
    /// 直前の操作で飾りが変わった所。次に描くとき、カーソルの代わりにここを見せる
    changed_mark: Option<Pos>,
    /// ブラウザで変換が続いている。打鍵は変換のもので、操作にしない
    pub(crate) converting: bool,
    /// 編集をほかへ移す前に入れた、変換の途中の文字と、その範囲。
    ///
    /// ブラウザの変換はまだ続くので、続きが届いたら、足さずにここを書き換える
    taken: Option<(Range<Pos>, String)>,
    /// ドラッグで選んでいる間の、指している位置
    dragging: Option<Point<Pixels>>,
    /// 本文の長押しを受けている。離すまで続く
    pub(crate) holding: bool,
    /// ドラッグで端の外に出て、送り続けている
    rolling: bool,
    /// 指で払う送りの段。勢いで動いている間に打つと、勢いを捨てる
    flick: Flick,
    pub(crate) tools: Tools,
    /// 最後に本文を押したのが指か。指なら、道具の帯に貼り付けなど、メニューの代わりを出す
    pub(crate) finger: bool,
    /// クリップボードの答えを待っている。待つ間にもう一度押しても、2回は貼らない・切らない
    pub(crate) pasting: Asking,
    cutting: Asking,
    /// 指で押して置いたカーソルの位置。そこを押し直すと、選んでいないときの帯を出す
    placed: Option<Pos>,
    /// キーボードが出ているか。閉じたら、選んでいないときの帯を消す
    keyboard: bool,
    pub(crate) menu: Option<Menu>,
    pub(crate) bar: Bar,
    /// 前に描いてから、送るのにかかった時間（ミリ秒）
    pub(crate) scrolling: f64,
    pub(crate) edited_at: Option<Instant>,
    pub(crate) probe: Probe,
}

impl EventEmitter<EditorEvent> for EditorView {}

impl Focusable for EditorView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// 組めないのはフォントが壊れているときだけで、そのときは描かずに続ける。
pub(crate) fn report<T>(result: Result<T, impl std::fmt::Debug>) -> Option<T> {
    result
        .inspect_err(|error| log::error!("組めません：{error:?}"))
        .ok()
}

pub(crate) fn milliseconds(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.
}

fn count(text: &str) -> usize {
    text.chars().filter(|ch| !ch.is_whitespace()).count()
}

impl EditorView {
    /// `font` は本文のフォント。`ui::BODY` の名前で gpui にも登録しておく。
    pub fn new(
        font: Vec<u8>,
        manuscript: impl Manuscript,
        style: Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let blurred = cx.on_blur(&focus, window, Self::on_blur);
        let page = Page::new(Bounds::default(), style.vertical, style.font_size, false);
        let typesetter = Typesetter::new(font, page.metrics()).expect("本文のフォントを読める");
        Self {
            manuscript: Box::new(manuscript),
            editor: Editor::new(&[], typesetter),
            mode: Mode::ReadOnly,
            waiting: VecDeque::new(),
            count: 0,
            focus,
            _blurred: blurred,
            style,
            page: None,
            split: None,
            pull: None,
            pull_base: None,
            area: Bounds::default(),
            shift: 0.,
            carry: 0.,
            font: None,
            reveal: None,
            glide: None,
            changed_mark: None,
            converting: false,
            taken: None,
            dragging: None,
            holding: false,
            rolling: false,
            flick: Flick::default(),
            tools: Tools::default(),
            finger: false,
            pasting: Asking::default(),
            cutting: Asking::default(),
            placed: None,
            keyboard: false,
            menu: None,
            bar: Bar::default(),
            scrolling: 0.,
            edited_at: None,
            probe: Probe::default(),
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// 改行と空白を除いた字数。変換の途中の文字は数えない。
    pub fn character_count(&self) -> usize {
        self.count
    }

    pub fn can_undo(&self) -> bool {
        self.can_type() && self.editor.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.can_type() && self.editor.can_redo()
    }

    /// 変換の途中の文字があるか。
    pub fn is_composing(&self) -> bool {
        self.editor.marked().is_some()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn style(&self) -> Style {
        self.style
    }

    pub fn set_style(&mut self, style: Style, cx: &mut Context<Self>) {
        if self.style != style {
            self.style = style;
            cx.notify();
        }
    }

    /// キーボードに隠れた高さ（隠れていなければ `None`）を受ける。
    ///
    /// 書ける縦書きのときだけ、画面を左の引きと右の拡大に分ける。
    pub fn set_split(&mut self, hidden: Option<Pixels>, cx: &mut Context<Self>) {
        if self.split != hidden {
            self.split = hidden;
            cx.notify();
        }
    }

    /// キーボードが出ているかを受ける。閉じたら、選んでいないときの帯を消す。
    pub fn set_keyboard(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.keyboard && !open && self.tools.bare {
            self.tools.close();
            cx.notify();
        }
        self.keyboard = open;
    }

    /// 今、左右に分けるなら、隠れた高さ。
    fn splitting(&self) -> Option<f32> {
        let hidden = self.split?;
        (self.style.vertical && self.can_type()).then(|| f32::from(hidden))
    }

    /// 左の引きと右の拡大に分けているか。
    pub(crate) fn is_split(&self) -> bool {
        self.pull_base.is_some()
    }

    /// 左の引きの面に指があるか。
    pub(crate) fn in_pull(&self, position: Point<Pixels>) -> bool {
        match (self.pull, self.page) {
            (Some(_), Some(page)) => position.x < page.bounds.left(),
            _ => false,
        }
    }

    pub fn probe(&self) -> Probe {
        self.probe
    }

    pub fn text(&self) -> String {
        let document = self.editor.document();
        document.text_in(document.start()..document.end())
    }

    // --- 本文の持ち主とのやりとり ---

    /// 別の本文を開き、カーソルを [`Manuscript::resume`] の所に置いて見せる。変換を受ける入力欄の写しも、開いた本文にそろえる。
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_bar();
        let editor = &mut self.editor;
        let at = self.manuscript.resume();
        self.manuscript.read(&mut |body| editor.open_at(body, at));
        self.want(Follow::Center);
        self.count = count(&self.text());
        window.notify_text_input_changed(&self.focus);
        cx.emit(EditorEvent::Edited);
        cx.notify();
    }

    /// 今の位置（カーソルと表示の先頭）。場面を離れるときに覚える。
    pub fn viewpoint(&self) -> Option<Viewpoint> {
        self.editor.viewpoint()
    }

    /// 別の場面の本文を開く。`at` があればその位置から、無ければ [`Self::open`] と同じにする。
    pub fn open_at_viewpoint(
        &mut self,
        at: Option<&Viewpoint>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = at else {
            return self.open(window, cx);
        };
        self.drop_bar();
        let editor = &mut self.editor;
        self.manuscript
            .read(&mut |body| editor.open_at_viewpoint(body, at));
        // 表示の先頭は戻した。カーソルが見えない所にあるときだけ、真ん中に置き直す
        self.want(Follow::Edge);
        self.count = count(&self.text());
        window.notify_text_input_changed(&self.focus);
        cx.emit(EditorEvent::Edited);
        cx.notify();
    }

    /// 場面を離れるとき、元に戻す控えを持ち出す。別の場面を開く前に呼ぶ。
    pub fn shelve(&mut self) -> tategaki::Shelved {
        self.editor.shelve()
    }

    /// 持ち出した控えを戻す。開いている本文が、持ち出したときと同じときだけ戻り、真を返す。
    pub fn resume(&mut self, shelved: tategaki::Shelved, cx: &mut Context<Self>) -> bool {
        let editor = &mut self.editor;
        let (mut back, mut shelved) = (false, Some(shelved));
        self.manuscript.read(&mut |body| {
            if let Some(shelved) = shelved.take() {
                back = editor.resume(shelved, body);
            }
        });
        cx.notify();
        back
    }

    /// 持ち主の側で変わった本文を取り込む。変換を受ける入力欄の写しも、取り込んだ本文にそろえる。
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = &mut self.editor;
        self.manuscript.read(&mut |body| editor.refresh(body));
        self.renew_bar();
        self.count = count(&self.text());
        window.notify_text_input_changed(&self.focus);
        cx.emit(EditorEvent::Edited);
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        match mode {
            Mode::Writable => {
                // 書けない間に変換が確定していたら、その文字を先に入れる
                for step in std::mem::take(&mut self.waiting) {
                    self.run(step);
                }
                self.changed(window, cx);
            }
            Mode::Waiting => {}
            Mode::ReadOnly => {
                self.waiting.clear();
                self.taken = None;
                // 入れられなかった変換の途中の文字は、画面からも消す
                let _ = self.editor.insert(None, "");
                self.tools.close();
            }
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    /// 変換が終わったので、途中の文字が残っていれば本文に入れる。
    pub(crate) fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.converting = false;
        self.taken = None;
        if self.editor.marked().is_some() {
            self.act(Waiting::Unmark, window, cx);
        }
    }

    /// メニューや題名の欄へ入力先が移った。変換の終わりはもう本文に届かないので、ここで入れる。
    ///
    /// ウィンドウが裏に回っただけのときは、変換が続くことがあるので、そのまま待つ。
    fn on_blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            self.confirm(window, cx);
        }
    }

    /// 変換の途中の文字を、今すぐ本文に入れる。編集をほかへ移す前に呼ぶ。
    ///
    /// ブラウザの変換は止められないので、権利が戻れば続きが届く。
    pub fn take_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let marked = self.editor.marked();
        let Some(marked) = marked.filter(|_| self.mode == Mode::Writable) else {
            return;
        };
        let document = self.editor.document();
        let start = document.pos_to_utf16(marked.start);
        let text = document.text_in(marked);
        self.act(Waiting::Unmark, window, cx);
        if self.editor.marked().is_none() {
            let document = self.editor.document();
            let end = start + text.encode_utf16().count();
            let range = document.pos_from_utf16(start)..document.pos_from_utf16(end);
            self.taken = Some((range, text));
        }
    }

    /// 書けるならすぐ行い、待っているなら、ためておく。
    fn act(&mut self, step: Waiting, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(step, Waiting::Compose(..)) {
            self.taken = None;
        }
        match self.mode {
            Mode::ReadOnly => return,
            Mode::Waiting => {
                // 変換の途中の文字は記録にしないので、待たずに見せる
                let shown = matches!(step, Waiting::Compose(..)) && self.waiting.is_empty();
                if shown {
                    self.run(step);
                } else {
                    let step = self.relative(step);
                    self.waiting.push_back(step);
                }
            }
            Mode::Writable => {
                self.edited_at = Some(Instant::now());
                self.run(step);
            }
        }
        self.changed(window, cx);
    }

    /// ためる間に位置が動いても合うよう、範囲を選択からの近さに直す。
    fn relative(&self, step: Waiting) -> Waiting {
        let around = |place| {
            let Place::At(range) = place else {
                return place;
            };
            let document = self.editor.document();
            let selection = self.editor.selection();
            let units = |pos| document.pos_to_utf16(pos);
            let before = units(selection.start).saturating_sub(units(range.start));
            let after = units(range.end).saturating_sub(units(selection.end));
            Place::Around(before, after)
        };
        match step {
            Waiting::Insert(place, text) => Waiting::Insert(around(place), text),
            Waiting::Compose(place, text, selected) => {
                Waiting::Compose(around(place), text, selected)
            }
            step => step,
        }
    }

    fn resolve(&self, place: Place) -> Option<Range<Pos>> {
        match place {
            Place::Current => None,
            Place::At(range) => Some(range),
            Place::Around(before, after) => {
                let document = self.editor.document();
                let selection = self.editor.selection();
                let start = document.pos_to_utf16(selection.start);
                let end = document.pos_to_utf16(selection.end);
                let start = document.pos_from_utf16(start.saturating_sub(before));
                Some(start..document.pos_from_utf16(end + after))
            }
        }
    }

    fn run(&mut self, step: Waiting) {
        let edit = match step {
            Waiting::Insert(place, text) => {
                let range = self.resolve(place);
                self.editor.insert(range, &text)
            }
            Waiting::Compose(place, text, selected) => {
                let range = self.resolve(place);
                self.editor.compose(range, &text, selected)
            }
            Waiting::Unmark => self.editor.unmark(),
            Waiting::Delete(forward) => report(self.editor.delete(forward)).flatten(),
            Waiting::Emphasize(on) => report(self.editor.emphasize(on)).flatten(),
            Waiting::Ruby(reading) => report(self.editor.ruby(&reading)).flatten(),
            Waiting::Undo => self.editor.undo(),
            Waiting::Redo => self.editor.redo(),
        };
        self.changed_mark = edit.as_ref().and_then(|edit| self.first_changed_mark(edit));
        self.record(edit);
    }

    /// 飾りだけを変える書き換えなら、変わるはじめの所。カーソルが動かないので、代わりにそこを見せる。
    fn first_changed_mark(&self, edit: &Edit) -> Option<Pos> {
        let marks = edit.marks.as_ref()?;
        let document = self.editor.document();
        if document.text_in(edit.start..edit.end) != edit.text {
            return None;
        }
        let first = document.locate(edit.start).0;
        let last = document.locate(edit.end).0;
        (first..=last).find_map(|index| {
            let old = document.paragraphs()[index].marks();
            let new = marks.iter().filter(|(line, _)| first + line == index);
            let new: Vec<_> = new.map(|(_, mark)| mark).collect();
            let added = new.iter().filter(|mark| !old.contains(mark)).copied();
            let removed = old.iter().filter(|mark| !new.contains(mark));
            let at = added.chain(removed).map(|mark| mark.range.start).min()?;
            Some(document.at(index, at))
        })
    }

    /// エディタの返した書き換えを記録にする。
    fn record(&mut self, edit: Option<Edit>) {
        let mut next = edit;
        while let Some(edit) = next {
            let removed = self.editor.document().text_in(edit.start..edit.end);
            next = match self.manuscript.write(&edit) {
                Some(end) => {
                    let mut follow = None;
                    let editor = &mut self.editor;
                    self.manuscript
                        .read(&mut |body| follow = editor.done(&edit, end, body));
                    self.count = (self.count + count(&edit.text)).saturating_sub(count(&removed));
                    follow
                }
                None => {
                    self.editor.keep(&edit);
                    None
                }
            };
        }
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(edited) = self.edited_at {
            // 組み直す時間も含めて測る。結果は描画でそのまま使う
            report(self.editor.caret());
            self.probe.handle = milliseconds(edited);
        }
        self.want(Follow::Typing);
        self.tools.close();
        self.placed = None;
        self.drop_bar();
        window.notify_text_input_changed(&self.focus);
        window.invalidate_character_coordinates();
        cx.emit(EditorEvent::Edited);
        cx.notify();
    }

    /// カーソルが動いた。決まった所に置く。本文を押して動いたときは [`Self::touched`]。
    pub(crate) fn moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.want(Follow::Center);
        self.changed_mark = None;
        self.taken = None;
        self.tools.close();
        self.placed = None;
        window.notify_text_selection_changed(&self.focus);
        window.invalidate_character_coordinates();
        cx.notify();
    }

    /// 本文を押す・長押し・なぞって選ぶで、カーソルが動いた。指の下の字が逃げないよう、見えている限り動かさない。
    pub(crate) fn touched(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.moved(window, cx);
        self.reveal = Some(Follow::Edge);
    }

    /// 次に描くとき、カーソルを見せる頼み。置き直す頼みが1つでもあれば、それに従う。
    ///
    /// 指を離したあとの勢いで動いている間なら、その勢いは捨てる。残すと、次のコマの勢いが、見せたカーソルをまた画面の外へ動かす（#212）。
    fn want(&mut self, rule: Follow) {
        self.flick = self.flick.after_want();
        self.reveal = Some(self.reveal.map_or(rule, |old| old.merge(rule)));
    }

    // --- 操作 ---

    pub(crate) fn insert(
        &mut self,
        range: Option<Range<Pos>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.converting = false;
        let text = clean(text);
        let place = range.map_or(Place::Current, Place::At);
        self.act(Waiting::Insert(place, text), window, cx);
    }

    pub(crate) fn compose(
        &mut self,
        range: Option<Range<Pos>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.converting = !text.is_empty();
        let taken = self.taken.clone().filter(|_| range.is_none());
        let taken = taken.filter(|_| self.waiting.is_empty());
        let mut place = range.map_or(Place::Current, Place::At);
        let mut dropped = None;
        if let Some((range, _)) = taken {
            if text.is_empty() {
                dropped = Some(range);
            } else if self.editor.marked().is_none() && self.still_taken() {
                place = Place::At(range);
            }
        }
        let step = Waiting::Compose(place, text.to_owned(), selected);
        self.act(step, window, cx);
        // 先に入れた文字まで取り消したので、本文からも消す
        if let Some(range) = dropped.filter(|_| self.still_taken()) {
            self.act(Waiting::Insert(Place::At(range), String::new()), window, cx);
        }
    }

    /// 先に入れた文字が、今もそのままあるか。
    fn still_taken(&self) -> bool {
        let document = self.editor.document();
        let taken = self.taken.as_ref();
        taken.is_some_and(|(range, text)| document.text_in(range.clone()) == *text)
    }

    pub(crate) fn delete(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.act(Waiting::Delete(forward), window, cx);
    }

    pub(crate) fn emphasize(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.act(Waiting::Emphasize(on), window, cx);
    }

    /// 選んだ文字にルビを付ける。読みが空なら外す。
    pub(crate) fn ruby(&mut self, reading: String, window: &mut Window, cx: &mut Context<Self>) {
        self.act(Waiting::Ruby(reading), window, cx);
    }

    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.act(Waiting::Undo, window, cx);
    }

    pub fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.act(Waiting::Redo, window, cx);
    }

    pub(crate) fn go(
        &mut self,
        movement: Movement,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        report(self.editor.move_by(movement, extend));
        self.moved(window, cx);
    }

    pub(crate) fn turn_page(
        &mut self,
        forward: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.page else {
            return;
        };
        let movement = if forward {
            Movement::NextLine
        } else {
            Movement::PreviousLine
        };
        // 前の画面の行を1つ残して、続きを追えるようにする
        let lines = (page.text_extent() / page.pitch()).floor() as usize;
        for _ in 1..lines.max(2) {
            report(self.editor.move_by(movement, extend));
        }
        self.moved(window, cx);
    }

    pub(crate) fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.select_all();
        self.moved(window, cx);
        self.reveal = None;
    }

    pub(crate) fn unselect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let head = self.editor.head();
        self.editor.select(head..head);
        self.touched(window, cx);
    }

    fn selected_text(&self) -> Option<String> {
        let text = self.editor.document().text_in(self.editor.selection());
        (!text.is_empty()).then_some(text)
    }

    /// クリップボードへ書けたかは、あとで分かる（https でなかったり、ブラウザが断ったりする）。
    fn write_clipboard(text: String, cx: &mut Context<Self>) -> Task<bool> {
        let written = cx.write_to_clipboard_async(ClipboardItem::new_string(text));
        cx.spawn(async move |view, cx| {
            let result = written.await;
            if let Err(error) = &result {
                log::warn!("コピーできません：{error:#}");
                view.update(cx, |_, cx| cx.emit(EditorEvent::CopyFailed))
                    .ok();
            }
            result.is_ok()
        })
    }

    pub(crate) fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(written) = self.write_selection(cx) {
            written.detach();
        }
    }

    /// 選んだ文を写し、写せたかを返す。選んでいなければ `None`。
    pub(crate) fn write_selection(&mut self, cx: &mut Context<Self>) -> Option<Task<bool>> {
        let text = self.selected_text()?;
        Some(Self::write_clipboard(text, cx))
    }

    /// コピーできたと分かってから消す。できなかったり、待つ間に選択や本文が変わったりしたら消さない。
    ///
    /// 答えを待つ間にもう一度頼まれても、2回は切らない。答えが3秒たっても来なければ、頼み直せる。
    pub(crate) fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_type() {
            return self.copy(cx);
        }
        let Some(text) = self.selected_text() else {
            return;
        };
        let Some(id) = self.cutting.start() else {
            return;
        };
        let selection = self.editor.selection();
        let written = Self::write_clipboard(text.clone(), cx);
        cx.spawn_in(window, async move |view, cx| {
            let written = written.await;
            view.update_in(cx, |view, window, cx| {
                if !view.cutting.finish(id) {
                    return;
                }
                let same = view.editor.selection() == selection;
                if written && same && view.selected_text().as_ref() == Some(&text) {
                    view.delete(false, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    // --- 指す・送る ---

    pub(crate) fn click(&mut self, position: Point<Pixels>, extend: bool) {
        if let Some(page) = self.page {
            self.click_in(&page, position, extend);
        }
    }

    fn click_in(&mut self, page: &Page, position: Point<Pixels>, extend: bool) {
        let (block, inline) = page.to_text(position);
        report(self.editor.click(block, inline, extend));
    }

    fn select_word(&mut self) {
        let document = self.editor.document();
        let index = document.locate(self.editor.head()).0;
        let boundaries = words::boundaries(document.paragraphs()[index].text());
        report(self.editor.select_word(boundaries.as_deref()));
    }

    pub(crate) fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.land();
        self.finger = window.last_input_was_touch();
        self.tools.swap.mark_near(Instant::now(), event.position);
        if event.click_count == 1 && self.show_tools_again(event.position, cx) {
            return;
        }
        // 指で、カーソルのある所をもう一度軽く押したら、貼り付けなどの帯を出す。出ていれば消す。
        // 空の作品ではどこを押してもカーソルの所になるので、消さないと、押しても帯が残り続ける
        let again = self.finger
            && !self.tools.bare
            && event.click_count == 1
            && self.hits_caret(event.position)
            && (self.keyboard || self.placed == Some(self.editor.head()));
        if self.can_type() {
            // 面を送ると止まるので、押すたびに頼む。iPhone では、指を離した処理の中で頼まないと出ない
            window.request_virtual_keyboard();
        }
        self.confirm(window, cx);
        if let (Some(pull), true) = (self.pull, self.in_pull(event.position)) {
            // 左の引きでは、押した字にカーソルを置くだけ。右がそこを写す
            self.click_in(&pull, event.position, false);
            self.moved(window, cx);
            return;
        }
        match event.click_count {
            2 => {
                self.click(event.position, false);
                self.select_word();
            }
            3 => {
                self.click(event.position, false);
                let document = self.editor.document();
                let index = document.locate(self.editor.head()).0;
                let paragraph = document.at(index, 0)..document.at(index, usize::MAX);
                self.editor.select(paragraph);
            }
            _ => {
                self.click(event.position, event.modifiers.shift);
                self.dragging = Some(event.position);
            }
        }
        self.touched(window, cx);
        self.tools.bare = again && event.click_count == 1 && !event.modifiers.shift;
        // 帯を出すのは、指で置いたカーソルの所を押し直したとき。新しい作品の先頭を、初めて1回押しただけでは出さない
        self.placed = (self.finger && event.click_count == 1 && !event.modifiers.shift)
            .then(|| self.editor.head());
    }

    /// 選んでいなくて、`position` がカーソルのある所か。
    fn hits_caret(&mut self, position: Point<Pixels>) -> bool {
        let Some(page) = self.page else {
            return false;
        };
        let selection = self.editor.selection();
        if selection.start != selection.end || self.editor.marked().is_some() || self.converting {
            return false;
        }
        let (block, inline) = page.to_text(position);
        let hit = report(self.editor.hit(block, inline));
        hit.is_some_and(|(pos, _)| pos == self.editor.head())
    }

    /// 指を長く置いたら、その単語を選ぶ。動かすと選ぶ範囲が伸びる。
    pub(crate) fn on_long_press(
        &mut self,
        event: &gpui::LongPressEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui::TouchPhase::{Cancelled, Ended};
        self.holding = !matches!(event.phase, Ended | Cancelled);
        match event.phase {
            gpui::TouchPhase::Started => {
                window.prevent_default();
                window.focus(&self.focus, cx);
                self.finger = true;
                self.confirm(window, cx);
                self.click(event.start_position, false);
                self.select_word();
                self.touched(window, cx);
                // 選べる単語が無い所（空の作品、空の段落、行の無い所）では、貼り付けなどの帯を出す
                let selection = self.editor.selection();
                self.tools.bare = selection.start == selection.end;
            }
            gpui::TouchPhase::Moved => {
                self.dragging = Some(event.position);
                self.drag(window, cx);
            }
            Ended | Cancelled => {
                // 指の下に出た「貼り付け」などを、離してすぐ続けて押したことにしない
                self.tools.swap.mark_near(Instant::now(), event.position);
                self.release(cx);
                cx.notify();
            }
        }
    }

    pub(crate) fn is_dragging(&self) -> bool {
        self.dragging.is_some()
    }

    pub(crate) fn drag_to(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dragging = Some(position);
        self.drag(window, cx);
    }

    pub(crate) fn release(&mut self, cx: &mut Context<Self>) {
        if self.dragging.take().is_some() {
            cx.notify();
        }
        self.let_go(cx);
    }

    fn drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(position), Some(page)) = (self.dragging, self.page) else {
            return;
        };
        let outside = page.outside(position);
        if outside != 0. {
            // 離れるほど速く送る
            let step = (outside * 0.25).clamp(-page.pitch(), page.pitch());
            report(self.editor.scroll_by(step));
            if !self.rolling {
                self.rolling = true;
                cx.on_next_frame(window, |view, window, cx| {
                    view.rolling = false;
                    view.drag(window, cx);
                });
            }
        }
        let inside = Point {
            x: position.x.clamp(page.bounds.left(), page.bounds.right()),
            y: position.y.clamp(page.bounds.top(), page.bounds.bottom()),
        };
        self.click(inside, true);
        self.touched(window, cx);
        // 端の行は、はみ出している間は自分で送る
        if outside != 0. {
            self.reveal = None;
        }
    }

    pub(crate) fn on_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.source == ScrollSource::Touch {
            let was = self.flick;
            self.flick = was.next(event.touch_phase);
            // 捨てている間の勢いは、何もせずに返す。画面が変わらなければ、gpui が勢いを自分で終える（#174）
            if was == Flick::Dropped && event.touch_phase != gpui::TouchPhase::Started {
                return;
            }
        }
        let Some(page) = self.page else {
            return;
        };
        if event.source == ScrollSource::Touch {
            self.finger = true;
            // 送りの勢いを指で止めただけのときに、押したとみなしてキーボードを出さない
            window.prevent_default();
        }
        let delta = event.delta.pixel_delta(px(page.pitch()));
        let (x, y) = (f32::from(delta.x), f32::from(delta.y));
        let block = match (page.vertical, event.source) {
            (false, _) => -y,
            (true, ScrollSource::Touch) => x,
            // 縦書きでは、縦のホイールも行の進む向き（左）に送る
            (true, ScrollSource::Pointer) => x - y,
        };
        // 分けているときは、指を置いた側の動きにする。左は縮めた分だけ多く送り、右は縦にも動かす
        let landed = self.glide.is_some();
        self.land();
        let left = self.in_pull(event.position);
        let scale = self.pull.filter(|_| left).map_or(1., |pull| pull.scale());
        let block = block / scale;
        let slid = !left && event.source == ScrollSource::Touch && self.slide(-y);
        if block != 0. || slid {
            self.close_menu(window, cx);
            let bare = std::mem::take(&mut self.tools.bare);
            let started = Instant::now();
            let before = self.editor.scroll_top();
            if block != 0. {
                report(self.editor.scroll_by(block));
            }
            self.scrolling += milliseconds(started);
            // 始めか終わりに着いていて動かなかったときは、描き直さない。描き直すと、指の勢いが
            // 動かない面に渡され続けて、次の1回の押しが、見えない勢いを止めるだけで終わる（#174、#187）
            if slid || self.editor.scroll_top() != before || bare || landed {
                self.keep_busy(cx);
                window.invalidate_character_coordinates();
                cx.notify();
            }
        }
    }

    // --- 画面の位置 ---

    /// 今の面で、頼まれていた送りと、カーソルへの移動を済ませる。
    ///
    /// 位置はここですぐに決める。描くときだけ、前に見えていた所から [`Glide`] で寄せる。
    pub(crate) fn settle(&mut self) {
        self.follow_bar();
        let Some(page) = self.page else {
            return;
        };
        let Some(rule) = self.reveal.take() else {
            return;
        };
        let moved_mark = self.changed_mark.take();
        // 動かす前に、カーソルの行がどこに見えていたか。見えていなければ、寄せずに飛ぶ
        let before = if self.pull_base.is_some() {
            self.caret_block().map(|block| (block, self.shift))
        } else {
            None
        };
        match moved_mark {
            Some(place) => report(self.editor.reveal(place, page.text_extent())),
            None => self.place_caret(page, rule),
        };
        if moved_mark.is_none() {
            self.keep_in_sight(page, rule);
        }
        if let Some((block, shift)) = before {
            let now = self.caret_block().unwrap_or(block);
            self.glide_from(now - block, shift - self.shift);
        }
    }

    /// カーソルの行を、行の進む向きで見える所へ動かす。
    ///
    /// 分けているときの `Center` は、決まった所に置く。それ以外は、見えていなければ見える所まで動かす。
    fn place_caret(&mut self, page: Page, rule: Follow) -> Option<()> {
        if self.pull_base.is_some() && rule == Follow::Typing {
            // かなになる前のローマ字は、無いものとして置く。次の行へ出ても、行を行き来しない
            let (target, affinity) = self.editor.typing_target();
            report(
                self.editor
                    .hold_caret_at(target, affinity, page.caret_block()),
            )
        } else if rule == Follow::Center && self.pull_base.is_some() {
            report(self.editor.hold_caret(page.caret_block()))
        } else {
            report(self.editor.reveal_caret(page.text_extent()))
        }
    }

    /// 右の拡大の面を、カーソルが見える所へ、行に沿って動かす。
    fn keep_in_sight(&mut self, page: Page, rule: Follow) {
        if self.pull_base.is_none() {
            return;
        }
        let caret = match rule {
            Follow::Typing => {
                let (target, affinity) = self.editor.typing_target();
                report(self.editor.caret_at(target, affinity))
            }
            _ => report(self.editor.caret()),
        };
        let Some(caret) = caret else {
            return;
        };
        let next = follow(
            rule,
            self.shift,
            caret.start,
            page.window(),
            page.font_size,
            page.longest_shift(),
        );
        if next != self.shift {
            self.shift = next;
            self.carry = 0.;
            self.page = Some(page.slid(next));
            self.probe.shifts += 1;
        }
    }

    /// 位置が `block`・`inline` だけ動いた。見えていた所から今の所へ寄せる。寄せている途中なら、今見えている所から続ける。
    fn glide_from(&mut self, block: f32, inline: f32) {
        let same = block == 0. && inline == 0.;
        if same || self.pull_base.is_none() || ui::reduced_motion() {
            return;
        }
        // 今見えている所は、前の動きの途中にある。そこからのずれにする
        let (rest_block, rest_inline) = self
            .glide
            .and_then(|glide| glide.left())
            .unwrap_or((0., 0.));
        self.glide = Some(Glide {
            block: block + rest_block,
            inline: inline + rest_inline,
            since: Instant::now(),
        });
    }

    /// いま描く面。位置が決まったあとの面を、寄せている間だけ、前の位置のほうへずらす。
    /// 寄せ終えたら動きを捨てる。
    pub(crate) fn shown_page(&mut self) -> Option<(Page, bool)> {
        let page = self.page?;
        let Some(glide) = self.glide else {
            return Some((page, false));
        };
        match glide.left() {
            Some((block, inline)) => Some((page.moved_to(block).slid(page.along() + inline), true)),
            None => {
                self.glide = None;
                Some((page, false))
            }
        }
    }

    /// 寄せている動きを止めて、決まった位置にする。押した所を、決まったあとの位置で調べるとき。
    fn land(&mut self) {
        if self.glide.take().is_some()
            && let Some(page) = self.page
        {
            self.pull_view(&page);
        }
    }

    /// なぞった分だけ、右の拡大の面を行に沿って動かす。字の大きさずつ動く。動いたかを返す。
    fn slide(&mut self, by: f32) -> bool {
        let Some(page) = self.page.filter(|_| self.pull_base.is_some()) else {
            return false;
        };
        self.carry += by;
        let steps = (self.carry / page.font_size).trunc();
        if steps == 0. {
            return false;
        }
        self.carry -= steps * page.font_size;
        let next = (self.shift + steps * page.font_size).clamp(0., page.longest_shift());
        if next == self.shift {
            return false;
        }
        self.shift = next;
        self.page = Some(page.slid(next));
        self.glide = None;
        true
    }

    /// 長い段落の組み残りを、1コマの間に少しだけ組む。
    pub(crate) fn lay_more(&mut self, cx: &mut Context<Self>) {
        let started = Instant::now();
        report(self.editor.lay_rest(|| started.elapsed() >= REST_BUDGET));
        // 組み終えたら、行の数が確かになったバーなどを描き直す
        cx.notify();
    }

    /// 面の大きさや組み方が変わったら組み直す。
    ///
    /// カーソルの行が見えていたら、画面の同じ所に残す。キーボードを出して閉じると、元の所に戻る。
    /// 変わったかを返す。
    pub(crate) fn fit(&mut self, bounds: Bounds<Pixels>, narrow: bool) -> bool {
        let font_size = self.style.font_size;
        let split = self
            .splitting()
            .map(|hidden| Split::new(bounds, hidden, font_size, narrow, self.shift));
        let (page, pull, metrics) = match split {
            Some(split) => (split.hold, Some(split.pull), split.metrics),
            None => {
                let page = Page::new(bounds, self.style.vertical, font_size, narrow);
                (page, None, page.metrics())
            }
        };
        if self.page == Some(page) && self.pull_base == pull && self.area == bounds {
            return false;
        }
        let started = Instant::now();
        let held = self.caret_block();
        // 分けている間は、カーソルがいつも右の面の中にあるようにする
        // 初めて置くときは決まった所へ。大きさだけが変わったときは、見えていれば動かさない
        if self.page.is_none() {
            self.want(Follow::Center);
        } else if held.is_some() || pull.is_some() {
            self.want(Follow::Edge);
        }
        self.glide = None;
        self.page = Some(page);
        self.pull_base = pull;
        self.pull = self.pull.filter(|_| pull.is_some());
        self.area = bounds;
        self.shift = page.along();
        self.carry = 0.;
        self.drop_bar();
        report(self.editor.set_metrics(metrics));
        if let Some(block) = held {
            report(self.editor.hold_caret(block));
        }
        self.settle();
        // 面の大きさが変わったときは、動きを付けない
        self.glide = None;
        self.probe.fit = milliseconds(started);
        true
    }

    /// 見えているカーソルの行の、表示の先頭からのずれ。
    fn caret_block(&mut self) -> Option<f32> {
        let page = self.page?;
        let index = self.editor.document().locate(self.editor.head()).0;
        let visible = self.visible();
        let start = visible.iter().find(|(shown, _)| *shown == index)?.1;
        let line = report(self.editor.caret())?.line;
        let block = start + line as f32 * page.pitch();
        let (from, to) = page.visible();
        (block + page.font_size > from && block < to).then_some(block)
    }

    /// 見えている段落の番号と、表示の先頭からのずれ。余白にかかる前の段落も入れる。
    pub(crate) fn visible(&mut self) -> Vec<(usize, f32)> {
        match self.page {
            Some(page) => self.visible_in(&page),
            None => Vec::new(),
        }
    }

    /// `page` に見えている段落。面が写す範囲まで組んでから返す。
    pub(crate) fn visible_in(&mut self, page: &Page) -> Vec<(usize, f32)> {
        let (from, to) = page.visible();
        // ルビと傍点は行の手前に出るので、次の行が面の外でも見えることがある
        let to = to + page.pitch();
        let mut visible = report(self.editor.visible(to)).unwrap_or_default();
        let Some(&(mut index, mut start)) = visible.first() else {
            return visible;
        };
        let mut before = Vec::new();
        while start > from && index > 0 {
            index -= 1;
            let Some(layout) = report(self.editor.layout(index)) else {
                break;
            };
            start -= layout.line_count() as f32 * page.pitch();
            before.push((index, start));
        }
        before.reverse();
        before.append(&mut visible);
        before
    }

    /// 左の引きの面と、そこに見えている段落。右に写っている所が真ん中に来る。
    /// 作品の始めでは、始めの行を右端に着ける。
    pub(crate) fn pull_view(&mut self, right: &Page) -> Option<(Page, Vec<(usize, f32)>)> {
        let base = self.pull_base?;
        let (from, to) = right.blocks();
        let mut page = base.moved_to(base.centering((from + to) / 2.));
        let mut visible = self.visible_in(&page);
        if let Some(&(0, start)) = visible.first()
            && page.across() < start
        {
            page = page.moved_to(start);
            visible = self.visible_in(&page);
        }
        self.pull = Some(page);
        Some((page, visible))
    }

    /// 変換の候補を出す位置に使う、範囲のはじめの行の四角。
    pub(crate) fn range_bounds(&mut self, range: Range<Pos>) -> Option<Bounds<Pixels>> {
        let page = self.page?;
        let visible = self.visible();
        let document = self.editor.document();
        let (index, from) = document.locate(range.start);
        let (last, to) = document.locate(range.end);
        let length = document.paragraphs()[index].text().len();
        let start = visible.iter().find(|(shown, _)| *shown == index)?.1;
        let span = if range.start == range.end && range.end == self.editor.head() {
            report(self.editor.caret())?
        } else {
            let layout = self.editor.laid(index)?;
            if range.start == range.end {
                layout.caret(from, Affinity::Downstream)
            } else {
                let to = if last == index { to } else { length };
                *layout.selection(from..to).first()?
            }
        };
        Some(page.text_box(start, span))
    }

    /// `range` のうち、見えている段落にかかる区間。段落のずれと一緒に返す。
    pub(crate) fn spans(&mut self, range: Range<Pos>) -> Vec<(f32, tategaki::Span)> {
        let visible = self.visible();
        self.spans_in(&visible, range)
    }

    /// `range` のうち、`visible`（`visible_in` の答え）にかかる区間。
    pub(crate) fn spans_in(
        &mut self,
        visible: &[(usize, f32)],
        range: Range<Pos>,
    ) -> Vec<(f32, tategaki::Span)> {
        if range.start == range.end {
            return Vec::new();
        }
        let document = self.editor.document();
        let (first, from) = document.locate(range.start);
        let (last, to) = document.locate(range.end);
        let blank = self.style.font_size / 2.;
        let mut spans = Vec::new();
        for &(index, start) in visible {
            if !(first..=last).contains(&index) {
                continue;
            }
            let length = self.editor.document().paragraphs()[index].text().len();
            let from = if index == first { from } else { 0 };
            let to = if index == last { to } else { length };
            let Some(layout) = self.editor.laid(index) else {
                continue;
            };
            if length == 0 && index < last {
                // 空の行も、選んでいることが分かるようにする
                let mut span = layout.caret(0, Affinity::Downstream);
                span.end = span.start + blank;
                spans.push((start, span));
            } else {
                spans.extend(
                    layout
                        .selection(from..to)
                        .into_iter()
                        .map(|span| (start, span)),
                );
            }
        }
        spans
    }
}

/// 自動の試験のための口。
impl EditorView {
    /// 付いている飾り。ルビは「字《読み》」、傍点は「《《字》》」の形にする。
    pub fn probe_marks(&self) -> Vec<String> {
        let paragraphs = self.editor.document().paragraphs().iter();
        let marks = paragraphs.flat_map(|paragraph| {
            paragraph.marks().iter().filter_map(|mark| {
                let text = &paragraph.text()[mark.range.clone()];
                match &mark.kind {
                    model::MarkKind::Ruby(reading) => Some(format!("{text}《{reading}》")),
                    model::MarkKind::Emphasis => Some(format!("《《{text}》》")),
                    _ => None,
                }
            })
        });
        marks.collect()
    }

    /// カーソル、変換中の文字、選択の位置と数を渡す。描いたときの面で答える。
    pub fn probe_positions(&self, set: &mut dyn FnMut(&str, f64)) {
        let document = self.editor.document();
        let selection = self.editor.selection();
        set("length", document.utf16_len() as f64);
        set("head", document.pos_to_utf16(self.editor.head()) as f64);
        set("start", document.pos_to_utf16(selection.start) as f64);
        set("end", document.pos_to_utf16(selection.end) as f64);
        set("marked", self.editor.marked().is_some().into());
        let mut place = |key: &str, at: Option<Point<Pixels>>| {
            if let Some(at) = at {
                set(&format!("{key}X"), f32::from(at.x).into());
                set(&format!("{key}Y"), f32::from(at.y).into());
            }
        };
        place("pulledCaret", self.probe.pulled_caret);
        place("band", self.probe.bands[0]);
        place("pulledBand", self.probe.bands[1]);
        place("line", self.probe.lines[0]);
        place("pulledLine", self.probe.lines[1]);
        place("caret", self.probe.caret);
        place("marked", self.probe.marked);
        place("tools", self.probe.tools);
        for (index, button) in self.tools.buttons.iter().enumerate() {
            place(&format!("tool{index}"), Some(*button));
        }
        place("bar", self.probe.bar.map(|bar| bar.center()));
        place("menu", self.menu.as_ref().map(|menu| menu.at));
        set("toolCount", self.tools.buttons.len() as f64);
        let copied = matches!(self.tools.copied, Some(Copied::Shown { .. }));
        set("copied", copied.into());
        let gone = matches!(self.tools.copied, Some(Copied::Gone));
        set("copyGone", gone.into());
        set("dragging", self.is_dragging().into());
        set(
            "swapBusy",
            self.tools.swap.is_busy_at(Instant::now()).into(),
        );
        if let Some(size) = self.tools.size {
            set("toolsW", f32::from(size.width).into());
            set("toolsH", f32::from(size.height).into());
        }
        set("split", self.pull_base.is_some().into());
        set("shift", self.shift.into());
        set("position", f64::from(self.editor.position().0));
        set("shifts", self.probe.shifts.into());
        set("gliding", self.probe.gliding.into());
        if let (Some(hold), Some(pull)) = (self.page, self.pull) {
            let mut area = |key: &str, bounds: Bounds<Pixels>| {
                for (name, value) in [
                    ("X", bounds.origin.x),
                    ("Y", bounds.origin.y),
                    ("W", bounds.size.width),
                    ("H", bounds.size.height),
                ] {
                    set(&format!("{key}{name}"), f32::from(value).into());
                }
            };
            area("hold", hold.bounds);
            area("pull", pull.bounds);
            area("clip", hold.clip());
            area(
                "region",
                pull.region(hold.blocks(), (hold.along(), hold.along() + hold.window())),
            );
            set("pullScale", pull.scale().into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TouchPhase::{Cancelled, Ended, Moved, Started};

    fn run(phases: &[gpui::TouchPhase]) -> Flick {
        phases
            .iter()
            .fold(Flick::default(), |flick, phase| flick.next(*phase))
    }

    #[test]
    fn a_move_after_the_release_is_a_fling() {
        assert_eq!(run(&[Started, Moved, Moved]), Flick::Finger);
        assert_eq!(run(&[Started, Moved, Ended]), Flick::Released);
        assert_eq!(run(&[Started, Moved, Ended, Moved]), Flick::Coasting);
        assert_eq!(run(&[Started, Moved, Ended, Moved, Moved]), Flick::Coasting);
        assert_eq!(run(&[Started, Moved, Ended, Moved, Ended]), Flick::Rest);
        assert_eq!(run(&[Started, Moved, Cancelled]), Flick::Rest);
    }

    #[test]
    fn a_finger_that_stops_a_fling_starts_a_new_pan() {
        // 勢いを止めた指は、勢いの `Ended` のあとに `Started` を送る
        assert_eq!(run(&[Started, Ended, Moved, Ended, Started]), Flick::Finger);
    }

    #[test]
    fn a_wish_to_show_the_caret_drops_only_a_fling() {
        assert_eq!(Flick::Rest.after_want(), Flick::Rest);
        assert_eq!(Flick::Finger.after_want(), Flick::Finger);
        assert_eq!(Flick::Released.after_want(), Flick::Dropped);
        assert_eq!(Flick::Coasting.after_want(), Flick::Dropped);
        // 捨てている間は、勢いが来ても捨てたまま。指を置けば戻る
        let dropped = Flick::Coasting.after_want();
        assert_eq!(dropped.next(Moved), Flick::Dropped);
        assert_eq!(dropped.next(Ended), Flick::Rest);
        assert_eq!(dropped.next(Started), Flick::Finger);
    }

    #[test]
    fn a_repeated_request_is_refused_until_the_wait_is_over() {
        let mut asking = Asking::default();
        let start = Instant::now();
        let first = asking.start_at(start).expect("はじめの頼み");
        assert_eq!(asking.start_at(start), None);
        assert_eq!(
            asking.start_at(start + ASKING - Duration::from_millis(1)),
            None
        );
        let second = asking.start_at(start + ASKING).expect("頼み直せる");
        assert_ne!(first, second);
    }

    #[test]
    fn the_answer_of_an_old_request_is_dropped_only_after_asking_again() {
        let mut asking = Asking::default();
        let start = Instant::now();
        // 押し直していなければ、遅く来た答えも使う
        let slow = asking.start_at(start).expect("頼み");
        assert!(asking.finish(slow));
        assert!(!asking.finish(slow), "同じ答えを2回は使わない");
        // 押し直したあとに、前の答えが来たら捨てる
        let old = asking.start_at(start).expect("頼み");
        let new = asking.start_at(start + ASKING).expect("頼み直し");
        assert!(!asking.finish(old));
        assert!(asking.finish(new));
    }
}
