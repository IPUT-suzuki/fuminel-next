use std::{f32::consts::FRAC_PI_2, ops::Range};

use gpui::{
    Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    FocusHandle, FontId, GlyphId, Hsla, InteractiveElement as _, IntoElement, KeyBinding,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement as _, Pixels, Point, Render, Result,
    ScrollEvent, StatefulInteractiveElement as _, Styled as _, Task, UTF16Selection, Window,
    actions, canvas, div, fill, font, point, px, radians, rgb, rgba, size,
};
use model::{Kind, NodeId, Op, Order, Part, Place};
use sync::{Replica, append_paragraph};
use tategaki::{
    Affinity, Edit, Editor, GlyphKind, Metrics, Movement, Pos, Span, Typesetter, parse,
};

use crate::{PROBE, binding, words};

actions!(
    tategaki,
    [
        Up,
        Down,
        Left,
        Right,
        SelectUp,
        SelectDown,
        SelectLeft,
        SelectRight,
        Home,
        End,
        SelectHome,
        SelectEnd,
        DocumentStart,
        DocumentEnd,
        SelectAll,
        Backspace,
        Delete,
        Enter,
        Copy,
        Cut,
    ]
);

/// 貼り付けは、ブラウザの paste イベントが `replace_text_in_range` に届けるので割り当てない。
pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        binding("up", Up),
        binding("down", Down),
        binding("left", Left),
        binding("right", Right),
        binding("shift-up", SelectUp),
        binding("shift-down", SelectDown),
        binding("shift-left", SelectLeft),
        binding("shift-right", SelectRight),
        binding("home", Home),
        binding("end", End),
        binding("shift-home", SelectHome),
        binding("shift-end", SelectEnd),
        binding("backspace", Backspace),
        binding("delete", Delete),
        binding("enter", Enter),
        binding("ctrl-home", DocumentStart),
        binding("ctrl-end", DocumentEnd),
        binding("ctrl-a", SelectAll),
        binding("ctrl-c", Copy),
        binding("ctrl-x", Cut),
        binding("cmd-home", DocumentStart),
        binding("cmd-end", DocumentEnd),
        binding("cmd-a", SelectAll),
        binding("cmd-c", Copy),
        binding("cmd-x", Cut),
    ]
}

const SAMPLE: &str = "　｜吾輩《わがはい》は猫《ねこ》である。名前はまだ無い。
　どこで生れたかとんと｜見当《けんとう》がつかぬ。何でも薄暗いじめじめした所で《《ニャーニャー》》泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。

「え、12月25日!?　それは本当ですか」
　彼は Rust と gpui で書かれたエディタを、ゆっくりと開いた。「速い……」——そう呟《つぶや》いた。";

const FONT_SIZE: f32 = 22.;
const LINE_PITCH: f32 = 40.;
const PADDING: f32 = 40.;

pub struct EditorView {
    /// 本文の持ち主。保存と同期はしないので、記録はたまるだけになる
    replica: Replica,
    home: model::Home,
    editor: Editor,
    focus: FocusHandle,
    vertical: bool,
    selecting: bool,
    bounds: Option<Bounds<Pixels>>,
    font_id: Option<FontId>,
    /// 次に描くとき、カーソルを見える位置へ動かす
    reveal: bool,
    /// 直前の書き換えを始めた時刻（ミリ秒）
    edited_at: Option<f64>,
    edit_ms: f64,
    /// 書き換えの処理だけの時間
    handle_ms: f64,
}

pub fn now() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map_or(0., |performance| performance.now())
}

fn metrics(vertical: bool, bounds: Option<Bounds<Pixels>>) -> Metrics {
    let extent = bounds.map_or(600., |bounds| {
        f32::from(if vertical {
            bounds.size.height
        } else {
            bounds.size.width
        }) - PADDING * 2.
    });
    Metrics {
        font_size: FONT_SIZE,
        line_pitch: LINE_PITCH,
        // 1行に入る字数をそろえる
        line_extent: (extent / FONT_SIZE).floor().max(4.) * FONT_SIZE,
        vertical,
    }
}

/// 文章を1つの場面に書く。
fn write(source: &str) -> (Replica, model::Home) {
    let mut replica = Replica::new(1, 0);
    let create = Op::CreateNode {
        kind: Kind::Scene,
        place: Place {
            parent: None,
            order: Order::between(None, None, 1),
        },
        title: String::new(),
    };
    let node = replica.push(create).expect("場面を作れる");
    let home = model::Home {
        node: NodeId(node),
        part: Part::Body,
    };
    for content in parse(source) {
        append_paragraph(&mut replica, home, content).expect("段落を足せる");
    }
    (replica, home)
}

impl EditorView {
    pub fn new(font: Vec<u8>, cx: &mut Context<Self>) -> Self {
        let typesetter =
            Typesetter::new(font, metrics(true, None)).expect("同梱のフォントを読める");
        let (replica, home) = write(SAMPLE);
        Self {
            editor: Editor::new(replica.view().body(home), typesetter),
            replica,
            home,
            focus: cx.focus_handle(),
            vertical: true,
            selecting: false,
            bounds: None,
            font_id: None,
            reveal: false,
            edited_at: None,
            edit_ms: 0.,
            handle_ms: 0.,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    fn block_extent(&self) -> f32 {
        self.bounds.map_or(0., |bounds| {
            f32::from(if self.vertical {
                bounds.size.width
            } else {
                bounds.size.height
            }) - PADDING * 2.
        })
    }

    /// 表示の先頭から測った位置を、画面の位置にする。
    fn to_screen(&self, bounds: Bounds<Pixels>, inline: f32, block: f32) -> Point<Pixels> {
        if self.vertical {
            point(
                bounds.right() - px(PADDING + block),
                bounds.top() + px(PADDING + inline),
            )
        } else {
            point(
                bounds.left() + px(PADDING + inline),
                bounds.top() + px(PADDING + block),
            )
        }
    }

    fn text_position(&self, position: Point<Pixels>) -> Option<(f32, f32)> {
        let bounds = self.bounds?;
        Some(if self.vertical {
            (
                f32::from(bounds.right() - position.x) - PADDING,
                f32::from(position.y - bounds.top()) - PADDING,
            )
        } else {
            (
                f32::from(position.y - bounds.top()) - PADDING,
                f32::from(position.x - bounds.left()) - PADDING,
            )
        })
    }

    /// 行の中の区間を、文字の幅の帯にする。
    fn band(
        &self,
        bounds: Bounds<Pixels>,
        start: f32,
        span: Span,
        thickness: f32,
    ) -> Bounds<Pixels> {
        let block = start + span.line as f32 * LINE_PITCH;
        let length = (span.end - span.start).max(thickness);
        let origin = self.to_screen(bounds, span.start, block);
        if self.vertical {
            Bounds::new(
                point(origin.x - px(FONT_SIZE), origin.y),
                size(px(FONT_SIZE), px(length)),
            )
        } else {
            Bounds::new(origin, size(px(length), px(FONT_SIZE)))
        }
    }

    fn range_bounds(&mut self, range: Range<Pos>) -> Option<Bounds<Pixels>> {
        let bounds = self.bounds?;
        let visible = self.editor.visible(self.block_extent()).ok()?;
        let document = self.editor.document();
        let (index, from) = document.locate(range.start);
        let (last, to) = document.locate(range.end);
        let length = document.paragraphs()[index].text().len();
        let start = visible.iter().find(|(shown, _)| *shown == index)?.1;
        let span = if range.start == range.end && range.end == self.editor.head() {
            self.editor.caret().ok()?
        } else {
            let layout = self.editor.layout(index).ok()?;
            if range.start == range.end {
                layout.caret(from, Affinity::Downstream)
            } else {
                let to = if last == index { to } else { length };
                *layout.selection(from..to).first()?
            }
        };
        Some(self.band(bounds, start, span, 1.))
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(edited) = self.edited_at {
            // 組み直す時間も含めて測る。結果は描画でそのまま使う
            report(self.editor.caret());
            self.handle_ms = now() - edited;
        }
        self.reveal = true;
        window.notify_text_input_changed(&self.focus);
        window.invalidate_character_coordinates();
        cx.notify();
    }

    fn moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reveal = true;
        window.notify_text_selection_changed(&self.focus);
        window.invalidate_character_coordinates();
        cx.notify();
    }

    fn arrow(&mut self, key: Arrow, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let movement = match (key, self.vertical) {
            (Arrow::Down, true) | (Arrow::Right, false) => Movement::NextCharacter,
            (Arrow::Up, true) | (Arrow::Left, false) => Movement::PreviousCharacter,
            (Arrow::Left, true) | (Arrow::Down, false) => Movement::NextLine,
            (Arrow::Right, true) | (Arrow::Up, false) => Movement::PreviousLine,
        };
        self.go(movement, extend, window, cx);
    }

    fn go(
        &mut self,
        movement: Movement,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        report(self.editor.move_by(movement, extend));
        self.moved(window, cx);
    }

    /// エディタの返した書き換えを記録にする。
    fn record(&mut self, edit: Option<Edit>) {
        let mut next = edit;
        while let Some(edit) = next {
            next = match sync::edit(&mut self.replica, self.home, &edit) {
                Ok(end) => {
                    let body = self.replica.view().body(self.home);
                    self.editor.done(&edit, end, body)
                }
                Err(error) => {
                    self.editor.keep(&edit);
                    report::<()>(Err(error));
                    None
                }
            };
        }
    }

    fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.edited_at = Some(now());
        let edit = self.editor.insert(None, text);
        self.record(edit);
        self.changed(window, cx);
    }

    fn delete(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.edited_at = Some(now());
        match self.editor.delete(forward) {
            Ok(edit) => self.record(edit),
            Err(error) => report::<()>(Err(error)),
        }
        self.changed(window, cx);
    }

    /// 選択をクリップボードへ書く。結果は非同期に分かる（https でなかったり、ブラウザが断ったりする）。
    /// 選択が空なら何もしない。
    fn copy(&mut self, cx: &mut Context<Self>) -> Option<Task<Result<()>>> {
        let selection = self.editor.selection();
        if selection.start == selection.end {
            return None;
        }
        let text = self.editor.document().text_in(selection);
        Some(cx.write_to_clipboard_async(ClipboardItem::new_string(text)))
    }

    fn on_copy(&mut self, cx: &mut Context<Self>) {
        if let Some(written) = self.copy(cx) {
            cx.spawn(async move |_, _| warn_unless_ok(written.await))
                .detach();
        }
    }

    /// コピーできたと分かってから消す。できなかったり、待つ間に選択や本文が変わったりしたら消さない。
    fn on_cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.editor.selection();
        let copied = self.editor.document().text_in(selection.clone());
        let Some(written) = self.copy(cx) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let result = written.await;
            let copied_ok = result.is_ok();
            warn_unless_ok(result);
            if !copied_ok {
                return;
            }
            this.update_in(cx, |view, window, cx| {
                let unchanged = view.editor.selection() == selection
                    && view.editor.document().text_in(selection) == copied;
                if unchanged {
                    view.delete(false, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let Some((block, inline)) = self.text_position(event.position) else {
            return;
        };
        let edit = self.editor.unmark();
        self.record(edit);
        report(self.editor.click(block, inline, event.modifiers.shift));
        if event.click_count == 2 {
            self.select_word();
        } else {
            self.selecting = true;
        }
        self.moved(window, cx);
    }

    /// ブラウザの単語区切りで選ぶ。対応していないブラウザでは、組版の部品の区切りで選ぶ。
    fn select_word(&mut self) {
        let head = self.editor.head();
        let text = self.editor.document().paragraphs()[head.paragraph].text();
        if let Some(word) = words::range_at(text, head.byte) {
            self.editor
                .select(Pos::new(head.paragraph, word.start)..Pos::new(head.paragraph, word.end));
        } else {
            report(self.editor.select_word());
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selecting
            && let Some((block, inline)) = self.text_position(event.position)
        {
            report(self.editor.click(block, inline, true));
            self.moved(window, cx);
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(LINE_PITCH));
        let block = if self.vertical {
            // 縦書きでは、縦のホイールも行の進む向き（左）に送る
            f32::from(delta.x) - f32::from(delta.y)
        } else {
            -f32::from(delta.y)
        };
        report(self.editor.scroll_by(block));
        window.invalidate_character_coordinates();
        cx.notify();
    }

    fn load(&mut self, characters: usize, window: &mut Window, cx: &mut Context<Self>) {
        let block: String = SAMPLE.chars().filter(|ch| *ch != '\r').collect::<String>() + "\n";
        let lengths = parse(&block)
            .into_iter()
            .map(|p| p.text.chars().count() + 1);
        let source = block.repeat(characters.div_ceil(lengths.sum()));
        (self.replica, self.home) = write(&source);
        self.editor.open(self.replica.view().body(self.home));
        self.changed(window, cx);
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window) {
        let started = now();
        self.bounds = Some(bounds);
        report(self.editor.set_metrics(metrics(self.vertical, self.bounds)));
        let extent = self.block_extent();
        if std::mem::take(&mut self.reveal) {
            report(self.editor.reveal_caret(extent));
        }
        let font_id = *self
            .font_id
            .get_or_insert_with(|| window.text_system().resolve_font(&font("Noto Serif JP")));
        let visible = match self.editor.visible(extent + PADDING) {
            Ok(visible) => visible,
            Err(error) => return report::<()>(Err(error)),
        };
        let selection = self.editor.selection();
        let marked = self.editor.marked();
        let ink: Hsla = rgb(0x24211d).into();
        let mut glyphs = 0;

        for &(paragraph, start) in &visible {
            for (range, color, underline) in [
                (Some(selection.clone()), rgba(0x3b82f640), false),
                (marked.clone(), rgba(0x24211dff), true),
            ] {
                let Some(range) = range.filter(|range| range.start != range.end) else {
                    continue;
                };
                let document = self.editor.document();
                let (first, start_byte) = document.locate(range.start);
                let (last, end_byte) = document.locate(range.end);
                if !(first..=last).contains(&paragraph) {
                    continue;
                }
                let length = document.paragraphs()[paragraph].text().len();
                let from = if paragraph == first { start_byte } else { 0 };
                let to = if paragraph == last { end_byte } else { length };
                let spans = self
                    .editor
                    .layout(paragraph)
                    .map(|layout| layout.selection(from..to))
                    .unwrap_or_default();
                for span in spans {
                    let mut band = self.band(bounds, start, span, 1.);
                    if underline {
                        // 変換中の線は、縦書きでは右、横書きでは下に引く
                        if self.vertical {
                            band.origin.x += band.size.width + px(1.);
                            band.size.width = px(1.5);
                        } else {
                            band.origin.y += band.size.height + px(1.);
                            band.size.height = px(1.5);
                        }
                    }
                    window.paint_quad(fill(band, color));
                }
            }

            let Ok(layout) = self.editor.layout(paragraph) else {
                continue;
            };
            let drawn: Vec<_> = layout
                .glyphs()
                .iter()
                .filter(|glyph| {
                    (-LINE_PITCH..extent + PADDING * 2.).contains(&(start + glyph.block))
                })
                .copied()
                .collect();
            glyphs += drawn.len();
            for glyph in drawn {
                let origin = self.to_screen(bounds, glyph.inline, start + glyph.block);
                let rotation = match glyph.kind {
                    GlyphKind::Upright => 0.,
                    GlyphKind::Rotated => FRAC_PI_2,
                };
                if let Err(error) = window.paint_glyph_rotated(
                    origin,
                    font_id,
                    GlyphId(glyph.id),
                    px(glyph.size),
                    ink,
                    radians(rotation),
                ) {
                    web_sys::console::error_1(&format!("文字を描けません：{error:#}").into());
                }
            }
        }

        let head = self.editor.head();
        let caret = self.range_bounds(head..head);
        if let Some(mut caret) = caret
            && self.focus.is_focused(window)
        {
            if self.vertical {
                caret.size.height = px(2.);
            } else {
                caret.size.width = px(2.);
            }
            window.paint_quad(fill(caret, rgb(0xb4412f)));
        }

        let finished = now();
        if let Some(edited) = self.edited_at.take() {
            self.edit_ms = finished - edited;
        }
        let composing = self
            .editor
            .marked()
            .and_then(|marked| self.range_bounds(marked.start..marked.start));
        self.write_probe(caret, composing, finished - started, glyphs);
    }

    /// 自動の試験が読む状態を残す。本文は長さだけにし、短いときだけ中身も入れる。
    fn write_probe(
        &self,
        caret: Option<Bounds<Pixels>>,
        composing: Option<Bounds<Pixels>>,
        paint_ms: f64,
        glyphs: usize,
    ) {
        let document = self.editor.document();
        let length = document.utf16_len();
        let text = (length < 2000).then(|| document.text_in(document.start()..document.end()));
        let value = js_sys::Object::new();
        let set = |key: &str, item: wasm_bindgen::JsValue| {
            js_sys::Reflect::set(&value, &key.into(), &item).ok();
        };
        set("vertical", self.vertical.into());
        set("length", (length as f64).into());
        set("text", text.into());
        set(
            "head",
            (document.pos_to_utf16(self.editor.head()) as f64).into(),
        );
        set("selected", document.text_in(self.editor.selection()).into());
        set("marked", self.editor.marked().is_some().into());
        set("paintMs", paint_ms.into());
        set("handleMs", self.handle_ms.into());
        set("editMs", self.edit_ms.into());
        set("glyphs", (glyphs as f64).into());
        if let Some(caret) = caret {
            set("caretX", f32::from(caret.origin.x).into());
            set("caretY", f32::from(caret.origin.y).into());
        }
        if let Some(composing) = composing {
            set("composingX", f32::from(composing.center().x).into());
            set("composingY", f32::from(composing.center().y).into());
        }
        if let Ok(json) = js_sys::JSON::stringify(&value) {
            PROBE.set(json.into());
        }
    }
}

#[derive(Clone, Copy)]
enum Arrow {
    Up,
    Down,
    Left,
    Right,
}

/// コピーできなかったことは、ブラウザの console に残す。
fn warn_unless_ok(result: Result<()>) {
    if let Err(error) = result {
        web_sys::console::warn_1(&format!("コピーできません：{error:#}").into());
    }
}

fn report<T>(result: Result<T, impl std::fmt::Debug>) {
    if let Err(error) = result {
        web_sys::console::error_1(&format!("組めません：{error:?}").into());
    }
}

impl EntityInputHandler for EditorView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let document = self.editor.document();
        let range = document.pos_from_utf16(range.start)..document.pos_from_utf16(range.end);
        adjusted.replace(document.pos_to_utf16(range.start)..document.pos_to_utf16(range.end));
        Some(document.text_in(range))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let document = self.editor.document();
        let range = self.editor.selection();
        Some(UTF16Selection {
            range: document.pos_to_utf16(range.start)..document.pos_to_utf16(range.end),
            reversed: self.editor.selection_reversed(),
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let document = self.editor.document();
        let range = document.pos_from_utf16(range.start)..document.pos_from_utf16(range.end);
        self.editor.select(range);
        self.moved(window, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.editor.document().utf16_len())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let document = self.editor.document();
        let range = self.editor.marked()?;
        Some(document.pos_to_utf16(range.start)..document.pos_to_utf16(range.end))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.editor.unmark();
        self.record(edit);
        self.changed(window, cx);
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edited_at = Some(now());
        let range = range.map(|range| self.positions(range));
        let edit = self.editor.insert(range, &text.replace("\r\n", "\n"));
        self.record(edit);
        self.changed(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edited_at = Some(now());
        let range = range.map(|range| self.positions(range));
        let edit = self.editor.compose(range, text, selected);
        self.record(edit);
        self.changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.positions(range);
        self.range_bounds(range)
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (block, inline) = self.text_position(position)?;
        let (pos, _) = self.editor.hit(block, inline).ok()?;
        Some(self.editor.document().pos_to_utf16(pos))
    }
}

impl EditorView {
    fn positions(&self, range: Range<usize>) -> Range<Pos> {
        let document = self.editor.document();
        document.pos_from_utf16(range.start)..document.pos_from_utf16(range.end)
    }
}

impl Render for EditorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(rgb(0xd5d0c4))
                .cursor_pointer()
                .child(label)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xfbfaf6))
            .font_family("Noto Serif JP")
            .text_color(rgb(0x24211d))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .text_size(px(14.))
                    .border_b_1()
                    .border_color(rgb(0xe5e0d4))
                    .child(
                        button(
                            "mode",
                            if self.vertical {
                                "横書きにする"
                            } else {
                                "縦書きにする"
                            },
                        )
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.vertical = !view.vertical;
                            view.moved(window, cx);
                            view.focus(window, cx);
                        })),
                    )
                    .child(button("long", "20万字の文章を開く").on_click(cx.listener(
                        |view, _, window, cx| {
                            view.load(200_000, window, cx);
                            view.focus(window, cx);
                        },
                    )))
                    .child(format!(
                        "{}字　打鍵から描画まで {:.1}ミリ秒",
                        self.editor.document().utf16_len(),
                        self.edit_ms
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .key_context("Tategaki")
                    .track_focus(&self.focus)
                    .cursor(if self.vertical {
                        CursorStyle::IBeamCursorForVerticalLayout
                    } else {
                        CursorStyle::IBeam
                    })
                    .on_action(cx.listener(|v, _: &Up, w, cx| v.arrow(Arrow::Up, false, w, cx)))
                    .on_action(cx.listener(|v, _: &Down, w, cx| v.arrow(Arrow::Down, false, w, cx)))
                    .on_action(cx.listener(|v, _: &Left, w, cx| v.arrow(Arrow::Left, false, w, cx)))
                    .on_action(
                        cx.listener(|v, _: &Right, w, cx| v.arrow(Arrow::Right, false, w, cx)),
                    )
                    .on_action(
                        cx.listener(|v, _: &SelectUp, w, cx| v.arrow(Arrow::Up, true, w, cx)),
                    )
                    .on_action(
                        cx.listener(|v, _: &SelectDown, w, cx| v.arrow(Arrow::Down, true, w, cx)),
                    )
                    .on_action(
                        cx.listener(|v, _: &SelectLeft, w, cx| v.arrow(Arrow::Left, true, w, cx)),
                    )
                    .on_action(
                        cx.listener(|v, _: &SelectRight, w, cx| v.arrow(Arrow::Right, true, w, cx)),
                    )
                    .on_action(
                        cx.listener(|v, _: &Home, w, cx| v.go(Movement::LineStart, false, w, cx)),
                    )
                    .on_action(
                        cx.listener(|v, _: &End, w, cx| v.go(Movement::LineEnd, false, w, cx)),
                    )
                    .on_action(cx.listener(|v, _: &SelectHome, w, cx| {
                        v.go(Movement::LineStart, true, w, cx)
                    }))
                    .on_action(
                        cx.listener(|v, _: &SelectEnd, w, cx| v.go(Movement::LineEnd, true, w, cx)),
                    )
                    .on_action(cx.listener(|v, _: &DocumentStart, w, cx| {
                        v.go(Movement::DocumentStart, false, w, cx)
                    }))
                    .on_action(cx.listener(|v, _: &DocumentEnd, w, cx| {
                        v.go(Movement::DocumentEnd, false, w, cx)
                    }))
                    .on_action(cx.listener(|v, _: &SelectAll, w, cx| {
                        v.editor.select_all();
                        v.moved(w, cx);
                        v.reveal = false;
                    }))
                    .on_action(cx.listener(|v, _: &Backspace, w, cx| v.delete(false, w, cx)))
                    .on_action(cx.listener(|v, _: &Delete, w, cx| v.delete(true, w, cx)))
                    .on_action(cx.listener(|v, _: &Enter, w, cx| v.insert("\n", w, cx)))
                    .on_action(cx.listener(|v, _: &Copy, _, cx| v.on_copy(cx)))
                    .on_action(cx.listener(|v, _: &Cut, w, cx| v.on_cut(w, cx)))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                    .on_mouse_move(cx.listener(Self::on_mouse_move))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|v, _, _, _| v.selecting = false),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|v, _, _, _| v.selecting = false),
                    )
                    .on_scroll(cx.listener(Self::on_scroll))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, cx| {
                                let focus = view.read(cx).focus.clone();
                                window.handle_input(
                                    &focus,
                                    ElementInputHandler::new(bounds, view.clone()),
                                    cx,
                                );
                                view.update(cx, |view, _| view.paint(bounds, window));
                            },
                        )
                        .size_full(),
                    ),
            )
    }
}
