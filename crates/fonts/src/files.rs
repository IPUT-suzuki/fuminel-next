use ttf_parser::Face;

use crate::FAMILY;

/// 後から読むファイルの数。
pub const PARTS: usize = 41;

const FILES: &str = include_str!("../../../assets/fonts/noto-serif-jp/split/files.txt");
/// 字形番号ごとに1バイト。部品の番号（0〜40）か、255（核）、254（組版で出てこない字形）
const OWNER: &[u8] = include_bytes!("../../../assets/fonts/noto-serif-jp/split/owner.bin");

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
    for char in text.chars() {
        let (word, bit) = (char as usize / 64, 1 << (char as usize % 64));
        if seen[word] & bit != 0 {
            continue;
        }
        seen[word] |= bit;
        if let Some(glyph) = core.glyph_index(char)
            && let Owner::Part(part) = owner(glyph.0.into())
        {
            needed[part] = true;
        }
    }
    (0..PARTS).filter(|part| needed[*part]).collect()
}
