use std::{borrow::Cow, cell::RefCell, f32::consts::FRAC_PI_2};

use fonts::{FAMILY, Fonts};
use gpui::{
    App, AppContext as _, Bounds, Context, FocusHandle, GlyphId, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Pixels, Render, Styled as _, Window,
    WindowOptions, canvas, div, font, point, px, radians, rgb,
};
use tategaki::{GlyphKind, Metrics, ParagraphLayout, Typesetter, parse};
use wasm_bindgen::prelude::*;

const FONT_SIZE: f32 = 22.;
const LINE_PITCH: f32 = 40.;
const PADDING: f32 = 40.;
const SANS: &str = "Noto Sans JP UI";

/// 核に無い字（第2水準・人名用・異体字）を、いろいろな部品から使う。ルビ・傍点・縦中横・約物の連続も入れる。
const SAMPLE: &str = "　｜鬱蒼《うっそう》とした森の奥で、｜朧《おぼろ》な灯りが揺れていた。
　「誰だ」と𠮷田は低く叫んだ。髙橋は答えず、竈の火を《《じっと》》見つめている。……やがて、——それは12月25日の夜明け前だった——と呟《つぶや》いた。
「罅の入った甕を、蠱惑的な唖然とした鯵の鰭で！？」と、饅頭屋の凜は笑った。
　He said “Rust と gpui” (3.14) ABC xyz. 曖昧、籠、鬩ぎ合う魑魅魍魎。
　丼丿乂乖乘亂亅豫亊舒弍于亞亟亠亢亰亳亶从仍仄仆仂仗仞仭仟价伉佚估";
const TITLE: &str = "𠮷野家の鬱蒼たる竈、罅、饅頭、凜、髙橋、魑魅魍魎";

thread_local! {
    static PROBE: RefCell<String> = const { RefCell::new(String::new()) };
}

/// 最後に描いたときのこと。`layout` は、字形番号と位置から作る指紋。
#[wasm_bindgen]
pub fn probe() -> String {
    PROBE.with_borrow(Clone::clone)
}

#[wasm_bindgen]
pub fn start(serif: Vec<u8>, sans: Vec<u8>, whole: bool, prepare: bool) {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web().run(move |cx: &mut App| {
        let core = if whole {
            let add = cx.text_system().add_fonts(vec![Cow::Owned(serif.clone())]);
            add.expect("フォントを登録できる");
            serif
        } else {
            let fonts: Fonts = fonts::install(serif, cx).expect("核を登録できる");
            if prepare {
                fonts.prepare(SAMPLE);
                fonts.prepare(TITLE);
            }
            fonts.core().to_vec()
        };
        let add = cx.text_system().add_fonts(vec![Cow::Owned(sans)]);
        add.expect("フォントを登録できる");
        let opening = cx.open_window(WindowOptions::default(), |window, cx| {
            let view = cx.new(|cx| Page::new(core, cx));
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
            view
        });
        cx.spawn(async move |_| {
            opening.await.expect("画面を開ける");
        })
        .detach();
    });
}

struct Page {
    focus: FocusHandle,
    typesetter: Typesetter,
    text: String,
    layouts: Vec<ParagraphLayout>,
    paints: usize,
}

impl Page {
    fn new(font: Vec<u8>, cx: &mut Context<Self>) -> Self {
        let metrics = Metrics {
            font_size: FONT_SIZE,
            line_pitch: LINE_PITCH,
            line_extent: FONT_SIZE * 24.,
            vertical: true,
        };
        let mut page = Self {
            focus: cx.focus_handle(),
            typesetter: Typesetter::new(font, metrics).expect("フォントを読める"),
            text: SAMPLE.to_owned(),
            layouts: Vec::new(),
            paints: 0,
        };
        page.compose();
        page
    }

    fn compose(&mut self) {
        let layout = |content| self.typesetter.layout(&content).expect("組める");
        self.layouts = parse(&self.text).into_iter().map(layout).collect();
    }

    fn type_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = &event.keystroke.key_char {
            self.text.insert_str(0, text);
            self.compose();
            cx.notify();
        }
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window) {
        let started = now();
        let serif = window.text_system().resolve_font(&font(FAMILY));
        let mut layout_hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut start = 0.;
        for layout in &self.layouts {
            for glyph in layout.glyphs() {
                let block = start + glyph.block;
                for word in [glyph.id, block.to_bits(), glyph.inline.to_bits()] {
                    layout_hash = (layout_hash ^ u64::from(word)).wrapping_mul(0x0100_0000_01b3);
                }
                let origin = point(
                    bounds.right() - px(PADDING + block),
                    bounds.top() + px(PADDING + glyph.inline),
                );
                let rotation = match glyph.kind {
                    GlyphKind::Upright => 0.,
                    GlyphKind::Rotated => FRAC_PI_2,
                };
                let painted = window.paint_glyph_rotated(
                    origin,
                    serif,
                    GlyphId(glyph.id),
                    px(glyph.size),
                    rgb(0x24211d).into(),
                    radians(rotation),
                );
                painted.expect("描ける");
            }
            start += layout.line_count() as f32 * LINE_PITCH;
        }
        self.paints += 1;
        let (paints, paint) = (self.paints, now() - started);
        let typed = self.text.len() - SAMPLE.len();
        PROBE.set(format!(
            r#"{{"layout":"{layout_hash:016x}","paints":{paints},"paint":{paint:.2},"typed":{typed}}}"#
        ));
    }
}

fn now() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map_or(0., |performance| performance.now())
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = cx.entity();
        let line = || div().h(px(40.)).px(px(16.)).flex().items_center();
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::type_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xfbfaf6))
            .text_color(rgb(0x24211d))
            .text_size(px(20.))
            // 題名は本文の書体。画面の文言は、使う字だけを持つ小さなゴシック体で出し、無い字は本文の書体になる
            .child(line().font_family(FAMILY).child(TITLE))
            .child(
                line()
                    .font_family(SANS)
                    .child(format!("作品を開く：{TITLE}")),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        page.update(cx, |page, _| page.paint(bounds, window));
                    },
                )
                .flex_1(),
            )
    }
}
