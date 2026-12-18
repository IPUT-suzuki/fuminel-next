//! 文字列との読み書き。ファイルを選ぶ・保存することは、ここでは扱わない。
//!
//! 書き出しは節（章・話・場面）の木を読む順に1つの文字列にし、読み込みは文字列を段落の一覧にする。
//! ルビと傍点の書き方は [`model::Style`]。

use std::time::Duration;

use model::{Content, Kind, NodeId, Op, Order, Place, State, Style, clean, parse, write};

use crate::{
    Storage, WriteError,
    tree::{check_parent, push, siblings},
    work::{Work, body},
};

/// 場面と場面の境目の書き方。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SceneBreak {
    /// 空行1つ
    #[default]
    BlankLine,
    /// 「＊」だけの行を、空行ではさむ
    Mark,
}

/// 「＊」だけの行。場面の境目に使う。
const MARK: &str = "＊";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportOptions {
    pub style: Style,
    /// 作品・章・話の題名を出すか
    pub titles: bool,
    pub scene_break: SceneBreak,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exported {
    pub text: String,
    /// 書き方に書けなくて、落とした飾りの数。0でなければ、利用者に知らせる
    pub dropped: usize,
}

/// 節の下を、読む順に1つの文字列にする。`root` が `None` なら作品全体で、作品の題名から始める。
///
/// 並びは、作品の題名、章の題名、話の題名、本文。題名は前後に空行を1つ置き、空の題名は行ごと出さない。
/// 段落は1行に1つ、行の終わりは LF、最後に改行を1つ。ゴミ箱の節とプラグインの項目は出さない。
/// 本文が続く節の間には、場面の境目を置く。ぶつかって選ぶのを待つ版は出さない。
pub fn export(state: &State, root: Option<NodeId>, options: &ExportOptions) -> Exported {
    let mut out = Out::new(state, *options);
    match root {
        None => {
            out.title(&state.work.title);
            out.children(None);
        }
        Some(node) => out.node(node),
    }
    out.finish()
}

/// 「今の話」の節。`scene` から上へたどって、最初の話。話の外の場面は、その場面そのもの。
pub fn episode_of(state: &State, scene: NodeId) -> NodeId {
    let mut at = Some(scene);
    // 壊れた記録で親が輪になっていても止まるよう、たどる段の数に上限を置く
    for _ in 0..=state.nodes.len() {
        let Some(node) = at.and_then(|id| state.nodes.get(&id).map(|node| (id, node))) else {
            break;
        };
        if node.1.kind == Kind::Episode {
            return node.0;
        }
        at = node.1.parent;
    }
    scene
}

/// ファイル名の最大の字数（拡張子を除く）。
const FILE_NAME_CHARS: usize = 60;

/// 書き出すテキストファイルの名前。作品の題名に、話を書き出すときは話の題名を続ける。
///
/// ファイル名に使えない字（`\ / : * ? " < > |` と制御文字）は `＿` に替え、前後の空白と、前の「.」を除く。
/// 題名が空なら「無題」。
pub fn file_name(work_title: &str, episode_title: Option<&str>) -> String {
    let mut parts = vec![work_title];
    parts.extend(episode_title);
    let joined = parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let cleaned: String = joined
        .chars()
        .map(|ch| {
            if ch.is_control() || "\\/:*?\"<>|".contains(ch) {
                '＿'
            } else {
                ch
            }
        })
        .take(FILE_NAME_CHARS)
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let stem = if cleaned.is_empty() {
        "無題"
    } else {
        cleaned
    };
    format!("{stem}.txt")
}

struct Out<'a> {
    state: &'a State,
    options: ExportOptions,
    lines: Vec<String>,
    /// 次の行の前に、空行を1つ置く
    gap: bool,
    /// 直前に出したのが本文
    after_body: bool,
    dropped: usize,
}

impl<'a> Out<'a> {
    fn new(state: &'a State, options: ExportOptions) -> Self {
        Self {
            state,
            options,
            lines: Vec::new(),
            gap: false,
            after_body: false,
            dropped: 0,
        }
    }

    fn finish(self) -> Exported {
        let mut text = self.lines.join("\n");
        if !self.lines.is_empty() {
            text.push('\n');
        }
        Exported {
            text,
            dropped: self.dropped,
        }
    }

    /// 空行を1つにそろえる。先頭と、もう空行のあとには足さない。
    fn blank(&mut self) {
        if self.lines.last().is_some_and(|last| !last.is_empty()) {
            self.lines.push(String::new());
        }
    }

    fn line(&mut self, line: String) {
        if std::mem::take(&mut self.gap) {
            self.blank();
        }
        self.lines.push(line);
    }

    fn title(&mut self, title: &str) {
        if !self.options.titles || title.is_empty() {
            return;
        }
        // 題の中の改行は、行を分けてしまうので空白にする
        let one: String = title
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect();
        let written = write(&Content::plain(one), self.options.style);
        self.blank();
        self.gap = false;
        self.line(written.line);
        self.gap = true;
        self.after_body = false;
    }

    fn children(&mut self, parent: Option<NodeId>) {
        let mut nodes: Vec<_> = (self.state.nodes.iter())
            .filter(|(_, node)| node.parent == parent && node.trashed.is_none())
            .filter(|(_, node)| !matches!(node.kind, Kind::Item(_)))
            .map(|(id, node)| (&node.order, *id))
            .collect();
        nodes.sort();
        for (_, id) in nodes {
            self.node(id);
        }
    }

    fn node(&mut self, id: NodeId) {
        let Some(node) = self.state.nodes.get(&id) else {
            return;
        };
        if node.trashed.is_some() || matches!(node.kind, Kind::Item(_)) {
            return;
        }
        self.title(&node.title);
        self.body(id);
        self.children(Some(id));
    }

    fn body(&mut self, id: NodeId) {
        let state = self.state;
        let paragraphs = state.body(body(id));
        let contents: Vec<_> = (paragraphs.iter())
            .filter_map(|paragraph| paragraph.main.as_ref())
            .map(|variant| &variant.content)
            .collect();
        if contents.is_empty() {
            return;
        }
        if self.after_body {
            self.blank();
            if self.options.scene_break == SceneBreak::Mark {
                self.lines.push(MARK.to_owned());
                self.gap = true;
            }
        }
        for content in contents {
            let written = write(content, self.options.style);
            self.dropped += written.dropped;
            self.line(written.line);
        }
        self.after_body = true;
    }
}

/// 文字列を、段落の一覧にして場面ごとに分ける。
///
/// 行の分け方は CRLF・CR・LF のどれでもよく、最後の改行は段落にしない。空行は空の段落として残す。
/// 使えない制御文字は、貼り付けと同じ決まりで除く（[`model::clean`]）。
/// `split_scenes` が真なら、「＊」だけの行で場面を分ける。その前後の空行1つずつは、境目の一部として除く。
/// 段落が1つもない場面は作らない。分けないときは、場面は1つ。
pub fn import(source: &str, split_scenes: bool) -> Vec<Vec<Content>> {
    let cleaned = clean(source);
    let mut lines: Vec<&str> = cleaned.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    if !split_scenes {
        return vec![paragraphs(&lines)];
    }
    let mut scenes = Vec::new();
    let mut start = 0;
    for (index, line) in lines.iter().enumerate() {
        if line.trim() != MARK {
            continue;
        }
        let end = if index > start && lines[index - 1].is_empty() {
            index - 1
        } else {
            index
        };
        scenes.push(&lines[start..end]);
        start = index + 1;
        if lines.get(start).is_some_and(|next| next.is_empty()) {
            start += 1;
        }
    }
    scenes.push(&lines[start.min(lines.len())..]);
    let mut scenes: Vec<_> = (scenes.iter())
        .filter(|lines| !lines.is_empty())
        .map(|lines| paragraphs(lines))
        .collect();
    if scenes.is_empty() {
        scenes.push(Vec::new());
    }
    scenes
}

fn paragraphs(lines: &[&str]) -> Vec<Content> {
    // `parse` は空の行を段落にしないので、1行ずつ読む
    lines
        .iter()
        .map(|line| parse(line).pop().unwrap_or_default())
        .collect()
}

impl<S: Storage> Work<S> {
    /// 読み込んだ場面を、話として `parent`（章。`None` なら一番上）の最後に足す。話の節を返す。
    ///
    /// 話の下に場面を1つずつ作る。`scenes` が空なら、空の場面を1つ作る。置けない所は
    /// [`WriteError::Misplaced`]、親がゴミ箱にあれば [`WriteError::Trashed`] で、何も足さない。
    pub fn add_episode(
        &mut self,
        parent: Option<NodeId>,
        title: &str,
        mut scenes: Vec<Vec<Content>>,
        now: Duration,
    ) -> Result<NodeId, WriteError> {
        if scenes.is_empty() {
            scenes.push(Vec::new());
        }
        self.write_with(now, |replica| {
            check_parent(replica.view(), &Kind::Episode, parent)?;
            let device = replica.device();
            let siblings = siblings(replica.view(), parent, None);
            let order = Order::between(siblings.last().map(|(order, _)| *order), None, device);
            let episode = NodeId(push(
                replica,
                Op::CreateNode {
                    kind: Kind::Episode,
                    place: Place { parent, order },
                    title: title.to_owned(),
                },
            )?);
            let mut before: Option<Order> = None;
            for scene in scenes {
                let order = Order::between(before.as_ref(), None, device);
                before = Some(order.clone());
                let create = Op::CreateNode {
                    kind: Kind::Scene,
                    place: Place {
                        parent: Some(episode),
                        order,
                    },
                    title: String::new(),
                };
                let home = body(NodeId(push(replica, create)?));
                for content in scene {
                    sync::append_paragraph(replica, home, content).map_err(WriteError::Edit)?;
                }
            }
            Ok(episode)
        })
    }
}
