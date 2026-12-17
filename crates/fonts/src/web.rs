use std::{
    borrow::Cow,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use async_channel::{Receiver, Sender};
use gpui::{App, AsyncApp, FontId, GlyphId, GlyphOutline, GlyphOutlines, font};
use js_sys::{Array, Uint8Array};
use ttf_parser::Face;
use wasm_bindgen::prelude::*;

use crate::{
    FAMILY, Owner, Parts, Want, core_file, family, load, look_files, owner, part_files, parts_for,
};

// 画面の入口も同じファイルで核を読むので、埋め込まずに、隣に置いたものを使う
#[wasm_bindgen(raw_module = "./fonts.js")]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn read(name: &str) -> Result<Uint8Array, JsValue>;
    async fn rest(milliseconds: f64);
    #[wasm_bindgen(catch, js_name = forgetOthers)]
    async fn forget_others(names: Array) -> Result<(), JsValue>;
}

/// 本文の書体。
#[derive(Clone)]
pub struct Fonts {
    core: &'static [u8],
    face: Arc<Face<'static>>,
    outlines: Arc<Outlines>,
}

struct Outlines {
    parts: Mutex<Parts<FontId>>,
    wanted: Sender<usize>,
    /// 要る部品がサーバーから無くなっていた
    outdated: AtomicBool,
}

impl Outlines {
    fn want(&self, part: usize) -> Option<FontId> {
        let want = self.parts().want(part);
        match want {
            Want::Ready(font) => return Some(font),
            // 数に限りの無い通り道なので、断られるのは画面が終わったときだけ
            Want::Start => drop(self.wanted.try_send(part)),
            Want::Loading => {}
        }
        None
    }

    fn parts(&self) -> std::sync::MutexGuard<'_, Parts<FontId>> {
        self.parts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl GlyphOutlines for Outlines {
    fn locate(&self, glyph: GlyphId) -> GlyphOutline {
        match owner(glyph.0) {
            Owner::Core | Owner::Nobody => GlyphOutline::Own,
            Owner::Part(part) => self
                .want(part)
                .map_or(GlyphOutline::Pending, GlyphOutline::In),
        }
    }
}

/// 核を gpui に登録し、足りない輪郭を、描くときに読むようにする。
///
/// 届くまでの字は薄い四角になり、届くと画面を描き直す。
pub fn install(core: Vec<u8>, cx: &mut App) -> anyhow::Result<Fonts> {
    // 画面を閉じるまで使う。gpui と分け合い、写しを作らない
    let core: &'static [u8] = core.leak();
    let face = Arc::new(Face::parse(core, 0)?);
    cx.text_system().add_fonts(vec![Cow::Borrowed(core)])?;
    let (wanted, requests) = async_channel::unbounded();
    let outlines = Arc::new(Outlines {
        parts: Mutex::default(),
        wanted,
        outdated: AtomicBool::new(false),
    });
    cx.text_system()
        .set_glyph_outlines(FAMILY, outlines.clone());
    cx.spawn({
        let outlines = outlines.clone();
        async move |cx| serve(&outlines, requests, cx).await
    })
    .detach();
    cx.spawn(async |_| {
        let names = part_files().chain([core_file()]).chain(look_files());
        if let Err(error) = forget_others(names.map(JsValue::from).collect()).await {
            log::warn!("前のフォントを消せません：{error:?}");
        }
    })
    .detach();
    Ok(Fonts {
        core,
        face,
        outlines,
    })
}

/// 見た目の書体など、1つのファイルを読む。一度読んだものは端末に残し、次からは通信しない。
pub async fn read_file(name: &str) -> Result<Vec<u8>, JsValue> {
    Ok(read(name).await?.to_vec())
}

/// サーバーに無いという失敗か。`fonts.js` が、この名前の失敗にする。
fn is_gone(error: &JsValue) -> bool {
    error
        .dyn_ref::<js_sys::Error>()
        .is_some_and(|error| error.name() == "NotFoundError")
}

async fn serve(outlines: &Arc<Outlines>, requests: Receiver<usize>, cx: &mut AsyncApp) {
    while let Ok(part) = requests.recv().await {
        let outlines = outlines.clone();
        cx.spawn(async move |cx| {
            let name = part_files().nth(part).expect("部品の名前がある");
            let loaded = load(
                || read(name),
                is_gone,
                async |wait: Duration, error| {
                    log::warn!("フォントを読めません。やり直します：{error:?}");
                    rest(wait.as_millis() as f64).await;
                },
            )
            .await;
            cx.update(|cx| {
                let bytes = match loaded {
                    Ok(bytes) => bytes.to_vec(),
                    Err(error) => {
                        log::warn!("フォントがサーバーにありません：{error:?}");
                        outlines.outdated.store(true, Ordering::Relaxed);
                        return cx.refresh_windows();
                    }
                };
                if let Err(error) = cx.text_system().add_fonts(vec![Cow::Owned(bytes)]) {
                    return log::error!("{name} を登録できません：{error:#}");
                }
                let font = cx.text_system().resolve_font(&font(family(part)));
                outlines.parts().ready(part, font);
                cx.refresh_windows();
            });
        })
        .detach();
    }
}

impl Fonts {
    /// 組版に渡すフォント。
    pub fn core(&self) -> &'static [u8] {
        self.core
    }

    /// フォントを作り直した新しい版がサーバーにあり、この画面のままでは読めない字があるか。
    ///
    /// 真になったときは画面を描き直すので、描くときに見ればよい。
    pub fn is_outdated(&self) -> bool {
        self.outlines.outdated.load(Ordering::Relaxed)
    }

    /// 文章に要る部品を、描く前に頼んでおく。場面を開いたときに呼ぶと、動かした先で四角が出にくい。
    pub fn prepare(&self, text: &str) {
        for part in parts_for(text, &self.face) {
            self.outlines.want(part);
        }
    }
}
