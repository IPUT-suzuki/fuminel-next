//! でたらめに打つ・変換する・消す・動かすを300回続けても、本文とカーソルが、素の文字列で同じ操作をした結果と同じになる。
//!
//! 画面の試験（`crates/web/check`）にあった同じ試験の、本文の比べ方の部分（#287）。画面では、押す・打つが
//! 本文に届くことだけを短く確かめる。

mod support;

use support::{Random, page};
use tategaki::Movement;

const SAMPLE: &str = "　吾輩は猫である。名前はまだ無い。\n　どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。\n\n「え、12月25日!?　それは本当ですか」\n　彼は Rust と gpui で書かれたエディタを、ゆっくりと開いた。「速い……」——そう呟いた。";

fn run(seed: u64, steps: usize) {
    let mut page = page(SAMPLE);
    let mut text = SAMPLE.to_owned();
    // 本文の先頭からの UTF-16 の数
    let mut head = 0;
    let mut random = Random(seed);
    let words = ["猫", "吾輩は", "、", "「あ」", "𠮷野家", "abc", "12"];
    for step in 0..steps {
        let units = |text: &str| text.encode_utf16().count();
        let chars = |text: &str, head: usize| {
            // UTF-16 の位置を、char の位置（バイト）にする
            let mut at = 0;
            for (byte, ch) in text.char_indices() {
                if at >= head {
                    return byte;
                }
                at += ch.len_utf16();
            }
            text.len()
        };
        match random.below(5) {
            0 | 1 => {
                let word = *random.pick(&words);
                page.compose(None, "よみ", None);
                if random.below(4) == 0 {
                    page.compose(None, "", None);
                } else {
                    page.write(word);
                    let byte = chars(&text, head);
                    text.insert_str(byte, word);
                    head += units(word);
                }
            }
            2 if head > 0 => {
                page.erase(false);
                let byte = chars(&text, head);
                let ch = text[..byte].chars().next_back().unwrap();
                text.replace_range(byte - ch.len_utf8()..byte, "");
                head -= ch.len_utf16();
            }
            _ => {
                for _ in 0..random.below(6) {
                    page.move_by(Movement::NextCharacter, false).unwrap();
                    let byte = chars(&text, head);
                    if let Some(ch) = text[byte..].chars().next() {
                        head += ch.len_utf16();
                    }
                }
            }
        }
        assert_eq!(page.text(), text, "{seed}番の{step}回目");
        let document = page.document();
        assert_eq!(
            document.pos_to_utf16(page.head()),
            head,
            "{seed}番の{step}回目のカーソル"
        );
    }
    page.check();
}

#[test]
fn でたらめに打っても素の文字列と同じ() {
    for seed in [7, 11, 23] {
        run(seed, 300);
    }
}
