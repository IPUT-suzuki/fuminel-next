//! 場面を移って戻るときに、書いていた位置を当てる。

mod support;

use support::{HOME, Page, page};

/// 本文を開き直して、覚えていた位置を当てる。
fn reopen(page: &mut Page, at: &tategaki::Viewpoint) {
    let body = page.replica.view().body(HOME).to_vec();
    page.editor.open_at_viewpoint(&body, at);
}

#[test]
fn the_place_comes_back_after_opening_again() {
    let mut page = page("一行目\n二行目の文\n三行目\n四行目");
    page.put_caret(1, 6);
    let place = page.viewpoint().unwrap();
    page.put_caret(0, 0);
    reopen(&mut page, &place);
    assert_eq!(page.place(), (1, 6));
    assert_eq!(page.viewpoint(), Some(place));
}

#[test]
fn a_paragraph_that_is_gone_puts_the_caret_at_the_start() {
    let mut page = page("一\n二\n三");
    page.put_caret(2, 3);
    let place = page.viewpoint().unwrap();
    // 段落が1つしか無い別の本文には、3つ目の段落が無い
    let other = support::page("別");
    let body = other.replica.view().body(HOME).to_vec();
    page.editor.open_at_viewpoint(&body, &place);
    assert_eq!(page.place(), (0, 0));
}

#[test]
fn a_byte_past_the_end_goes_to_the_end_of_the_paragraph() {
    let mut page = page("あいう\nえお");
    page.put_caret(0, 3);
    let mut place = page.viewpoint().unwrap();
    place.head.byte = 1000;
    place.anchor = place.head;
    reopen(&mut page, &place);
    assert_eq!(page.place(), (0, 9));
}

#[test]
fn a_byte_inside_a_character_goes_back_to_the_boundary() {
    let mut page = page("あいう");
    page.put_caret(0, 3);
    let mut place = page.viewpoint().unwrap();
    place.head.byte = 4;
    place.anchor = place.head;
    reopen(&mut page, &place);
    assert_eq!(page.place(), (0, 3));
}
