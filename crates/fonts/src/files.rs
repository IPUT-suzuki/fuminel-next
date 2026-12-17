use ttf_parser::{Face, GlyphId};

use crate::FAMILY;

/// 後から読むファイルの数。
pub const PARTS: usize = 43;

const FILES: &str = include_str!("../../../assets/fonts/noto-serif-jp/split/files.txt");
/// 字形番号ごとに1バイト。部品の番号（0〜42）か、255（核）、254（組版で出てこない字形）
const OWNER: &[u8] = include_bytes!("../../../assets/fonts/noto-serif-jp/split/owner.bin");

/// 見た目の書体の表。「見た目の名前 役割 ファイル名」の行（`tools/fonts/looks.py` が書く）。
const LOOKS: &str = include_str!("../../../assets/fonts/looks/files.txt");

/// 見た目の書体のファイルの名前。`kind` は見た目の名前（`machine` など）、`role` は `ui`・`title`・`mono`。
/// 余白（`margin`）は、画面に同梱した書体を使うので無い。
pub fn look_file(kind: &str, role: &str) -> Option<&'static str> {
    LOOKS.lines().find_map(|line| {
        let mut parts = line.split(' ');
        let found = (parts.next()? == kind && parts.next()? == role).then(|| parts.next());
        found.flatten()
    })
}

/// 見た目の書体のファイルの名前の全部。
pub fn look_files() -> impl Iterator<Item = &'static str> {
    LOOKS.lines().filter_map(|line| line.split(' ').nth(2))
}

/// 字形の輪郭を持つファイル。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Core,
    Part(usize),
    /// 組版で出てこない字形。どのファイルにも無い
    Nobody,
}

pub fn owner(glyph: u32) -> Owner {
    match OWNER.get(glyph as usize) {
        Some(255) => Owner::Core,
        Some(part) if usize::from(*part) < PARTS => Owner::Part(usize::from(*part)),
        _ => Owner::Nobody,
    }
}

/// ファイルの名前。中身の SHA-256 が入っていて、中身が変わると名前も変わる。
pub fn core_file() -> &'static str {
    FILES.lines().next().expect("核は1行目にある")
}

pub fn part_files() -> impl Iterator<Item = &'static str> {
    FILES.lines().skip(1)
}

/// 部品の書体名。gpui は書体名でフォントを区別する。
pub fn family(part: usize) -> String {
    format!("{FAMILY} Part {part:02}")
}

/// 文章を描くのに要る部品。
pub fn parts_for(text: &str, core: &Face) -> Vec<usize> {
    // 同じ字を何度も引かない。20万字でも、違う字は数千しかない
    let mut seen = vec![0u64; (char::MAX as usize + 1).div_ceil(64)];
    let mut needed = [false; PARTS];
    let mut need = |glyph: Option<GlyphId>| {
        if let Some(Owner::Part(part)) = glyph.map(|glyph| owner(glyph.0.into())) {
            needed[part] = true;
        }
    };
    let mut before = None;
    for char in text.chars() {
        let base = before.replace(char);
        // 異体字の指定は、直前の字と組で字形を選ぶ
        if matches!(char, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}') {
            need(base.and_then(|base| core.glyph_variation_index(base, char)));
            continue;
        }
        let (word, bit) = (char as usize / 64, 1 << (char as usize % 64));
        if seen[word] & bit != 0 {
            continue;
        }
        seen[word] |= bit;
        need(core.glyph_index(char));
    }
    (0..PARTS).filter(|part| needed[*part]).collect()
}
