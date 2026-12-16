//! 画面の文言の字が、同梱のフォントに入っているか。

use std::{collections::BTreeSet, fs, path::Path};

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

#[test]
fn the_bundled_font_has_every_character_on_screen() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut used = BTreeSet::new();
    for name in ["ui", "editor-view", "web"] {
        characters(&crates.join(name).join("src"), &mut used);
    }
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
