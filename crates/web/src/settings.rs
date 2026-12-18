//! 端末に残す設定。読めない・書けないブラウザでは、毎回はじめの値で始める。

use editor_view::Style;
use gpui::App;
use ui::{Density, Kind, ShelfInfo, Tuning};
use web_sys::{HtmlElement, Storage};

const DIRECTION: &str = "fuminel-direction";
const SIZE: &str = "fuminel-size";
/// `www/boot.js` も、読み込み中の画面の色を決めるために読む
const THEME: &str = "fuminel-theme";
/// 見た目と調整。`www/main.js` と `www/boot.js` も、先に読む書体と読み込み中の色を決めるために読む
pub const LOOK: &str = "fuminel-look";
const TUNING: &str = "fuminel-tuning";
/// 本棚の形。まだ選んでいない端末には残さない
const SHELF: &str = "fuminel-shelf";
/// 本棚の表紙の大きさ
const SHELF_SIZE: &str = "fuminel-shelf-size";
/// 本棚に出す情報。出すものの名前を `,` でつなぐ。無ければ全部
const SHELF_INFO: &str = "fuminel-shelf-info";

/// 本棚の形。選びが無い端末は、表紙の格子（#391）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShelfForm {
    /// 表紙の格子
    Cover,
    /// 背表紙を段に並べる
    Spine,
}

impl ShelfForm {
    pub const DEFAULT: ShelfForm = ShelfForm::Cover;

    pub fn id(self) -> &'static str {
        match self {
            ShelfForm::Cover => "cover",
            ShelfForm::Spine => "spine",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        [ShelfForm::Cover, ShelfForm::Spine]
            .into_iter()
            .find(|form| form.id() == id)
    }
}

pub const SIZES: [(u8, &str); 3] = [(16, "小"), (18, "中"), (21, "大")];

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// スマホ（指で押す端末で、画面の短い辺が 600px より小さい）。ここだけで決める
    pub phone: bool,
    /// 書き方。スマホでもパソコンでも端末に残し、値が無ければ縦書き
    pub vertical: bool,
    pub size: u8,
    pub dark: bool,
    /// 見た目。値が無い、または壊れていれば、はじめの見た目
    pub look: Kind,
    /// 好みの調整。壊れた項目は、その項目だけ既定に戻る
    pub tuning: Tuning,
    /// 本棚の形。選んでいなければ `None`（表紙の格子で出す。[`Settings::shelf_form`]）
    pub shelf: Option<ShelfForm>,
    /// 本棚の表紙の大きさ
    pub shelf_size: Density,
    /// 本棚の表紙に出す情報
    pub shelf_info: ShelfInfo,
}

/// 広い画面で、左の面を閉じておく選び方。値が無ければ開く。
const SIDE: &str = "fuminel-side";

/// 広い画面で、作品を開いたときに左の面を閉じておくか。
pub fn side_closed() -> bool {
    let value = storage().and_then(|storage| storage.get_item(SIDE).ok().flatten());
    value.as_deref() == Some("closed")
}

/// 広い画面で、左の面を開け閉めした選び方を残す。
pub fn set_side_closed(closed: bool) {
    if let Some(storage) = storage() {
        let _ = storage.set_item(SIDE, if closed { "closed" } else { "open" });
    }
}

fn storage() -> Option<Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// 読み込み中の画面と、止まったときの窓の色は、この印で決まる。
fn page() -> Option<HtmlElement> {
    use wasm_bindgen::JsCast as _;
    let root = web_sys::window()?.document()?.document_element()?;
    root.dyn_into().ok()
}

/// 指で押す端末で、窓ではなく画面の短い辺が 600px より小さければスマホ。横向きでも変わらない。
fn is_phone() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let coarse = window
        .match_media("(pointer: coarse)")
        .ok()
        .flatten()
        .is_some_and(|query| query.matches());
    let short = window.screen().ok().and_then(|screen| {
        let (width, height) = (screen.width().ok()?, screen.height().ok()?);
        Some(width.min(height))
    });
    coarse && short.is_some_and(|short| short < 600)
}

impl Settings {
    pub fn load() -> Self {
        let get = |key| storage()?.get_item(key).ok()?;
        let size = get(SIZE).and_then(|size| size.parse().ok());
        let phone = is_phone();
        Self {
            phone,
            vertical: get(DIRECTION).as_deref() != Some("horizontal"),
            size: size
                .filter(|size| SIZES.iter().any(|(known, _)| known == size))
                .unwrap_or(18),
            look: get(LOOK)
                .as_deref()
                .and_then(Kind::from_id)
                .unwrap_or(Kind::DEFAULT),
            tuning: get(TUNING)
                .map(|text| Tuning::decode(&text))
                .unwrap_or_default(),
            shelf: get(SHELF).as_deref().and_then(ShelfForm::from_id),
            shelf_size: get(SHELF_SIZE)
                .as_deref()
                .and_then(Density::from_id)
                .unwrap_or_default(),
            shelf_info: get(SHELF_INFO).map_or(ShelfInfo::DEFAULT, |text| ShelfInfo::decode(&text)),
            // はじめての端末では、OS の明暗に合わせて boot.js が決める
            dark: page()
                .and_then(|page| page.dataset().get("theme"))
                .as_deref()
                == Some("dark"),
        }
    }

    pub fn save(&self) {
        let theme = if self.dark { "dark" } else { "light" };
        let direction = if self.vertical {
            "vertical"
        } else {
            "horizontal"
        };
        if let Some(page) = page() {
            let _ = page.dataset().set("theme", theme);
            let _ = page.dataset().set("look", self.look.id());
        }
        if let Some(storage) = storage() {
            let _ = storage.set_item(THEME, theme);
            let _ = storage.set_item(DIRECTION, direction);
            let _ = storage.set_item(SIZE, &self.size.to_string());
            let _ = storage.set_item(LOOK, self.look.id());
            let _ = storage.set_item(TUNING, &self.tuning.encode());
            let _ = storage.set_item(SHELF_SIZE, self.shelf_size.id());
            let _ = storage.set_item(SHELF_INFO, &self.shelf_info.encode());
            if let Some(shelf) = self.shelf {
                let _ = storage.set_item(SHELF, shelf.id());
            }
        }
    }

    /// 本棚を出す形。
    pub fn shelf_form(&self) -> ShelfForm {
        self.shelf.unwrap_or(ShelfForm::DEFAULT)
    }

    /// 横長の画面では、縦書きには高さが足りないので、その間だけ横書きで書く。
    pub fn style(&self, landscape: bool) -> Style {
        let wide = self.phone && landscape;
        Style {
            vertical: self.vertical && !wide,
            font_size: self.size.into(),
        }
    }
}

impl gpui::Global for Settings {}

/// 今の設定。`Desk::new` が置く。
pub fn get(cx: &App) -> Settings {
    *cx.global::<Settings>()
}

/// 設定を変える。変えるのは、窓も「表示」のメニューも、ここだけ。端末に残し、見た目・明るさ・調整が替わったら、
/// 部品の見た目と、使う書体も替える。
pub fn change(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut settings = get(cx);
    change(&mut settings);
    settings.save();
    let now = ui::look(cx);
    if ui::palette(cx).dark != settings.dark
        || now.kind != settings.look
        || now.tuning != settings.tuning
    {
        ui::set_look(settings.look, settings.tuning, settings.dark, cx);
        crate::looks::load_used(cx);
    }
    cx.set_global(settings);
}
