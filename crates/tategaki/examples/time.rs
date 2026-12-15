//! 段落を組む時間を、飾りの有無と長さごとに測る。続けて、20万字の本文での打鍵の計算を測る。
use std::time::Instant;

use model::{Home, Kind, NodeId, Op, Order, Part, Place};
use sync::{Replica, append_paragraph};
use tategaki::{Editor, Metrics, Typesetter, parse};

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
        let paragraph = &parse(&source)[0];
        let start = Instant::now();
        for _ in 0..20 {
            typesetter.layout(paragraph).unwrap();
        }
        println!(
            "{name}　{}字　{:.2}ミリ秒",
            paragraph.text.encode_utf16().count(),
            start.elapsed().as_secs_f64() * 1000. / 20.
        );
    }
    typing(plain, typesetter);
}

/// 1文字を書き、記録にして、カーソルの位置を出すまでの時間。本文の真ん中で続けて打つ。
fn typing(plain: &str, typesetter: Typesetter) {
    let mut replica = Replica::new(1, 0);
    let node = replica.push(Op::CreateNode {
        kind: Kind::Scene,
        place: Place {
            parent: None,
            order: Order::between(None, None, 1),
        },
        title: String::new(),
    });
    let home = Home {
        node: NodeId(node.unwrap()),
        part: Part::Body,
    };
    let count = 200_000 / plain.chars().count();
    for content in parse(&format!("{plain}\n").repeat(count)) {
        append_paragraph(&mut replica, home, content).unwrap();
    }
    let mut editor = Editor::new(replica.view().body(home), typesetter);
    let middle = editor.document().at(count / 2, 30);
    editor.select(middle..middle);
    let mut whole = Vec::new();
    let mut layout = Vec::new();
    for step in 0..200 {
        let start = Instant::now();
        let edit = editor.insert(None, "あ").unwrap();
        let end = sync::edit(&mut replica, home, &edit).unwrap();
        let more = editor.done(&edit, end, replica.view().body(home));
        assert!(more.is_none());
        let written = start.elapsed();
        editor.caret().unwrap();
        whole.push(start.elapsed());
        layout.push(start.elapsed() - written);
        if step % 10 == 9 {
            // 段落が長くなりすぎないようにする
            let edit = editor.insert(None, "\n").unwrap();
            let end = sync::edit(&mut replica, home, &edit).unwrap();
            let more = editor.done(&edit, end, replica.view().body(home));
            assert!(more.is_none());
        }
    }
    let at = |times: &mut Vec<std::time::Duration>, rate: usize| {
        times.sort();
        times[times.len() * rate / 100].as_secs_f64() * 1000.
    };
    println!(
        "20万字での打鍵　{count}段落　中央 {:.2}ミリ秒　95% {:.2}ミリ秒（うち組版 中央 {:.2}ミリ秒）",
        at(&mut whole, 50),
        at(&mut whole, 95),
        at(&mut layout, 50),
    );
}
