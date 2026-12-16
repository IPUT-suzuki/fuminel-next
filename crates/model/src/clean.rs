/// 貼り付けや読み込みの文字列を、本文に入れられる形にする。
///
/// 改行と行区切り（U+000B・U+000C・U+0085・U+2028・U+2029）は `\n` にそろえる。
/// `\t` と `\n` 以外の制御文字と U+FEFF は取り除く。U+200D や異体字の指定など、絵文字や字の形に要る
/// 見えない文字は残す。
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push('\n');
            }
            '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}' => out.push('\n'),
            '\t' | '\n' => out.push(ch),
            '\u{FEFF}' => {}
            ch if ch.is_control() => {}
            ch => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::clean;

    // 本文の字はフォントに無くてよいので、ここでは ASCII と \u の指定だけを使う。

    #[test]
    fn line_breaks_become_one_kind() {
        assert_eq!(clean("a\r\nb\rc\nd"), "a\nb\nc\nd");
        assert_eq!(clean("a\r\r\nb"), "a\n\nb");
    }

    #[test]
    fn line_separators_become_line_breaks() {
        assert_eq!(
            clean("a\u{B}b\u{C}c\u{85}d\u{2028}e\u{2029}f"),
            "a\nb\nc\nd\ne\nf"
        );
    }

    #[test]
    fn controls_other_than_tab_and_newline_and_bom_are_dropped() {
        assert_eq!(
            clean("a\0b\u{1}c\u{1F}d\u{7F}e\u{80}\u{9F}f\u{FEFF}"),
            "abcdef"
        );
        assert_eq!(clean("\ta\nb"), "\ta\nb");
    }

    #[test]
    fn invisible_characters_that_shape_text_stay() {
        let text =
            "\u{1F468}\u{200D}\u{1F469} \u{845B}\u{E0100} \u{2714}\u{FE0F} a\u{AD}b \u{200C}";
        assert_eq!(clean(text), text);
    }
}
