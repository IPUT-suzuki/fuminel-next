//! 目次の行の作り方と、作品を開くときの場面の決め方。
//!
//! どれも [`State`] と [`TreeRow`] を読むだけの計算で、画面は出来た行を描くだけにする。

use model::{Kind, NodeId, State};

use crate::{Counts, TreeRow, tree_rows};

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
