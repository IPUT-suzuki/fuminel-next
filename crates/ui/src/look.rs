//! 見た目。色（明るい・暗い）、角、動き、大きさ、書体、部品の形を、ここだけに書く。
//!
//! 画面の側は、どの見た目かを見ない。部品が、その部品に選ばれた見た目を見て、形を描き分ける。
//! [`apply`] は gpui の `App` を使わない計算で、単体試験で見る。

use gpui::{App, Global, Hsla, Pixels, px};

use crate::{
    color::{WHITE, hex, luminance, on, readable},
    shelf::spine_color,
    theme::Palette,
};

/// 5つの見た目。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// 機材：押し込める厚いキーとランプ
    Machine,
    /// 変形：大きな色。丸が四角に変わる
    Morph,
    /// 動くカーソル：選んだものへ、印が伸びて動く
    Cursor,
    /// 余白：これまでの小説らしい静けさ
    Margin,
    /// ドット：昔のゲーム機。四角だけで描く
    Dot,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Machine,
        Kind::Morph,
        Kind::Cursor,
        Kind::Margin,
        Kind::Dot,
    ];

    /// 初めて開いた端末の見た目。
    pub const DEFAULT: Kind = Kind::Margin;

    pub fn name(self) -> &'static str {
        match self {
            Kind::Machine => "機材",
            Kind::Morph => "変形",
            Kind::Cursor => "動くカーソル",
            Kind::Margin => "余白",
            Kind::Dot => "ドット",
        }
    }

    /// 端末に残すときの名前。
    pub fn id(self) -> &'static str {
        match self {
            Kind::Machine => "machine",
            Kind::Morph => "morph",
            Kind::Cursor => "cursor",
            Kind::Margin => "margin",
            Kind::Dot => "dot",
        }
    }

    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// 画面の文言の書体。届くまでは、同梱の書体。
    pub fn family(self) -> &'static str {
        crate::fontset::ui_family(self)
    }

    /// 画面の文言の書体の名前（使う字だけを抜いたもの）。
    pub(crate) fn own_family(self) -> &'static str {
        match self {
            Kind::Machine => "Fuminel Machine UI",
            Kind::Morph => "Fuminel Morph UI",
            Kind::Cursor => "Fuminel Cursor UI",
            Kind::Margin => "Noto Sans JP UI",
            Kind::Dot => "Fuminel Dot UI",
        }
    }

    /// 題名の書体の名前（JIS 第1・第2水準）。余白は、題名も明朝のまま。
    pub fn title_family(self) -> Option<&'static str> {
        match self {
            Kind::Machine => Some("Fuminel Machine Title"),
            Kind::Morph => Some("Fuminel Morph Title"),
            Kind::Cursor => Some("Fuminel Cursor Title"),
            Kind::Margin => None,
            Kind::Dot => Some("Fuminel Dot Title"),
        }
    }

    /// 文言の書体の太さ（書体の中に1つだけある太さ）。
    pub fn weight(self) -> f32 {
        match self {
            Kind::Machine => 600.,
            Kind::Morph => 900.,
            Kind::Cursor => 700.,
            Kind::Margin => 400.,
            Kind::Dot => 400.,
        }
    }

    /// 角の倍率。変形は、丸と四角の差が要るので、角ばるでも0にしない。ドットは変えられない。
    fn corner_rate(self, corner: Corner) -> f32 {
        match (self, corner) {
            (Kind::Dot, _) => 0.,
            (Kind::Morph, Corner::Sharp) => 0.45,
            (Kind::Morph, Corner::Round) => 1.35,
            (Kind::Margin, Corner::Round) => 2.4,
            (_, Corner::Sharp) => 0.,
            (_, Corner::Normal) => 1.,
            (_, Corner::Round) => 1.9,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    Sharp,
    Normal,
    Round,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Off,
    Normal,
    Slow,
}

impl Motion {
    fn rate(self) -> f32 {
        match self {
            Motion::Off => 0.,
            Motion::Normal => 1.,
            Motion::Slow => 1.8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Small,
    Normal,
    Large,
}

impl Size {
    fn rate(self) -> f32 {
        match self {
            Size::Small => 0.9,
            Size::Normal => 1.,
            Size::Large => 1.12,
        }
    }
}

/// 部品の種類。部品ごとに別の見た目へ差し替えられる。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Button,
    Rail,
    Segments,
    Row,
    Field,
    Switch,
    Swatch,
    Status,
    Notice,
    Tools,
    Menu,
    Dialog,
    /// 本棚の本（背表紙と開いた本）
    Book,
}

impl Part {
    pub const ALL: [Part; 13] = [
        Part::Button,
        Part::Rail,
        Part::Segments,
        Part::Row,
        Part::Field,
        Part::Switch,
        Part::Swatch,
        Part::Status,
        Part::Notice,
        Part::Tools,
        Part::Menu,
        Part::Dialog,
        Part::Book,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Part::Button => "ボタン",
            Part::Rail => "帯の項目",
            Part::Segments => "切り替え",
            Part::Row => "一覧の行",
            Part::Field => "入力欄",
            Part::Switch => "スイッチ",
            Part::Swatch => "色の見本",
            Part::Status => "札",
            Part::Notice => "知らせ",
            Part::Tools => "選んだ文の道具",
            Part::Menu => "メニュー",
            Part::Dialog => "窓",
            Part::Book => "本",
        }
    }

    /// 端末に残すときの名前。
    pub fn id(self) -> &'static str {
        match self {
            Part::Button => "button",
            Part::Rail => "rail",
            Part::Segments => "segments",
            Part::Row => "row",
            Part::Field => "field",
            Part::Switch => "switch",
            Part::Swatch => "swatch",
            Part::Status => "status",
            Part::Notice => "notice",
            Part::Tools => "tools",
            Part::Menu => "menu",
            Part::Dialog => "dialog",
            Part::Book => "book",
        }
    }

    pub(crate) fn index(self) -> usize {
        Part::ALL.iter().position(|part| *part == self).unwrap_or(0)
    }
}

/// 好みの調整。端末ごとに残し、見た目に当てる。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuning {
    /// 色。`0xRRGGBB`。無ければ見た目の色
    pub accent: Option<u32>,
    pub corner: Corner,
    pub motion: Motion,
    pub size: Size,
    /// 部品ごとの差し替え
    pub parts: [Option<Kind>; 13],
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            accent: None,
            corner: Corner::Normal,
            motion: Motion::Normal,
            size: Size::Normal,
            parts: [None; 13],
        }
    }
}

impl Tuning {
    /// 端末に残す文字。「名前=値」を「,」でつなぐ。既定のままの項目は書かない。
    pub fn encode(&self) -> String {
        let mut items = Vec::new();
        if let Some(color) = self.accent {
            items.push(format!("accent={color:06x}"));
        }
        let corner = match self.corner {
            Corner::Sharp => Some("sharp"),
            Corner::Normal => None,
            Corner::Round => Some("round"),
        };
        items.extend(corner.map(|name| format!("corner={name}")));
        let motion = match self.motion {
            Motion::Off => Some("off"),
            Motion::Normal => None,
            Motion::Slow => Some("slow"),
        };
        items.extend(motion.map(|name| format!("motion={name}")));
        let size = match self.size {
            Size::Small => Some("small"),
            Size::Normal => None,
            Size::Large => Some("large"),
        };
        items.extend(size.map(|name| format!("size={name}")));
        for part in Part::ALL {
            if let Some(kind) = self.parts[part.index()] {
                items.push(format!("{}={}", part.id(), kind.id()));
            }
        }
        items.join(",")
    }

    /// `encode` の逆。壊れた項目は、その項目だけ既定に戻す。
    pub fn decode(text: &str) -> Self {
        let mut tuning = Self::default();
        for item in text.split(',') {
            let Some((name, value)) = item.split_once('=') else {
                continue;
            };
            match name {
                "accent" => {
                    tuning.accent = (value.len() == 6)
                        .then(|| u32::from_str_radix(value, 16).ok())
                        .flatten();
                }
                "corner" => {
                    tuning.corner = match value {
                        "sharp" => Corner::Sharp,
                        "round" => Corner::Round,
                        _ => Corner::Normal,
                    }
                }
                "motion" => {
                    tuning.motion = match value {
                        "off" => Motion::Off,
                        "slow" => Motion::Slow,
                        _ => Motion::Normal,
                    }
                }
                "size" => {
                    tuning.size = match value {
                        "small" => Size::Small,
                        "large" => Size::Large,
                        _ => Size::Normal,
                    }
                }
                _ => {
                    if let Some(part) = Part::ALL.into_iter().find(|part| part.id() == name) {
                        tuning.parts[part.index()] = Kind::from_id(value);
                    }
                }
            }
        }
        tuning
    }
}

/// 部品が描くときに見る、1つの見た目の分の値。
#[derive(Clone, Copy)]
pub struct Skin<'a> {
    pub kind: Kind,
    pub c: &'a Palette,
    /// 角の倍率
    pub rd: f32,
    /// 動きの倍率。0なら動かさない
    pub mo: f32,
    /// 大きさの倍率
    pub zm: f32,
}

impl Skin<'_> {
    /// 大きさの倍率を掛けた長さ。
    pub fn s(&self, value: f32) -> Pixels {
        px(value * self.zm)
    }

    /// 表紙の地の色と、その上の字の色。本の名前で決まるので、並べ替えても変わらない。
    /// 字は、白か黒の読みやすいほう（`on`。#217 の色の上の字と同じ計算）。
    pub fn cover(&self, name: &str) -> (Hsla, Hsla) {
        self.cover_of(spine_color(name))
    }

    /// 表紙の地の色の組の `index` 番（0〜3）と、その上の字の色。
    pub fn cover_of(&self, index: usize) -> (Hsla, Hsla) {
        let ground = self.c.covers[index % 4];
        (ground, on(ground))
    }

    /// 角の長さ。角の倍率と大きさの倍率を掛ける。
    pub fn r(&self, value: f32) -> Pixels {
        px(value * self.rd * self.zm)
    }

    /// 動きの時間（ミリ秒）。
    pub fn ms(&self, value: f32) -> f32 {
        value * self.mo
    }
}

/// 今の見た目。見た目の色と、部品ごとの差し替えの色を持つ。
#[derive(Clone)]
pub struct Look {
    pub kind: Kind,
    pub tuning: Tuning,
    pub palette: Palette,
    parts: Vec<Option<Palette>>,
}

impl Global for Look {}

/// 見た目と調整から、色・角・動き・大きさを決める。`dark` は明るさ。
pub fn apply(kind: Kind, tuning: &Tuning, dark: bool) -> Look {
    let palette = Palette::new(kind, dark, tuning.accent);
    let parts = Part::ALL
        .iter()
        .map(|part| {
            tuning.parts[part.index()]
                .filter(|own| *own != kind)
                .map(|own| Palette::new(own, dark, tuning.accent))
        })
        .collect();
    Look {
        kind,
        tuning: *tuning,
        palette,
        parts,
    }
}

impl Look {
    /// この見た目を、画面で使っているか。全体の見た目か、部品ごとの差し替えのどれかがそうなら真。
    pub fn uses(&self, kind: Kind) -> bool {
        self.kind == kind || self.tuning.parts.contains(&Some(kind))
    }

    /// この部品を描く見た目。
    pub fn skin(&self, part: Part) -> Skin<'_> {
        let own = self.tuning.parts[part.index()];
        let kind = own.unwrap_or(self.kind);
        let palette = self.parts[part.index()].as_ref().unwrap_or(&self.palette);
        self.skin_of(kind, palette)
    }

    /// 入力欄で字を選んだときの、（欄の字の色, 選びの色）。選びの色は透けない色で、字がその上で読める
    /// （比が4.5以上）。選びの色は、飾りの色の色合いを残し、字の色と反対のほうへ寄せて決める（#468）。
    pub fn field_selected(&self) -> (Hsla, Hsla) {
        let skin = self.skin(Part::Field);
        let c = skin.c;
        let text = crate::field::ink(skin.kind, c);
        let toward = if luminance(text) < 0.18 {
            hex(WHITE)
        } else {
            hex(0x000000)
        };
        (text, readable(c.accent, text, toward, 4.5))
    }

    /// 探す欄などの、何も打っていないときの薄い字の色。
    pub fn field_hint(&self) -> Hsla {
        let skin = self.skin(Part::Field);
        crate::field::hint(skin.kind, skin.c)
    }

    /// 全体の見た目。
    pub fn main(&self) -> Skin<'_> {
        self.skin_of(self.kind, &self.palette)
    }

    fn skin_of<'a>(&'a self, kind: Kind, palette: &'a Palette) -> Skin<'a> {
        Skin {
            kind,
            c: palette,
            rd: kind.corner_rate(self.tuning.corner),
            mo: self.tuning.motion.rate(),
            zm: self.tuning.size.rate(),
        }
    }
}

/// 設定の窓で選べる色（もとの色のほかに7つ）。読めることは試験が全部の組で確かめる。
pub const ACCENTS: [(u32, &str); 7] = [
    (0xff5a1f, "朱"),
    (0x2438ff, "青"),
    (0x00d296, "緑"),
    (0xffd02e, "黄"),
    (0xff6fae, "桃"),
    (0x7a4bff, "紫"),
    (0x3a3f47, "墨"),
];

/// 今の見た目。
pub fn look(cx: &App) -> &Look {
    cx.global::<Look>()
}

/// この部品を描く見た目。
pub fn skin(part: Part, cx: &App) -> Skin<'_> {
    look(cx).skin(part)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::contrast;

    #[test]
    fn uses_the_main_look_and_the_looks_of_parts() {
        let mut tuning = Tuning::default();
        tuning.parts[0] = Some(Kind::Machine);
        let look = apply(Kind::Cursor, &tuning, false);
        assert!(look.uses(Kind::Cursor));
        assert!(look.uses(Kind::Machine));
        assert!(!look.uses(Kind::Dot));
    }

    #[test]
    fn every_pair_of_text_and_ground_is_readable() {
        for kind in Kind::ALL {
            for dark in [false, true] {
                for accent in std::iter::once(None).chain(ACCENTS.iter().map(|(c, _)| Some(*c))) {
                    let tuning = Tuning {
                        accent,
                        ..Tuning::default()
                    };
                    let look = apply(kind, &tuning, dark);
                    for (name, front, ground) in look.palette.pairs() {
                        let ratio = contrast(front, ground);
                        assert!(
                            ratio >= 4.5,
                            "{} {} {:?} {name}：{ratio:.2}",
                            kind.name(),
                            if dark { "暗い" } else { "明るい" },
                            accent.map(|color| format!("{color:06x}"))
                        );
                    }
                }
            }
        }
    }

    /// 題名の入力欄で字を全部選んだとき（#468）、選んだ字が、選びの色の上で読める。
    /// 5つの見た目の全部と、部品ごとに見た目を替えた場合、明るい・暗い、飾りの色の全部で。
    #[test]
    fn selected_text_in_a_field_is_readable() {
        for kind in Kind::ALL {
            for field_kind in std::iter::once(None).chain(Kind::ALL.map(Some)) {
                for dark in [false, true] {
                    for accent in std::iter::once(None).chain(ACCENTS.map(|(color, _)| Some(color)))
                    {
                        let mut tuning = Tuning {
                            accent,
                            ..Tuning::default()
                        };
                        tuning.parts[Part::Field.index()] = field_kind;
                        let look = apply(kind, &tuning, dark);
                        let (text, selection) = look.field_selected();
                        assert!(
                            (selection.a - 1.).abs() < f32::EPSILON,
                            "選びの色は、下の色と混ざらない色にする"
                        );
                        let ratio = contrast(text, selection);
                        assert!(
                            ratio >= 4.5,
                            "{} 欄は{} {} {:?}：{ratio:.2}",
                            kind.name(),
                            field_kind.map_or("そのまま", Kind::name),
                            if dark { "暗い" } else { "明るい" },
                            accent.map(|color| format!("{color:06x}"))
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn dark_screens_lift_a_dark_accent() {
        let tuning = Tuning {
            accent: Some(0x3a3f47),
            ..Tuning::default()
        };
        let look = apply(Kind::Cursor, &tuning, true);
        assert!(contrast(look.palette.accent, look.palette.background) >= 3.);
    }

    #[test]
    fn text_on_an_accent_is_white_or_black() {
        let tuning = Tuning {
            accent: Some(0xffd02e),
            ..Tuning::default()
        };
        let look = apply(Kind::Morph, &tuning, false);
        assert_eq!(look.palette.on_accent, crate::color::hex(crate::color::INK));
    }

    #[test]
    fn an_accent_near_the_side_colors_moves_the_side_colors() {
        let tuning = Tuning {
            accent: Some(0xffd43b),
            ..Tuning::default()
        };
        let look = apply(Kind::Morph, &tuning, false);
        assert!(!crate::color::near(
            look.palette.accent,
            look.palette.yellow
        ));
        let tuning = Tuning {
            accent: Some(0xff9ec7),
            ..Tuning::default()
        };
        let look = apply(Kind::Morph, &tuning, false);
        assert!(!crate::color::near(look.palette.accent, look.palette.pink));
    }

    #[test]
    fn dot_corners_never_change() {
        for corner in [Corner::Sharp, Corner::Normal, Corner::Round] {
            let tuning = Tuning {
                corner,
                ..Tuning::default()
            };
            assert_eq!(apply(Kind::Dot, &tuning, false).main().rd, 0.);
        }
    }

    #[test]
    fn morph_keeps_a_difference_between_round_and_square() {
        let tuning = Tuning {
            corner: Corner::Sharp,
            ..Tuning::default()
        };
        assert!(apply(Kind::Morph, &tuning, false).main().rd > 0.);
    }

    #[test]
    fn a_part_can_take_another_look() {
        let mut tuning = Tuning::default();
        tuning.parts[Part::Button.index()] = Some(Kind::Dot);
        let look = apply(Kind::Margin, &tuning, false);
        assert_eq!(look.skin(Part::Button).kind, Kind::Dot);
        assert_eq!(look.skin(Part::Rail).kind, Kind::Margin);
        assert_eq!(look.skin(Part::Button).rd, 0.);
    }

    #[test]
    fn tuning_round_trips_and_a_broken_item_falls_back_alone() {
        let mut tuning = Tuning {
            accent: Some(0x2438ff),
            corner: Corner::Round,
            motion: Motion::Slow,
            size: Size::Large,
            ..Tuning::default()
        };
        tuning.parts[Part::Rail.index()] = Some(Kind::Dot);
        assert_eq!(Tuning::decode(&tuning.encode()), tuning);
        assert_eq!(Tuning::decode(""), Tuning::default());
        let broken =
            Tuning::decode("accent=zzzzzz,corner=round,motion=??,size=small,rail=nothing,x");
        assert_eq!(broken.accent, None);
        assert_eq!(broken.corner, Corner::Round);
        assert_eq!(broken.motion, Motion::Normal);
        assert_eq!(broken.size, Size::Small);
        assert_eq!(broken.parts, [None; 13]);
    }

    #[test]
    fn kinds_round_trip_through_their_ids() {
        for kind in Kind::ALL {
            assert_eq!(Kind::from_id(kind.id()), Some(kind));
        }
        assert_eq!(Kind::from_id("nothing"), None);
    }
}
