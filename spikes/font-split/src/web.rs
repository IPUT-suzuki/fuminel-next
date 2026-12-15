//! gpui の Web 版で、分けたフォントを後から足して縦書きを描く。
//!
//! 組版は先に読んだ核（`core-layout.otf`）だけで行う。字形の輪郭が部品に入っているときは、
//! 読み込むまで仮の四角を出し、`add_part` で足したら同じ位置に字を描く。

use std::{borrow::Cow, cell::RefCell, f32::consts::FRAC_PI_2};

use gpui::{
    App, AppContext as _, AsyncApp, Bounds, Context, Entity, FontId, GlyphId, Hsla, IntoElement,
    ParentElement as _, Pixels, Render, Styled as _, Window, WindowOptions, canvas, div, fill,
    font, point, px, radians, rgb, size,
};
use tategaki::{GlyphKind, Metrics, ParagraphLayout, Typesetter, parse};
use wasm_bindgen::prelude::*;

use crate::split::{Manifest, Owner};

const FONT_SIZE: f32 = 22.;
const LINE_PITCH: f32 = 40.;
const PADDING: f32 = 40.;
/// 1行 28 字。どの読み込み方でも同じ組みになるよう、画面の大きさに依らず固定する
const LINE_EXTENT: f32 = FONT_SIZE * 28.;
const FAMILY: &str = "Noto Serif JP";

/// 先に読む分に無い字（第2水準・人名用・異体字）を、いろいろな部品から使う。ルビ・傍点・縦中横・約物の連続も入れる。
const SAMPLE: &str = "　｜鬱蒼《うっそう》とした森の奥で、｜朧《おぼろ》な灯りが揺れていた。
　「誰だ」と𠮷田は低く叫んだ。髙橋は答えず、竈の火を《《じっと》》見つめている。……やがて、——それは12月25日の夜明け前だった——と呟《つぶや》いた。
「罅の入った甕を、蠱惑的な唖然とした鯵の鰭で！？」と、饅頭屋の凜は笑った。
　He said “Rust と gpui” (3.14) ABC xyz。曖昧、籠、鬩ぎ合う魑魅魍魎。
　丼丿乂乖乘亂亅豫亊舒弍于亞亟亠亢亰亳亶从仍仄仆仂仗仞仭仟价伉佚估";

/// 標準の文字描画（gpui の `div` の文字）で出す1行。分けたフォントを同じ書体名で足したとき、gpui が選べるかを見る
const NORMAL_LINE: &str = "標準の描画：𠮷野家の鬱蒼たる竈、罅、饅頭、凜、髙橋、魑魅魍魎";

thread_local! {
    static PROBE: RefCell<String> = const { RefCell::new(String::new()) };
    static APP: RefCell<Option<(AsyncApp, Entity<SplitView>)>> = const { RefCell::new(None) };
    /// 最初の描画の前に足す部品（`start_split` より前に `queue_part` で入れる）
    static QUEUED: RefCell<Vec<(usize, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
}

/// 最初の描画の前に足す部品を、開始の前に預ける。
#[wasm_bindgen]
pub fn queue_part(index: usize, bytes: Vec<u8>) {
    QUEUED.with_borrow_mut(|queue| queue.push((index, bytes)));
}

#[wasm_bindgen]
pub fn probe() -> String {
    PROBE.with_borrow(Clone::clone)
}

#[wasm_bindgen]
pub fn start_full(font_bytes: Vec<u8>) {
    start(font_bytes, None, false);
}

/// `same_family` が真のとき、部品は核と同じ書体名で足す（`split.py --same-family` の出力）
#[wasm_bindgen]
pub fn start_split(core: Vec<u8>, manifest: &str, same_family: bool) {
    let manifest = Manifest::parse(manifest).expect("manifest を読める");
    start(core, Some(manifest), same_family);
}

fn start(font_bytes: Vec<u8>, manifest: Option<Manifest>, same_family: bool) {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web().run(move |cx: &mut App| {
        cx.text_system()
            .add_fonts(vec![Cow::Owned(font_bytes.clone())])
            .expect("フォントを登録できる");
        let queued = QUEUED.with_borrow_mut(std::mem::take);
        let preloaded: Vec<usize> = queued.iter().map(|(i, _)| *i).collect();
        for (_, bytes) in queued {
            cx.text_system()
                .add_fonts(vec![Cow::Owned(bytes)])
                .expect("部品を登録できる");
        }
        let async_app = cx.to_async();
        let opening = cx.open_window(WindowOptions::default(), move |_, cx| {
            let view = cx.new(|_| SplitView::new(font_bytes, manifest, same_family, &preloaded));
            APP.with_borrow_mut(|app| *app = Some((async_app, view.clone())));
            view
        });
        cx.spawn(async move |_| {
            opening.await.expect("画面を開ける");
        })
        .detach();
    });
}

/// 部品のフォントを足す。足したあと、画面を描き直す。
#[wasm_bindgen]
pub fn add_part(index: usize, bytes: Vec<u8>) -> Result<(), JsError> {
    let (app, view) = APP
        .with_borrow(Clone::clone)
        .ok_or_else(|| JsError::new("まだ始まっていません"))?;
    app.update(|cx| {
        cx.text_system()
            .add_fonts(vec![Cow::Owned(bytes)])
            .map_err(|e| JsError::new(&format!("{e:#}")))?;
        view.update(cx, |view, cx| {
            if let Some(slot) = view.loaded.get_mut(index) {
                *slot = true;
            }
            cx.notify();
        });
        cx.refresh_windows();
        Ok(())
    })
}

struct SplitView {
    layouts: Vec<ParagraphLayout>,
    /// 段落の始まりの、行の方向と直角の位置
    starts: Vec<f32>,
    manifest: Option<Manifest>,
    same_family: bool,
    core_font: Option<FontId>,
    part_fonts: Vec<Option<FontId>>,
    loaded: Vec<bool>,
}

impl SplitView {
    fn new(
        font_bytes: Vec<u8>,
        manifest: Option<Manifest>,
        same_family: bool,
        preloaded: &[usize],
    ) -> Self {
        let metrics = Metrics {
            font_size: FONT_SIZE,
            line_pitch: LINE_PITCH,
            line_extent: LINE_EXTENT,
            vertical: true,
        };
        let mut typesetter = Typesetter::new(font_bytes, metrics).expect("フォントを読める");
        let document = parse(SAMPLE);
        let (mut layouts, mut starts, mut at) = (Vec::new(), Vec::new(), 0.);
        for paragraph in document.paragraphs() {
            let layout = typesetter.layout(paragraph).expect("組める");
            starts.push(at);
            at += layout.line_count() as f32 * LINE_PITCH;
            layouts.push(layout);
        }
        let parts = manifest.as_ref().map_or(0, |m| m.parts.len());
        Self {
            layouts,
            starts,
            manifest,
            same_family,
            core_font: None,
            part_fonts: vec![None; parts],
            loaded: (0..parts).map(|i| preloaded.contains(&i)).collect(),
        }
    }

    fn font_for(&mut self, owner: Owner, window: &Window) -> Option<FontId> {
        if self.same_family {
            // 書体名が同じファイルが複数あるときの選び方は gpui に任せる。部品を足すたびに引き直す
            let loaded = match owner {
                Owner::Core => true,
                Owner::Part(i) => self.loaded.get(i) == Some(&true),
                Owner::None => false,
            };
            return loaded.then(|| window.text_system().resolve_font(&font(FAMILY)));
        }
        match owner {
            Owner::Core => Some(
                *self
                    .core_font
                    .get_or_insert_with(|| window.text_system().resolve_font(&font(FAMILY))),
            ),
            Owner::Part(i) if self.loaded.get(i) == Some(&true) => {
                let family = self.manifest.as_ref()?.parts[i].family.clone();
                Some(
                    *self.part_fonts[i]
                        .get_or_insert_with(|| window.text_system().resolve_font(&font(family))),
                )
            }
            Owner::Part(_) | Owner::None => None,
        }
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window) {
        let started = now();
        let ink: Hsla = rgb(0x24211d).into();
        let (mut drawn, mut placeholders) = (0usize, 0usize);
        let mut missing = std::collections::BTreeSet::new();
        // 組版の結果（字形番号と位置）の指紋。後から部品を足しても変わらないはず
        let mut layout_hash: u64 = 0xcbf2_9ce4_8422_2325;
        for i in 0..self.layouts.len() {
            let start = self.starts[i];
            let glyphs: Vec<_> = self.layouts[i].glyphs().to_vec();
            for glyph in glyphs {
                for word in [
                    glyph.id,
                    (start + glyph.block).to_bits(),
                    glyph.inline.to_bits(),
                ] {
                    layout_hash = (layout_hash ^ u64::from(word)).wrapping_mul(0x0100_0000_01b3);
                }
                let origin = point(
                    bounds.right() - px(PADDING + start + glyph.block),
                    bounds.top() + px(PADDING + glyph.inline),
                );
                let owner = self
                    .manifest
                    .as_ref()
                    .map_or(Owner::Core, |m| m.owner(glyph.id));
                match self.font_for(owner, window) {
                    Some(font_id) => {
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
                            web_sys::console::error_1(&format!("{error:#}").into());
                        }
                        drawn += 1;
                    }
                    None => {
                        // まだ読んでいない部品の字は、仮の四角。位置は組版が決めたまま
                        if let Owner::Part(p) = owner {
                            missing.insert(p);
                        }
                        let side = glyph.size * 0.8;
                        let top_left = match glyph.kind {
                            GlyphKind::Upright => point(
                                origin.x + px(glyph.size * 0.1),
                                origin.y - px(glyph.size * 0.8),
                            ),
                            GlyphKind::Rotated => point(
                                origin.x - px(glyph.size * 0.9),
                                origin.y + px(glyph.size * 0.1),
                            ),
                        };
                        window.paint_quad(fill(
                            Bounds::new(top_left, size(px(side), px(side))),
                            rgb(0xd9d4c7),
                        ));
                        placeholders += 1;
                    }
                }
            }
        }
        let family_font = window.text_system().resolve_font(&font(FAMILY)).0;
        write_probe(
            drawn,
            placeholders,
            &missing,
            &self.loaded,
            layout_hash,
            family_font,
            now() - started,
        );
    }
}

fn now() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map_or(0., |performance| performance.now())
}

fn write_probe(
    drawn: usize,
    placeholders: usize,
    missing: &std::collections::BTreeSet<usize>,
    loaded: &[bool],
    layout_hash: u64,
    family_font: usize,
    paint_ms: f64,
) {
    let list = |items: Vec<usize>| {
        format!(
            "[{}]",
            items
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let loaded_parts: Vec<usize> = loaded
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.then_some(i))
        .collect();
    let json = format!(
        "{{\"drawn\":{drawn},\"placeholders\":{placeholders},\"missing\":{},\"loaded\":{},\"layout\":\"{layout_hash:016x}\",\"familyFont\":{family_font},\"paintMs\":{paint_ms:.2}}}",
        list(missing.iter().copied().collect()),
        list(loaded_parts),
    );
    PROBE.with_borrow_mut(|probe| *probe = json);
}

impl Render for SplitView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xfbfaf6))
            .font_family(FAMILY)
            .text_color(rgb(0x24211d))
            .child(
                div().flex_1().min_h_0().child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, cx| {
                            view.update(cx, |view, _| view.paint(bounds, window));
                        },
                    )
                    .size_full(),
                ),
            )
            .child(
                div()
                    .p_2()
                    .text_size(px(18.))
                    .border_t_1()
                    .border_color(rgb(0xe5e0d4))
                    .child(NORMAL_LINE),
            )
    }
}
