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

/// 文字の並びではないファイル（画像など）か。UTF-16 の BOM が無いのに、NUL（0 のバイト）がある。
///
/// 文字のファイルに NUL は入らないが、Shift_JIS は画像のバイト列を読めてしまうことがあるので、先に除く。
pub fn is_binary(bytes: &[u8]) -> bool {
    !matches!(bytes, [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..]) && bytes.contains(&0)
}

/// `read` に、試す文字コードの名前とバイト列を渡して、読めたものを使う。BOM は `read` が除く。
///
/// 文字のファイルではないもの（[`is_binary`]）と、どの文字コードでも読めないものは [`Unreadable`]。
pub fn decode_with(
    bytes: &[u8],
    mut read: impl FnMut(&str, &[u8]) -> Option<String>,
) -> Result<String, Unreadable> {
    if is_binary(bytes) {
        return Err(Unreadable);
    }
    candidates(bytes)
        .iter()
        .find_map(|label| read(label, bytes))
        .ok_or(Unreadable)
}

/// バイト列を文字にする。BOM は除く。
#[cfg(target_family = "wasm")]
pub fn decode(bytes: &[u8]) -> Result<String, Unreadable> {
    use web_sys::{TextDecoder, TextDecoderOptions};

    let options = TextDecoderOptions::new();
    options.set_fatal(true);
    decode_with(bytes, |label, bytes| {
        // 対応していない名前は、ここで例外になる。読めなかったものとして次へ進む
        let decoder = TextDecoder::new_with_label_and_options(label, &options).ok()?;
        decoder.decode_with_u8_array(bytes).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::{Unreadable, candidates, decode_with, is_binary};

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

    /// 試験用の読み手。UTF-8 は本物、Shift_JIS は「0x81 のあとが 0x20 以外」だけ読めるまね。
    fn fake(label: &str, bytes: &[u8]) -> Option<String> {
        match label {
            "utf-8" => String::from_utf8(bytes.to_vec()).ok(),
            "shift_jis" => {
                (!bytes.windows(2).any(|pair| pair == [0x81, 0x20])).then(|| "SJIS".into())
            }
            _ => None,
        }
    }

    #[test]
    fn utf8_is_used_before_shift_jis() {
        assert_eq!(decode_with("あ".as_bytes(), fake), Ok("あ".to_owned()));
        assert_eq!(decode_with(&[0x82, 0xA0], fake), Ok("SJIS".to_owned()));
        assert_eq!(decode_with(&[], fake), Ok(String::new()));
    }

    #[test]
    fn unreadable_in_every_encoding_is_an_error() {
        assert_eq!(decode_with(&[0x81, 0x20], fake), Err(Unreadable));
    }

    #[test]
    fn a_bom_allows_only_its_own_encoding() {
        // BOM 付きの UTF-8 が壊れていても、Shift_JIS では試さない
        assert_eq!(
            decode_with(&[0xEF, 0xBB, 0xBF, 0xFF], fake),
            Err(Unreadable)
        );
    }

    #[test]
    fn images_are_not_text_even_when_shift_jis_could_read_them() {
        // PNG・JPEG・GIF・ZIP の頭。どれも NUL を含む
        let png = [
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D,
        ];
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F'];
        let zip = [b'P', b'K', 3, 4, 0x14, 0, 0, 0];
        for bytes in [&png[..], &jpeg[..], &zip[..]] {
            assert!(is_binary(bytes));
            assert_eq!(
                decode_with(bytes, |_, _| Some("読めた".into())),
                Err(Unreadable)
            );
        }
    }

    #[test]
    fn utf16_has_nul_bytes_but_is_text() {
        let le = [0xFF, 0xFE, 0x42, 0x30];
        assert!(!is_binary(&le));
        assert!(!is_binary(&[0xFE, 0xFF, 0x30, 0x42, 0, 0x41]));
        assert!(is_binary(&[b'a', 0, b'b']));
        assert!(!is_binary("吾輩は猫である".as_bytes()));
    }
}
