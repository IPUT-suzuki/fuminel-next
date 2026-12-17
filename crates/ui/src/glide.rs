//! 動くカーソル。並んだ項目の後ろに、選んでいる項目の四角を描く。
//!
//! 前の場所から次の場所へ、進む側の辺が先に着く。4つの辺を別々に動かし、進む側を0.12秒、
//! 後ろを0.28秒にする。項目の位置は、描く前に測った値を使う。動き終えたら、次のコマを頼まない。
//! 動くカーソルでない見た目では、印はその場で替わる。

use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, Bounds, Canvas, Element, ElementId, GlobalElementId, Hsla, InspectorElementId, LayoutId,
    Pixels, Point, Style, Styled as _, Window, canvas, fill, point, px, relative,
};
use web_time::Instant;

use crate::{
    look::Skin,
    motion::{Pace, Tween, reduced_motion},
};

/// 印の形。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// 項目いっぱいの四角
    Block,
    /// 項目の下の線（太さ）
    Underline(f32),
}

/// 動くカーソルの1つ。項目の後ろの印（[`Glide::mark`]）と、項目の位置を測る目印（[`Glide::slot`]）を作る。
#[derive(Clone)]
pub struct Glide {
    id: ElementId,
    selected: Option<usize>,
    color: Hsla,
    radius: Pixels,
    mark: Mark,
    pace: Pace,
    /// 進む側の辺の時間と、後ろの辺の時間（ミリ秒）
    fast: f32,
    slow: f32,
    slots: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
}

impl Glide {
    /// `radius` は、基準の角（見た目の角の倍率を掛ける前）。
    pub fn new(
        id: impl Into<ElementId>,
        skin: &Skin,
        selected: Option<usize>,
        color: Hsla,
        radius: f32,
        mark: Mark,
        pace: Pace,
    ) -> Self {
        Self {
            id: id.into(),
            selected,
            color,
            radius: skin.r(radius),
            mark,
            pace,
            fast: skin.ms(120.),
            slow: skin.ms(280.),
            slots: Rc::default(),
        }
    }

    /// 印。項目を並べる箱の、いちばん前の子にする（箱は `relative()` にする）。
    pub fn mark(&self) -> GlideMark {
        GlideMark {
            glide: self.clone(),
        }
    }

    /// `index` 番目の項目の位置を測る目印。項目の中に置く（項目は `relative()` にする）。
    pub fn slot(&self, index: usize) -> Canvas<()> {
        let slots = self.slots.clone();
        canvas(
            move |bounds, _, _| {
                let mut slots = slots.borrow_mut();
                if slots.len() <= index {
                    slots.resize(index + 1, None);
                }
                slots[index] = Some(bounds);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

pub struct GlideMark {
    glide: Glide,
}

struct MarkState {
    epoch: Instant,
    edges: [Tween; 4],
}

impl Element for GlideMark {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.glide.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            position: gpui::Position::Absolute,
            ..Style::default()
        };
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        style.inset.top = px(0.).into();
        style.inset.left = px(0.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _state: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let glide = &self.glide;
        let Some(slot) = glide
            .selected
            .and_then(|index| glide.slots.borrow().get(index).copied().flatten())
        else {
            return;
        };
        let target = [
            slot.top() - bounds.top(),
            slot.right() - bounds.left(),
            slot.bottom() - bounds.top(),
            slot.left() - bounds.left(),
        ]
        .map(f32::from);
        let quiet = glide.fast <= 0. || cx.reduce_motion() || reduced_motion();
        let (edges, moving) =
            window.with_element_state(id.expect("id がある"), |state: Option<MarkState>, _| {
                let mut state = state.unwrap_or_else(|| MarkState {
                    epoch: cx.background_executor().now(),
                    edges: target.map(Tween::at),
                });
                let now = cx.background_executor().now();
                let now = now.saturating_duration_since(state.epoch).as_secs_f64() * 1000.;
                // 進む側の辺（右・下は増える向き、左・上は減る向き）が先に着く
                for (index, edge) in state.edges.iter_mut().enumerate() {
                    let forward = target[index] > edge.target();
                    let leading = (index == 1 || index == 2) == forward;
                    let ms = if quiet {
                        0.
                    } else if leading {
                        glide.fast
                    } else {
                        glide.slow
                    };
                    edge.aim(target[index], ms, glide.pace, now);
                }
                let edges = state.edges.map(|edge| edge.value(now));
                let moving = state.edges.iter().any(|edge| !edge.done(now));
                ((edges, moving), state)
            });
        let [top, right, bottom, left] = edges;
        let origin = bounds.origin;
        let place = |x: f32, y: f32| -> Point<Pixels> { point(origin.x + px(x), origin.y + px(y)) };
        let rect = match glide.mark {
            Mark::Block => Bounds::from_corners(place(left, top), place(right, bottom)),
            Mark::Underline(thickness) => {
                Bounds::from_corners(place(left, bottom - thickness), place(right, bottom))
            }
        };
        let radius = match glide.mark {
            Mark::Block => glide.radius,
            Mark::Underline(_) => px(0.),
        };
        window.paint_quad(fill(rect, glide.color).corner_radii(radius));
        if moving {
            window.request_animation_frame();
        }
    }
}
