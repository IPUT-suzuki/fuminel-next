//! 章・話・場面の木を読んで並べる処理と、木とゴミ箱を直す操作。
//!
//! 本文を持つのは場面だけ。話は場面を1つ以上持つ入れ物で、話を作ると題名の無い場面を1つ一緒に作る。
//! 場面が1つで題名も無い話は、[`TreeRow::bare`] で教える。画面は話だけを出せる。
//!
//! 読む処理は [`State`] を見るだけで、書かない。操作は [`Work`] に足してあり、どれも先に失敗する条件を
//! 全部確かめてから書き始める。失敗したときは何も書いていない。

use std::{collections::HashMap, sync::Arc, time::Duration};

use model::{
    Content, DeviceId, Home, Kind, Node, NodeId, Op, OpId, Order, ParaId, Part, Place, State,
    Version,
};
use sync::Replica;

use crate::{Storage, Work, WriteError};

// --- 読む：木 ---

/// 木の1行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub node: NodeId,
    /// 章・話・場面のどれか
    pub kind: Kind,
    /// いちばん上が0
    pub depth: usize,
    pub title: String,
    /// 場面は、本文のロック。話と章は、下の場面が1つ以上あり、全部ロックしている
    pub locked: bool,
    /// 下にあるゴミ箱に無い節の数
    pub children: usize,
    /// 場面が1つで、題名も無い話。画面は場面を出さず、話だけを出せる
    pub bare: bool,
}

fn rank(kind: &Kind) -> Option<u8> {
    match kind {
        Kind::Chapter => Some(0),
        Kind::Episode => Some(1),
        Kind::Scene => Some(2),
        Kind::Item(_) => None,
    }
}

/// 同じ親の下の節。並び順の鍵と id の順。ゴミ箱のものも含む。`skip` は除く。項目は含めない。
pub(crate) fn siblings(
    state: &State,
    parent: Option<NodeId>,
    skip: Option<NodeId>,
) -> Vec<(&Order, NodeId)> {
    let nodes = state.nodes.iter();
    let nodes = nodes.filter(|(id, node)| node.parent == parent && Some(**id) != skip);
    let nodes = nodes.filter(|(_, node)| rank(&node.kind).is_some());
    let mut nodes: Vec<_> = nodes.map(|(id, node)| (&node.order, *id)).collect();
    nodes.sort();
    nodes
}

/// ゴミ箱に無い節を、読む順に、深さを付けて並べる。上の節がゴミ箱にあるものと、項目は出さない。
pub fn tree_rows(state: &State) -> Vec<TreeRow> {
    let mut children: HashMap<Option<NodeId>, Vec<(&Order, NodeId)>> = HashMap::new();
    for (id, node) in &state.nodes {
        if rank(&node.kind).is_some() && node.trashed.is_none() {
            children
                .entry(node.parent)
                .or_default()
                .push((&node.order, *id));
        }
    }
    for list in children.values_mut() {
        list.sort();
    }
    let mut rows = Vec::new();
    rows_below(state, &children, None, 0, &mut rows);
    rows
}

/// `parent` の下を並べる。下にある場面の数と、ロックした数を返す。
fn rows_below(
    state: &State,
    children: &HashMap<Option<NodeId>, Vec<(&Order, NodeId)>>,
    parent: Option<NodeId>,
    depth: usize,
    rows: &mut Vec<TreeRow>,
) -> (usize, usize) {
    let (mut scenes, mut locked) = (0, 0);
    let below = children.get(&parent).map_or(&[][..], |list| &list[..]);
    for (_, id) in below {
        let node = &state.nodes[id];
        let at = rows.len();
        rows.push(TreeRow {
            node: *id,
            kind: node.kind.clone(),
            depth,
            title: node.title.clone(),
            locked: node.locked,
            children: children.get(&Some(*id)).map_or(0, Vec::len),
            bare: false,
        });
        let (inner, inner_locked) = rows_below(state, children, Some(*id), depth + 1, rows);
        if node.kind == Kind::Scene {
            scenes += 1;
            locked += usize::from(node.locked);
        } else {
            rows[at].locked = inner > 0 && inner == inner_locked;
            scenes += inner;
            locked += inner_locked;
        }
        if node.kind == Kind::Episode {
            let only = rows.get(at + 1).filter(|only| only.depth == depth + 1);
            let only = only.filter(|only| only.kind == Kind::Scene && only.title.is_empty());
            rows[at].bare = only.is_some() && rows[at].children == 1;
        }
    }
    (scenes, locked)
}

// --- 読む：字数 ---

/// 節とその下の本文の字数。数え方は `EditorView::character_count` と同じで、改行と空白を数えない。
///
/// 段落ごとに、数えた中身と字数を覚え、[`Self::update`] では中身が替わった段落だけ数え直す。
/// 続けて書いた分は1つの変更にまとまり、段落の版が変わらないので、版では見分けない。中身を持ち続ける
/// ので、書き換えは必ず別の `Arc` になる。
#[derive(Debug, Default)]
pub struct Counts {
    paragraphs: HashMap<ParaId, (Arc<Content>, usize)>,
    totals: HashMap<NodeId, usize>,
    recounted: usize,
}

fn characters(text: &str) -> usize {
    text.chars().filter(|ch| !ch.is_whitespace()).count()
}

impl Counts {
    /// `state` に合わせる。あらすじは数えない。
    pub fn update(&mut self, state: &State) {
        let mut seen = HashMap::with_capacity(self.paragraphs.len());
        let mut own: HashMap<NodeId, usize> = HashMap::new();
        self.recounted = 0;
        for (home, body) in state.bodies().filter(|(home, _)| home.part == Part::Body) {
            for paragraph in body {
                let Some(shown) = &paragraph.main else {
                    continue;
                };
                let known = self.paragraphs.get(&paragraph.id);
                let known = known.filter(|(content, _)| Arc::ptr_eq(content, &shown.content));
                let count = known.map(|(_, count)| *count).unwrap_or_else(|| {
                    self.recounted += 1;
                    characters(&shown.content.text)
                });
                seen.insert(paragraph.id, (shown.content.clone(), count));
                *own.entry(home.node).or_default() += count;
            }
        }
        self.paragraphs = seen;
        self.totals.clear();
        for (node, count) in own {
            // 自分でゴミ箱に入れた節の下は、上の節の字数に入れない
            let mut next = Some(node);
            for _ in 0..state.nodes.len() {
                let Some(id) = next else { break };
                *self.totals.entry(id).or_default() += count;
                let above = state.nodes.get(&id);
                next = above
                    .filter(|node| node.trashed.is_none())
                    .and_then(|n| n.parent);
            }
        }
    }

    /// `update` した時点の、節とその下の字数。
    pub fn characters(&self, node: NodeId) -> usize {
        self.totals.get(&node).copied().unwrap_or(0)
    }

    /// 直近の `update` で数え直した段落の数。
    pub fn recounted(&self) -> usize {
        self.recounted
    }
}

// --- 読む：ゴミ箱 ---

/// ゴミ箱の1行。入れた順の新しいものが先。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrashRow {
    /// 自分がゴミ箱に入れられた節。親ごと入れたときは、親だけが出る
    Node {
        node: NodeId,
        kind: Kind,
        title: String,
        /// 元の親の題名。親が無い（いちばん上）か、もう無ければ `None`
        parent_title: Option<String>,
        /// 節とその下の字数
        characters: usize,
        /// 元の親が使えるか。いちばん上の節は常に真。偽なら、戻すといちばん上の最後に置く
        parent_usable: bool,
    },
    /// 節に入っていない文章（`State::loose`）
    Text {
        para: ParaId,
        version: Version,
        /// 元の場面の題名
        home_title: Option<String>,
        characters: usize,
        /// 元の場面が使えるか。偽なら、置く所を渡して戻す
        home_usable: bool,
    },
}

/// ゴミ箱を、入れた順の新しいものから並べる。字数は `counts` を `state` に合わせて読む。
///
/// 入れた順は、記録の番号（端末ごとの通し番号）で決める。端末が違うものは、時刻の前後と一致しないことがある。
pub fn trash_rows(state: &State, counts: &mut Counts) -> Vec<TrashRow> {
    counts.update(state);
    let usable = |parent: Option<NodeId>| parent.is_none_or(|p| !state.is_trashed(p));
    let title = |id: Option<NodeId>| {
        id.and_then(|id| state.nodes.get(&id))
            .map(|n| n.title.clone())
    };
    let mut rows: Vec<(When, TrashRow)> = Vec::new();
    for (id, node) in &state.nodes {
        let Some(trashed) = node.trashed else {
            continue;
        };
        if rank(&node.kind).is_none() {
            continue;
        }
        let row = TrashRow::Node {
            node: *id,
            kind: node.kind.clone(),
            title: node.title.clone(),
            parent_title: title(node.parent),
            characters: counts.characters(*id),
            parent_usable: node.parent.is_none_or(|p| state.nodes.contains_key(&p))
                && usable(node.parent),
        };
        rows.push((when(trashed), row));
    }
    for ((para, version), loose) in &state.loose {
        let home = Some(loose.home.node);
        let row = TrashRow::Text {
            para: *para,
            version: *version,
            home_title: title(home),
            characters: characters(&loose.content.text),
            home_usable: state.nodes.contains_key(&loose.home.node) && usable(home),
        };
        rows.push((when(*version), row));
    }
    rows.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
    rows.into_iter().map(|(_, row)| row).collect()
}

type When = (u32, u32, DeviceId);

fn when(id: OpId) -> When {
    (id.seq, id.index, id.device)
}

// --- 操作 ---

/// [`Work::create`] の結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Created {
    pub node: NodeId,
    /// 本文を書く場面。場面を作ったときはその場面、話を作ったときは一緒に作った場面、章は `None`
    pub scene: Option<NodeId>,
}

/// [`Work::restore`] で、戻した所。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restored {
    /// 元の親の下の、元の位置
    InPlace,
    /// 元の親が無いか、ゴミ箱にあったので、いちばん上の最後
    AtTop,
}

fn tree_node(state: &State, id: NodeId) -> Result<&Node, WriteError> {
    let node = state.nodes.get(&id).ok_or(WriteError::Missing)?;
    rank(&node.kind).map(|_| &**node).ok_or(WriteError::Missing)
}

/// `parent` の下に `kind` を置けるか。親は、あるものでゴミ箱に無いものだけ。
pub(crate) fn check_parent(
    state: &State,
    kind: &Kind,
    parent: Option<NodeId>,
) -> Result<(), WriteError> {
    let Some(parent) = parent else {
        return Ok(());
    };
    let above = tree_node(state, parent)?;
    if state.is_trashed(parent) {
        return Err(WriteError::Trashed);
    }
    match (rank(&above.kind), rank(kind)) {
        (Some(above), Some(below)) if above < below => Ok(()),
        _ => Err(WriteError::Misplaced),
    }
}

/// 新しい鍵と、付け直す後ろの節。
struct Slot {
    order: Order,
    rekeys: Vec<(NodeId, Order)>,
}

/// `parent` の下で、`after` のすぐ後ろ（無ければ先頭）に入る鍵。`skip` は動かす節。
///
/// 並べる相手は、ゴミ箱のものも含めた全部。飛ばすと、戻したときに同じ鍵になる。後ろに `after` と同じ鍵の
/// 節が続いていたら、間に入る鍵が無いので、その節の鍵を付け直す。
fn slot(
    state: &State,
    device: DeviceId,
    parent: Option<NodeId>,
    skip: Option<NodeId>,
    after: Option<NodeId>,
) -> Result<Slot, WriteError> {
    let all = siblings(state, parent, skip);
    let (before, rest) = match after {
        None => (None, &all[..]),
        Some(after) => {
            let at = all.iter().position(|(_, id)| *id == after);
            let at = at.ok_or(WriteError::Misplaced)?;
            (Some(all[at].0), &all[at + 1..])
        }
    };
    let same = rest.iter().take_while(|(order, _)| Some(*order) == before);
    let same = same.count();
    let next = rest.get(same).map(|(order, _)| *order);
    let mut orders = Vec::with_capacity(1 + same);
    let mut last = before.cloned();
    for _ in 0..=same {
        let order = Order::between(last.as_ref(), next, device);
        last = Some(order.clone());
        orders.push(order);
    }
    let mut orders = orders.into_iter();
    let order = orders.next().ok_or(WriteError::Misplaced)?;
    let rekeys = rest[..same].iter().map(|(_, id)| *id).zip(orders);
    Ok(Slot {
        order,
        rekeys: rekeys.collect(),
    })
}

fn place_op(node: NodeId, parent: Option<NodeId>, order: Order) -> Op {
    Op::MoveNode {
        node,
        place: Place { parent, order },
    }
}

pub(crate) fn push(replica: &mut Replica, op: Op) -> Result<OpId, WriteError> {
    replica.push(op).map_err(WriteError::Edit)
}

/// `node` とその下の場面。ゴミ箱のものも含む。
fn scenes_below(state: &State, node: NodeId) -> Vec<NodeId> {
    let mut found = vec![node];
    let mut next = 0;
    while let Some(parent) = found.get(next).copied() {
        let below = state.nodes.iter().filter(|(_, n)| n.parent == Some(parent));
        found.extend(below.map(|(id, _)| *id));
        next += 1;
    }
    found.retain(|id| state.nodes[id].kind == Kind::Scene);
    found
}

impl<S: Storage> Work<S> {
    /// 節を作る。`after` は同じ親の下の節で、そのすぐ後ろに置く。無ければ先頭。
    ///
    /// 話には、題名の無い場面を1つ付ける。置けない所は [`WriteError::Misplaced`]、親がゴミ箱にあれば
    /// [`WriteError::Trashed`]。
    pub fn create(
        &mut self,
        kind: Kind,
        parent: Option<NodeId>,
        after: Option<NodeId>,
        title: &str,
        now: Duration,
    ) -> Result<Created, WriteError> {
        self.write_with(now, |replica| {
            let state = replica.view();
            if rank(&kind).is_none() {
                return Err(WriteError::Misplaced);
            }
            check_parent(state, &kind, parent)?;
            let device = replica.device();
            let slot = slot(state, device, parent, None, after)?;
            let create = Op::CreateNode {
                kind: kind.clone(),
                place: Place {
                    parent,
                    order: slot.order,
                },
                title: title.to_owned(),
            };
            let node = NodeId(push(replica, create)?);
            for (sibling, order) in slot.rekeys {
                push(replica, place_op(sibling, parent, order))?;
            }
            let scene = match kind {
                Kind::Scene => Some(node),
                Kind::Episode => {
                    let create = Op::CreateNode {
                        kind: Kind::Scene,
                        place: Place {
                            parent: Some(node),
                            order: Order::between(None, None, device),
                        },
                        title: String::new(),
                    };
                    Some(NodeId(push(replica, create)?))
                }
                _ => None,
            };
            Ok(Created { node, scene })
        })
    }

    /// 節を、`parent` の下の `after` のすぐ後ろ（無ければ先頭）へ動かす。
    ///
    /// 置けない所と、自分の下と、`after` が自分自身のときは [`WriteError::Misplaced`]。ゴミ箱にある節は動かせない。
    pub fn move_node(
        &mut self,
        node: NodeId,
        parent: Option<NodeId>,
        after: Option<NodeId>,
        now: Duration,
    ) -> Result<(), WriteError> {
        self.write_with(now, |replica| {
            let state = replica.view();
            let kind = tree_node(state, node)?.kind.clone();
            if state.is_trashed(node) {
                return Err(WriteError::Trashed);
            }
            if after == Some(node) || parent == Some(node) {
                return Err(WriteError::Misplaced);
            }
            check_parent(state, &kind, parent)?;
            let slot = slot(state, replica.device(), parent, Some(node), after)?;
            push(replica, place_op(node, parent, slot.order))?;
            for (sibling, order) in slot.rekeys {
                push(replica, place_op(sibling, parent, order))?;
            }
            Ok(())
        })
    }

    pub fn set_title(
        &mut self,
        node: NodeId,
        title: &str,
        now: Duration,
    ) -> Result<(), WriteError> {
        self.write_with(now, |replica| {
            tree_node(replica.view(), node)?;
            let title = title.to_owned();
            push(replica, Op::Title { node, title }).map(drop)
        })
    }

    /// 場面の本文をロックする。話と章は、下の場面の全部（ゴミ箱のものも含む）に付ける。
    pub fn set_locked(
        &mut self,
        node: NodeId,
        locked: bool,
        now: Duration,
    ) -> Result<(), WriteError> {
        self.write_with(now, |replica| {
            let state = replica.view();
            tree_node(state, node)?;
            let changed = scenes_below(state, node)
                .into_iter()
                .filter(|scene| state.nodes[scene].locked != locked);
            for scene in changed.collect::<Vec<_>>() {
                push(
                    replica,
                    Op::Lock {
                        node: scene,
                        locked,
                    },
                )?;
            }
            Ok(())
        })
    }

    /// 節だけをゴミ箱に入れる。下の節は、そのまま付いていく。
    pub fn trash(&mut self, node: NodeId, now: Duration) -> Result<(), WriteError> {
        self.write_with(now, |replica| {
            tree_node(replica.view(), node)?;
            if replica.view().is_trashed(node) {
                return Err(WriteError::Trashed);
            }
            push(replica, Op::Trash { node }).map(drop)
        })
    }

    /// ゴミ箱から戻す。元の親があり、ゴミ箱に無ければ元の位置へ、そうでなければいちばん上の最後へ置く。
    pub fn restore(&mut self, node: NodeId, now: Duration) -> Result<Restored, WriteError> {
        self.write_with(now, |replica| {
            let state = replica.view();
            let found = tree_node(state, node)?;
            if found.trashed.is_none() {
                return Err(WriteError::NotTrashed);
            }
            let parent = found.parent;
            let usable =
                parent.is_none_or(|p| state.nodes.contains_key(&p) && !state.is_trashed(p));
            if usable {
                return push(replica, Op::Restore { node, place: None }).map(|_| Restored::InPlace);
            }
            let all = siblings(state, None, Some(node));
            let order = Order::between(all.last().map(|(order, _)| *order), None, replica.device());
            let place = Some(Place {
                parent: None,
                order,
            });
            push(replica, Op::Restore { node, place }).map(|_| Restored::AtTop)
        })
    }

    /// ゴミ箱の節と、その下を完全に消す。
    pub fn purge(&mut self, node: NodeId, now: Duration) -> Result<(), WriteError> {
        self.write_with(now, |replica| {
            let state = replica.view();
            tree_node(state, node)?;
            if !state.is_trashed(node) {
                return Err(WriteError::NotTrashed);
            }
            let op = state.purge(node);
            push(replica, op).map(drop)
        })
    }

    /// ゴミ箱の文章を完全に消す。
    pub fn purge_text(
        &mut self,
        para: ParaId,
        version: Version,
        now: Duration,
    ) -> Result<(), WriteError> {
        self.write_with(now, |replica| {
            if !replica.view().loose.contains_key(&(para, version)) {
                return Err(WriteError::Missing);
            }
            push(replica, Op::PurgeText { para, version }).map(drop)
        })
    }

    /// ゴミ箱の文章を、新しい段落として戻す。
    ///
    /// `to` が `None` なら元の場面の元の位置へ。元の場面が無いか、ゴミ箱にあれば [`WriteError::NoHome`] を
    /// 返すので、`to` に場面の本文を渡して呼び直す。そのときは、本文の最後へ置く。
    /// ロックした本文へは戻せない。
    pub fn restore_text(
        &mut self,
        para: ParaId,
        version: Version,
        to: Option<Home>,
        now: Duration,
    ) -> Result<ParaId, WriteError> {
        self.write_with(now, |replica| {
            let state = replica.view();
            let loose = state.loose.get(&(para, version));
            let loose = loose.ok_or(WriteError::Missing)?;
            let (home, order) = match to {
                None => {
                    let home = loose.home;
                    let usable =
                        tree_node(state, home.node).is_ok() && !state.is_trashed(home.node);
                    if !usable {
                        return Err(WriteError::NoHome);
                    }
                    (home, loose.order.clone())
                }
                Some(home) => {
                    let scene = tree_node(state, home.node)?;
                    if scene.kind != Kind::Scene || home.part != Part::Body {
                        return Err(WriteError::Misplaced);
                    }
                    if state.is_trashed(home.node) {
                        return Err(WriteError::Trashed);
                    }
                    let last = state.body(home).last().map(|p| &p.order);
                    (home, Order::between(last, None, replica.device()))
                }
            };
            if state.is_locked(home) {
                return Err(WriteError::Edit(sync::Error::Locked));
            }
            let restore = Op::RestoreText {
                para,
                version,
                home,
                order,
            };
            push(replica, restore).map(ParaId)
        })
    }
}
