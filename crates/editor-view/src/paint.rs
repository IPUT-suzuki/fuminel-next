use std::{
    f32::consts::FRAC_PI_2,
    hash::{DefaultHasher, Hash as _, Hasher as _},
};

use gpui::{
    Bounds, ContentMask, Context, CursorStyle, ElementInputHandler, FontId, GlyphId, Hitbox,
    HitboxBehavior, InteractiveElement as _, IntoElement, LongPressEvent, MouseButton,
    MouseMoveEvent, ParentElement as _, Render, Styled as _, TextAlign, TextRun, TouchDragEvent,
    Window, canvas, div, fill, font, point, px, radians, size,
};
use tategaki::{Affinity, GlyphKind, Goal};
use web_time::Instant;

use crate::{
    geometry::Page,
    keys,
    view::{EditorView, milliseconds, report},
};

/// 何も書いていないときに、薄く出す文。
const EMPTY: &str = "ここから書き始められます";

/// 左の引きで、右に写っている所を示す塗りと枠の濃さ。左で選んだ帯（0.35）と見分けられる範囲で薄くする
const SHOWN_FILL: f32 = 0.10;
const SHOWN_BORDER: f32 = 0.35;

/// 描いた字の数と、字形の指紋。面ごとに足していく。
#[derive(Default)]
struct Ink {
    glyphs: usize,
    notdef: usize,
    hash: Option<DefaultHasher>,
}

impl EditorView {
    fn paint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let started = Instant::now();
        // 位置が決まったあとの面と、寄せている間の、いま描く面
        let Some((page, gliding)) = self.shown_page() else {
            return;
        };
        self.probe.gliding = gliding;
        if gliding {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let colors = ui::palette(cx).clone();
        let font_id = *self
            .font
            .get_or_insert_with(|| window.text_system().resolve_font(&font(ui::BODY)));
        let mut ink = Ink {
            hash: Some(DefaultHasher::new()),
            ..Ink::default()
        };

        self.probe.pulled_caret = None;
        if let Some((pull, visible)) = self.pull_view(&page) {
            self.paint_divider(window, &page, &pull, &colors);
            self.paint_pane(window, &pull, &visible, font_id, &colors, &mut ink);
        }
        let visible = self.visible_in(&page);
        window.with_content_mask(
            Some(ContentMask {
                bounds: page.clip(),
            }),
            |window| {
                self.paint_pane(window, &page, &visible, font_id, &colors, &mut ink);
            },
        );

        if self.editor.document().utf16_len() == 0 && self.can_type() {
            self.paint_empty(window, cx);
        }
        let marked = self.editor.marked();
        let marked = marked.and_then(|marked| self.range_bounds(marked.start..marked.start));
        self.probe.marked = marked.map(|bounds| bounds.center());
        self.probe.glyphs = ink.glyphs;
        self.probe.notdef = ink.notdef;
        self.paint_bar(window, cx);
        self.probe.layout = ink.hash.map_or(0, |hash| hash.finish());
        self.probe.paints += 1;
        self.probe.scroll = std::mem::take(&mut self.scrolling);
        self.probe.paint = milliseconds(started);
        if let Some(edited) = self.edited_at.take() {
            self.probe.edit = milliseconds(edited);
        }
    }

    /// 左右の面の間の線と、右に写っている所を左に示す塗り。
    fn paint_divider(
        &mut self,
        window: &mut Window,
        hold: &Page,
        pull: &Page,
        colors: &ui::Palette,
    ) {
        let line = Bounds::new(
            point(pull.bounds.right(), pull.bounds.top()),
            size(
                hold.bounds.left() - pull.bounds.right(),
                pull.bounds.size.height,
            ),
        );
        window.paint_quad(fill(line, colors.line));
        let shown = pull.region(hold.blocks(), (hold.along(), hold.along() + hold.window()));
        let quad = fill(shown, colors.accent.opacity(SHOWN_FILL))
            .border_widths(px(1.))
            .border_color(colors.accent.opacity(SHOWN_BORDER));
        window.paint_quad(quad);
    }

    /// 本文を、`page` の位置に描く。選択の帯、変換中の線、字、カーソルの順。
    fn paint_pane(
        &mut self,
        window: &mut Window,
        page: &Page,
        visible: &[(usize, f32)],
        font_id: FontId,
        colors: &ui::Palette,
        ink: &mut Ink,
    ) {
        let own = !page.is_split() || page.scale() == 1.;
        let pane = usize::from(!own);
        self.probe.bands[pane] = None;
        self.probe.lines[pane] = None;
        // 左では、右に写っている所の青い塗りに重なるので、濃くする
        let band_color = if own {
            colors.selection
        } else {
            colors.accent.opacity(0.35)
        };
        let selection = self.editor.selection();
        for (start, span) in self.spans_in(visible, selection) {
            let band = page.band(start, span);
            self.probe.bands[pane].get_or_insert(band.center());
            window.paint_quad(fill(band, band_color));
        }
        if let Some(marked) = self.editor.marked() {
            for (start, span) in self.spans_in(visible, marked) {
                let line = page.underline(start, span);
                self.probe.lines[pane].get_or_insert(line.center());
                window.paint_quad(fill(line, colors.text));
            }
        }

        let (from, to) = page.visible();
        let edges = from - page.pitch()..to + page.pitch();
        let scale = page.scale();
        for &(index, start) in visible {
            let Some(layout) = self.editor.laid(index) else {
                continue;
            };
            for glyph in layout.glyphs_between(edges.start - start, edges.end - start) {
                let block = start + glyph.block;
                if !edges.contains(&block) {
                    continue;
                }
                ink.glyphs += 1;
                ink.notdef += usize::from(glyph.id == 0);
                let rotation = match glyph.kind {
                    GlyphKind::Upright => 0.,
                    GlyphKind::Rotated => FRAC_PI_2,
                };
                let origin = page.to_screen(block, glyph.inline);
                let place =
                    [origin.x, origin.y, px(glyph.size * scale)].map(|at| f32::from(at).to_bits());
                if let Some(hash) = &mut ink.hash {
                    (glyph.id, place).hash(hash);
                }
                let mask = ContentMask {
                    bounds: page.ink_clip(),
                };
                let painted = window.with_content_mask(Some(mask), |window| {
                    window.paint_glyph_rotated(
                        origin,
                        font_id,
                        GlyphId(glyph.id),
                        px(glyph.size * scale),
                        colors.text,
                        radians(rotation),
                    )
                });
                if let Err(error) = painted {
                    log::error!("文字を描けません：{error:#}");
                }
            }
        }

        if own {
            self.probe.caret = None;
        }
        let choosing = self.editor.selection();
        let choosing = choosing.start != choosing.end;
        // メニューを開いている間も、貼り付ける所が分かるようにする
        let active = self.focus.is_focused(window) || self.menu.is_some();
        if active && self.can_type() && !choosing {
            let head = self.editor.head();
            let index = self.editor.document().locate(head).0;
            let start = visible.iter().find(|(shown, _)| *shown == index);
            if let (Some(&(_, start)), Some(span)) = (start, report(self.editor.caret())) {
                let caret = page.caret(start, span);
                if own {
                    self.probe.caret = Some(caret.center());
                } else {
                    self.probe.pulled_caret = Some(caret.center());
                }
                window.paint_quad(fill(caret, colors.accent));
            }
        }
    }

    fn paint_empty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.page else {
            return;
        };
        let size = px(page.font_size);
        // 縦書きでは1字ずつ縦に置く。横に寝かせる字は使っていない
        let pieces: Vec<String> = if page.vertical {
            EMPTY.chars().map(String::from).collect()
        } else {
            vec![EMPTY.to_owned()]
        };
        let Some(layout) = report(self.editor.layout_to(0, Goal::Line(0))) else {
            return;
        };
        let mut span = layout.caret(0, Affinity::Downstream);
        for piece in pieces {
            let run = TextRun {
                len: piece.len(),
                font: font(ui::BODY),
                color: ui::palette(cx).muted.opacity(0.7),
                ..TextRun::default()
            };
            let line = window
                .text_system()
                .shape_line(piece.into(), size, &[run], None);
            let origin = page.text_box(0., span).origin;
            if let Err(error) = line.paint(origin, size, TextAlign::Left, None, window, cx) {
                log::error!("文字を描けません：{error:#}");
            }
            span.start += page.font_size;
            span.end = span.start;
        }
    }

    /// ドラッグは面の外に出ても続くので、面の上かどうかを問わずに受ける。
    ///
    /// 長押しは、押した所の上に何も重なっていないときだけ受ける。受けないものは、離したときに、上にある
    /// ものを押したことになる。受け始めたら、出した帯が指の下に重なっても、離すまで受ける。
    fn listen(&self, area: Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.bubble() {
                return;
            }
            if view.read(cx).is_pulling() {
                view.update(cx, |view, cx| match event.pressed_button {
                    Some(MouseButton::Left) => view.pull(event.position, cx),
                    _ => view.let_go(cx),
                });
            } else if view.read(cx).is_dragging() {
                view.update(cx, |view, cx| match event.pressed_button {
                    Some(MouseButton::Left) => view.drag_to(event.position, window, cx),
                    _ => view.release(cx),
                });
            }
        });
        let view = cx.entity();
        window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
            if phase.bubble() {
                view.update(cx, |view, cx| view.on_touch_drag(event, window, cx));
            }
        });
        let view = cx.entity();
        window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
            if !phase.bubble() {
                return;
            }
            if view.read(cx).holding && event.phase != gpui::TouchPhase::Started {
                view.update(cx, |view, cx| view.on_long_press(event, window, cx));
                return;
            }
            if !area.is_hovered_at(event.start_position, window) {
                return;
            }
            if view.read(cx).in_pull(event.start_position) {
                // 左の引きでの長押しは、何もしない。離したときに、押したことにもしない
                window.prevent_default();
            } else {
                view.update(cx, |view, cx| view.on_long_press(event, window, cx));
            }
        });
    }
}

impl Render for EditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.settle();
        let view = cx.entity();
        let narrow = ui::is_narrow(window);
        let surface = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, area, window, cx| {
                let focus = view.read(cx).focus.clone();
                let input = ElementInputHandler::new(bounds, view.clone());
                window.handle_input(&focus, input, cx);
                // 勢いで送られている間、この面の外に置いた指は、止めずにふつうの指として扱う（#189）
                window.insert_fling_hitbox(&area);
                view.update(cx, |view, cx| {
                    let moved = view.fit(bounds, narrow)
                        && (view.shows_tools() || view.tools.copied.is_some());
                    if moved || view.bar_is_stale() {
                        // 道具の帯とスクロールバーは、前の面で置いてある
                        cx.on_next_frame(window, |_, _, cx| cx.notify());
                    }
                    view.listen(area, window, cx);
                    view.paint(window, cx);
                    if view.editor.has_rest() {
                        // 長い段落の組み残しは、1コマに少しずつ組む。組み終えたら止まる
                        cx.on_next_frame(window, |view, _, cx| view.lay_more(cx));
                    }
                });
            },
        );
        let element = div()
            .id("manuscript")
            .size_full()
            .overflow_hidden()
            .key_context(if self.converting {
                keys::CONVERTING
            } else {
                keys::CONTEXT
            })
            .track_focus(&self.focus)
            .cursor(if self.style().vertical {
                CursorStyle::IBeamCursorForVerticalLayout
            } else {
                CursorStyle::IBeam
            });
        let surface = Self::with_keys(element, cx)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| view.release(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| view.release(cx)),
            )
            .on_scroll(cx.listener(Self::on_scroll))
            .child(surface.size_full());
        // 道具は本文の外に置く。中に置くと、ルビの欄で押したキーが本文の操作にもなる
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(surface)
            .children(self.render_bar(window, cx))
            .children(self.render_tools(window, cx))
            .children(self.render_menu(window, cx))
    }
}
