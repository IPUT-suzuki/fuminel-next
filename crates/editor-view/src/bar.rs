//! 見えている所を示し、つかんで送るスクロールバー。縦書きでは下、横書きでは右に置く。

use std::time::Duration;

use gpui::{
    Context, Hitbox, HitboxBehavior, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement as _, Pixels, Point, StatefulInteractiveElement as _,
    Styled as _, Task, TouchDragEvent, TouchPhase, Window, canvas, div, fill,
    prelude::FluentBuilder as _, px,
};
use tategaki::Outline;
use web_time::Instant;

use crate::{
    geometry::Thumb,
    view::{EditorView, milliseconds, report},
};

/// 送り終えてから、控えめな見た目に戻すまで。
const REST: Duration = Duration::from_millis(800);

#[derive(Default)]
pub(crate) struct Bar {
    grab: Option<Grab>,
    over: bool,
    /// 送っている間だけある
    busy: Option<Task<()>>,
    /// 押す所を置いてあるか
    placed: bool,
    /// 置いた押す所。上にメニューなどが重なっていれば、そこでは指でつかめない
    area: Option<Hitbox>,
}

/// つかんでいるバー。
///
/// 送ると段落が組まれて見積もりが変わるが、つかんだときのものを使い続ける。途中で替えると、
/// バーが指から離れたり、同じ向きに動かしているのに本文が戻ったりする。
struct Grab {
    outline: Outline,
    thumb: Thumb,
    /// つまみのはじめから、指までの長さ
    hold: f32,
    moved: bool,
}

impl EditorView {
    /// 今描くつまみ。全部が見えていれば `None`。
    pub(crate) fn thumb(&self) -> Option<Thumb> {
        if let Some(grab) = &self.bar.grab {
            return Some(grab.thumb);
        }
        // 分けている間は、左の引きがスクロールバーの代わりになる
        if self.is_split() {
            return None;
        }
        let (position, total) = self.editor.position();
        self.page?.thumb(position, total)
    }

    /// 描いた面に合わせて、押す所を置き直すか。
    pub(crate) fn bar_is_stale(&self) -> bool {
        self.thumb().is_some() != self.bar.placed
    }

    pub(crate) fn is_pulling(&self) -> bool {
        self.bar.grab.is_some()
    }

    pub(crate) fn let_go(&mut self, cx: &mut Context<Self>) {
        // 描く前に離されても、動かした分は送る
        self.follow_bar();
        if self.bar.grab.take().is_some() {
            self.keep_busy(cx);
            cx.notify();
        }
    }

    /// 送っている間は見やすくする。
    pub(crate) fn keep_busy(&mut self, cx: &mut Context<Self>) {
        self.bar.busy = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(REST).await;
            view.update(cx, |view, cx| {
                view.bar.busy = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// つまみの上ならつかみ、外ならつまみをそこへ動かしてつかむ。
    fn grab(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(page), Some(thumb)) = (self.page, self.thumb()) else {
            return;
        };
        let at = page.along_bar(position);
        let on = (thumb.start..=thumb.start + thumb.length).contains(&at);
        self.bar.grab = Some(Grab {
            outline: self.editor.outline(),
            thumb,
            hold: if on {
                at - thumb.start
            } else {
                thumb.length / 2.
            },
            moved: false,
        });
        if !on {
            self.pull(position, cx);
        }
        cx.notify();
    }

    /// 次に描くときに送る。1コマの間に何度動いても、組むのは1度で済む。
    pub(crate) fn pull(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let (Some(page), Some(grab)) = (self.page, &mut self.bar.grab) {
            let room = page.track() - grab.thumb.length;
            let start = page.along_bar(position) - grab.hold;
            grab.thumb.start = start.clamp(0., room.max(0.));
            grab.moved = true;
            cx.notify();
        }
    }

    /// つかんで動かした分だけ送る。
    pub(crate) fn follow_bar(&mut self) {
        let (Some(page), Some(grab)) = (self.page, &mut self.bar.grab) else {
            return;
        };
        if !std::mem::take(&mut grab.moved) {
            return;
        }
        let started = Instant::now();
        let room = page.track() - grab.thumb.length;
        let fraction = if room > 0. {
            grab.thumb.start / room
        } else {
            0.
        };
        let view = page.text_extent();
        report(self.editor.scroll_to(&grab.outline, fraction, view));
        self.scrolling += milliseconds(started);
    }

    /// 別の所で本文が変わっても、つかんだまま続けられるようにする。
    pub(crate) fn renew_bar(&mut self) {
        if let Some(grab) = &mut self.bar.grab {
            grab.outline = self.editor.outline();
        }
    }

    /// 組み方や本文が変わったら、つかんだときの見積もりは使えない。
    pub(crate) fn drop_bar(&mut self) {
        self.bar.grab = None;
    }

    pub(crate) fn paint_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(page), Some(thumb)) = (self.page, self.thumb()) else {
            self.probe.bar = None;
            return;
        };
        let (thickness, strength) = if self.bar.over || self.is_pulling() {
            (8., 0.8)
        } else if self.bar.busy.is_some() {
            (6., 0.65)
        } else {
            (4., 0.35)
        };
        let bounds = page.thumb_bounds(thumb, thickness);
        let color = ui::palette(cx).muted.opacity(strength);
        window.paint_quad(fill(bounds, color).corner_radii(px(thickness / 2.)));
        self.probe.bar = Some(bounds);
    }

    /// 指でつまみをつかむ。受けたと伝えないと、面を送る操作になる。
    pub(crate) fn on_touch_drag(
        &mut self,
        event: &TouchDragEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.phase == TouchPhase::Started {
            let area = self.bar.area.as_ref().filter(|_| self.thumb().is_some());
            if !area.is_some_and(|area| area.is_hovered_at(event.start_position, window)) {
                return;
            }
            self.grab(event.start_position, cx);
        } else if !self.is_pulling() {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        if event.phase != TouchPhase::Cancelled {
            self.pull(event.position, cx);
        }
        if matches!(event.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.let_go(cx);
        }
        window.invalidate_character_coordinates();
    }

    /// つかむ所。細いバーより広く取るが、本文の字にはかけない。
    pub(crate) fn render_bar(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        self.bar.placed = self.thumb().is_some();
        if !self.bar.placed {
            self.bar.over = false;
            self.bar.area = None;
            return None;
        }
        let page = self.page?;
        let area = page.bar_area(ui::is_narrow(window));
        let view = cx.entity();
        Some(
            div()
                .id("scrollbar")
                .absolute()
                .right_0()
                .bottom_0()
                .map(|this| match page.vertical {
                    true => this.w_full().h(area.size.height),
                    false => this.h_full().w(area.size.width),
                })
                .cursor_default()
                .block_mouse_except_scroll()
                .on_hover(cx.listener(|view, over: &bool, _, cx| {
                    view.bar.over = *over;
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, event: &MouseDownEvent, window, cx| {
                        // 焦点を本文から動かさない
                        window.prevent_default();
                        view.grab(event.position, cx);
                        window.invalidate_character_coordinates();
                    }),
                )
                .child(
                    canvas(
                        move |bounds, window, cx| {
                            let area = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                            view.update(cx, |view, _| view.bar.area = Some(area));
                        },
                        |_, (), _, _| {},
                    )
                    .size_full(),
                ),
        )
    }
}
