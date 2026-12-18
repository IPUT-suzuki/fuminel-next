//! 表紙の格子の本棚（#411）。最後に書いた本を横長の1枚で出し、そのあとに表紙を格子に並べる。
//!
//! 並べ方（列の数・表紙の幅）は `ui::grid`。ここでは、縦に送る一覧（`gpui::list`）と、押したときの動きを決める。
//! 一覧は、先頭が横長の1枚（あれば）、そのあとが表紙の段。見えている段だけを描く。押す・長押しの「…」・探す・
//! 並べ替え・ゴミ箱は、背表紙の形と同じ（`shelf_view.rs`・`shelf_ops.rs`）。

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{
    AnyElement, App, ClickEvent, Context, IntoElement as _, ListAlignment, ListOffset, ListState,
    ParentElement as _, SharedString, Styled as _, WeakEntity, Window, div, hsla, list, px,
};
use ui::Marks;

use crate::{
    sheet::Spots,
    shelf_ops::more_button,
    shelf_view::{Plan, ShelfEvent, ShelfView, day_label},
};

/// 最後に書いた本の1枚の印は、この頭に作品の名前を付けた名前で持つ（表紙の格子の同じ作品の印と分ける）。
pub(crate) const LEAD: &str = "lead:";

impl ShelfView {
    /// 表紙の格子の一覧。並べ方が変わったときは、前の送り位置を保ったまま測り直す。
    pub(crate) fn render_covers(
        &mut self,
        plan: &Rc<Plan>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = plan.lines.len() + usize::from(plan.open);
        let state = match self.cover.take() {
            Some((state, laid)) => {
                if !Rc::ptr_eq(&laid, plan) {
                    // 並べ方が変わったら測り直す。見ていた所は保つ
                    let top = state.logical_scroll_top();
                    state.reset(count);
                    state.scroll_to(ListOffset {
                        item_ix: top.item_ix.min(count.saturating_sub(1)),
                        offset_in_item: top.offset_in_item,
                    });
                }
                state
            }
            // 全部の段を測る。測らない段は高さが0に見え、測り終えた所が棚の終わりになって、送れない
            None => ListState::new(count, ListAlignment::Top, px(0.)).measure_all(),
        };
        self.cover = Some((state.clone(), plan.clone()));
        let marks = self.marks.clone();
        let spots = self.ops.spots();
        let view = cx.weak_entity();
        let plan = plan.clone();
        list(state, move |index, window, cx| {
            Self::cover_item(&plan, index, &marks, &spots, &view, window, cx)
        })
        .size_full()
        .into_any_element()
    }

    /// 一覧の1つ分。`index` が0で最後に書いた本の1枚があれば、それ。ほかは表紙の段。
    fn cover_item(
        plan: &Rc<Plan>,
        index: usize,
        marks: &Rc<RefCell<HashMap<String, Marks>>>,
        spots: &Spots,
        view: &WeakEntity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let grid = plan.grid;
        let last = plan.lines.len() + usize::from(plan.open) - 1;
        let top = if index == 0 { grid.pad_top } else { 0. };
        let bottom = if index == last {
            grid.pad_bottom
        } else {
            grid.gap
        };
        let item = div()
            .w_full()
            .flex()
            .items_start()
            .px(px(grid.pad_side))
            .pt(px(top))
            .pb(px(bottom));
        if plan.open && index == 0 {
            return item
                .child(Self::lead(plan, marks, view, window, cx))
                .into_any_element();
        }
        let row = index - usize::from(plan.open);
        let covers: Vec<AnyElement> = plan.lines[row]
            .clone()
            .map(|at| Self::cover(plan, at, marks, spots, view, cx))
            .collect();
        item.gap(px(grid.gap)).children(covers).into_any_element()
    }

    /// 開く動き。名前を持って、根元に知らせる。
    fn opener(
        view: &WeakEntity<Self>,
        name: &str,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + Clone + 'static {
        let (view, name) = (view.clone(), name.to_owned());
        move |_, _, cx| {
            let _ = view.update(cx, |_, cx| cx.emit(ShelfEvent::Open(name.clone())));
        }
    }

    /// 最後に書いた本の、横長の1枚。
    fn lead(
        plan: &Rc<Plan>,
        marks: &Rc<RefCell<HashMap<String, Marks>>>,
        view: &WeakEntity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let row = &plan.shown[0];
        let mark = marks
            .borrow_mut()
            .entry(format!("{LEAD}{}", row.name))
            .or_default()
            .clone();
        let spec = ui::Lead {
            name: row.name.clone(),
            title: row.title.clone(),
            count: ui::count_label(row.count).filter(|_| plan.key.info.count),
            date: (row.changed > 0 && plan.key.info.date).then(|| day_label(row.changed, true)),
            width: plan.grid.cols as f32 * plan.grid.width
                + (plan.grid.cols - 1) as f32 * plan.grid.gap,
            marks: mark,
        };
        ui::lead(spec, Self::opener(view, &row.name), window, cx).into_any_element()
    }

    /// 表紙1枚。右下に「作品の操作」の「…」を重ねる。
    fn cover(
        plan: &Rc<Plan>,
        index: usize,
        marks: &Rc<RefCell<HashMap<String, Marks>>>,
        spots: &Spots,
        view: &WeakEntity<Self>,
        cx: &mut App,
    ) -> AnyElement {
        let row = &plan.shown[index];
        let mark = marks
            .borrow_mut()
            .entry(row.name.clone())
            .or_default()
            .clone();
        let spec = ui::Cover {
            name: row.name.clone(),
            title: row.title.clone(),
            count: ui::count_label(row.count).filter(|_| plan.key.info.count),
            date: (row.changed > 0 && plan.key.info.date).then(|| day_label(row.changed, false)),
            excerpt: row.excerpt.clone().filter(|_| plan.key.info.excerpt),
            width: plan.grid.width,
            marks: mark,
        };
        let (_, ink) = ui::skin(ui::Part::Book, cx).cover(&row.name);
        let id = SharedString::from(format!("book-{}", row.name));
        let open = Self::opener(view, &row.name);
        let button = ui::cover_button(id, spec, cx)
            .on_click(move |event, window, cx| open(event, window, cx))
            .into_any_element();
        let faded = hsla(ink.h, ink.s, ink.l, ink.a * 0.9);
        div()
            .relative()
            .flex_none()
            .w(px(plan.grid.width))
            .child(button)
            .child(
                div()
                    .absolute()
                    .bottom(px(2.))
                    .right(px(2.))
                    .child(more_button(
                        &row.name,
                        view,
                        spots,
                        plan.key.narrow,
                        faded,
                        cx,
                    )),
            )
            .into_any_element()
    }
}
