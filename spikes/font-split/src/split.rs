//! `tools/fonts/split.py` が書く `manifest.json` を読み、字形番号から、それを持つファイルを引く。

use serde::Deserialize;

/// 字形の輪郭を持っているファイル。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// 先に読む `core-layout.otf`
    Core,
    /// `part-NN.otf` の NN
    Part(usize),
    /// どの字からも届かない字形。組版は返さない
    None,
}

#[derive(Debug, Deserialize)]
pub struct PartInfo {
    pub file: String,
    pub family: String,
    pub bytes: usize,
    pub brotli: usize,
}

#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub glyph_count: u32,
    pub parts: Vec<PartInfo>,
    /// 字形番号ごとの持ち主。-1 が核、-2 が無し、0 以上が部品の番号
    owner: Vec<i32>,
}

impl Manifest {
    pub fn parse(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    pub fn owner(&self, glyph: u32) -> Owner {
        match self.owner.get(glyph as usize).copied() {
            Some(-1) => Owner::Core,
            Some(part @ 0..) => Owner::Part(part as usize),
            _ => Owner::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_by_glyph() {
        let m =
            Manifest::parse(r#"{"glyph_count":10,"parts":[],"owner":[-1,-1,-1,0,0,-2,1,1,1,1]}"#)
                .unwrap();
        assert_eq!(m.owner(0), Owner::Core);
        assert_eq!(m.owner(2), Owner::Core);
        assert_eq!(m.owner(3), Owner::Part(0));
        assert_eq!(m.owner(5), Owner::None);
        assert_eq!(m.owner(9), Owner::Part(1));
        assert_eq!(m.owner(10), Owner::None);
    }
}
