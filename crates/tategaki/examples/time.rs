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
        line_extent: std::env::var("EXTENT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(572.),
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
        // 飾りの数を2倍にしたとき、時間も2倍ほどに収まること（#96）
        ("縦中横4千", "12あ".repeat(4_000)),
        ("縦中横8千", "12あ".repeat(8_000)),
        ("ルビ8千", "｜漢《かん》字は".repeat(8_000)),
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
    drop(typesetter);
    // 段落の長さを変えて、20万字の本文で打つ。最後は改行のない1段落
    let only: Option<usize> = std::env::var("ONLY").ok().and_then(|v| v.parse().ok());
    for per in [plain.chars().count(), 2_000, 20_000, 200_000] {
        if only.is_some_and(|only| only != per) {
            continue;
        }
        let mut typesetter = Typesetter::new(FONT.to_vec(), metrics).unwrap();
        if let Some(window) = std::env::var("WINDOW").ok().and_then(|v| v.parse().ok()) {
            typesetter.set_window(window);
        }
        typing(plain, per, typesetter);
    }
}

/// 1文字を書き、記録にして、カーソルの位置を出すまでの時間。本文の真ん中で続けて打つ。
fn typing(plain: &str, per: usize, typesetter: Typesetter) {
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
    let sentences = per.div_ceil(plain.chars().count());
    let count = (200_000 / (sentences * plain.chars().count())).max(1);
    let paragraph = plain.repeat(sentences);
    for content in parse(&format!("{paragraph}\n").repeat(count)) {
        append_paragraph(&mut replica, home, content).unwrap();
    }
    let mut editor = Editor::new(replica.view().body(home), typesetter);
    let middle = editor.document().at(count / 2, per * 3 / 2);
    editor.select(middle..middle);
    let mut whole = Vec::new();
    let mut layout = Vec::new();
    let mut composes: Vec<usize> = Vec::new();
    let mut first = std::time::Duration::ZERO;
    let mut first_windows = 0;
    let mut rests: Vec<usize> = Vec::new();
    let mut parts: Vec<[std::time::Duration; 3]> = Vec::new();
    let steps = std::env::var("STEPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200);
    for step in 0..steps {
        let composed = editor.composed();
        let start = Instant::now();
        let edit = editor.insert(None, "あ").unwrap();
        let inserted = start.elapsed();
        let end = sync::edit(&mut replica, home, &edit).unwrap();
        let recorded = start.elapsed();
        let more = editor.done(&edit, end, replica.view().body(home));
        assert!(more.is_none());
        let written = start.elapsed();
        editor.caret().unwrap();
        // 画面を描くときと同じに、カーソルまで動かし、見える所を組む
        editor.reveal_caret(900.).unwrap();
        editor.visible(900.).unwrap();
        if step == 0 {
            first = start.elapsed();
            first_windows = editor.composed() - composed;
        }
        composes.push(editor.composed() - composed);
        let before_rest = editor.composed();
        editor.lay_rest(|| false).unwrap();
        rests.push(editor.composed() - before_rest);
        whole.push(start.elapsed());
        layout.push(start.elapsed() - written);
        parts.push([inserted, recorded - inserted, written - recorded]);
        if per < 100 && step % 10 == 9 {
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
        "20万字での打鍵　1段落{per}字　{count}段落　中央 {:.2}ミリ秒　95% {:.2}ミリ秒（うち組版 中央 {:.2}ミリ秒）",
        at(&mut whole, 50),
        at(&mut whole, 95),
        at(&mut layout, 50),
    );
    rests.sort();
    println!(
        "　残りを組んだ窓 中央 {} 95% {} 最大 {}",
        rests[rests.len() / 2],
        rests[rests.len() * 95 / 100],
        rests[rests.len() - 1]
    );
    composes.sort();
    println!(
        "　1回の打鍵で組んだ窓 中央 {} 最大 {}",
        composes[composes.len() / 2],
        composes[composes.len() - 1]
    );
    println!(
        "　最初の打鍵 {:.1}ミリ秒（窓 {}）",
        first.as_secs_f64() * 1000.,
        first_windows
    );
    for (name, at) in ["挿入", "記録", "done"].iter().zip(0..3) {
        let mut times: Vec<_> = parts.iter().map(|part| part[at]).collect();
        times.sort();
        println!(
            "　{name} 中央 {:.2}ミリ秒",
            times[times.len() / 2].as_secs_f64() * 1000.
        );
    }
}
