use gpui::{App, Hsla, Pixels, Window, hsla, px};

use crate::{
    color::{INK, WHITE, contrast, hex, legible, mix, near, on, readable},
    look::{Kind, Part, Tuning, apply, look},
};

/// 本文と題名の書体。
pub const BODY: &str = "Noto Serif JP";

pub const SMALL: Pixels = px(12.);
pub const TEXT: Pixels = px(13.);
pub const TITLE: Pixels = px(15.);

/// これより狭い画面では、文言を省いて絵だけにし、押す所を広げる。
const NARROW: Pixels = px(620.);

/// 見た目の色の組。名前は、見た目の見本（#149）の CSS の変数に当たる。
#[derive(Clone, Debug)]
pub struct Palette {
    pub dark: bool,
    /// 本文の紙（`--paper`）
    pub background: Hsla,
    /// 左の帯と、脇の面の地（`--base`）
    pub base: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub line: Hsla,
    /// 色（`--ai`・`--hot`）
    pub accent: Hsla,
    /// 色の上の字（`--on`）
    pub on_accent: Hsla,
    /// 選んでいる行の地（`--tint`）
    pub tint: Hsla,
    /// 浮かせる面の地：メニュー・窓（`--lift`）
    pub lift: Hsla,
    /// 押す部品の地。機材のキー、ドットの白、変形の淡い色
    pub key: Hsla,
    /// 機材の黒い所。ドットの暗い欄
    pub panel: Hsla,
    /// 機材の黒い所の上の字（`--lcd`）
    pub lcd: Hsla,
    /// 変形の淡い色（`--soft`）
    pub soft: Hsla,
    pub pink: Hsla,
    pub yellow: Hsla,
    /// 桃や黄の上の字
    pub on_pop: Hsla,
    pub hover: Hsla,
    pub selection: Hsla,
    pub danger: Hsla,
    pub shade: Hsla,
    /// 選んだ文のそばに出す道具の地と字
    pub tools: Hsla,
    pub tools_text: Hsla,
    /// 道具の帯のボタンが「入っている」ときの地
    pub tools_on: Hsla,
    /// 本の背の地。作品の名前で1色を選ぶ。変形とドットだけが使い、明るい画面と暗い画面で変えない。
    /// ほかの見た目は使わないので、浮かせる面の地を入れておく
    pub spines: [Hsla; 4],
    /// 表紙の地の色の組。作品の名前で1色を選ぶ（[`crate::Skin::cover`]）。見た目と明るさごとに決まる
    pub covers: [Hsla; 4],
}

/// 見た目ごとの、元の色。
struct Raw {
    paper: u32,
    base: u32,
    ink: u32,
    sub: u32,
    line: u32,
    ai: u32,
    on: u32,
    lift: u32,
    key: u32,
    panel: u32,
    soft: u32,
    pink: u32,
    yellow: u32,
    on_pop: u32,
    danger: u32,
}

impl Raw {
    fn new(kind: Kind, dark: bool) -> Self {
        let plain = |paper, base, ink, sub, line, ai, on, lift, danger| Self {
            paper,
            base,
            ink,
            sub,
            line,
            ai,
            on,
            lift,
            key: lift,
            panel: base,
            soft: base,
            pink: ai,
            yellow: ai,
            on_pop: ink,
            danger,
        };
        match (kind, dark) {
            (Kind::Machine, false) => Self {
                key: 0xf3f4f5,
                panel: 0x1c1f23,
                ..plain(
                    0xf4f5f6, 0xcfd2d6, 0x15171a, 0x555b64, 0xb4b9c0, 0xff5a1f, 0x15171a, 0xe4e6e9,
                    0xb3260a,
                )
            },
            (Kind::Machine, true) => Self {
                key: 0x484e56,
                panel: 0x0e1012,
                ..plain(
                    0x202327, 0x2d3136, 0xf3f4f5, 0xa9b0b9, 0x14161a, 0xff5a1f, 0x15171a, 0x33383e,
                    0xffb09a,
                )
            },
            (Kind::Morph, false) => Self {
                key: 0xeceef5,
                soft: 0xeceef5,
                pink: 0xff9ec7,
                yellow: 0xffd43b,
                on_pop: 0x0d0d14,
                panel: 0xffd43b,
                ..plain(
                    0xffffff, 0xffffff, 0x0d0d14, 0x5d5f70, 0xe6e7ee, 0x2438ff, 0xffffff, 0xffffff,
                    0xb3361f,
                )
            },
            (Kind::Morph, true) => Self {
                key: 0x262633,
                soft: 0x262633,
                pink: 0xff9ec7,
                yellow: 0xffd43b,
                on_pop: 0x0d0d14,
                panel: 0xffd43b,
                ..plain(
                    0x101018, 0x101018, 0xf6f6fb, 0xa9abbe, 0x262633, 0x4d5eff, 0xffffff, 0x1a1a26,
                    0xf0907d,
                )
            },
            (Kind::Cursor, false) => plain(
                0xf8fbfa, 0xe9f0ed, 0x0f1513, 0x52605b, 0xd5dfda, 0x00d296, 0x0f1513, 0xffffff,
                0xb3361f,
            ),
            (Kind::Cursor, true) => plain(
                0x111816, 0x18211e, 0xeef5f2, 0x9fb0aa, 0x2a3631, 0x00d296, 0x0f1513, 0x202b27,
                0xf0907d,
            ),
            (Kind::Margin, false) => plain(
                0xffffff, 0xf3f4f6, 0x16181d, 0x666b76, 0xe3e5ea, 0x24508c, 0xffffff, 0xffffff,
                0xb3361f,
            ),
            (Kind::Margin, true) => plain(
                0x17181b, 0x1f2125, 0xeceef2, 0xa0a5b0, 0x2f3238, 0x93b7ec, 0x10131a, 0x26282d,
                0xf0907d,
            ),
            (Kind::Dot, false) => Self {
                key: 0xffffff,
                panel: 0x14152b,
                yellow: 0xffcd3c,
                pink: 0xffcd3c,
                on_pop: 0x1b1d3a,
                ..plain(
                    0xffffff, 0xd9def2, 0x1b1d3a, 0x4d5078, 0x1b1d3a, 0xd42f3c, 0xffffff, 0xffffff,
                    0xb3361f,
                )
            },
            (Kind::Dot, true) => Self {
                key: 0x2a2d55,
                panel: 0x14152b,
                yellow: 0xffcd3c,
                pink: 0xffcd3c,
                on_pop: 0x1b1d3a,
                ..plain(
                    0x1c1e3c, 0x14152b, 0xeef0ff, 0xb3b7dc, 0xeef0ff, 0xff6b75, 0x14152b, 0x2a2d55,
                    0xf0907d,
                )
            },
        }
    }
}

impl Palette {
    /// 見た目と明るさと、好みの色から作る。字は、どの地の上でも比が4.5以上になる。
    pub fn new(kind: Kind, dark: bool, accent: Option<u32>) -> Self {
        let raw = Raw::new(kind, dark);
        let paper = hex(raw.paper);
        let mut ai = hex(raw.ai);
        let mut on_accent = hex(raw.on);
        let (mut pink, mut yellow) = (hex(raw.pink), hex(raw.yellow));
        if let Some(chosen) = accent {
            ai = hex(chosen);
            // 暗い画面では、濃い色を明るくして、地から浮かせる
            if dark {
                ai = readable(ai, paper, hex(WHITE), 3.);
            }
            ai = fit_accent(ai);
            on_accent = on(ai);
            // 脇の色と近いと、見分けられない。脇の色を替える
            if matches!(kind, Kind::Morph) {
                if near(ai, pink) {
                    pink = hex(0xffa05c);
                }
                if near(ai, yellow) {
                    yellow = hex(0x8fd8ff);
                }
            }
            if matches!(kind, Kind::Dot) && near(ai, yellow) {
                yellow = hex(0x8fd8ff);
                pink = yellow;
            }
        }
        let (base, lift, key) = (hex(raw.base), hex(raw.lift), hex(raw.key));
        let panel = if matches!(kind, Kind::Morph) {
            yellow
        } else {
            hex(raw.panel)
        };
        let tint = match (kind, accent) {
            (Kind::Machine, _) => mix(paper, ai, 0.3),
            (Kind::Cursor, _) => mix(paper, ai, 0.32),
            (Kind::Morph, _) => hex(if dark { 0x57480a } else { 0xffe98f }),
            (Kind::Margin, Some(_)) => mix(paper, ai, 0.14),
            (Kind::Margin, None) => hex(if dark { 0x26334a } else { 0xe4ecf7 }),
            (Kind::Dot, _) => {
                if dark {
                    hex(0x6b4d00)
                } else {
                    yellow
                }
            }
        };
        let lcd = match kind {
            Kind::Machine => mix(ai, hex(WHITE), 0.58),
            _ => hex(WHITE),
        };
        let (tools, tools_text) = match kind {
            Kind::Machine => (panel, lcd),
            Kind::Morph => (ai, on_accent),
            Kind::Cursor if dark => (hex(0xeef5f2), hex(0x0f1513)),
            Kind::Cursor => (hex(0x0f1513), hex(0xeef5f2)),
            Kind::Margin => (lift, hex(raw.ink)),
            Kind::Dot => (hex(0x14152b), hex(WHITE)),
        };
        let spines = match kind {
            Kind::Morph => [0xffd43b, 0xff9ec7, 0x9be7c4, 0xc3ccff].map(hex),
            Kind::Dot => [0x2f5fd0, 0x1e7a4c, 0x6a3fb0, 0xa8431f].map(hex),
            _ => [lift; 4],
        };
        let covers = match (kind, dark) {
            (Kind::Machine, false) => [0x24272d, 0x3a3f47, 0xff5a1f, 0x545a64],
            (Kind::Machine, true) => [0x2b2f37, 0x3d424b, 0xff5a1f, 0x4c525c],
            (Kind::Morph, _) => [0xc9ccff, 0xffd43b, 0xff9ec7, 0x9be8c4],
            (Kind::Cursor, false) => [0xe6f7ef, 0xffffff, 0xeef1ef, 0xd4f4e6],
            (Kind::Cursor, true) => [0x18261f, 0x1d2420, 0x222a26, 0x14302a],
            (Kind::Margin, false) => [0xf5f5f3, 0xeef1f7, 0xf7f3ee, 0xf1f1f1],
            (Kind::Margin, true) => [0x1c1c1c, 0x1a1d24, 0x211e1a, 0x202020],
            (Kind::Dot, _) => [0xb5432a, 0x2d5fc4, 0x1a7a42, 0x6a3fb5],
        }
        .map(hex);
        let mut palette = Self {
            dark,
            background: paper,
            base,
            text: hex(raw.ink),
            muted: hex(raw.sub),
            line: hex(raw.line),
            accent: ai,
            on_accent,
            tint,
            lift,
            key,
            panel,
            lcd,
            soft: hex(raw.soft),
            pink,
            yellow,
            on_pop: hex(raw.on_pop),
            hover: if dark {
                hsla(0., 0., 1., 0.07)
            } else {
                hsla(0.6, 0.38, 0.13, 0.06)
            },
            selection: tint,
            danger: hex(raw.danger),
            shade: if dark {
                hsla(0., 0., 0., 0.5)
            } else {
                hsla(0.61, 0.3, 0.1, 0.34)
            },
            tools,
            tools_text,
            tools_on: if matches!(kind, Kind::Machine) {
                mix(key, ai, 0.45)
            } else {
                mix(tools, tools_text, 0.22)
            },
            spines,
            covers,
        };
        palette.fix();
        if matches!(kind, Kind::Machine) {
            palette.tools_text = palette.lcd;
        }
        palette
    }

    /// 字の色を、乗る地の上で比が4.5以上になるまで寄せる。
    fn fix(&mut self) {
        let grounds = [self.background, self.base, self.lift];
        for ground in grounds {
            self.muted = legible(self.muted, ground, 4.5);
            self.text = legible(self.text, ground, 4.5);
        }
        self.text = legible(self.text, self.key, 4.5);
        self.text = legible(self.text, self.tint, 4.5);
        for ground in [self.background, self.lift] {
            self.danger = legible(self.danger, ground, 4.5);
        }
        self.lcd = legible(self.lcd, self.panel, 4.5);
        self.on_pop = legible(self.on_pop, self.yellow, 4.5);
        self.on_pop = legible(self.on_pop, self.pink, 4.5);
    }

    /// 字と地の組。どれも比が4.5以上になる。試験が見る。
    pub fn pairs(&self) -> Vec<(&'static str, Hsla, Hsla)> {
        vec![
            ("文字と紙", self.text, self.background),
            ("文字と帯", self.text, self.base),
            ("文字と面", self.text, self.lift),
            ("文字とキー", self.text, self.key),
            ("文字と選んだ行", self.text, self.tint),
            ("薄い字と紙", self.muted, self.background),
            ("薄い字と帯", self.muted, self.base),
            ("薄い字と面", self.muted, self.lift),
            ("色の上の字", self.on_accent, self.accent),
            ("危ない字と紙", self.danger, self.background),
            ("危ない字と面", self.danger, self.lift),
            ("道具の字", self.tools_text, self.tools),
            ("黒い所の字", self.lcd, self.panel),
            ("黄の上の字", self.on_pop, self.yellow),
            ("桃の上の字", self.on_pop, self.pink),
        ]
    }

    /// 組のうち、比がいちばん低いもの。
    pub fn weakest(&self) -> (&'static str, f32) {
        self.pairs()
            .into_iter()
            .map(|(name, front, ground)| (name, contrast(front, ground)))
            .fold(
                ("", f32::MAX),
                |least, now| {
                    if now.1 < least.1 { now } else { least }
                },
            )
    }
}

/// 色の上に黒か白の字を置いたとき、比が4.5以上になるよう、色を少し動かす。
fn fit_accent(accent: Hsla) -> Hsla {
    let mut now = accent;
    for _ in 0..30 {
        let text = on(now);
        if contrast(text, now) >= 4.5 {
            break;
        }
        // 白の字が近いなら色を暗く、黒の字が近いなら明るくして、比を広げる
        let toward = if text == hex(INK) { WHITE } else { 0x000000 };
        now = mix(now, hex(toward), 0.04);
    }
    now
}

/// 今の見た目の色。
pub fn palette(cx: &App) -> &Palette {
    &look(cx).palette
}

/// 全体の見た目と調整、明るさを替える。
pub fn set_look(kind: Kind, tuning: Tuning, dark: bool, cx: &mut App) {
    let applied = apply(kind, &tuning, dark);
    let theme = gpui_base::Theme::global_mut(cx);
    theme.appearance = if dark {
        gpui_base::ThemeAppearance::Dark
    } else {
        gpui_base::ThemeAppearance::Light
    };
    crate::sync_tokens(
        &applied.palette,
        applied.field_selected().1,
        &mut theme.tokens.colors,
    );
    // 入力欄の薄い字（何も打っていないとき）は、欄の地の上で読める色にする
    theme.tokens.colors.muted_foreground = applied.field_hint();
    cx.set_global(applied);
    crate::motion::refresh_reduced(cx);
    cx.refresh_windows();
}

/// 見た目と調整は今のまま、明るさだけ替える。
pub fn set_dark(dark: bool, cx: &mut App) {
    let (kind, tuning) = {
        let now = look(cx);
        (now.kind, now.tuning)
    };
    set_look(kind, tuning, dark, cx);
}

/// 画面の文言の書体。部品ごとの見た目ではなく、全体の見た目の書体。
pub fn font(cx: &App) -> &'static str {
    look(cx).kind.family()
}

/// 部品の書体。
pub fn font_of(part: Part, cx: &App) -> &'static str {
    look(cx).skin(part).kind.family()
}

pub fn is_narrow(window: &Window) -> bool {
    window.viewport_size().width <= NARROW
}

/// 押す所の高さ。狭い画面は指で押すので広げる。
pub fn control_height(window: &Window) -> Pixels {
    if is_narrow(window) { px(40.) } else { px(34.) }
}
