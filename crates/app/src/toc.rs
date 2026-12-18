//! 目次の行の作り方と、作品を開くときの場面の決め方。
//!
//! どれも [`State`] と [`TreeRow`] を読むだけの計算で、画面は出来た行を描くだけにする。

use std::time::Duration;

use model::{Edit, Home, Kind, NodeId, OpId, ParaId, Part, Pos, State};

use crate::{Counts, Storage, TreeRow, Work, WriteError, tree_rows};

/// 目次の1行。上から読む順に並ぶ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TocLine {
    /// 章の見出し。押せない
    Chapter {
        node: NodeId,
        title: String,
        locked: bool,
    },
    /// 章のあとに、章に入っていない話や場面が続くときの見出し
    Outside,
    /// 場面が2つ以上か、題名のある場面を持つ話の見出し。`first` は最初の場面で、無ければ押しても移らない
    Episode {
        node: NodeId,
        first: Option<NodeId>,
        title: String,
        locked: bool,
    },
    /// 場面の行。場面が1つで題名も無い話は、話を `node`、その場面を `scene` にした1行だけを出す
    Scene {
        node: NodeId,
        scene: NodeId,
        title: String,
        /// 話の中で何番目か（1から）。話に入っていない場面は `None`
        ordinal: Option<usize>,
        /// 話の下にあるので字下げする
        indent: bool,
        characters: usize,
        locked: bool,
    },
}

impl TocLine {
    /// 押すと移る場面。章と、場面が無い話は `None`。
    pub fn target(&self) -> Option<NodeId> {
        match self {
            Self::Scene { scene, .. } => Some(*scene),
            Self::Episode { first, .. } => *first,
            Self::Chapter { .. } | Self::Outside => None,
        }
    }

    /// 題名を変える相手の節と、今の題名（空なら空）。「章に入っていない話」の見出しは変えられない。
    pub fn rename_target(&self) -> Option<(NodeId, &str)> {
        match self {
            Self::Chapter { node, title, .. }
            | Self::Episode { node, title, .. }
            | Self::Scene { node, title, .. } => Some((*node, title)),
            Self::Outside => None,
        }
    }

    /// 行に出す名前。名前が空のときは「無題の章」「無題の話」、話の中の番号のある場面は「場面 2」、
    /// 番号の無い場面は「無題の場面」。
    pub fn label(&self) -> String {
        let named = |title: &str, empty: &str| {
            if title.is_empty() {
                empty.to_owned()
            } else {
                title.to_owned()
            }
        };
        match self {
            Self::Chapter { title, .. } => named(title, "無題の章"),
            Self::Outside => "章に入っていない話".to_owned(),
            Self::Episode { title, .. } => named(title, "無題の話"),
            Self::Scene {
                node,
                scene,
                title,
                ordinal,
                ..
            } => match ordinal {
                Some(number) => named(title, &format!("場面 {number}")),
                // 話の1行（場面が1つで題名も無い話）
                None if node != scene => named(title, "無題の話"),
                None => named(title, "無題の場面"),
            },
        }
    }

    /// ロックしているか。話・章は、下の場面の全部がロックしているとき（ゴミ箱の場面も数える）。
    pub fn locked(&self) -> bool {
        match self {
            Self::Chapter { locked, .. }
            | Self::Episode { locked, .. }
            | Self::Scene { locked, .. } => *locked,
            Self::Outside => false,
        }
    }

    /// 場面の行の字数。ほかは `None`。
    pub fn characters(&self) -> Option<usize> {
        match self {
            Self::Scene { characters, .. } => Some(*characters),
            _ => None,
        }
    }
}

/// 目次の行を作る。`rows` は [`tree_rows`] の結果。
pub fn toc_lines(rows: &[TreeRow], counts: &Counts) -> Vec<TocLine> {
    let mut lines = Vec::with_capacity(rows.len() + 1);
    let mut seen_chapter = false;
    let mut outside_shown = false;
    // いま読んでいる話の深さと、その中の場面の数
    let mut episode: Option<(usize, usize)> = None;
    let mut at = 0;
    while at < rows.len() {
        let row = &rows[at];
        at += 1;
        if episode.is_some_and(|(depth, _)| row.depth <= depth) {
            episode = None;
        }
        if row.depth == 0 {
            if row.kind == Kind::Chapter {
                seen_chapter = true;
                outside_shown = false;
            } else if seen_chapter && !outside_shown {
                outside_shown = true;
                lines.push(TocLine::Outside);
            }
        }
        match row.kind {
            Kind::Chapter => lines.push(TocLine::Chapter {
                node: row.node,
                title: row.title.clone(),
                locked: row.locked,
            }),
            Kind::Episode if row.bare => {
                // 下の場面は出さず、話の1行にする
                let scene = rows[at].node;
                at += 1;
                lines.push(TocLine::Scene {
                    node: row.node,
                    scene,
                    title: row.title.clone(),
                    ordinal: None,
                    indent: false,
                    characters: counts.characters(scene),
                    locked: row.locked,
                });
            }
            Kind::Episode => {
                let first = rows.get(at).filter(|next| next.depth == row.depth + 1);
                lines.push(TocLine::Episode {
                    node: row.node,
                    first: first.map(|next| next.node),
                    title: row.title.clone(),
                    locked: row.locked,
                });
                episode = Some((row.depth, 0));
            }
            Kind::Scene => {
                let ordinal = episode
                    .as_mut()
                    .filter(|(depth, _)| row.depth == *depth + 1)
                    .map(|(_, count)| {
                        *count += 1;
                        *count
                    });
                lines.push(TocLine::Scene {
                    node: row.node,
                    scene: row.node,
                    title: row.title.clone(),
                    ordinal,
                    indent: ordinal.is_some(),
                    characters: counts.characters(row.node),
                    locked: row.locked,
                });
            }
            Kind::Item(_) => {}
        }
    }
    lines
}

/// 作品でいちばん長い場面の字数。機材の目盛りの基準。
pub fn longest(lines: &[TocLine]) -> usize {
    lines
        .iter()
        .filter_map(TocLine::characters)
        .max()
        .unwrap_or(0)
}

/// 機材の目盛り。`0.15 + 0.85 × 字数 ÷ いちばん長い場面の字数`。全部0字なら 0.15。
pub fn fill(characters: usize, longest: usize) -> f32 {
    if longest == 0 {
        return 0.15;
    }
    0.15 + 0.85 * (characters.min(longest) as f32 / longest as f32)
}

/// 作品を開くときの場面。`remembered`（この端末で最後に書いた場面）が、場面で、自分も上の節も
/// ゴミ箱に無ければそれ。無ければ、読む順で最初の、ゴミ箱に無い場面。場面が無ければ `None`。
pub fn opening_scene(state: &State, remembered: Option<NodeId>) -> Option<NodeId> {
    let usable = remembered.filter(|node| {
        let found = state.nodes.get(node);
        found.is_some_and(|found| found.kind == Kind::Scene) && !state.is_trashed(*node)
    });
    usable.or_else(|| {
        let rows = tree_rows(state);
        rows.iter()
            .find(|row| row.kind == Kind::Scene)
            .map(|row| row.node)
    })
}

/// 目次の下の「＋話」「＋場面」「＋章」のどれを押したか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Add {
    Episode,
    Scene,
    Chapter,
}

/// [`insert_place`] の結果。作る節の種類と、置く所。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Insert {
    /// 作る節。今の場面が無いときの「＋場面」は話になる
    pub kind: Kind,
    pub parent: Option<NodeId>,
    /// 同じ親の下で、すぐ前に置く節。無ければ先頭
    pub after: Option<NodeId>,
}

/// 足す節を置く所を決める。`current` は今の場面。無いか、ゴミ箱にあるときは、いちばん上の最後に作る
/// （章は、どの場合も、いちばん上）。すぐ前の節は、ゴミ箱に無い節から選ぶ。
pub fn insert_place(state: &State, current: Option<NodeId>, add: Add) -> Insert {
    let last_top = || {
        tree_rows(state)
            .iter()
            .rfind(|row| row.depth == 0)
            .map(|row| row.node)
    };
    let scene = current.filter(|node| state.nodes.contains_key(node) && !state.is_trashed(*node));
    let Some(scene) = scene else {
        let kind = if add == Add::Chapter {
            Kind::Chapter
        } else {
            Kind::Episode
        };
        return Insert {
            kind,
            parent: None,
            after: last_top(),
        };
    };
    let parent = state.nodes[&scene].parent;
    let parent_episode = parent.filter(|up| state.nodes[up].kind == Kind::Episode);
    match add {
        Add::Scene => Insert {
            kind: Kind::Scene,
            parent: parent_episode.or(parent),
            after: Some(scene),
        },
        Add::Episode => match parent_episode {
            Some(episode) => Insert {
                kind: Kind::Episode,
                parent: state.nodes[&episode].parent,
                after: Some(episode),
            },
            None => Insert {
                kind: Kind::Episode,
                parent,
                after: Some(scene),
            },
        },
        Add::Chapter => {
            let mut up = Some(scene);
            let mut chapter = None;
            while let Some(node) = up {
                if state.nodes[&node].kind == Kind::Chapter {
                    chapter = Some(node);
                    break;
                }
                up = state.nodes[&node].parent;
            }
            Insert {
                kind: Kind::Chapter,
                parent: None,
                after: chapter.or_else(last_top),
            }
        }
    }
}

/// 試験と写真のために作る木の1節。`kind` は章・話・場面。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeSeed {
    pub kind: Kind,
    pub title: String,
    /// 本文の字数。話に場面が無いときは、一緒に作る場面の本文になる
    pub chars: usize,
    pub children: Vec<TreeSeed>,
}

impl<S: Storage> Work<S> {
    /// 作品のいちばん上の最後に、`seeds` の木を足す。試験と写真のための口で、ふつうの操作では使わない。
    ///
    /// 話は、下に場面があればその場面を、無ければ一緒に作った場面を使う（本文は `chars` 字）。
    pub fn seed_tree(&mut self, seeds: &[TreeSeed], now: Duration) -> Result<(), WriteError> {
        let last = tree_rows(self.view().ok_or(WriteError::NotWriting)?)
            .into_iter()
            .rfind(|row| row.depth == 0)
            .map(|row| row.node);
        self.seed_below(None, last, seeds, now).map(drop)
    }

    fn seed_below(
        &mut self,
        parent: Option<NodeId>,
        mut after: Option<NodeId>,
        seeds: &[TreeSeed],
        now: Duration,
    ) -> Result<Option<NodeId>, WriteError> {
        for seed in seeds {
            let made = self.create(seed.kind.clone(), parent, after, &seed.title, now)?;
            after = Some(made.node);
            let Some(scene) = made.scene else {
                self.seed_below(Some(made.node), None, &seed.children, now)?;
                continue;
            };
            let mut scenes = seed
                .children
                .iter()
                .filter(|child| child.kind == Kind::Scene);
            match scenes.next() {
                // 話の下の最初の場面は、話と一緒に作った場面を使う
                Some(first) if seed.kind == Kind::Episode => {
                    self.set_title(scene, &first.title, now)?;
                    self.seed_text(scene, first.chars, now)?;
                    let mut before = scene;
                    for next in scenes {
                        let node = self.create(
                            Kind::Scene,
                            Some(made.node),
                            Some(before),
                            &next.title,
                            now,
                        )?;
                        let node = node.node;
                        self.seed_text(node, next.chars, now)?;
                        before = node;
                    }
                }
                _ => self.seed_text(scene, seed.chars, now)?,
            }
        }
        Ok(after)
    }

    fn seed_text(&mut self, scene: NodeId, chars: usize, now: Duration) -> Result<(), WriteError> {
        if chars == 0 {
            return Ok(());
        }
        let nowhere = Pos {
            para: ParaId(OpId::default()),
            byte: 0,
        };
        let home = Home {
            node: scene,
            part: Part::Body,
        };
        let edit = Edit {
            start: nowhere,
            end: nowhere,
            text: "あ".repeat(chars),
            marks: None,
        };
        self.edit(home, &edit, now).map(drop)
    }
}
