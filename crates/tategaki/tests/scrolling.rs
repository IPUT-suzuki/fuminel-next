//! 見えていない段落の長さの見積もりと、割合で送る動き。

mod support;

use support::{METRICS, Page, page};
use tategaki::Metrics;

const VIEW: f32 = 400.;

/// 長さも、飾りも、字の種類も違う段落を並べる。
fn novel(count: usize) -> Page {
    let lines = [
        "　吾輩は猫である。名前はまだ無い。",
        "　どこで生れたかとんと見当《けんとう》がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。",
        "",
        "「え、12月25日!?　それは本当ですか」",
        "　彼は Rust と gpui で書かれたエディタを、ゆっくりと開いた。「速い……」——そう呟いた。",
        "あ",
    ];
    let lines: Vec<_> = (0..count).map(|at| lines[at % lines.len()]).collect();
    page(&lines.join("\n"))
}

#[test]
fn 組む前の見積もりは組んだ長さに近い() {
    let mut page = novel(120);
    let (position, guessed) = page.position();
    assert_eq!(position, 0.);
    for index in 0..120 {
        page.layout(index).unwrap();
    }
    let (_, real) = page.position();
    let lines: usize = (0..120)
        .map(|index| page.layout(index).unwrap().line_count())
        .sum();
    assert_eq!(real, lines as f32 * METRICS.line_pitch);
    assert!((guessed / real - 1.).abs() < 0.1, "{guessed} {real}");
}

#[test]
fn 割合で送ると同じ向きに進み両端にちょうど着く() {
    let mut page = novel(300);
    let outline = page.outline();
    let mut before = (0, 0.);
    for step in 0..=1000 {
        let fraction = step as f32 / 1000.;
        page.scroll_to(&outline, fraction, VIEW).unwrap();
        let (index, start) = page.visible(VIEW).unwrap()[0];
        let now = (index, -start);
        assert!(now >= before, "{step}：{before:?} から {now:?} へ戻った");
        before = now;
    }
    let ends = |page: &mut Page| {
        let (index, start) = *page.visible(VIEW).unwrap().last().unwrap();
        let lines = page.layout(index).unwrap().line_count() as f32;
        (index, start + lines * METRICS.line_pitch)
    };
    let (index, end) = ends(&mut page);
    assert_eq!(index, 299);
    assert!(
        (end - VIEW).abs() < 0.1,
        "末尾の行が、面のおわりに無い：{end}"
    );
    page.scroll_to(&outline, 0., VIEW).unwrap();
    assert_eq!(page.visible(VIEW).unwrap()[0], (0, 0.));
}

#[test]
fn つかんだ所の見積もりと今の位置は合っている() {
    let mut page = novel(300);
    for _ in 0..40 {
        page.scroll_by(123.).unwrap();
        page.visible(VIEW).unwrap();
        let first = page.visible(VIEW).unwrap()[0];
        let (position, total) = page.position();
        let outline = page.outline();
        page.scroll_to(&outline, position / (total - VIEW), VIEW)
            .unwrap();
        let again = page.visible(VIEW).unwrap()[0];
        assert_eq!(again.0, first.0);
        assert!((again.1 - first.1).abs() < 0.5, "{first:?} {again:?}");
    }
}

#[test]
fn 本文が変わったあとの古い見積もりでは動かない() {
    let mut page = novel(60);
    let outline = page.outline();
    page.put_caret(0, 0);
    page.write("新しい\n段落");
    let before = page.visible(VIEW).unwrap();
    page.scroll_to(&outline, 0.5, VIEW).unwrap();
    assert_eq!(page.visible(VIEW).unwrap(), before);
}

#[test]
fn 面に収まる本文は割合で送っても動かない() {
    let mut page = page("あ\nい");
    let outline = page.outline();
    for fraction in [0., 0.5, 1.] {
        page.scroll_to(&outline, fraction, VIEW).unwrap();
        assert_eq!(page.visible(VIEW).unwrap()[0], (0, 0.));
    }
}

#[test]
fn 行の長さを変えても先頭の行の文字とカーソルの所が残る() {
    let long = "　どこで生れたかとんと見当がつかぬ。".repeat(30);
    let mut page = page(&[long.as_str(); 4].join("\n"));
    let short = Metrics {
        line_extent: METRICS.line_extent / 2.,
        ..METRICS
    };
    // 2つ目の段落の、途中の行を先頭にする
    let first = page.layout(0).unwrap().line_count() as f32;
    page.scroll_by((first + 7.) * METRICS.line_pitch).unwrap();
    let top = page.hit(0., 0.).unwrap().0;
    page.set_metrics(short).unwrap();
    let after = page.hit(0., METRICS.line_extent).unwrap().0;
    let document = page.document();
    let (before, after) = (document.locate(top), document.locate(after));
    assert_eq!(before.0, after.0);
    let shown = page.hit(0., 0.).unwrap().0;
    let shown = page.document().locate(shown).1..after.1;
    assert!(shown.contains(&before.1), "{before:?} {shown:?}");

    // カーソルの行は、短くして戻しても同じ所にある
    page.set_metrics(METRICS).unwrap();
    page.click(5. * METRICS.line_pitch, 0., false).unwrap();
    let place = page.visible(VIEW).unwrap();
    for metrics in [short, METRICS] {
        page.set_metrics(metrics).unwrap();
        page.hold_caret(5. * METRICS.line_pitch).unwrap();
        let byte = |pos| page.document().locate(pos).1;
        let head = byte(page.head());
        let mut edge = |inline| {
            let pos = page.hit(5. * METRICS.line_pitch, inline).unwrap().0;
            page.document().locate(pos).1
        };
        let line = edge(0.)..=edge(METRICS.line_extent);
        assert!(line.contains(&head), "{line:?} {head}");
    }
    assert_eq!(page.visible(VIEW).unwrap(), place);
}

#[test]
fn 別の所で書かれても見ている位置が動かない() {
    let long = "　どこで生れたかとんと見当がつかぬ。".repeat(20);
    let mut page = page(&[long.as_str(); 4].join("\n"));
    let lines = |page: &mut Page, index| page.layout(index).unwrap().line_count() as f32;
    let first = lines(&mut page, 0);
    // 2つ目の段落の、6行目の途中を先頭にする
    let pitch = METRICS.line_pitch;
    page.scroll_by((first + 5.) * pitch + 10.).unwrap();
    let see = |page: &mut Page| {
        let pos = page.hit(0., 0.).unwrap().0;
        let byte = page.document().locate(pos).1;
        let paragraph = page.document().locate(pos).0;
        let text = page.document().paragraphs()[paragraph].text();
        let seen: String = text[byte..].chars().take(60).collect();
        (seen, page.visible(VIEW).unwrap()[0].1.rem_euclid(pitch))
    };
    let before = see(&mut page);
    let write = |page: &mut Page, paragraph: usize, byte: usize, text: &str| {
        let body = page.replica.view().body(support::HOME);
        let para = body[paragraph].id;
        let at = tategaki::Pos { para, byte };
        sync::replace(&mut page.replica, support::HOME, at, at, text).unwrap();
        page.editor.refresh(page.replica.view().body(support::HOME));
    };
    // 前の段落に足す、前に段落を増やす、同じ段落の前の行に1行ぶん足す、後ろに足す
    let row = "字".repeat((METRICS.line_extent / METRICS.font_size) as usize);
    write(&mut page, 0, 0, &row.repeat(3));
    assert_eq!(see(&mut page), before);
    write(&mut page, 0, 0, "新しい段落\n\n");
    assert_eq!(see(&mut page), before);
    write(&mut page, 3, 0, &row);
    let after = see(&mut page);
    assert_eq!(after.1, before.1);
    let kept: String = before.0.chars().skip(12).take(20).collect();
    assert!(after.0.contains(&kept), "{before:?} {after:?}");
    write(&mut page, 5, 0, "後ろ\n");
    assert_eq!(see(&mut page), after);
}

#[test]
fn 折り返した行の先頭の文字を見せるとその行が見える() {
    let long = "　どこで生れたかとんと見当がつかぬ。".repeat(30);
    let mut page = page(&[long.as_str(); 3].join("\n"));
    let pitch = METRICS.line_pitch;
    let count = page.layout(0).unwrap().line_count();
    assert!(count > 12);
    for line in [3, 7, count - 1] {
        // 折り返した行の先頭の文字
        let byte = layout_hit(&mut page, line);
        let pos = page.document().at(0, byte);
        // 行が表示の終わりの外にある所と、先頭より前にある所の両方から送る
        for start in [0., (count as f32 - 1.) * pitch] {
            page.scroll_by(-1e6).unwrap();
            page.scroll_by(start).unwrap();
            page.reveal(pos, VIEW).unwrap();
            let shown = page.visible(VIEW).unwrap();
            let (index, block) = shown[0];
            assert_eq!(index, 0);
            // 先頭から数えた、見えている範囲の行の数
            let (top, rows) = (-block / pitch, VIEW / pitch);
            let line = line as f32;
            assert!(
                line >= top - 0.01 && line + 1. <= top + rows + 0.01,
                "{line} 行目が見えない（{top} 行目から {rows} 行）"
            );
        }
    }
}

/// `line` 行目の先頭の文字のバイトの位置。
fn layout_hit(page: &mut Page, line: usize) -> usize {
    page.layout(0).unwrap().hit(line, 0.).0
}

#[test]
fn 終わりに着いたあとに送っても位置は動かない() {
    let mut page = novel(60);
    page.layout(0).unwrap();
    let mut seen = Vec::new();
    for _ in 0..6 {
        page.scroll_by(5000.).unwrap();
        seen.push(page.scroll_top());
    }
    assert!(
        seen.windows(2).skip(1).all(|pair| pair[0] == pair[1]),
        "終わりで位置がゆれた：{seen:?}"
    );
    page.scroll_by(-1e6).unwrap();
    assert_eq!(page.scroll_top(), (0, 0.));
    page.scroll_by(-100.).unwrap();
    assert_eq!(page.scroll_top(), (0, 0.));
}

#[test]
fn 最後が空の段落でも終わりで位置は動かない() {
    let mut page = page("　吾輩は猫である。\n　名前はまだ無い。\n");
    let mut seen = Vec::new();
    for delta in [5000., 16., 38., 37., 1., 100.] {
        page.scroll_by(delta).unwrap();
        seen.push(page.scroll_top());
    }
    assert!(
        seen.windows(2).all(|pair| pair[0] == pair[1]),
        "終わりで位置がゆれた：{seen:?}"
    );
}
