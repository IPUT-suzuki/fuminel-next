//! 動き。値を1つ覚えて目標へ近づける `Tween` と、それで部品を動かす `Eased`。
//!
//! 部品ごとに時計を持たない。動いている間だけ次のコマを頼み、動き終えたら何も頼まない。
//! 端末が「動きを減らす」のときと、動きが「なし」（時間が0）のときは、すぐ目標へ行く。

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};
use web_time::Instant;

/// 進み方。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// `cubic-bezier(.23, 1, .32, 1)`。始めに速く、終わりにゆっくり
    Out,
    /// 段で進める。滑らかにしない
    Steps(u32),
}

/// `cubic-bezier(.23, 1, .32, 1)`。0〜1の時間から0〜1の進みを返す。
pub fn ease_out(time: f32) -> f32 {
    const X1: f32 = 0.23;
    const Y1: f32 = 1.;
    const X2: f32 = 0.32;
    const Y2: f32 = 1.;
    let time = time.clamp(0., 1.);
    let bezier = |t: f32, a: f32, b: f32| {
        let u = 1. - t;
        3. * u * u * t * a + 3. * u * t * t * b + t * t * t
    };
    // x(t) = time になる t を、二分法で探す
    let (mut low, mut high) = (0f32, 1f32);
    for _ in 0..24 {
        let middle = (low + high) / 2.;
        if bezier(middle, X1, X2) < time {
            low = middle;
        } else {
            high = middle;
        }
    }
    bezier((low + high) / 2., Y1, Y2)
}

impl Pace {
    fn shape(self, time: f32) -> f32 {
        match self {
            Pace::Out => ease_out(time),
            Pace::Steps(steps) => {
                let steps = steps.max(1) as f32;
                ((time * steps).floor() / steps).min(1.)
            }
        }
    }
}

/// 目標へ近づく値。時刻はミリ秒で、どこから数えてもよい。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    from: f32,
    to: f32,
    began: f64,
    ms: f32,
    pace: Pace,
}

impl Tween {
    /// 動かず、`value` にいる。
    pub fn at(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            began: 0.,
            ms: 0.,
            pace: Pace::Out,
        }
    }

    /// 今の値。
    pub fn value(&self, now: f64) -> f32 {
        if self.ms <= 0. {
            return self.to;
        }
        let time = ((now - self.began) / f64::from(self.ms)) as f32;
        if time >= 1. {
            return self.to;
        }
        self.from + (self.to - self.from) * self.pace.shape(time)
    }

    /// 目標に着いたか。
    pub fn done(&self, now: f64) -> bool {
        self.ms <= 0. || now - self.began >= f64::from(self.ms)
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    /// 目標を替える。途中なら、今の値から続ける。`ms` が0なら、すぐ着く。
    pub fn aim(&mut self, to: f32, ms: f32, pace: Pace, now: f64) {
        if (to - self.to).abs() < f32::EPSILON {
            return;
        }
        STARTS.with(|starts| {
            let (moved, jumped) = starts.get();
            starts.set(if ms > 0. {
                (moved.wrapping_add(1), jumped)
            } else {
                (moved, jumped.wrapping_add(1))
            });
        });
        let from = self.value(now);
        *self = Self {
            from,
            to,
            began: now,
            ms,
            pace,
        };
    }
}

thread_local! {
    /// 目標が替わった回数（試験用）。「動いて着く」と「すぐ着く」を分けて数える。描く速さに左右されない
    static STARTS: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
}

/// 目標が替わった回数。「動いて着く（`ms` が正）」と「すぐ着く」の順。試験用。
pub fn starts() -> (u32, u32) {
    STARTS.with(std::cell::Cell::get)
}

/// 端末の設定が「動きを減らす」か。
#[cfg(target_family = "wasm")]
pub fn reduced_motion() -> bool {
    use js_sys::{Function, Reflect};
    use wasm_bindgen::JsCast as _;
    let global = js_sys::global();
    let ask = Reflect::get(&global, &"matchMedia".into())
        .ok()
        .and_then(|found| found.dyn_into::<Function>().ok());
    let Some(ask) = ask else {
        return false;
    };
    ask.call1(&global, &"(prefers-reduced-motion: reduce)".into())
        .ok()
        .and_then(|found| Reflect::get(&found, &"matches".into()).ok())
        .and_then(|matches| matches.as_bool())
        .unwrap_or(false)
}

#[cfg(not(target_family = "wasm"))]
pub fn reduced_motion() -> bool {
    false
}

/// gpui の部品（`with_animation`）にも、端末の「動きを減らす」を伝える。
pub(crate) fn refresh_reduced(cx: &mut App) {
    cx.set_reduce_motion(reduced_motion());
}

/// 時刻の元。画面ごとに1つ。
struct Clock {
    epoch: Instant,
}

fn milliseconds(clock: &Clock, cx: &App) -> f64 {
    let now: Instant = cx.background_executor().now();
    now.saturating_duration_since(clock.epoch).as_secs_f64() * 1000.
}

/// 目標の値に合わせて、部品を作り直しながら動かす。
///
/// `target` が替わると、今の値から目標へ、`ms` ミリ秒で動く。途中で替わっても戻らない。
/// 初めて描くときは動かさない。動いている間だけ次のコマを頼む。
pub struct Eased<E> {
    id: ElementId,
    element: Option<E>,
    target: f32,
    ms: f32,
    pace: Pace,
    animator: Option<Box<dyn FnOnce(E, f32) -> E>>,
}

/// `element` を `animator(element, 今の値)` で作り直しながら、`target` へ動かす。
pub fn eased<E: IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
    target: f32,
    ms: f32,
    pace: Pace,
    animator: impl FnOnce(E, f32) -> E + 'static,
) -> Eased<E> {
    Eased {
        id: id.into(),
        element: Some(element),
        target,
        ms,
        pace,
        animator: Some(Box::new(animator)),
    }
}

struct EasedState {
    clock: Clock,
    tween: Tween,
}

impl<E: IntoElement + 'static> Element for Eased<E> {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let (target, ms, pace) = (self.target, self.ms, self.pace);
        let quiet = ms <= 0. || cx.reduce_motion() || reduced_motion();
        window.with_element_state(global_id.expect("id がある"), |state, window| {
            let mut state = state.unwrap_or_else(|| EasedState {
                clock: Clock {
                    epoch: cx.background_executor().now(),
                },
                tween: Tween::at(target),
            });
            let now = milliseconds(&state.clock, cx);
            state
                .tween
                .aim(target, if quiet { 0. } else { ms }, pace, now);
            let value = state.tween.value(now);
            if !state.tween.done(now) {
                window.request_animation_frame();
            }
            let element = self.element.take().expect("1回だけ呼ばれる");
            let animate = self.animator.take().expect("1回だけ呼ばれる");
            let mut element = animate(element, value).into_any_element();
            ((element.request_layout(window, cx), element), state)
        })
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        element: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        element: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

/// `from` から `to` へ `value`（0〜1）だけ進んだ値。
pub fn lerp(from: f32, to: f32, value: f32) -> f32 {
    from + (to - from) * value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_starts_fast_and_ends_at_one() {
        assert!(ease_out(0.).abs() < 1e-3);
        assert!((ease_out(1.) - 1.).abs() < 1e-3);
        assert!(ease_out(0.2) > 0.5);
        assert!(ease_out(0.5) > ease_out(0.2));
    }

    #[test]
    fn a_new_target_starts_from_where_it_is() {
        let mut tween = Tween::at(0.);
        tween.aim(100., 200., Pace::Out, 0.);
        let halfway = tween.value(60.);
        assert!(halfway > 0. && halfway < 100.);
        // 途中で戻す。今の値から、0へ向かう
        tween.aim(0., 200., Pace::Out, 60.);
        assert!((tween.value(60.) - halfway).abs() < 1e-3);
        assert!(tween.value(100.) < halfway);
        assert_eq!(tween.value(260.), 0.);
    }

    #[test]
    fn a_target_that_changes_midway_never_jumps_back() {
        let mut tween = Tween::at(0.);
        tween.aim(1., 200., Pace::Out, 0.);
        let mut last = 0.;
        // 目標を替えず、同じ目標を何度も頼んでも、動きは進み続ける
        for now in (0..=200).step_by(10) {
            tween.aim(1., 200., Pace::Out, f64::from(now));
            let value = tween.value(f64::from(now));
            assert!(value >= last);
            last = value;
        }
        assert_eq!(last, 1.);
    }

    #[test]
    fn it_stops_when_it_arrives() {
        let mut tween = Tween::at(0.);
        tween.aim(5., 100., Pace::Out, 0.);
        assert!(!tween.done(50.));
        assert!(tween.done(100.));
        assert_eq!(tween.value(1000.), 5.);
    }

    #[test]
    fn no_time_means_it_arrives_at_once() {
        let mut tween = Tween::at(0.);
        tween.aim(5., 0., Pace::Out, 0.);
        assert!(tween.done(0.));
        assert_eq!(tween.value(0.), 5.);
    }

    #[test]
    fn steps_advance_in_whole_steps() {
        let mut tween = Tween::at(0.);
        tween.aim(4., 400., Pace::Steps(4), 0.);
        assert_eq!(tween.value(50.), 0.);
        assert_eq!(tween.value(150.), 1.);
        assert_eq!(tween.value(399.), 3.);
        assert_eq!(tween.value(400.), 4.);
    }
}
