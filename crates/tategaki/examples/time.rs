//! 段落を組む時間を、飾りの有無と長さごとに測る。
use std::time::Instant;
use tategaki::{Metrics, Typesetter, parse};

const FONT: &[u8] = include_bytes!("../../../assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf");

fn main() {
    let metrics = Metrics {
        font_size: 22.,
        line_pitch: 40.,
        line_extent: 572.,
        vertical: true,
    };
    let mut typesetter = Typesetter::new(FONT.to_vec(), metrics).unwrap();
    let plain = "どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所で泣いていた事だけは記憶している。";
    for (name, source) in [
        ("飾りなし", plain.to_owned()),
        ("ルビ1つ", plain.replace("見当", "見当《けんとう》")),
        ("傍点1つ", plain.replace("泣いて", "《《泣いて》》")),
        ("縦中横1つ", plain.replace("何でも", "12何でも")),
        ("飾りなし10倍", plain.repeat(10)),
        (
            "ルビ10",
            plain.replace("見当", "見当《けんとう》").repeat(10),
        ),
    ] {
        let document = parse(&source);
        let start = Instant::now();
        for _ in 0..20 {
            typesetter.layout(&document.paragraphs()[0]).unwrap();
        }
        println!(
            "{name}　{}字　{:.2}ミリ秒",
            document.utf16_len(),
            start.elapsed().as_secs_f64() * 1000. / 20.
        );
    }
}
