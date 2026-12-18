//! 目次の行の作り方と、作品を開くときの場面の決め方。
//!
//! どれも [`State`] と [`TreeRow`] を読むだけの計算で、画面は出来た行を描くだけにする。

use std::time::Duration;

use model::{Edit, Home, Kind, NodeId, OpId, ParaId, Part, Pos, State};

use crate::{Counts, Storage, TreeRow, Work, WriteError, tree::siblings, tree_rows};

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

/// 節を動かす先。`Work::move_node(node, parent, after)` にそのまま渡す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dest {
    pub parent: Option<NodeId>,
    /// 同じ親の下で、すぐ前に置く節（ゴミ箱に無い節）。無ければ先頭
    pub after: Option<NodeId>,
}

/// 「別の章へ」「別の話へ」の行き先1つ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// 行に出す名前。章・話の名前（空なら「無題の章」「無題の話」）。いちばん上は「章に入っていない所」
    pub label: String,
    /// 場面の行き先（話）が属する章の名前。章の見出し行に使う。章に入っていない話は、章があるとき
    /// 「章に入っていない話」。章がまったく無いときは `None`
    pub group: Option<String>,
    pub dest: Dest,
}

/// 1つの節で押せる並べ替え。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moves {
    pub up: Option<Dest>,
    pub down: Option<Dest>,
    pub targets: Vec<Target>,
}

fn named(title: &str, empty: &str) -> String {
    if title.is_empty() { empty } else { title }.to_owned()
}

/// `parent` の下の、ゴミ箱に無い最後の子。
fn last_child(state: &State, parent: Option<NodeId>) -> Option<NodeId> {
    live_children(state, parent).last().copied()
}

fn live_children(state: &State, parent: Option<NodeId>) -> Vec<NodeId> {
    siblings(state, parent, None)
        .into_iter()
        .map(|(_, id)| id)
        .filter(|id| state.nodes[id].trashed.is_none())
        .collect()
}

/// 節の「上へ」「下へ」「別の章へ」「別の話へ」の行き先を決める。
///
/// 上へ・下へは、ゴミ箱に無い同じ親の兄弟の中だけで1つ動く。行き先は、話なら章（今の親を除く。
/// 今の親が章なら、章に入っていない所も）、場面なら話（今の親を除く）で、置く所は行き先の最後。
/// 章と、見つからない節の行き先は空。
pub fn moves(state: &State, node: NodeId) -> Moves {
    let mut found = Moves {
        up: None,
        down: None,
        targets: Vec::new(),
    };
    let Some(this) = state.nodes.get(&node) else {
        return found;
    };
    if this.trashed.is_some() || state.is_trashed(node) {
        return found;
    }
    let parent = this.parent;
    let kind = this.kind.clone();
    let brothers = live_children(state, parent);
    if let Some(at) = brothers.iter().position(|id| *id == node) {
        if at > 0 {
            found.up = Some(Dest {
                parent,
                after: at.checked_sub(2).map(|before| brothers[before]),
            });
        }
        if let Some(next) = brothers.get(at + 1) {
            found.down = Some(Dest {
                parent,
                after: Some(*next),
            });
        }
    }
    let rows = tree_rows(state);
    let end_of = |parent: Option<NodeId>| Dest {
        parent,
        after: last_child(state, parent),
    };
    match kind {
        Kind::Episode => {
            for row in rows.iter().filter(|row| row.kind == Kind::Chapter) {
                if Some(row.node) != parent {
                    found.targets.push(Target {
                        label: named(&row.title, "無題の章"),
                        group: None,
                        dest: end_of(Some(row.node)),
                    });
                }
            }
            let in_chapter = parent.is_some_and(|up| state.nodes[&up].kind == Kind::Chapter);
            if in_chapter {
                found.targets.push(Target {
                    label: "章に入っていない所".to_owned(),
                    group: None,
                    dest: end_of(None),
                });
            }
        }
        Kind::Scene => {
            let any_chapter = rows.iter().any(|row| row.kind == Kind::Chapter);
            for row in rows.iter().filter(|row| row.kind == Kind::Episode) {
                if Some(row.node) == parent {
                    continue;
                }
                let up = state.nodes[&row.node].parent;
                let group = match up {
                    Some(chapter) => Some(named(&state.nodes[&chapter].title, "無題の章")),
                    None => any_chapter.then(|| "章に入っていない話".to_owned()),
                };
                found.targets.push(Target {
                    label: named(&row.title, "無題の話"),
                    group,
                    dest: end_of(Some(row.node)),
                });
            }
        }
        _ => {}
    }
    found
}

// --- つかんで動かす（#468） ---

/// 置く所。[`drop_place`] の結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landing {
    /// 動かしたあとの親
    pub parent: Option<NodeId>,
    /// 同じ親の下で、すぐ前に置く節。無ければ先頭
    pub after: Option<NodeId>,
    /// 線を出す行の間。0 はいちばん上、行の数はいちばん下
    pub line: usize,
    /// 線の字下げ。場面の下は 1、そのほかは 0
    pub depth: usize,
    /// 今と同じ所。離しても何もしない（線も出さない）
    pub stays: bool,
}

/// 目次の行を、動かせる節ごとに見た形。
struct Item {
    /// 先頭の行
    start: usize,
    /// 塊の終わりの次の行
    end: usize,
    node: NodeId,
    parent: Option<NodeId>,
    kind: Held,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    Chapter,
    Episode,
    Scene,
}

/// 塊の読み取り。章の見出し・話の見出し・場面の行・場面が1つの話の1行を、1つずつ節にする。
fn items(lines: &[TocLine]) -> Vec<Item> {
    let mut found: Vec<Item> = Vec::new();
    let mut chapter: Option<NodeId> = None;
    let mut episode: Option<NodeId> = None;
    for (at, line) in lines.iter().enumerate() {
        let (node, parent, kind) = match line {
            TocLine::Chapter { node, .. } => {
                chapter = Some(*node);
                episode = None;
                (*node, None, Held::Chapter)
            }
            TocLine::Outside => {
                chapter = None;
                episode = None;
                continue;
            }
            TocLine::Episode { node, .. } => {
                episode = Some(*node);
                (*node, chapter, Held::Episode)
            }
            TocLine::Scene {
                node,
                scene,
                indent,
                ..
            } => {
                if *indent {
                    (*node, episode, Held::Scene)
                } else {
                    episode = None;
                    // 話の1行は、話として動かす
                    let kind = if node == scene {
                        Held::Scene
                    } else {
                        Held::Episode
                    };
                    (*node, chapter, kind)
                }
            }
        };
        found.push(Item {
            start: at,
            end: at + 1,
            node,
            parent,
            kind,
        });
    }
    // 塊の終わり：章は次の章か区切りまで、話の見出しは字下げした場面の続くところまで
    for item in &mut found {
        item.end = match item.kind {
            Held::Chapter => lines[item.start + 1..]
                .iter()
                .position(|line| matches!(line, TocLine::Chapter { .. } | TocLine::Outside))
                .map_or(lines.len(), |at| item.start + 1 + at),
            Held::Episode if matches!(lines[item.start], TocLine::Episode { .. }) => lines
                [item.start + 1..]
                .iter()
                .position(|line| !matches!(line, TocLine::Scene { indent: true, .. }))
                .map_or(lines.len(), |at| item.start + 1 + at),
            _ => item.start + 1,
        };
    }
    found
}

/// 行の間 `gap`（0 はいちばん上、行の数はいちばん下）に、`dragged` を置く所を決める。
///
/// 動かす節とその下の行は自分の塊とし、`gap` が塊の中か、塊のすぐ上・すぐ下なら今と同じ所
/// （[`Landing::stays`]）。それ以外は、`gap` のすぐ上の行から、親とすぐ前の節を決める。置けない所と、
/// 一覧に無い節（ゴミ箱の中）は `None`。結果が今の親と今のすぐ前の兄弟と同じときも `stays`。
pub fn drop_place(lines: &[TocLine], dragged: NodeId, gap: usize) -> Option<Landing> {
    if gap > lines.len() {
        return None;
    }
    let all = items(lines);
    let held = all.iter().find(|item| item.node == dragged)?;
    let depth_of = |kind: Held, indent: bool| usize::from(kind == Held::Scene && indent);
    let indented = matches!(lines[held.start], TocLine::Scene { indent: true, .. });
    let current = {
        let before = all
            .iter()
            .rfind(|item| item.start < held.start && item.parent == held.parent);
        (held.parent, before.map(|item| item.node))
    };
    let land = |parent, after, line, depth| Landing {
        parent,
        after,
        line,
        depth,
        stays: (parent, after) == current,
    };
    if (held.start..=held.end).contains(&gap) {
        return Some(Landing {
            parent: current.0,
            after: current.1,
            line: gap,
            depth: depth_of(held.kind, indented),
            stays: true,
        });
    }
    // すぐ上の行
    let Some(above) = gap.checked_sub(1).map(|at| &lines[at]) else {
        return match held.kind {
            Held::Scene => None,
            Held::Episode | Held::Chapter => Some(land(None, None, 0, 0)),
        };
    };
    let above_at = gap - 1;
    // すぐ上の行を含む節（話の見出し・話の1行・場面・章）
    let containing = |kind: Held| {
        all.iter()
            .rev()
            .find(|item| item.kind == kind && (item.start..item.end).contains(&above_at))
    };
    let top_of = || {
        all.iter()
            .find(|item| item.parent.is_none() && (item.start..item.end).contains(&above_at))
    };
    match held.kind {
        Held::Scene => match above {
            TocLine::Scene {
                node, indent: true, ..
            } => {
                let episode = containing(Held::Scene)?.parent;
                Some(land(episode, Some(*node), gap, 1))
            }
            TocLine::Episode { node, .. } => Some(land(Some(*node), None, gap, 1)),
            TocLine::Scene { node, scene, .. } if node != scene => {
                Some(land(Some(*node), Some(*scene), gap, 1))
            }
            _ => None,
        },
        Held::Episode => match above {
            TocLine::Chapter { node, .. } => Some(land(Some(*node), None, gap, 0)),
            TocLine::Outside => {
                let chapter = lines[..above_at].iter().rev().find_map(|line| match line {
                    TocLine::Chapter { node, .. } => Some(*node),
                    _ => None,
                })?;
                Some(land(None, Some(chapter), gap, 0))
            }
            TocLine::Scene {
                node,
                scene,
                indent: false,
                ..
            } if node == scene => {
                let loose = all.iter().find(|item| item.node == *node)?;
                Some(land(loose.parent, Some(loose.node), gap, 0))
            }
            TocLine::Scene { .. } | TocLine::Episode { .. } => {
                // 話の見出し・話の中の場面・話の1行：その話の塊の下に置く
                let episode = all.iter().rev().find(|item| {
                    item.kind == Held::Episode && (item.start..item.end).contains(&above_at)
                })?;
                Some(land(episode.parent, Some(episode.node), episode.end, 0))
            }
        },
        Held::Chapter => {
            let top = match above {
                TocLine::Outside => all
                    .iter()
                    .rev()
                    .find(|item| item.kind == Held::Chapter && item.end <= above_at)?,
                _ => top_of()?,
            };
            Some(land(None, Some(top.node), top.end, 0))
        }
    }
}

/// つかんだまま、目次の端へ寄せたときの自動の送り（1コマの px）。`pos` は一覧の上端からの距離、
/// `height` は一覧の高さ。上の端は負（上へ）、下の端は正（下へ）。端から 32px 以内で、端に近いほど速く
/// 2〜12px。一覧の外に出たら 0。
pub fn edge_scroll(pos: f32, height: f32) -> f32 {
    const EDGE: f32 = 32.;
    const SLOWEST: f32 = 2.;
    const FASTEST: f32 = 12.;
    if !pos.is_finite() || !height.is_finite() || pos < 0. || pos > height {
        return 0.;
    }
    let speed = |closeness: f32| SLOWEST + (FASTEST - SLOWEST) * closeness.clamp(0., 1.);
    if pos <= EDGE {
        -speed((EDGE - pos) / EDGE)
    } else if pos >= height - EDGE {
        speed((pos - (height - EDGE)) / EDGE)
    } else {
        0.
    }
}

/// 上の帯に出す、今の場面の名前（#468）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    /// 帯の名前。目次の行の名前と同じ決まり
    pub name: String,
    /// 名前の前に薄く添える話の名前。パソコンで、場面が2つ以上の話の中にいるときだけ
    pub lead: Option<String>,
    /// 帯で名前を直す相手の節。場面が1つで題名の無い話は、話
    pub target: NodeId,
}

/// 今の場面 `scene` の帯の名前を、目次の行から決める。`wide` はパソコン。一覧に無ければ `None`。
pub fn banner(lines: &[TocLine], scene: NodeId, wide: bool) -> Option<Banner> {
    let at = lines
        .iter()
        .position(|line| matches!(line, TocLine::Scene { scene: s, .. } if *s == scene))?;
    let line = &lines[at];
    let TocLine::Scene { node, ordinal, .. } = line else {
        return None;
    };
    let lead = (wide && ordinal.is_some())
        .then(|| {
            let head = lines[..at]
                .iter()
                .rposition(|line| matches!(line, TocLine::Episode { .. }))?;
            let scenes = lines[head + 1..]
                .iter()
                .take_while(|line| matches!(line, TocLine::Scene { indent: true, .. }))
                .count();
            (scenes >= 2).then(|| lines[head].label())
        })
        .flatten();
    Some(Banner {
        name: line.label(),
        lead,
        target: *node,
    })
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
