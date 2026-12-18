//! テキストを、話・場面・段落に分ける処理（読み込み）。
//!
//! 大きなテキストでも画面を固めないよう、[`Importer`] は少しずつ進める。呼ぶ側が [`Importer::step`] を
//! 呼ぶ間に画面へ返せば、途中でやめられる（やめたら捨てるだけで、何も作らない）。
//! まとめて読むだけなら [`import`]。ルビと傍点の書き方は [`model::Style`]。

use model::{Content, clean, parse};

use crate::text::MARK;

/// 分け方の選び方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportOptions {
    /// 「＊」だけの行で場面を分ける
    pub split_scenes: bool,
    /// 「第1話」「第二章」のような見出しの行で話を分ける
    pub split_episodes: bool,
}

/// 読み込んだ1つの話。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Episode {
    /// 見出しの行から取った題名。無ければ空
    pub title: String,
    /// 場面ごとの段落。場面は1つ以上
    pub scenes: Vec<Vec<Content>>,
    /// 本文の字数（ルビの読みは数えない）
    pub chars: usize,
}

/// 1行の字数の数え方は、本棚の字数と同じ（段落の文字）。
fn chars_of(content: &Content) -> usize {
    content.text.chars().count()
}

/// 数を書く字。
const NUMBERS: &str = "0123456789０１２３４５６７８９〇零一二三四五六七八九十百千壱弐参";

/// 見出しの行なら、題名（前後の空白を除き、ルビの書き方を外した文字）を返す。
///
/// 「第」＋数＋「話」「回」「章」で始まり、そのあとが行の終わりか、空白・「：」「・」「－」などで
/// 区切られているもの。「第一話は面白かった。」のような本文は見出しにしない。長い行も見出しにしない。
fn heading(line: &str) -> Option<String> {
    let line = line.trim();
    if line.chars().count() > 40 {
        return None;
    }
    let rest = line.strip_prefix('第')?;
    let rest = rest.trim_start_matches(|ch: char| NUMBERS.contains(ch));
    if rest.len() == line.len() - '第'.len_utf8() {
        return None;
    }
    let mut after = rest.chars();
    after.next().filter(|unit| "話回章".contains(*unit))?;
    let tail = after.as_str();
    let ends = tail.is_empty()
        || tail.starts_with(|ch: char| ch.is_whitespace() || "：:・－-―「『【（(".contains(ch));
    ends.then(|| parse(line).pop().unwrap_or_default().text)
}

/// 読み込むファイルの名前から、作品の題名を作る。拡張子と前後の空白を除く。名前が無ければ空。
pub fn title_of_file(name: &str) -> String {
    let stem = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    };
    stem.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// 少しずつ進める読み込み。
pub struct Importer {
    /// まだ整えていない文字列。最初の [`Self::step`] で整える
    source: Option<String>,
    text: String,
    at: usize,
    options: ImportOptions,
    done: bool,
    episodes: Vec<Episode>,
    title: Option<String>,
    scenes: Vec<Vec<Content>>,
    scene: Vec<Content>,
    chars: usize,
    /// いまの場面の最後の行が空
    last_blank: bool,
    /// 次の行が空なら、境目の一部として読み飛ばす
    skip_blank: bool,
}

impl Importer {
    pub fn new(source: String, options: ImportOptions) -> Self {
        Self {
            source: Some(source),
            text: String::new(),
            at: 0,
            options,
            done: false,
            episodes: Vec::new(),
            title: None,
            scenes: Vec::new(),
            scene: Vec::new(),
            chars: 0,
            last_blank: false,
            skip_blank: false,
        }
    }

    /// 読み終えたか。
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// 進み具合。（読んだバイト数, 全部のバイト数）。最初の [`Self::step`] の前は `(0, 0)`。
    pub fn progress(&self) -> (usize, usize) {
        (self.at, self.text.len())
    }

    /// およそ `budget` バイトぶんの行を読む。読み終えたら真。
    pub fn step(&mut self, budget: usize) -> bool {
        if let Some(source) = self.source.take() {
            // 使えない制御文字を除き、改行をそろえる。ここだけは、全体を1度に通す
            self.text = clean(&source);
        }
        let end = self.at.saturating_add(budget.max(1));
        while !self.done && self.at < end {
            let rest = &self.text[self.at..];
            let (line, next) = match rest.find('\n') {
                Some(index) => (&rest[..index], self.at + index + 1),
                // 最後の改行のあとは、行にしない
                None if rest.is_empty() => {
                    self.finish();
                    break;
                }
                None => (rest, self.text.len()),
            };
            // 行の持ち主（`self.text`）を借りたまま、自分を書き換えるので、先に取り出す
            let line = line.to_owned();
            self.at = next;
            self.line(&line);
            if self.at >= self.text.len() {
                self.finish();
            }
        }
        self.done
    }

    /// 読んだ結果。読み終える前に呼ぶと、そこまでの結果。
    pub fn episodes(&self) -> &[Episode] {
        &self.episodes
    }

    /// 読み終えたあとの結果を取り出す。
    pub fn into_episodes(self) -> Vec<Episode> {
        self.episodes
    }

    fn line(&mut self, line: &str) {
        if let Some(title) = self.options.split_episodes.then(|| heading(line)).flatten() {
            // 見出しの前の空行は、境目の一部
            if self.last_blank {
                self.scene.pop();
            }
            self.close_episode();
            self.title = Some(title);
            self.skip_blank = true;
            return;
        }
        if self.options.split_scenes && line.trim() == MARK {
            if self.last_blank {
                self.scene.pop();
            }
            self.close_scene();
            self.skip_blank = true;
            return;
        }
        if std::mem::take(&mut self.skip_blank) && line.is_empty() {
            return;
        }
        let content = parse(line).pop().unwrap_or_default();
        self.chars += chars_of(&content);
        self.scene.push(content);
        self.last_blank = line.is_empty();
    }

    fn close_scene(&mut self) {
        if !self.scene.is_empty() {
            self.scenes.push(std::mem::take(&mut self.scene));
        }
        self.last_blank = false;
    }

    fn close_episode(&mut self) {
        self.close_scene();
        let title = self.title.take().unwrap_or_default();
        let scenes = std::mem::take(&mut self.scenes);
        let chars = std::mem::take(&mut self.chars);
        // 見出しより前に何も無ければ、その話は作らない
        if scenes.is_empty() && title.is_empty() {
            return;
        }
        self.episodes.push(Episode {
            title,
            scenes,
            chars,
        });
    }

    fn finish(&mut self) {
        if self.done {
            return;
        }
        self.close_episode();
        if self.episodes.is_empty() {
            self.episodes.push(Episode::default());
        }
        for episode in &mut self.episodes {
            if episode.scenes.is_empty() {
                episode.scenes.push(Vec::new());
            }
        }
        self.done = true;
    }
}

/// 文字列を、段落の一覧にして場面ごとに分ける（話は分けない）。
///
/// 行の分け方は CRLF・CR・LF のどれでもよく、最後の改行は段落にしない。空行は空の段落として残す。
/// 使えない制御文字は、貼り付けと同じ決まりで除く（[`model::clean`]）。
/// `split_scenes` が真なら、「＊」だけの行で場面を分ける。その前後の空行1つずつは、境目の一部として除く。
/// 段落が1つもない場面は作らない。分けないときは、場面は1つ。
pub fn import(source: &str, split_scenes: bool) -> Vec<Vec<Content>> {
    let options = ImportOptions {
        split_scenes,
        split_episodes: false,
    };
    let mut importer = Importer::new(source.to_owned(), options);
    while !importer.step(usize::MAX / 2) {}
    importer
        .into_episodes()
        .pop()
        .map_or_else(|| vec![Vec::new()], |episode| episode.scenes)
}

#[cfg(test)]
mod tests {
    use super::title_of_file;

    #[test]
    fn the_extension_is_not_part_of_the_title() {
        assert_eq!(title_of_file("吾輩は猫である.txt"), "吾輩は猫である");
        assert_eq!(title_of_file("第1稿.v2.txt"), "第1稿.v2");
        assert_eq!(title_of_file(".txt"), ".txt");
        assert_eq!(title_of_file("  題 \n.txt"), "題");
        assert_eq!(title_of_file(""), "");
    }
}
