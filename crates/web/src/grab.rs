//! 目次の行をつかんで動かす（#468、設計は #220 の子の案 D）。
//!
//! パソコンは、行の上で押したまま 6px 以上動かすとつかむ。スマホは gpui の長押し（0.5秒）でつかむ。
//! つかんでいる間は、一覧の行と行の間（`gap`）から [`app::drop_place`] で置く所を決め、線を出す。
//! 離したら動かす。置けない所・今と同じ所では何もしない。Esc（パソコン）・長押しの取り消し・窓を出したときは
//! 何もせずにやめる。置く所の決め方と、端での送りの速さは `app` の純粋な関数が持つ。

use app::{Landing, TocLine, drop_place, edge_scroll};
use gpui::{
    Context, DispatchPhase, KeyDownEvent, LongPressEvent, MouseButton, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, TouchPhase, Window, point, px,
};
use model::NodeId;

use crate::{screen::Screen, side::RowRef};

/// つかむまでに動かす距離（パソコン）。
const SLOP: f32 = 6.;

/// 押した行。まだつかんでいない（パソコン）。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Press {
    pub(crate) line: usize,
    pub(crate) at: Point<Pixels>,
}

/// つかんで動かしている行。
pub(crate) struct Grab {
    pub(crate) node: NodeId,
    /// 動かす行の番号（つかんだときの並びで数える。離すまで木は変わらない）
    pub(crate) line: usize,
    pub(crate) label: String,
    /// 指でつかんだか（スマホ）。パソコンのマウスは `false`
    pub(crate) touch: bool,
    pub(crate) pointer: Point<Pixels>,
    /// つかんだときの行。置く所は、この並びで決める
    pub(crate) lines: std::rc::Rc<Vec<TocLine>>,
    pub(crate) landing: Option<Landing>,
    /// このコマで送った量（下へ送ると正）。行の場所は前のコマに描いたものなので、線を出すとき引く
    pub(crate) shift: Pixels,
}

impl Grab {
    /// 線を出す置く所。今と同じ所には出さない。
    pub(crate) fn mark(&self) -> Option<Landing> {
        self.landing.filter(|landing| !landing.stays)
    }
}

/// 「…」の場所の幅。ここを押しても、つかまない。
const MORE: f32 = 48.;

impl Screen {
    /// 動かせる行の節。章の見出し・話・場面。区切りは動かせない。
    fn grabbable(&self, line: usize) -> Option<(NodeId, String)> {
        let found = self.toc.lines.get(line)?;
        let node = match found {
            TocLine::Chapter { node, .. }
            | TocLine::Episode { node, .. }
            | TocLine::Scene { node, .. } => *node,
            TocLine::Outside => return None,
        };
        Some((node, found.label()))
    }

    /// 押した所が、行の「…」の近くか。
    fn near_more(&self, line: usize, at: Point<Pixels>) -> bool {
        self.toc
            .seen
            .borrow()
            .get(&line)
            .is_some_and(|row| at.x > row.right() - px(MORE))
    }

    /// 行を押した（パソコン）。動かすまでは、ふつうの押しとして続ける。
    pub(crate) fn press_row(&mut self, line: usize, at: Point<Pixels>) {
        self.toc.hush = false;
        self.toc.press = (self.grabbable(line).is_some() && !self.near_more(line, at))
            .then_some(Press { line, at });
    }

    /// つかむ。窓が出ている間はつかまない。
    fn begin_grab(
        &mut self,
        line: usize,
        pointer: Point<Pixels>,
        touch: bool,
        cx: &mut Context<Self>,
    ) {
        if self.row_window_open() {
            return;
        }
        let Some((node, label)) = self.grabbable(line) else {
            return;
        };
        self.toc.press = None;
        // 指の長押しは、gpui が押しにしない。マウスの離しだけが、押しとして続く
        self.toc.hush = !touch;
        self.toc.grab = Some(Grab {
            node,
            line,
            label,
            touch,
            pointer,
            lines: self.toc.lines.clone(),
            landing: None,
            shift: px(0.),
        });
        self.update_landing();
        cx.notify();
    }

    /// 指やマウスの高さから、行と行の間を求める。見えている行の中心より上にある、いちばん上の行の手前。
    fn gap_at(&self, y: Pixels) -> usize {
        let seen = self.toc.seen.borrow();
        for (line, bounds) in seen.iter() {
            if y < bounds.center().y {
                return *line;
            }
        }
        seen.keys()
            .next_back()
            .map_or(self.toc.lines.len(), |last| last + 1)
    }

    /// 置く所を求め直す。
    pub(crate) fn update_landing(&mut self) {
        let Some(grab) = &self.toc.grab else {
            return;
        };
        let gap = self.gap_at(grab.pointer.y);
        let landing = drop_place(&grab.lines, grab.node, gap);
        if let Some(grab) = &mut self.toc.grab {
            grab.landing = landing;
        }
    }

    /// つかんでいる間の、端での送り。端に近いほど速い。
    /// 置く所は、前のコマに描いた行の場所で、送る前に求め直す。実際に送れたら真を返す（次のコマも描く）。
    pub(crate) fn auto_scroll(&mut self) -> bool {
        if self.toc.grab.is_none() {
            return false;
        }
        self.update_landing();
        let Some(grab) = &self.toc.grab else {
            return false;
        };
        let list = self.toc.list.get();
        let speed = edge_scroll(
            f32::from(grab.pointer.y - list.origin.y),
            f32::from(list.size.height),
        );
        let mut moved = px(0.);
        if speed != 0. {
            let state = self.toc.scroll.0.borrow();
            let offset = state.base_handle.offset();
            let max = state.base_handle.max_offset().y;
            let next = (offset.y - px(speed)).min(px(0.)).max(-max);
            if next != offset.y {
                state.base_handle.set_offset(point(offset.x, next));
                moved = offset.y - next;
            }
        }
        if let Some(grab) = &mut self.toc.grab {
            grab.shift = moved;
        }
        moved != px(0.)
    }

    /// 離した。置ける所なら動かす。
    pub(crate) fn finish_grab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(grab) = self.toc.grab.take() else {
            return;
        };
        cx.notify();
        let Some(landing) = grab.mark() else {
            return;
        };
        let row = RowRef {
            node: grab.node,
            label: grab.label,
            title: String::new(),
            locked: false,
        };
        let dest = app::Dest {
            parent: landing.parent,
            after: landing.after,
        };
        self.move_row(row, dest, None, window, cx);
    }

    /// 何もせずにやめる。
    pub(crate) fn cancel_grab(&mut self, cx: &mut Context<Self>) {
        if self.toc.grab.take().is_some() || self.toc.press.take().is_some() {
            cx.notify();
        }
    }

    /// マウスが動いた。押した行を 6px 動かしたらつかみ、つかんでいる間は追う。
    pub(crate) fn grab_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let held = event.pressed_button == Some(MouseButton::Left);
        if let Some(grab) = &mut self.toc.grab {
            if grab.touch {
                return;
            }
            if held {
                grab.pointer = event.position;
                self.update_landing();
                cx.notify();
            } else {
                self.cancel_grab(cx);
            }
            return;
        }
        let Some(press) = self.toc.press else {
            return;
        };
        if !held {
            self.toc.press = None;
        } else if distance(press.at, event.position) >= SLOP {
            self.begin_grab(press.line, event.position, false, cx);
        }
    }

    /// マウスを離した。
    pub(crate) fn grab_released(
        &mut self,
        _event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toc.press = None;
        if self.toc.grab.as_ref().is_some_and(|grab| !grab.touch) {
            self.finish_grab(window, cx);
        }
    }

    /// 長押し（スマホ）。始まりでつかみ、動きで追い、離したら置く。
    pub(crate) fn grab_long_pressed(
        &mut self,
        event: &LongPressEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.phase {
            TouchPhase::Started => {
                let list = self.toc.list.get();
                if self.side.is_none() || !list.contains(&event.start_position) {
                    return;
                }
                let found = self
                    .toc
                    .seen
                    .borrow()
                    .iter()
                    .find(|(_, bounds)| bounds.contains(&event.start_position))
                    .map(|(line, _)| *line);
                let Some(line) = found else {
                    return;
                };
                if self.near_more(line, event.start_position) || self.grabbable(line).is_none() {
                    return;
                }
                // 長押しを取る。離したあとの押しが、場面を移らない
                window.prevent_default();
                self.begin_grab(line, event.position, true, cx);
            }
            TouchPhase::Moved => {
                if let Some(grab) = self.toc.grab.as_mut().filter(|grab| grab.touch) {
                    grab.pointer = event.position;
                    self.update_landing();
                    cx.notify();
                }
            }
            TouchPhase::Ended => {
                if self.toc.grab.as_ref().is_some_and(|grab| grab.touch) {
                    self.finish_grab(window, cx);
                }
            }
            TouchPhase::Cancelled => {
                if self.toc.grab.as_ref().is_some_and(|grab| grab.touch) {
                    self.cancel_grab(cx);
                }
            }
        }
    }

    /// つかんでいる間の Esc。つかんでいれば取って、真を返す。
    pub(crate) fn grab_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if event.keystroke.key == "escape" && self.toc.grab.is_some() {
            self.cancel_grab(cx);
            return true;
        }
        false
    }

    /// つかんでいる行の、線を出す所（一覧の上端からの高さ）と字下げ。置く所が無ければ `None`。
    /// 置く所が見えていないときは、一覧の上か下の端に出し、その向こうに続くことを示す。
    pub(crate) fn drop_mark(&self) -> Option<(Pixels, usize)> {
        let grab = self.toc.grab.as_ref()?;
        let landing = grab.mark()?;
        let seen = self.toc.seen.borrow();
        let list = self.toc.list.get();
        let top = match seen.get(&landing.line) {
            Some(row) => row.top(),
            None => match landing
                .line
                .checked_sub(1)
                .and_then(|above| seen.get(&above))
            {
                // 見えている行のすぐ下の間
                Some(row) => row.bottom(),
                None if seen
                    .keys()
                    .next()
                    .is_some_and(|first| landing.line < *first) =>
                {
                    list.origin.y + grab.shift
                }
                None => list.origin.y + list.size.height - px(2.) + grab.shift,
            },
        };
        Some((top - list.origin.y - grab.shift, landing.depth))
    }
}

fn distance(a: Point<Pixels>, b: Point<Pixels>) -> f32 {
    let (dx, dy) = (f32::from(a.x - b.x), f32::from(a.y - b.y));
    (dx * dx + dy * dy).sqrt()
}

/// 窓の上で、つかむ動きに要る出来事を聞く。描くたびに呼ぶ。
pub(crate) fn listen(view: gpui::WeakEntity<Screen>, window: &mut Window) {
    let moved = view.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble {
            let _ = moved.update(cx, |screen, cx| screen.grab_moved(event, cx));
        }
    });
    let released = view.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
            let _ = released.update(cx, |screen, cx| screen.grab_released(event, window, cx));
        }
    });
    let pressed = view;
    window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble {
            let _ = pressed.update(cx, |screen, cx| screen.grab_long_pressed(event, window, cx));
        }
    });
}
