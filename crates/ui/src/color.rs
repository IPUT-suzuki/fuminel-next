//! 色の計算。字と地の明るさの比、混ぜる、明るくする。gpui の `App` を使わない。

use gpui::{Hsla, Rgba, rgb};

/// 6桁の16進数から色を作る。
pub fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

fn channels(color: Hsla) -> [f32; 3] {
    let Rgba { r, g, b, .. } = Rgba::from(color);
    [r, g, b]
}

fn linear(channel: f32) -> f32 {
    if channel <= 0.039_28 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

/// 相対輝度（WCAG）。
pub fn luminance(color: Hsla) -> f32 {
    let [r, g, b] = channels(color);
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// 字と地の明るさの比。1〜21。透ける色は、`ground` の上に重ねて測る。
pub fn contrast(front: Hsla, ground: Hsla) -> f32 {
    let front = if front.a < 1. {
        ground.blend(front)
    } else {
        front
    };
    let (a, b) = (luminance(front) + 0.05, luminance(ground) + 0.05);
    a.max(b) / a.min(b)
}

/// `from` に `to` を `amount`（0〜1）だけ混ぜる。
pub fn mix(from: Hsla, to: Hsla, amount: f32) -> Hsla {
    let (a, b) = (channels(from), channels(to));
    let at = |i: usize| a[i] + (b[i] - a[i]) * amount;
    Rgba {
        r: at(0),
        g: at(1),
        b: at(2),
        a: 1.,
    }
    .into()
}

pub const WHITE: u32 = 0xffffff;
/// 色の上に置く、黒いほうの字
pub const INK: u32 = 0x0f1115;

/// 色の上に置く字は、白か黒の、読みやすいほう。
pub fn on(color: Hsla) -> Hsla {
    let (white, ink) = (hex(WHITE), hex(INK));
    if contrast(white, color) > contrast(ink, color) {
        white
    } else {
        ink
    }
}

/// `ground` の上で `least` の比になるまで、`color` を `toward` へ寄せる。
pub fn readable(color: Hsla, ground: Hsla, toward: Hsla, least: f32) -> Hsla {
    let mut now = color;
    for step in 1..=20 {
        if contrast(now, ground) >= least {
            return now;
        }
        now = mix(color, toward, step as f32 * 0.05);
    }
    if contrast(now, ground) >= least {
        now
    } else {
        toward
    }
}

/// `ground` が暗いときは明るいほうへ、明るいときは暗いほうへ寄せて、字を読めるようにする。
pub fn legible(color: Hsla, ground: Hsla, least: f32) -> Hsla {
    let toward = if luminance(ground) < 0.18 {
        hex(WHITE)
    } else {
        hex(0x000000)
    };
    readable(color, ground, toward, least)
}

/// 色と色が近いか（RGB の距離）。
pub fn near(a: Hsla, b: Hsla) -> bool {
    let (a, b) = (channels(a), channels(b));
    let distance: f32 = (0..3).map(|i| ((a[i] - b[i]) * 255.).powi(2)).sum();
    distance.sqrt() < 90.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_on_white_is_twenty_one() {
        assert!((contrast(hex(0x000000), hex(WHITE)) - 21.).abs() < 0.01);
    }

    #[test]
    fn picks_the_readable_text_color() {
        assert_eq!(on(hex(0xffd43b)), hex(INK));
        assert_eq!(on(hex(0x2438ff)), hex(WHITE));
    }

    #[test]
    fn readable_reaches_the_ratio() {
        let ground = hex(0xcfd2d6);
        let fixed = legible(hex(0xa0a4aa), ground, 4.5);
        assert!(contrast(fixed, ground) >= 4.5);
    }
}
