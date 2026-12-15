//! 見えていない段落の長さの見積もりと、割合で送る動き。

mod support;

use support::{METRICS, Page, page};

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
