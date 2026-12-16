//! ファイルのバイト列を文字にする。
//!
//! 文字コードは見分けず、順に試して読めたものを使う。BOM があれば、それだけを試す。
//! なければ UTF-8、Shift_JIS の順。読めない並びがあると、そのコードは諦める（字を置き換えて読み進めない）。

/// 読めなかった。どの文字コードでも読めない、または BOM が示すコードで読めない。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

/// バイト列の先頭から、試す文字コード（`TextDecoder` の名前）を試す順に返す。
///
/// BOM のある UTF-8 と UTF-16 は、BOM が示す1つだけ。ない並びは UTF-8、Shift_JIS の順。
pub fn candidates(bytes: &[u8]) -> &'static [&'static str] {
    match bytes {
        [0xEF, 0xBB, 0xBF, ..] => &["utf-8"],
        [0xFF, 0xFE, ..] => &["utf-16le"],
        [0xFE, 0xFF, ..] => &["utf-16be"],
        _ => &["utf-8", "shift_jis"],
    }
}

/// バイト列を文字にする。BOM は除く。
#[cfg(target_family = "wasm")]
pub fn decode(bytes: &[u8]) -> Result<String, Unreadable> {
    use web_sys::{TextDecoder, TextDecoderOptions};

    let options = TextDecoderOptions::new();
    options.set_fatal(true);
    for label in candidates(bytes) {
        // 対応していない名前は、ここで例外になる。読めなかったものとして次へ進む
        let Ok(decoder) = TextDecoder::new_with_label_and_options(label, &options) else {
            continue;
        };
        if let Ok(text) = decoder.decode_with_u8_array(bytes) {
            return Ok(text);
        }
    }
    Err(Unreadable)
}

#[cfg(test)]
mod tests {
    use super::candidates;

    #[test]
    fn bom_decides_the_encoding() {
        assert_eq!(candidates(&[0xEF, 0xBB, 0xBF, b'a']), ["utf-8"]);
        assert_eq!(candidates(&[0xFF, 0xFE, b'a', 0]), ["utf-16le"]);
        assert_eq!(candidates(&[0xFE, 0xFF, 0, b'a']), ["utf-16be"]);
    }

    #[test]
    fn without_bom_utf8_comes_before_shift_jis() {
        assert_eq!(candidates(b"abc"), ["utf-8", "shift_jis"]);
        assert_eq!(candidates(&[]), ["utf-8", "shift_jis"]);
        assert_eq!(candidates(&[0xEF, 0xBB]), ["utf-8", "shift_jis"]);
    }
}
