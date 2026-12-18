//! 画面の文言の字が、同梱のフォントに入っているか。

use std::{collections::BTreeSet, fs, path::Path};

/// 見た目の書体の表（`tools/fonts/looks.py` が書く）。「見た目の名前 役割 ファイル名」。
fn look_files() -> Vec<(String, String, std::path::PathBuf)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/looks");
    let table = fs::read_to_string(folder.join("files.txt")).expect("書体の表を読める");
    table
        .lines()
        .map(|line| {
            let mut parts = line.split(' ');
            let (kind, role, file) = (parts.next(), parts.next(), parts.next());
            (
                kind.expect("見た目").to_owned(),
                role.expect("役割").to_owned(),
                folder.join(file.expect("ファイル名")),
            )
        })
        .collect()
}

/// `tools/fonts/ui.py` と同じ集め方。ソースからコメントと、
/// ファイルの終わりに置く試験を除いた、ASCII でない字。
fn characters(folder: &Path, found: &mut BTreeSet<char>) {
    for entry in fs::read_dir(folder).expect("ソースのフォルダを読める") {
        let path = entry.expect("項目を読める").path();
        if path.is_dir() {
            characters(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let source = fs::read_to_string(&path).expect("ソースを読める");
            let shown = source
                .split("#[cfg(test)]\nmod ")
                .next()
                .unwrap_or_default();
            let code = shown.lines().filter_map(|line| line.split("//").next());
            found.extend(code.flat_map(str::chars).filter(|char| !char.is_ascii()));
        }
    }
}

/// 画面に出す文言を持つ、ほかの crate のファイル（目次の行の名前）。`tools/fonts/ui.py` の `EXTRA` と同じ。
fn extra(crates: &Path, found: &mut BTreeSet<char>) {
    let source = fs::read_to_string(crates.join("app/src/toc.rs")).expect("ソースを読める");
    let shown = source
        .split("#[cfg(test)]\nmod ")
        .next()
        .unwrap_or_default();
    let code = shown.lines().filter_map(|line| line.split("//").next());
    found.extend(code.flat_map(str::chars).filter(|char| !char.is_ascii()));
}

#[test]
fn the_bundled_font_has_every_character_on_screen() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut used = BTreeSet::new();
    for name in ["ui", "editor-view", "web"] {
        characters(&crates.join(name).join("src"), &mut used);
    }
    extra(&crates, &mut used);
    assert!(used.contains(&'元'), "文言を集められていない");
    for font in ui::fonts() {
        let face = ttf_parser::Face::parse(&font, 0).expect("フォントを読める");
        let missing: String = used
            .iter()
            .filter(|char| face.glyph_index(**char).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "「{missing}」が無い。tools/fonts/ui.py でフォントを作り直す"
        );
    }
}

#[test]
fn every_look_font_has_every_character_on_screen() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut used = BTreeSet::new();
    for name in ["ui", "editor-view", "web"] {
        characters(&crates.join(name).join("src"), &mut used);
    }
    extra(&crates, &mut used);
    let files = look_files();
    for kind in ["machine", "morph", "cursor", "dot"] {
        for role in ["ui", "title"] {
            let found = files
                .iter()
                .find(|(own, what, _)| own == kind && what == role)
                .unwrap_or_else(|| panic!("{kind} の {role} の書体が無い"));
            let data = fs::read(&found.2).expect("書体を読める");
            let face = ttf_parser::Face::parse(&data, 0).expect("フォントを読める");
            let missing: String = used
                .iter()
                .filter(|char| face.glyph_index(**char).is_none())
                .collect();
            assert!(
                missing.is_empty(),
                "{kind} の {role} に「{missing}」が無い。tools/fonts/looks.py で作り直す"
            );
        }
    }
}

#[test]
fn a_title_font_has_the_kana_and_the_common_kanji() {
    let files = look_files();
    // かな、約物、英数、よく使う漢字。ここに無い字は、ほかの書体で出る。JIS 第2水準までの全部は、書体によって持たない
    let sample = "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをんがぎぐげござじずぜぞだぢづでどばびぶべぼぱぴぷぺぽアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲンガギグゲゴザジズゼゾダヂヅデドバビブベボパピプペポー、。「」『』（）…・〜！？ABCXYZabcxyz0123456789愛海空風花月日本語文字作品題名小説物語時間言葉人生世界心夢道光影雨雪春夏秋冬朝夜";
    for kind in ["machine", "morph", "cursor", "dot"] {
        let file = files
            .iter()
            .find(|(own, what, _)| own == kind && what == "title")
            .expect("題名の書体がある");
        let data = fs::read(&file.2).expect("書体を読める");
        let face = ttf_parser::Face::parse(&data, 0).expect("フォントを読める");
        let missing: String = sample
            .chars()
            .filter(|char| face.glyph_index(*char).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "{kind} の題名の書体に「{missing}」が無い"
        );
    }
}
