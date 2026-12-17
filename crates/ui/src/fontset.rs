//! 見た目ごとの書体。画面を出す前に読むのは、選んだ見た目の文言用だけ。
//! 題名用と数字用は、画面が出たあとに読む。届くまでは、ほかの書体で出す。

use std::{borrow::Cow, cell::RefCell, collections::HashMap, collections::HashSet};

use gpui::App;

use crate::{BODY, look::Kind};

/// 書体の役割。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// 画面の文言の字だけを抜いたもの
    Ui,
    /// 題名の字（JIS 第1・第2水準）
    Title,
    /// 数字（機材）
    Mono,
}

impl Role {
    pub fn id(self) -> &'static str {
        match self {
            Role::Ui => "ui",
            Role::Title => "title",
            Role::Mono => "mono",
        }
    }
}

/// 画面に同梱した書体。ほかの書体が届くまで、そして余白では、これで出す。
pub const BUNDLED: &str = "Noto Sans JP UI";

/// 登録した書体。題名用は、持っている字も覚える
type Loaded = HashMap<(Kind, Role), Option<HashSet<char>>>;

thread_local! {
    static LOADED: RefCell<Loaded> = RefCell::new(HashMap::new());
}

/// 書体を登録する。登録したあとは、画面を描き直す。
pub fn register(kind: Kind, role: Role, bytes: Vec<u8>, cx: &mut App) -> Result<(), String> {
    let coverage = (role == Role::Title).then(|| covered(&bytes));
    cx.text_system()
        .add_fonts(vec![Cow::Owned(bytes)])
        .map_err(|error| format!("{error:#}"))?;
    LOADED.with_borrow_mut(|loaded| loaded.insert((kind, role), coverage.flatten()));
    cx.refresh_windows();
    Ok(())
}

fn covered(bytes: &[u8]) -> Option<HashSet<char>> {
    let face = ttf_parser::Face::parse(bytes, 0).ok()?;
    let mut found = HashSet::new();
    for table in face.tables().cmap?.subtables {
        if table.is_unicode() {
            table.codepoints(|code| found.extend(char::from_u32(code)));
        }
    }
    Some(found)
}

/// この書体を登録したか。
pub fn is_loaded(kind: Kind, role: Role) -> bool {
    LOADED.with_borrow(|loaded| loaded.contains_key(&(kind, role)))
}

/// 画面の文言の書体。届くまで（と余白）は、同梱の書体。
pub(crate) fn ui_family(kind: Kind) -> &'static str {
    if is_loaded(kind, Role::Ui) {
        kind.own_family()
    } else {
        BUNDLED
    }
}

/// 題名や作品の名前など、何の字が入るか分からない文字の書体。
///
/// 見た目の題名用の書体が届いていて、その文字が全部入っているときだけ使う。ほかは、本文と同じ明朝。
/// 1つの題名の中で、書体が混ざらないようにするため。
pub fn title_font(kind: Kind, text: &str) -> &'static str {
    let Some(family) = kind.title_family() else {
        return BODY;
    };
    LOADED.with_borrow(|loaded| match loaded.get(&(kind, Role::Title)) {
        Some(Some(has))
            if text
                .chars()
                .all(|char| char.is_whitespace() || has.contains(&char)) =>
        {
            family
        }
        _ => BODY,
    })
}

/// 機材の数字の書体。届くまでは、画面の文言と同じ。
pub fn number_font(kind: Kind) -> &'static str {
    if kind == Kind::Machine && is_loaded(kind, Role::Mono) {
        "Fuminel Machine Mono"
    } else {
        ui_family(kind)
    }
}
