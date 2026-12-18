//! 設定の窓の「使っている書体」に出す、同梱の書体の一覧とライセンス。
//!
//! 元は `assets/fonts/`。ライセンスの本文（SIL Open Font License 1.1）は書体どうしで同じなので、1つだけ持つ。
//! 書体ごとに違う著作権の行はここに書く。Noto の2つの `OFL.txt` には著作権の行が無いので、フォントファイルの
//! 名前の表（nameID 0）から取った。同梱の書体を替えたら、ここも直す。

/// 書体の1行。
pub struct Typeface {
    pub name: &'static str,
    /// 使う所
    pub used_for: &'static str,
    /// 著作権の行
    pub copyright: &'static str,
}

pub const LICENSE_NAME: &str = "SIL Open Font License 1.1";

/// ライセンスの全文。
pub const LICENSE_TEXT: &str = include_str!("../../../assets/fonts/noto-serif-jp/OFL.txt");

pub const TYPEFACES: &[Typeface] = &[
    Typeface {
        name: "Noto Serif JP",
        used_for: "本文（どの見た目でも）",
        copyright: "Copyright 2017-2024 Adobe (http://www.adobe.com/).",
    },
    Typeface {
        name: "Noto Sans JP",
        used_for: "画面の文言（余白）",
        copyright: "Copyright 2014-2021 Adobe (http://www.adobe.com/).",
    },
    Typeface {
        name: "IBM Plex Sans JP・IBM Plex Mono",
        used_for: "画面の文言と数字（機材）",
        copyright: "Copyright © 2017 IBM Corp. with Reserved Font Name \"Plex\"",
    },
    Typeface {
        name: "Zen Kaku Gothic New",
        used_for: "画面の文言と題名（変形）",
        copyright: "Copyright 2022 The Zen Kaku Gothic Project Authors (https://github.com/googlefonts/zen-kakugothic)",
    },
    Typeface {
        name: "Murecho",
        used_for: "画面の文言と題名（動くカーソル）",
        copyright: "Copyright 2021 The Murecho Project Authors (https://github.com/positype/Murecho-Project)",
    },
    Typeface {
        name: "DotGothic16",
        used_for: "画面の文言と題名（ドット）",
        copyright: "Copyright 2020 The DotGothic16 Project Authors (https://github.com/fontworks-fonts/DotGothic16)",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// 見た目の書体の著作権の行は、同梱のライセンスのファイルの1行目と同じ。
    #[test]
    fn looks_copyright_lines_match_the_license_files() {
        let files = [
            (
                "IBM Plex Sans JP・IBM Plex Mono",
                include_str!("../../../assets/fonts/looks/licenses/ibmplexsansjp-OFL.txt"),
            ),
            (
                "Zen Kaku Gothic New",
                include_str!("../../../assets/fonts/looks/licenses/zenkakugothicnew-OFL.txt"),
            ),
            (
                "Murecho",
                include_str!("../../../assets/fonts/looks/licenses/murecho-OFL.txt"),
            ),
            (
                "DotGothic16",
                include_str!("../../../assets/fonts/looks/licenses/dotgothic16-OFL.txt"),
            ),
        ];
        for (name, text) in files {
            let face = TYPEFACES.iter().find(|face| face.name == name).unwrap();
            assert_eq!(
                face.copyright,
                text.lines().next().unwrap().trim(),
                "{name}"
            );
        }
    }

    #[test]
    fn license_text_is_the_ofl() {
        assert!(LICENSE_TEXT.contains("SIL OPEN FONT LICENSE Version 1.1"));
    }
}
