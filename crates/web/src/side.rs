//! 作品の中の左の面。今は目次だけ（足す・ゴミ箱・探すは、あとの子 issue で `Side` に足す）。
//!
//! 一覧は仮想リスト（`uniform_list`）で、見えている行だけを作る。行の作り方は `app` の [`toc_lines`]、
//! 面の開け閉めと場面の切り替えは [`Screen`] が持つ。

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    sync::Arc,
};

use app::{Add, Counts, Dest, Seat, Target, TocLine, fill, longest, moves, toc_lines, tree_rows};
use editor_view::Viewpoint;
use gpui::{
    AnyElement, App, Bounds, Context, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, ParentElement as _, Pixels, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, Window, canvas, div,
    prelude::FluentBuilder as _, px, uniform_list,
};
use js_sys::{Array, Object, Reflect};
use model::{Kind, Node, NodeId, State};
use ui::{Entry, Icon, Rows};
use wasm_bindgen::JsValue;

use crate::{
    grab::{Grab, Press},
    screen::{Screen, ScreenEvent, with_commas},
    sheet::{self, Rename, Spots},
};

/// 行の操作を開いている行。
#[derive(Clone)]
pub(crate) struct RowRef {
    pub(crate) node: NodeId,
    /// 行に出している名前（題名を変える窓の見出しと、空の欄の薄い字）
    pub(crate) label: String,
    /// 今の題名
    pub(crate) title: String,
    /// ロックしている行
    pub(crate) locked: bool,
}

/// 作品の題名を直す窓。書けない間に決めたら、窓を残して知らせ、書けるようになったら入れる。
pub(crate) struct WorkTitle {
    pub(crate) rename: Rename<()>,
    /// 決めたが、まだ書けていない
    pub(crate) confirmed: bool,
    /// 隠れる・離れるときに、打ちかけのまま作品に入れた題名。取りやめたら、窓を開く前の題名へ戻す
    pub(crate) flushed: Option<String>,
}

/// 行き先の窓の1行。
pub(crate) enum Pick {
    /// 章の見出し。押せない
    Heading(String),
    Target(Target),
}

/// 左の面の中身。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Toc,
}

/// 目次の幅（パソコン）。
const WIDTH: f32 = 256.;

/// 控えを覚えておく場面の数の上限。古いものから捨てる。
const SHELVED: usize = 100;

/// 目次の行と、それを作った木の写し。
pub(crate) struct Toc {
    nodes: BTreeMap<NodeId, Arc<Node>>,
    counts: Counts,
    pub(crate) lines: Rc<Vec<TocLine>>,
    longest: usize,
    pub(crate) scroll: UniformListScrollHandle,
    /// 見えている行の場所。描くたびに作り直す。試験とつかむ動きが読む
    pub(crate) seen: Rc<RefCell<BTreeMap<usize, Bounds<Pixels>>>>,
    /// 一覧の場所。つかんだまま端へ寄せたときの送りに使う
    pub(crate) list: Rc<Cell<Bounds<Pixels>>>,
    /// つかんで動かしている行（#468）
    pub(crate) grab: Option<Grab>,
    /// 押した行。6px 動かすとつかむ（パソコン）
    pub(crate) press: Option<Press>,
    /// つかんだあとの離しを、行を押したことにしない
    pub(crate) hush: bool,
    /// 最後に「今の行が見える所」へ送った場面
    shown: Option<NodeId>,
    pub(crate) close: Rc<Cell<Bounds<Pixels>>>,
    pub(crate) shelf: Rc<Cell<Bounds<Pixels>>>,
    /// スマホの面の上の「設定」
    pub(crate) settings: Rc<Cell<Bounds<Pixels>>>,
    /// 作品の操作の「書き出す」
    pub(crate) export: Rc<Cell<Bounds<Pixels>>>,
    pub(crate) import: Rc<Cell<Bounds<Pixels>>>,
    /// 狭い画面の、上の帯の「目次」
    pub(crate) opener: Rc<Cell<Bounds<Pixels>>>,
    /// 下の「＋話」「＋場面」「＋章」
    pub(crate) adders: [Rc<Cell<Bounds<Pixels>>>; 3],
    /// 行の操作の窓の押す所と、行の「…」の場所（試験用）
    spots: Spots,
    /// 行の操作の窓
    menu: Option<RowRef>,
    /// 行の操作の窓を開いた「…」（押した所）。パソコンは、この近くに出す
    menu_at: Bounds<Pixels>,
    /// 作品の操作の窓（目次の上の「…」）
    work_menu: bool,
    /// 作品の題名を変える窓
    pub(crate) work: Option<WorkTitle>,
    /// 決めたが書けないまま窓を閉じた題名。書けるようになったら入れる
    pending_work: Option<String>,
    /// 題名を変える窓
    rename: Option<Rename<NodeId>>,
    /// 「別の章へ」「別の話へ」の行き先の窓。動かす行と、行き先の行
    moving: Option<(RowRef, Rc<Vec<Pick>>)>,
    /// 動かした行。次に描くとき、見える所まで目次を送る
    reveal: Option<NodeId>,
    focus: Option<FocusHandle>,
    /// 窓を閉じたら、パソコンは本文に焦点を戻す
    refocus: bool,
}

/// 字数を除いて、行の並びと名前が同じか。
fn same_shape(a: &[TocLine], b: &[TocLine]) -> bool {
    let bare = |line: &TocLine| match line {
        TocLine::Scene {
            node,
            scene,
            title,
            ordinal,
            indent,
            locked,
            ..
        } => TocLine::Scene {
            node: *node,
            scene: *scene,
            title: title.clone(),
            ordinal: *ordinal,
            indent: *indent,
            characters: 0,
            locked: *locked,
        },
        other => other.clone(),
    };
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| bare(x) == bare(y))
}

impl Toc {
    /// 決めたが書けないまま窓を閉じた題名。
    pub(crate) fn pending_work(&self) -> Option<String> {
        self.pending_work.clone()
    }

    pub(crate) fn new() -> Self {
        Self {
            nodes: BTreeMap::new(),
            counts: Counts::default(),
            lines: Rc::default(),
            longest: 0,
            scroll: UniformListScrollHandle::new(),
            seen: Rc::default(),
            list: Rc::default(),
            grab: None,
            press: None,
            hush: false,
            shown: None,
            close: Rc::default(),
            shelf: Rc::default(),
            settings: Rc::default(),
            export: Rc::default(),
            import: Rc::default(),
            opener: Rc::default(),
            adders: Default::default(),
            spots: Spots::default(),
            menu: None,
            menu_at: Bounds::default(),
            work_menu: false,
            work: None,
            pending_work: None,
            rename: None,
            moving: None,
            reveal: None,
            focus: None,
            refocus: false,
        }
    }

    /// 作品の今の状態に合わせる。木が替わったときだけ行を作り直し、ふだん（打鍵）は字数だけを直す。
    /// `counted` が偽（面を閉じている）なら、字数は数えない。字数は面を開くときに数え直す。
    fn refresh(&mut self, state: &State, counted: bool) {
        if counted {
            self.counts.update(state);
        }
        let same = self.nodes.len() == state.nodes.len()
            && self
                .nodes
                .iter()
                .zip(&state.nodes)
                .all(|((a, x), (b, y))| a == b && Arc::ptr_eq(x, y));
        if same {
            if !counted {
                return;
            }
            for line in Rc::make_mut(&mut self.lines) {
                if let TocLine::Scene {
                    scene, characters, ..
                } = line
                {
                    *characters = self.counts.characters(*scene);
                }
            }
        } else {
            self.nodes = state.nodes.clone();
            let lines = Rc::new(toc_lines(&tree_rows(state), &self.counts));
            // 本文を打った・保存したなどで、行の並びも名前も同じなら、つかんでいる間もそのまま続ける。
            // 並びや名前が替わったら（別のタブの変更など）、つかんでいた行はもう無いかもしれない
            if !same_shape(&self.lines, &lines) {
                self.grab = None;
                self.press = None;
            }
            self.lines = lines;
        }
        self.longest = longest(&self.lines);
    }

    /// 次に開いたとき、行を作り直す。
    fn invalidate(&mut self) {
        self.nodes.clear();
        self.shown = None;
    }

    /// 節 `node` の行の番号。話の見出しと場面の行に分かれていれば、見出し。
    fn index_of(&self, node: NodeId) -> Option<usize> {
        self.lines.iter().position(|line| match line {
            TocLine::Chapter { node: n, .. } | TocLine::Episode { node: n, .. } => *n == node,
            TocLine::Scene { node: n, scene, .. } => *n == node || *scene == node,
            TocLine::Outside => false,
        })
    }

    /// 今の場面の行の番号。
    fn current(&self, scene: Option<NodeId>) -> Option<usize> {
        let scene = scene?;
        let found = |line: &TocLine| matches!(line, TocLine::Scene { scene: s, .. } if *s == scene);
        self.lines.iter().position(found)
    }
}

fn seat_of(point: &Viewpoint) -> Seat {
    Seat {
        anchor: point.anchor,
        head: point.head,
        top: point.top,
    }
}

fn viewpoint_of(seat: Seat) -> Viewpoint {
    Viewpoint {
        anchor: seat.anchor,
        head: seat.head,
        top: seat.top,
    }
}

fn measured(bounds: Rc<Cell<Bounds<Pixels>>>) -> AnyElement {
    canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
        .absolute()
        .inset_0()
        .into_any_element()
}

impl Screen {
    /// 左の面が開いているか。
    pub fn side_open(&self) -> bool {
        self.side.is_some()
    }

    /// 作品を開いたとき、広い画面なら目次を開いておく。画面の大きさが決まる前（幅0）は待つ。
    pub(crate) fn open_side_when_wide(&mut self, window: &Window) {
        if !self.side_auto || window.viewport_size().width <= px(0.) {
            return;
        }
        self.side_auto = false;
        if !ui::is_narrow(window) && !crate::settings::side_closed() {
            self.side = Some(Side::Toc);
            self.toc.invalidate();
            self.refresh_toc();
        }
    }

    /// 作品が変わったとき。面が開いていれば、目次を合わせる。
    pub(crate) fn refresh_toc(&mut self) {
        // 面を閉じていても、上の帯の名前のために行は合わせておく
        let toc = &mut self.toc;
        let counted = self.side.is_some();
        self.book.with_state(|state| toc.refresh(state, counted));
    }

    /// 左の帯・上の帯の「目次」。開いていれば閉じ、閉じていれば開く。
    pub fn toggle_toc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.side_auto = false;
        let wide = !ui::is_narrow(window);
        if self.side.take().is_some() {
            if wide {
                crate::settings::set_side_closed(true);
            }
            return cx.notify();
        }
        if wide {
            crate::settings::set_side_closed(false);
        }
        if ui::is_narrow(window) {
            // キーボードを出したままでは、全面の面が隠れる。変換の途中の文字は、入力先が外れるときに入る
            window.blur(cx);
            window.dismiss_virtual_keyboard();
        }
        self.side = Some(Side::Toc);
        self.toc.invalidate();
        self.refresh_toc();
        cx.notify();
    }

    /// 目次の上の「読み込む」。変換の途中の文字を本文に入れてから、窓を開く。
    fn open_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.take_in(window, cx));
        cx.emit(ScreenEvent::OpenImport);
    }

    /// 目次の上の「書き出す」。変換の途中の文字を本文に入れてから、窓を開く。
    fn open_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.take_in(window, cx));
        cx.emit(ScreenEvent::OpenExport);
    }

    pub(crate) fn close_side(&mut self, cx: &mut Context<Self>) {
        self.side = None;
        cx.notify();
    }

    /// 今の場面の位置を覚える（メモリ）。端末に書くのは `book.save_spots`。
    pub(crate) fn keep_place(&self, cx: &App) {
        let Some(node) = self.book.scene_node() else {
            return;
        };
        if let Some(point) = self.editor.read(cx).viewpoint() {
            self.book.keep_seat(node, seat_of(&point));
        }
    }

    /// `scene` の執筆に移る。
    pub(crate) fn go(&mut self, scene: NodeId, window: &mut Window, cx: &mut Context<Self>) {
        self.go_with(scene, true, window, cx);
    }

    /// `scene` の執筆に移る。`close` が偽なら、狭い画面でも面を開けたままにする。
    fn go_with(&mut self, scene: NodeId, close: bool, window: &mut Window, cx: &mut Context<Self>) {
        let narrow = ui::is_narrow(window);
        if self.book.scene_node() != Some(scene) {
            // 変換の途中の文字は、今の場面に入れる
            self.editor
                .update(cx, |editor, cx| editor.take_in(window, cx));
            self.keep_place(cx);
            self.book.save_spots();
            // 離れる場面の「元に戻す」の控えは、作品を閉じるまで覚える（#379）
            if let Some(left) = self.book.scene_node() {
                let kept = self.editor.update(cx, |editor, _| editor.shelve());
                self.shelved.retain(|(node, _)| *node != left);
                self.shelved.push_back((left, kept));
                while self.shelved.len() > SHELVED {
                    self.shelved.pop_front();
                }
            }
            self.book.set_scene(scene);
            let seat = self.book.seat(scene).map(viewpoint_of);
            self.editor.update(cx, |editor, cx| {
                editor.open_at_viewpoint(seat.as_ref(), window, cx)
            });
            // 戻った場面に控えがあれば戻す。離れている間に本文が変わっていたら、捨てる
            if let Some(at) = self.shelved.iter().position(|(node, _)| *node == scene)
                && let Some((_, kept)) = self.shelved.remove(at)
            {
                self.editor.update(cx, |editor, cx| editor.resume(kept, cx));
            }
            self.sync_lock(window, cx);
        }
        if narrow && close {
            // 面が閉じたあとの、連打の続きの押しは本文に届けない（#319）
            self.carry.moved();
            self.side = None;
        } else if !narrow {
            self.focus_editor(window, cx);
        }
        cx.notify();
    }

    /// 「＋話」「＋場面」「＋章」。今の場面の近くに足して、足した場面を開く。
    pub(crate) fn add_place(&mut self, add: Add, window: &mut Window, cx: &mut Context<Self>) {
        // 変換の途中の文字は、今の場面に入れる
        self.editor
            .update(cx, |editor, cx| editor.take_in(window, cx));
        let Some(scene) = self.book.add(add) else {
            return self.toast("足せませんでした。もう一度お試しください。", cx);
        };
        self.refresh_toc();
        // スマホでは面を開いたままにする。続けて足す・題名を変えるため
        self.go_with(scene, false, window, cx);
        self.toast(
            match add {
                Add::Episode => "話を足しました",
                Add::Scene => "場面を足しました",
                Add::Chapter => "章を足しました",
            },
            cx,
        );
    }

    fn render_adders(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let ids = ["toc-add-episode", "toc-add-scene", "toc-add-chapter"];
        let all = [
            (Add::Episode, "話"),
            (Add::Scene, "場面"),
            (Add::Chapter, "章"),
        ];
        let buttons = all.into_iter().enumerate().map(|(at, (add, name))| {
            ui::button(ids[at], window, cx)
                .relative()
                .px(px(8.))
                .on_click(
                    cx.listener(move |screen, _, window, cx| screen.add_place(add, window, cx)),
                )
                .child(measured(self.toc.adders[at].clone()))
                .child(Icon::Plus.shown(ui::ink(false, cx), 16., cx))
                .child(name)
        });
        div()
            .flex_none()
            .flex()
            .gap(px(4.))
            .p(px(8.))
            .children(buttons)
            .into_any_element()
    }

    // --- 行の操作 ---

    /// 行の操作の窓を開く。`at` は押した所（「…」の場所か、右クリックした点）。パソコンは、その近くに出す。
    fn open_row_menu(&mut self, row: RowRef, at: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.toast = None;
        self.toc.menu = Some(row);
        self.toc.menu_at = at;
        cx.notify();
    }

    /// 目次の上の「…」（作品の操作）。
    fn open_work_menu(&mut self, at: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.toast = None;
        self.toc.work_menu = true;
        self.toc.menu_at = at;
        cx.notify();
    }

    fn open_work_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toc.work_menu = false;
        let rename = Rename::open(
            (),
            self.book.title(),
            crate::screen::UNTITLED,
            window,
            cx,
            |screen: &mut Self, cx| {
                screen.confirm_work_title(cx);
            },
        );
        self.toc.work = Some(WorkTitle {
            rename,
            confirmed: false,
            flushed: None,
        });
        cx.notify();
    }

    /// 窓（窓を閉じたあとは、書けずに残した題名）にある、まだ作品に入れていない題名。
    pub(crate) fn unsaved_work_title(&self, cx: &App) -> Option<String> {
        let Some(work) = self.toc.work.as_ref() else {
            return self.toc.pending_work.clone();
        };
        let title = work.rename.value(cx);
        (title != self.book.title()).then_some(title)
    }

    /// 窓は閉じずに、打ちかけの題名を入れる。入れたら真。
    pub(crate) fn flush_work_title(&mut self, cx: &App) -> bool {
        let Some(title) = self.unsaved_work_title(cx) else {
            return false;
        };
        let written = self.book.set_title(title.clone());
        if written {
            self.toc.pending_work = None;
            if let Some(work) = &mut self.toc.work {
                work.flushed = Some(title);
            }
        }
        written
    }

    /// 取りやめて、窓を閉じる。打ちかけを入れていたなら、窓を開く前の題名に戻す。
    /// 決めたが書けていない題名は、捨てずに、書けるようになったら入れる。
    pub(crate) fn cancel_work_title(&mut self, cx: &App) -> bool {
        let Some(work) = self.toc.work.take() else {
            return false;
        };
        if work.confirmed {
            let title = work.rename.value(cx);
            self.toc.pending_work = (title != self.book.title()).then_some(title);
        } else if work
            .flushed
            .is_some_and(|flushed| flushed == self.book.title())
        {
            let _ = self.book.set_title(work.rename.before.clone());
        }
        true
    }

    /// 「変える」・Enter。入れられたら窓を閉じる。今は書けなければ、窓を残して知らせる。
    fn confirm_work_title(&mut self, cx: &mut Context<Self>) {
        if self.toc.work.is_none() {
            return;
        }
        if self.finish_work_title(cx) {
            self.toc.refocus = true;
        }
        cx.notify();
    }

    /// 作品の題名の窓を確定して閉じる。書けなければ、窓を残して偽を返す。窓も待っている題名も無ければ真。
    pub(crate) fn finish_work_title(&mut self, cx: &mut Context<Self>) -> bool {
        if self.toc.work.is_none() && self.toc.pending_work.is_none() {
            return true;
        }
        let written = match self.unsaved_work_title(cx) {
            Some(title) => self.book.set_title(title),
            None => true,
        };
        if written {
            self.toc.work = None;
            self.toc.pending_work = None;
            self.settle(cx);
        } else if let Some(work) = &mut self.toc.work {
            work.confirmed = true;
        }
        cx.notify();
        written
    }

    /// 書けるかどうかが変わったので、決めて待っていた作品の題名を入れる。
    pub(crate) fn sort_work_title(&mut self, cx: &mut Context<Self>) {
        let waiting = self.toc.pending_work.is_some()
            || self.toc.work.as_ref().is_some_and(|work| work.confirmed);
        if waiting && self.book.access() == app::Access::Writing {
            self.finish_work_title(cx);
        }
    }

    fn open_row_rename(&mut self, row: RowRef, window: &mut Window, cx: &mut Context<Self>) {
        self.toc.menu = None;
        self.toc.rename = Some(Rename::open(
            row.node,
            row.title,
            row.label,
            window,
            cx,
            |screen: &mut Self, cx| screen.finish_row_rename(cx),
        ));
        cx.notify();
    }

    /// 行をロックする・外す。
    fn toggle_row_lock(&mut self, row: RowRef, window: &mut Window, cx: &mut Context<Self>) {
        self.toc.menu = None;
        self.toc.refocus = true;
        // 変換の途中の文字は、ロックの前に今の場面へ入れる
        self.editor
            .update(cx, |editor, cx| editor.take_in(window, cx));
        if self.book.set_node_locked(row.node, !row.locked) {
            self.refresh_toc();
            self.sync_lock(window, cx);
        } else {
            self.toast("ロックを変えられませんでした。もう一度お試しください。", cx);
        }
        cx.notify();
    }

    /// 行を動かす。`notice` は、動いたあとに出す知らせ。
    pub(crate) fn move_row(
        &mut self,
        row: RowRef,
        dest: Dest,
        notice: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toc.menu = None;
        self.toc.moving = None;
        self.toc.refocus = true;
        // 変換の途中の文字は、動かす前に今の場面へ入れる
        self.editor
            .update(cx, |editor, cx| editor.take_in(window, cx));
        if self.book.move_node(row.node, dest.parent, dest.after) {
            self.refresh_toc();
            self.toc.reveal = Some(row.node);
            if let Some(notice) = notice {
                self.toast(notice, cx);
            }
        } else {
            self.toast("動かせませんでした。", cx);
        }
        cx.notify();
    }

    /// 「別の章へ」「別の話へ」。行き先を選ぶ窓を開く。
    fn open_row_targets(
        &mut self,
        row: RowRef,
        targets: Vec<Target>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 行き先が1つしか無いときは、選ぶ窓を挟まずに動かす
        if let [only] = targets.as_slice() {
            let notice = format!("「{}」を「{}」へ動かしました。", row.label, only.label);
            return self.move_row(row, only.dest, Some(notice), window, cx);
        }
        let mut picks = Vec::new();
        let mut group: Option<&String> = None;
        for target in &targets {
            if target.group.as_ref() != group {
                group = target.group.as_ref();
                if let Some(name) = group {
                    picks.push(Pick::Heading(name.clone()));
                }
            }
            picks.push(Pick::Target(target.clone()));
        }
        self.toc.menu = None;
        self.toc.moving = Some((row, Rc::new(picks)));
        cx.notify();
    }

    /// 題名の窓で決めた。変えていなければ閉じるだけ。
    fn finish_row_rename(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = self.toc.rename.take() else {
            return;
        };
        self.toc.refocus = true;
        let title = rename.value(cx);
        if title != rename.before {
            if self.book.set_node_title(rename.key, &title) {
                self.refresh_toc();
            } else {
                self.toast("題名を変えられませんでした。もう一度お試しください。", cx);
            }
        }
        cx.notify();
    }

    /// Esc。いちばん上の窓を1つだけ閉じる。閉じたら真。
    fn close_row_top(&mut self, cx: &mut Context<Self>) -> bool {
        let composing = self
            .toc
            .rename
            .as_ref()
            .is_some_and(|rename| rename.composing(cx))
            || self
                .toc
                .work
                .as_ref()
                .is_some_and(|work| work.rename.composing(cx));
        if composing {
            return false;
        }
        let closed = self.toc.rename.take().is_some()
            || self.cancel_work_title(cx)
            || self.toc.moving.take().is_some()
            || std::mem::take(&mut self.toc.work_menu)
            || self.toc.menu.take().is_some();
        if closed {
            self.toc.refocus = true;
            cx.notify();
        }
        closed
    }

    pub(crate) fn row_window_open(&self) -> bool {
        self.toc.menu.is_some()
            || self.toc.rename.is_some()
            || self.toc.moving.is_some()
            || self.toc.work_menu
            || self.toc.work.is_some()
    }

    /// 行の操作の窓と、題名を変える窓。出していなければ `None`。
    pub(crate) fn render_row_sheets(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.row_window_open() {
            if std::mem::take(&mut self.toc.refocus) && !ui::is_narrow(window) {
                self.focus_editor(window, cx);
            }
            sheet::forget(&self.toc.spots);
            return None;
        }
        let open = self.row_window_open();
        let field = self.toc.rename.is_some() || self.toc.work.is_some();
        let focus = sheet::keep_focus(&mut self.toc.focus, open, field, window, cx);
        let spots = self.toc.spots.clone();
        let close = |screen: &mut Self, cx: &mut Context<Self>| {
            screen.toc.menu = None;
            screen.toc.rename = None;
            screen.toc.moving = None;
            screen.toc.work_menu = false;
            screen.cancel_work_title(cx);
            screen.toc.refocus = true;
            cx.notify();
        };
        let layer = if let Some(work) = &self.toc.work {
            let note = work
                .confirmed
                .then_some("今は書けません。書けるようになったら入れます。");
            let cancel: Rc<dyn Fn(&mut App)> = Rc::new(sheet::act(cx, close));
            let ok = sheet::act(cx, |screen: &mut Self, cx| screen.confirm_work_title(cx));
            let card = sheet::rename_card_note(
                &work.rename.input,
                cancel.clone(),
                ok,
                &spots,
                note,
                window,
                cx,
            );
            sheet::sheet("work-rename-sheet", card, move |cx| cancel(cx), cx)
        } else if let Some(rename) = &self.toc.rename {
            let cancel: Rc<dyn Fn(&mut App)> = Rc::new(sheet::act(cx, close));
            let ok = sheet::act(cx, |screen: &mut Self, cx| screen.finish_row_rename(cx));
            let card = sheet::rename_card(&rename.input, cancel.clone(), ok, &spots, window, cx);
            sheet::sheet("row-rename-sheet", card, move |cx| cancel(cx), cx)
        } else if let Some((row, picks)) = self.toc.moving.clone() {
            self.render_targets(row, picks, close, window, cx)
        } else if self.toc.work_menu {
            let rename = ui::menu_item("題名を変える", "", false, true, window, cx)
                .relative()
                .child(sheet::spot(&spots, "menu:work-rename"))
                .on_click(cx.listener(|screen, _, window, cx| screen.open_work_rename(window, cx)))
                .into_any_element();
            let title = ui::shown_title(&self.book.title()).to_owned();
            self.menu_layer("work-menu-sheet", title, vec![rename], close, window, cx)
        } else {
            let row = self.toc.menu.clone()?;
            let (found, kind) = self
                .book
                .with_state(|state| (moves(state, row.node), state.nodes[&row.node].kind.clone()))
                .unwrap_or_else(|| {
                    let none = app::Moves {
                        up: None,
                        down: None,
                        targets: Vec::new(),
                    };
                    (none, Kind::Scene)
                });
            let target = row.clone();
            let rename = ui::menu_item("題名を変える", "", false, true, window, cx)
                .relative()
                .child(sheet::spot(&spots, "menu:rename"))
                .on_click(cx.listener({
                    let row = row.clone();
                    move |screen, _, window, cx| screen.open_row_rename(row.clone(), window, cx)
                }))
                .into_any_element();
            let mut items = vec![rename];
            for (label, key, dest) in [
                ("上へ", "menu:up", found.up),
                ("下へ", "menu:down", found.down),
            ] {
                let item = ui::menu_item(label, "", false, dest.is_some(), window, cx)
                    .relative()
                    .child(sheet::spot(&spots, key));
                items.push(match dest {
                    Some(dest) => {
                        let row = row.clone();
                        item.on_click(cx.listener(move |screen, _, window, cx| {
                            screen.move_row(row.clone(), dest, None, window, cx)
                        }))
                        .into_any_element()
                    }
                    None => item.into_any_element(),
                });
            }
            if !found.targets.is_empty() {
                let (label, key) = if kind == Kind::Episode {
                    ("別の章へ", "menu:to-chapter")
                } else {
                    ("別の話へ", "menu:to-episode")
                };
                let row = row.clone();
                let targets = found.targets;
                items.push(
                    ui::menu_item(label, "", false, true, window, cx)
                        .relative()
                        .child(sheet::spot(&spots, key))
                        .on_click(cx.listener(move |screen, _, window, cx| {
                            screen.open_row_targets(row.clone(), targets.clone(), window, cx)
                        }))
                        .into_any_element(),
                );
            }
            let name = if target.locked {
                "ロックを外す"
            } else {
                "ロックする"
            };
            let lock = ui::menu_item(name, "", false, true, window, cx)
                .relative()
                .child(sheet::spot(&spots, "menu:lock"))
                .on_click(cx.listener(move |screen, _, window, cx| {
                    screen.toggle_row_lock(target.clone(), window, cx)
                }))
                .into_any_element();
            items.push(lock);
            self.menu_layer("row-menu-sheet", row.label, items, close, window, cx)
        };
        Some(
            div()
                .id("row-sheets")
                .absolute()
                .inset_0()
                .track_focus(&focus)
                .on_key_down(cx.listener(|screen, event: &KeyDownEvent, _, cx| {
                    match event.keystroke.key.as_str() {
                        "escape" if screen.close_row_top(cx) => cx.stop_propagation(),
                        // 窓を閉じる Enter を、そのまま本文の改行にしない
                        "enter" => cx.stop_propagation(),
                        _ => {}
                    }
                }))
                .child(layer)
                .into_any_element(),
        )
    }

    /// 項目の一覧の窓。パソコンは、押した所のそばに小さく、スマホは真ん中に見出し付きで出す。
    fn menu_layer(
        &self,
        id: &'static str,
        title: String,
        items: Vec<AnyElement>,
        close: impl Fn(&mut Self, &mut Context<Self>) + Copy + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let spots = self.toc.spots.clone();
        let count = items.len();
        if ui::is_narrow(window) {
            let head = sheet::head(
                title,
                "row-menu-close",
                sheet::act(cx, close),
                &spots,
                window,
                cx,
            );
            let card = sheet::menu_card(head, items, cx)
                .relative()
                .child(sheet::spot(&spots, "menu:card"));
            sheet::sheet(id, card, sheet::act(cx, close), cx)
        } else {
            let known = sheet::cell(&spots, sheet::card_key(id)).get().size.height;
            let card = sheet::menu_list(id, items, &spots, cx);
            sheet::popover(
                id,
                card,
                self.toc.menu_at,
                known,
                count,
                sheet::act(cx, close),
                window,
            )
        }
    }

    /// 行き先を選ぶ窓。行き先は `uniform_list` で、見える行だけを作る。
    fn render_targets(
        &mut self,
        row: RowRef,
        picks: Rc<Vec<Pick>>,
        close: impl Fn(&mut Self, &mut Context<Self>) + Copy + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let spots = self.toc.spots.clone();
        let head = sheet::head(
            format!("「{}」を動かす先", row.label),
            "row-targets-close",
            sheet::act(cx, close),
            &spots,
            window,
            cx,
        );
        let pitch = ui::Rows::pitch(window, cx);
        let shown = picks.len().clamp(1, 8) as f32;
        let (view, count) = (cx.weak_entity(), picks.len());
        let list = uniform_list("row-targets", count, {
            let spots = spots.clone();
            move |range, window, cx| {
                let rows = ui::plain_rows(None, cx);
                range
                    .map(|at| match &picks[at] {
                        Pick::Heading(name) => {
                            let heading =
                                rows.heading(name.clone().into(), false, None, window, cx);
                            div().relative().child(heading).into_any_element()
                        }
                        Pick::Target(target) => {
                            let entry = Entry {
                                id: ("target-row", at).into(),
                                label: target.label.clone().into(),
                                count: None,
                                indent: target.group.is_some(),
                                fill: None,
                                dim: false,
                                locked: false,
                                trailing: None,
                            };
                            let (view, row, target) = (view.clone(), row.clone(), target.clone());
                            div()
                                .id(("target-item", at))
                                .relative()
                                .on_click(move |_, window, cx| {
                                    let notice = format!(
                                        "「{}」を「{}」へ動かしました。",
                                        row.label, target.label
                                    );
                                    let (row, dest) = (row.clone(), target.dest);
                                    let _ = view.update(cx, |screen, cx| {
                                        screen.move_row(row, dest, Some(notice), window, cx)
                                    });
                                })
                                .child(rows.row(at, entry, window, cx))
                                .child(sheet::spot(&spots, format!("target:{at}")))
                                .into_any_element()
                        }
                    })
                    .collect()
            }
        })
        .h(pitch * shown)
        .w_full();
        let card = ui::menu(cx)
            .w(px(360.))
            .max_w(gpui::relative(1.))
            .flex()
            .flex_col()
            .child(head)
            .child(list);
        sheet::sheet("row-targets-sheet", card, sheet::act(cx, close), cx)
    }

    // --- 描く ---

    pub(crate) fn render_side(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.side?;
        let colors = ui::palette(cx).clone();
        let narrow = ui::is_narrow(window);
        if self.toc.grab.is_some() {
            // 窓が出たら、つかむのをやめる。端に寄せている間は、次のコマも送る
            if self.row_window_open() {
                self.cancel_grab(cx);
            } else if self.auto_scroll() {
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
        }
        let scene = self.book.scene_node();
        let current = self.toc.current(scene);
        if self.toc.shown != scene {
            if let Some(at) = current {
                self.toc.scroll.scroll_to_item(at, ScrollStrategy::Center);
            }
            self.toc.shown = scene;
        }
        if let Some(node) = self.toc.reveal.take()
            && let Some(at) = self.toc.index_of(node)
        {
            self.toc.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        let (lines, longest) = (self.toc.lines.clone(), self.toc.longest);
        let (view, seen) = (cx.weak_entity(), self.toc.seen.clone());
        let spots = self.toc.spots.clone();
        let dragged = self.toc.grab.as_ref().map(|grab| grab.line);
        let list = uniform_list("toc-rows", lines.len(), move |range, window, cx| {
            let rows = ui::plain_rows(current, cx);
            let draw = |at: usize| {
                Self::toc_row(
                    &rows, &lines[at], at, longest, dragged, &view, &seen, &spots, window, cx,
                )
            };
            range.map(draw).collect()
        })
        .track_scroll(&self.toc.scroll)
        .size_full();
        let forget = {
            let seen = self.toc.seen.clone();
            canvas(move |_, _, _| seen.borrow_mut().clear(), |_, (), _, _| {})
        };
        let title = ui::shown_title(&self.book.title()).to_owned();
        // 作品の操作：題名の右に「書き出す」
        // 左の面（幅256）では、題名と「…」のあとに「読み込む」「書き出す」が入らないので、次の行に回す。
        // 回さないと、題名が1字ぶんの幅になる
        let heading = div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .pl(px(16.))
            .pr(px(8.))
            .pt(px(if narrow { 4. } else { 14. }))
            .pb(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(120.))
                    .truncate()
                    .text_size(px(15.))
                    .font_family(ui::title_font(ui::look(cx).kind, &title))
                    .child(title),
            )
            .child({
                let spots = self.toc.spots.clone();
                let button = sheet::cell(&spots, "side:more");
                let view = cx.weak_entity();
                sheet::more_button(
                    "side-more".into(),
                    "side:more".to_owned(),
                    move |cx| {
                        let from = button.get();
                        let _ = view.update(cx, |screen, cx| screen.open_work_menu(from, cx));
                    },
                    &spots,
                    narrow,
                    colors.muted,
                    cx,
                )
            })
            .child(
                ui::button("side-import", window, cx)
                    .relative()
                    .flex_none()
                    .px(px(8.))
                    .on_click(cx.listener(|screen, _, window, cx| screen.open_import(window, cx)))
                    .child(measured(self.toc.import.clone()))
                    .child("読み込む"),
            )
            .child(
                ui::button("side-export", window, cx)
                    .relative()
                    .flex_none()
                    .px(px(8.))
                    .on_click(cx.listener(|screen, _, window, cx| screen.open_export(window, cx)))
                    .child(measured(self.toc.export.clone()))
                    .child("書き出す"),
            );
        let view = cx.weak_entity();
        let listen = canvas(
            |_, _, _| {},
            move |_, (), window, _| crate::grab::listen(view.clone(), window),
        );
        let ghost = self.toc.grab.as_ref().map(|grab| {
            let list = self.toc.list.get();
            let pitch = ui::Rows::pitch(window, cx);
            let top = grab.pointer.y - list.origin.y - pitch / 2.;
            let rows = ui::plain_rows(None, cx);
            let entry = Entry {
                id: ("toc-grabbed", 0usize).into(),
                label: grab.label.clone().into(),
                count: None,
                indent: false,
                fill: None,
                dim: false,
                locked: false,
                trailing: None,
            };
            let row = rows.row(0, entry, window, cx);
            div()
                .absolute()
                .left(px(6.))
                .right(px(6.))
                .top(top)
                .child(ui::grabbed(row, cx))
        });
        let mark = self.drop_mark().map(|(top, depth)| {
            div()
                .absolute()
                .left(px(6.))
                .right(px(6.))
                .top(top - px(1.))
                .child(ui::drop_mark(depth, cx))
        });
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .px(px(6.))
            .child(forget)
            .child(measured(self.toc.list.clone()))
            .child(listen)
            .child(list)
            .children(mark)
            .children(ghost);
        let adders = self.render_adders(window, cx);
        let panel = div()
            .id("toc-panel")
            .flex()
            .flex_col()
            .text_color(colors.text)
            // 押しても、本文から焦点を取らない。保存を待つ間も、打った字を受けられる
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
        Some(if narrow {
            let top = div()
                .flex_none()
                .h(px(48.))
                .px(px(8.))
                .flex()
                .items_center()
                .child(
                    ui::button("side-shelf", window, cx)
                        .relative()
                        .px(px(8.))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ScreenEvent::ToShelf)))
                        .child(measured(self.toc.shelf.clone()))
                        .child("本棚へ"),
                )
                .child(
                    ui::quiet("side-settings", window, cx)
                        .relative()
                        .w(px(44.))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ScreenEvent::OpenSettings)))
                        .child(measured(self.toc.settings.clone()))
                        .child(Icon::Settings.shown(colors.text, 18., cx)),
                )
                .child(div().flex_1())
                .child(
                    ui::button("side-close", window, cx)
                        .relative()
                        .px(px(8.))
                        .on_click(cx.listener(|screen, _, _, cx| screen.close_side(cx)))
                        .child(measured(self.toc.close.clone()))
                        .child("閉じる"),
                );
            panel
                .absolute()
                .inset_0()
                .occlude()
                .bg(colors.background)
                .child(top)
                .child(heading)
                .child(body)
                .child(adders)
                .into_any_element()
        } else {
            panel
                .flex_none()
                .w(px(WIDTH))
                .h_full()
                .bg(colors.base)
                .border_r_1()
                .border_color(colors.line)
                .child(heading)
                .child(body)
                .child(adders)
                .into_any_element()
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn toc_row(
        rows: &Rows,
        line: &TocLine,
        at: usize,
        longest: usize,
        dragged: Option<usize>,
        view: &gpui::WeakEntity<Self>,
        seen: &Rc<RefCell<BTreeMap<usize, Bounds<Pixels>>>>,
        spots: &Spots,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let label: SharedString = line.label().into();
        let row_ref = line.rename_target().map(|(node, title)| RowRef {
            node,
            label: line.label(),
            title: title.to_owned(),
            locked: line.locked(),
        });
        // 行の右端の「…」。押しを行（場面を移る）に渡さない
        let more = row_ref.clone().map(|row| {
            let view = view.clone();
            let key = format!("row:{at}:more");
            let button = sheet::cell(spots, key.clone());
            let press = move |cx: &mut App| {
                let row = row.clone();
                let from = button.get();
                let _ = view.update(cx, |screen, cx| screen.open_row_menu(row, from, cx));
            };
            sheet::more_button(
                SharedString::from(format!("toc-more-{at}")),
                key,
                press,
                spots,
                ui::is_narrow(window),
                ui::palette(cx).muted,
                cx,
            )
        });
        let spot = {
            let seen = seen.clone();
            canvas(
                move |bounds, _, _| {
                    seen.borrow_mut().insert(at, bounds);
                },
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0()
        };
        let (count, indent, dim, tick) = match line {
            TocLine::Chapter { .. } | TocLine::Outside => {
                let heading = rows.heading(label, line.locked(), more, window, cx);
                return div()
                    .id(("toc-item", at))
                    .relative()
                    .when(dragged == Some(at), |this| this.opacity(0.4))
                    .child(heading)
                    .child(spot)
                    .on_mouse_down(MouseButton::Left, Self::on_press(at, view))
                    .when_some(row_ref, |this, row| Self::on_right_click(this, row, view))
                    .into_any_element();
            }
            TocLine::Episode { first, .. } => (None, false, first.is_none(), None),
            TocLine::Scene {
                characters, indent, ..
            } => (
                Some(SharedString::from(format!(
                    "{}字",
                    with_commas(*characters)
                ))),
                *indent,
                false,
                Some(fill(*characters, longest)),
            ),
        };
        let entry = Entry {
            id: ("toc-row", at).into(),
            label,
            count,
            indent,
            fill: tick,
            dim,
            locked: line.locked(),
            trailing: more,
        };
        let row = rows.row(at, entry, window, cx);
        let target = line.target();
        div()
            .id(("toc-item", at))
            .relative()
            .when(dragged == Some(at), |this| this.opacity(0.4))
            .when_some(target, |this, scene| {
                let view = view.clone();
                this.on_click(move |_, window, cx| {
                    let _ = view.update(cx, |screen, cx| {
                        // つかんで動かして離したあとの押しは、場面を移らない
                        if !std::mem::take(&mut screen.toc.hush) {
                            screen.go(scene, window, cx);
                        }
                    });
                })
            })
            .child(row)
            .child(spot)
            .on_mouse_down(MouseButton::Left, Self::on_press(at, view))
            .when_some(row_ref, |this, row| Self::on_right_click(this, row, view))
            .into_any_element()
    }

    /// 行を押した。押しは行（場面を移る）にもそのまま続ける。
    fn on_press(
        at: usize,
        view: &gpui::WeakEntity<Self>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
        let view = view.clone();
        move |event, _, cx| {
            let position = event.position;
            let _ = view.update(cx, |screen, _| screen.press_row(at, position));
        }
    }

    /// パソコンは、行の右クリックでも行の操作を開く。
    fn on_right_click(
        item: gpui::Stateful<gpui::Div>,
        row: RowRef,
        view: &gpui::WeakEntity<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let view = view.clone();
        item.on_mouse_down(MouseButton::Right, move |event, _, cx| {
            cx.stop_propagation();
            let row = row.clone();
            // 押した点のそばに出す
            let at = Bounds::new(event.position, gpui::Size::default());
            let _ = view.update(cx, |screen, cx| screen.open_row_menu(row, at, cx));
        })
    }

    // --- 試験 ---

    /// `side`・`scene`・`toc`（見えている行）・`spots`（押す所）を渡す。
    pub(crate) fn probe_side(&self, set: &dyn Fn(&str, JsValue)) {
        set(
            "side",
            self.side
                .map(|_| "toc")
                .map_or(JsValue::NULL, JsValue::from),
        );
        let scene = self.book.scene_node();
        let current = self.toc.current(scene);
        // 面を閉じている間は行を作っていないので、試験のために、その場で作って名前を調べる
        let name = match current {
            Some(at) if self.side.is_some() => Some(self.toc.lines[at].label()),
            _ => self
                .book
                .with_state(|state| {
                    let mut counts = Counts::default();
                    counts.update(state);
                    let lines = toc_lines(&tree_rows(state), &counts);
                    let found = lines.iter().find(
                        |line| matches!(line, TocLine::Scene { scene: s, .. } if Some(*s) == scene),
                    );
                    found.map(TocLine::label)
                })
                .flatten(),
        };
        set("scene", name.map_or(JsValue::NULL, JsValue::from));
        let rows = Array::new();
        if self.side.is_some() {
            for (at, bounds) in self.toc.seen.borrow().iter() {
                // 行が減ったあと、描き直すまでは、前の行の場所が残る
                let Some(line) = self.toc.lines.get(*at) else {
                    continue;
                };
                let kind = match line {
                    TocLine::Chapter { .. } => "chapter",
                    TocLine::Outside => "outside",
                    TocLine::Episode { .. } => "episode",
                    TocLine::Scene { .. } => "scene",
                };
                let row = Object::new();
                let put = |key: &str, value: JsValue| {
                    let _ = Reflect::set(&row, &key.into(), &value);
                };
                put("kind", kind.into());
                put("label", line.label().into());
                put(
                    "count",
                    line.characters()
                        .map_or(JsValue::NULL, |n| (n as f64).into()),
                );
                put("current", (current == Some(*at)).into());
                put("locked", line.locked().into());
                put("index", (*at as f64).into());
                put("x", f32::from(bounds.center().x).into());
                put("y", f32::from(bounds.center().y).into());
                rows.push(&row);
            }
        }
        set("toc", rows.into());
        set("tocLines", (self.toc.lines.len() as f64).into());
        let spots = Object::new();
        for (key, cell) in [
            ("side:close", &self.toc.close),
            ("side:shelf", &self.toc.shelf),
            ("side:settings", &self.toc.settings),
            ("side:export", &self.toc.export),
            ("side:import", &self.toc.import),
            ("bar:toc", &self.toc.opener),
            ("toc:add-episode", &self.toc.adders[0]),
            ("toc:add-scene", &self.toc.adders[1]),
            ("toc:add-chapter", &self.toc.adders[2]),
            ("toc:list", &self.toc.list),
        ] {
            let bounds = cell.get();
            // 面の中のボタンは、面を閉じたら出さない（前の場所が残らないように）
            let shown = self.side.is_some() || key == "bar:toc";
            if shown && bounds.size.width > px(0.) {
                let at = Object::new();
                let put = |key: &str, value: Pixels| {
                    let _ = Reflect::set(&at, &key.into(), &f32::from(value).into());
                };
                put("x", bounds.center().x);
                put("y", bounds.center().y);
                put("w", bounds.size.width);
                put("h", bounds.size.height);
                let _ = Reflect::set(&spots, &key.into(), &at);
            }
        }
        let put_spot = |key: &str, bounds: Bounds<Pixels>| {
            let at = Object::new();
            let put = |key: &str, value: Pixels| {
                let _ = Reflect::set(&at, &key.into(), &f32::from(value).into());
            };
            put("x", bounds.center().x);
            put("y", bounds.center().y);
            put("w", bounds.size.width);
            put("h", bounds.size.height);
            let _ = Reflect::set(&spots, &key.into(), &at);
        };
        // 行の「…」は、今見えている行のものだけ。窓の押す所は、出ている間だけ
        let seen = self.toc.seen.borrow();
        for (key, cell) in self.toc.spots.borrow().iter() {
            let bounds = cell.get();
            let visible = match key
                .strip_prefix("row:")
                .and_then(|k| k.strip_suffix(":more"))
            {
                Some(at) => at.parse().is_ok_and(|at: usize| seen.contains_key(&at)),
                None => true,
            };
            if self.side.is_some() && visible && bounds.size.width > px(0.) {
                put_spot(key, bounds);
            }
        }
        set("spots", spots.into());
        set(
            "rowMenu",
            self.toc.menu.as_ref().map(|row| row.label.as_str()).into(),
        );
        set("rowRename", self.toc.rename.is_some().into());
        set("workMenu", self.toc.work_menu.into());
        set("workRename", self.toc.work.is_some().into());
        set("sideTitle", ui::shown_title(&self.book.title()).into());
        let drag = match &self.toc.grab {
            Some(grab) => {
                let found = Object::new();
                let put = |key: &str, value: JsValue| {
                    let _ = Reflect::set(&found, &key.into(), &value);
                };
                put("label", grab.label.as_str().into());
                match grab.mark() {
                    Some(landing) => {
                        put("line", (landing.line as f64).into());
                        put("depth", (landing.depth as f64).into());
                    }
                    None => {
                        put("line", JsValue::NULL);
                        put("depth", JsValue::NULL);
                    }
                }
                found.into()
            }
            None => JsValue::NULL,
        };
        set("drag", drag);
        set("rowTargets", self.toc.moving.is_some().into());
    }
}
