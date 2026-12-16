//! 20万字の作品に使う文章を、決まった種から作る。何度作っても、どの端末でも同じになる。
//!
//! 本物の小説に近づけるのは、圧縮のしやすさ（deflate で1字あたり約1バイト）と、
//! ひらがな・漢字・句読点の割合（およそ6割・3割・1割）だけである。意味は無い。
//! 実物との比べ方は `tests/work.rs` の `text_is_like_a_novel` にある。

use std::ops::Range;

/// ルビ。本文の中の範囲と読み。
pub type Ruby = (Range<usize>, String);

/// 段落1つ。
pub struct Paragraph {
    pub text: String,
    pub marks: Vec<Ruby>,
}

/// 種から決まる乱数（xorshift64*）。暗号には使わない。
pub struct Seed(u64);

impl Seed {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// `0..n` のどれか。
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 11) % n as u64) as usize
    }

    /// `0..n` のどれか。前のほうが出やすい（よく使う字・語ほど、何度も出る）。
    pub fn skewed(&mut self, n: usize) -> usize {
        let wide = self.below(n) + 1;
        self.below(wide)
    }

    pub fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }
}

const KANJI: &str = "人日大年一出本中子見国上分生行二同\
手自者事思家前後多時間方今何言見心目気高野山川海風雲雨雪花木林森石火水金土空天地星月夜朝昼夕春夏秋冬\
明暗光影色白黒赤青黄緑重軽長短広狭深浅遠近内外右左東西南北古新若老男女父母兄弟姉妹友主客王君臣民\
町村道門窓戸屋庭橋船車馬鳥魚犬猫虫草竹米酒茶飯衣服紙筆書文字語話声音歌楽笑泣怒悲喜恐驚愛恋夢死命体\
頭顔首肩背胸腹足指耳口鼻眼髪力動止立座歩走飛落開閉入送受取持待会別知考感信忘覚教習問答答読聞食飲着脱\
始終初末昔未然当実正真全部半数万千百十計図形線点面角円回転変化代表現在過去将来所場合状況様式的性理由\
意味用途品物質量度速遅強弱旧久早暑寒暖冷熱温涼静騒平和戦争勝負敗対応答決定選択続連絡結果原因期待要求";

const OKURI: &[&str] = &[
    "った",
    "いた",
    "して",
    "している",
    "ていた",
    "である",
    "だった",
    "なかった",
    "ました",
    "れた",
    "った。",
    "く",
    "かった",
    "んだ",
    "える",
    "った",
    "きた",
    "せた",
    "ない",
    "ている",
];

const PARTICLES: &[&str] = &[
    "は", "が", "を", "に", "で", "と", "の", "も", "から", "まで", "へ", "より", "には", "では",
    "とも", "さえ",
];

const WORDS: &[&str] = &[
    "どこか",
    "やがて",
    "そのとき",
    "まるで",
    "いつも",
    "ときどき",
    "ゆっくり",
    "ふと",
    "すこし",
    "もう",
    "まだ",
    "ただ",
    "ずっと",
    "なぜか",
    "いかにも",
    "さっき",
    "それから",
    "しかし",
    "けれども",
    "だから",
    "そして",
    "ところが",
    "あの",
    "その",
    "この",
    "これ",
    "それ",
    "あれ",
    "ここ",
    "そこ",
    "どう",
    "こう",
    "ように",
    "ような",
    "らしい",
    "ばかり",
    "ほど",
    "くらい",
    "だけ",
    "しか",
    "ながら",
    "ので",
    "のに",
];

const KATAKANA: &[&str] = &[
    "ランプ",
    "テーブル",
    "ポケット",
    "ノート",
    "ベンチ",
    "ガラス",
    "ストーブ",
    "カーテン",
    "ボタン",
    "ペン",
];

fn kanji(seed: &mut Seed, pool: &[char]) -> char {
    pool[seed.skewed(pool.len())]
}

fn compound(seed: &mut Seed, pool: &[char]) -> String {
    let len = 1 + seed.below(3);
    (0..len).map(|_| kanji(seed, pool)).collect()
}

fn reading(seed: &mut Seed) -> String {
    const HIRA: &str = "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをん";
    let chars: Vec<char> = HIRA.chars().collect();
    let len = 2 + seed.below(5);
    (0..len).map(|_| chars[seed.below(chars.len())]).collect()
}

/// 文1つ。ルビを付けた所は、`base` からの位置で返す。
fn sentence(seed: &mut Seed, pool: &[char], base: usize, marks: &mut Vec<Ruby>) -> String {
    let mut text = String::new();
    let clauses = 3 + seed.below(5);
    for index in 0..clauses {
        let last = index + 1 == clauses;
        match seed.below(10) {
            0..=4 => {
                let noun = compound(seed, pool);
                if noun.chars().count() >= 2 && seed.chance(12) {
                    let start = base + text.len();
                    marks.push((start..start + noun.len(), reading(seed)));
                }
                text.push_str(&noun);
                if !last {
                    text.push_str(PARTICLES[seed.skewed(PARTICLES.len())]);
                }
            }
            5..=7 => {
                text.push_str(WORDS[seed.below(WORDS.len())]);
                if seed.chance(6) {
                    text.push('、');
                }
            }
            8 => {
                text.push_str(KATAKANA[seed.below(KATAKANA.len())]);
                text.push_str(PARTICLES[seed.skewed(PARTICLES.len())]);
            }
            _ => {
                text.push(kanji(seed, pool));
                text.push_str(OKURI[seed.below(OKURI.len())].trim_end_matches('。'));
            }
        }
        if last {
            let verb = kanji(seed, pool);
            text.push(verb);
            text.push_str(OKURI[seed.below(OKURI.len())].trim_end_matches('。'));
        } else if seed.chance(5) {
            text.push('、');
        }
    }
    text.push('。');
    text
}

/// 段落をちょうど `letters` 字になるまで作る。段落ごとに、1〜3文。
pub fn novel(seed: u64, letters: usize) -> Vec<Paragraph> {
    let mut seed = Seed::new(seed);
    let pool: Vec<char> = KANJI
        .chars()
        .filter(|c| ('一'..='鿿').contains(c))
        .collect();
    let mut left = letters;
    let mut out = Vec::new();
    while left > 0 {
        let mut text = String::new();
        let mut marks = Vec::new();
        let dialogue = seed.chance(5);
        if dialogue {
            text.push('「');
        }
        for _ in 0..1 + seed.below(3) {
            let part = sentence(&mut seed, &pool, text.len(), &mut marks);
            text.push_str(&part);
        }
        if dialogue {
            text.push('」');
        }
        // 残りがちょうどになるよう、最後の段落を切る
        let count = text.chars().count();
        if count > left {
            let end = text
                .char_indices()
                .nth(left)
                .map_or(text.len(), |(at, _)| at);
            text.truncate(end);
            marks.retain(|(range, _)| range.end <= text.len());
        }
        left -= text.chars().count();
        out.push(Paragraph { text, marks });
    }
    out
}
