//! 端末に残す設定。読めない・書けないブラウザでは、毎回はじめの値で始める。

use editor_view::Style;
use web_sys::{HtmlElement, Storage};

const DIRECTION: &str = "fuminel-direction";
const SIZE: &str = "fuminel-size";
/// `www/boot.js` も、読み込み中の画面の色を決めるために読む
const THEME: &str = "fuminel-theme";

pub const SIZES: [(u8, &str); 3] = [(16, "小"), (18, "中"), (21, "大")];

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// スマホ（指で押す端末で、画面の短い辺が 600px より小さい）。ここだけで決める
    pub phone: bool,
    /// 本文の向き。スマホでは、縦書きは読む画面か、縦書きで書く画面（お試し）で、端末には残さない
    pub vertical: bool,
    /// スマホで、縦書きのまま書くか（#127）。縦書きでないときと、パソコンでは使わない
    pub writing: bool,
    /// スマホで、読む画面に入る前の書き方が、縦書きだったか。読む画面から戻る先
    pub back: bool,
    pub size: u8,
    pub dark: bool,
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
            // スマホは、端末に残した向きを読まず、いつも横書きで始める
            vertical: !phone && get(DIRECTION).as_deref() != Some("horizontal"),
            writing: false,
            back: false,
            size: size
                .filter(|size| SIZES.iter().any(|(known, _)| known == size))
                .unwrap_or(18),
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
        }
        if let Some(storage) = storage() {
            let _ = storage.set_item(THEME, theme);
            if !self.phone {
                let _ = storage.set_item(DIRECTION, direction);
            }
            let _ = storage.set_item(SIZE, &self.size.to_string());
        }
    }

    /// 縦書きで読む画面か。
    pub fn reading(&self) -> bool {
        self.phone && self.vertical && !self.writing
    }

    /// スマホの「見え方」。
    pub fn view(&self) -> View {
        match (self.vertical, self.writing) {
            (false, _) => View::Horizontal,
            (true, false) => View::Reading,
            (true, true) => View::Vertical,
        }
    }

    /// スマホの「見え方」を替える。読む画面に入るときは、戻る先を覚える。
    pub fn set_view(&mut self, view: View) {
        if view == View::Reading && !self.reading() {
            self.back = self.vertical && self.writing;
        }
        (self.vertical, self.writing) = match view {
            View::Horizontal => (false, false),
            View::Reading => (true, false),
            View::Vertical => (true, true),
        };
        match view {
            View::Horizontal => self.back = false,
            View::Vertical => self.back = true,
            View::Reading => {}
        }
    }

    /// 読む画面から、前に使っていた書き方（はじめは横書き）に戻る。
    pub fn write_again(&mut self) {
        self.set_view(if self.back {
            View::Vertical
        } else {
            View::Horizontal
        });
    }

    /// 横長の画面では、縦書きで書くには高さが足りないので、その間だけ横書きで書く。
    pub fn style(&self, landscape: bool) -> Style {
        let wide = self.phone && self.view() == View::Vertical && landscape;
        Style {
            vertical: self.vertical && !wide,
            font_size: self.size.into(),
        }
    }
}

/// スマホの「見え方」。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Horizontal,
    Reading,
    /// キーボードを出すと、左の引きと右の拡大に分けて書く（お試し）
    Vertical,
}
