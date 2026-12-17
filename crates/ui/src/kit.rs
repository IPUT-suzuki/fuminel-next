//! 部品が見た目ごとに描き分けるときの、共通の道具。影・枠・高さ。

use gpui::{BoxShadow, Hsla, Pixels, Window, hsla, point, px};

use crate::{
    look::{Kind, Skin},
    theme::is_narrow,
};

pub(crate) fn shadow(x: f32, y: f32, blur: f32, spread: f32, color: Hsla) -> BoxShadow {
    BoxShadow::new(px(x), px(y), color)
        .blur_radius(px(blur))
        .spread_radius(px(spread))
}

pub(crate) fn inner(x: f32, y: f32, blur: f32, color: Hsla) -> BoxShadow {
    shadow(x, y, blur, 0., color).inset()
}

pub(crate) fn black(alpha: f32) -> Hsla {
    hsla(0., 0., 0., alpha)
}

pub(crate) fn white(alpha: f32) -> Hsla {
    hsla(0., 0., 1., alpha)
}

/// 影を、見た目の大きさの倍率に合わせる。
pub(crate) fn scale(shadows: Vec<BoxShadow>, zm: f32) -> Vec<BoxShadow> {
    if (zm - 1.).abs() < f32::EPSILON {
        return shadows;
    }
    shadows
        .into_iter()
        .map(|mut one| {
            one.offset = point(one.offset.x * zm, one.offset.y * zm);
            one.blur_radius *= zm;
            one.spread_radius *= zm;
            one
        })
        .collect()
}

/// 機材のキー。下の内側に厚い影があり、上に細い光がある。
pub(crate) fn key(skin: &Skin) -> Vec<BoxShadow> {
    let shadows = if skin.c.dark {
        vec![
            inner(0., -4., 0., black(0.35)),
            inner(0., 1., 0., white(0.14)),
            shadow(0., 3., 6., 0., black(0.4)),
        ]
    } else {
        vec![
            inner(0., -4., 0., black(0.16)),
            inner(0., 1., 0., white(0.7)),
            shadow(0., 3., 5., 0., black(0.22)),
        ]
    };
    scale(shadows, skin.zm)
}

/// 押し込んだキー。影が薄くなる（3px 沈むのは、位置で表す）。
pub(crate) fn key_pressed(skin: &Skin) -> Vec<BoxShadow> {
    scale(
        vec![
            inner(0., -1., 0., black(0.16)),
            shadow(0., 1., 1., 0., black(0.2)),
        ],
        skin.zm,
    )
}

/// ドットの枠。3px の四角の線を、上下左右にずらして描く。角は欠ける。
pub(crate) fn frame(color: Hsla, width: f32) -> Vec<BoxShadow> {
    vec![
        shadow(0., -width, 0., 0., color),
        shadow(0., width, 0., 0., color),
        shadow(width, 0., 0., 0., color),
        shadow(-width, 0., 0., 0., color),
    ]
}

/// ドットの押す部品。枠と、右下の内側の影。
pub(crate) fn dot_key(skin: &Skin) -> Vec<BoxShadow> {
    let mut shadows = frame(skin.c.line, 3. * skin.zm);
    shadows.push(inner(
        -4. * skin.zm,
        -4. * skin.zm,
        0.,
        hsla(0.65, 0.35, 0.12, 0.18),
    ));
    shadows
}

/// 見た目の高さ。狭い画面は指で押すので、40px を下回らない。
pub(crate) fn height(skin: &Skin, base: f32, window: &Window) -> Pixels {
    let tall = px(base * skin.zm);
    if is_narrow(window) {
        tall.max(px(40.))
    } else {
        tall
    }
}

/// 見た目ごとの、ふつうの字の大きさ。
pub(crate) fn text_size(skin: &Skin) -> Pixels {
    let base = match skin.kind {
        Kind::Dot => 15.,
        _ => 13.,
    };
    px(base * skin.zm)
}

/// 小さな字。
pub(crate) fn small_size(skin: &Skin) -> Pixels {
    let base = match skin.kind {
        Kind::Dot => 13.,
        _ => 12.,
    };
    px(base * skin.zm)
}
