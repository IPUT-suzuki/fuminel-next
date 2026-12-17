use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

use crate::{
    Batch, Content, DeviceId, Home, Kind, Last, MarkKind, NodeId, Op, OpId, Order, ParaId, Part,
    Place, Version, WorkField,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub title: String,
    pub horizontal: bool,
    pub plugins: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    pub parent: Option<NodeId>,
    pub order: Order,
    /// 今の場所に置いた変更
    pub placed: OpId,
    pub title: String,
    pub locked: bool,
    /// ゴミ箱へ入れた変更。上の節がゴミ箱にあるだけのときは `None`
    pub trashed: Option<OpId>,
    pub fields: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    pub version: Version,
    pub content: Arc<Content>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    pub id: ParaId,
    pub order: Order,
    pub placed: OpId,
    /// 本文に出すもの。片方の端末で消した段落と、ロック中に足した段落では `None`
    pub main: Option<Variant>,
    /// ぶつかって、利用者が選ぶのを待っているもの
    pub others: Vec<Variant>,
}

impl Paragraph {
    /// 本文に出しているものと、選ぶのを待っているもの。
    pub fn variants(&self) -> impl Iterator<Item = &Variant> {
        self.main.iter().chain(&self.others)
    }
}

/// ゴミ箱に文章が入った理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// ぶつかった段落で選ばなかった
    Dropped,
    /// 完全に消した節の中を、別の端末で直していた
    Gone,
}

/// ゴミ箱にある文章。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loose {
    pub home: Home,
    pub order: Order,
    pub content: Arc<Content>,
    pub why: Why,
}

/// 消えた段落があった場所と、消えた番号。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dead {
    pub home: Home,
    pub order: Order,
    pub at: u64,
}

/// 当てたときに、利用者かアプリに知らせること。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// 同じ段落がぶつかり、両方を残した
    Conflict(ParaId),
    /// ロックした本文を守り、変更を横に置いた
    HeldByLock(ParaId),
    /// ゴミ箱にある節の中を直した
    EditedInTrash(ParaId),
    /// 完全に消した節の中を直したので、文章をゴミ箱へ入れた
    PutInTrash(ParaId),
    /// 元の中身が見つからず、当てられなかった。起きたら記録か処理の不具合
    Broken(OpId),
}

/// 段落を書いた結果、どこに入ったか。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Landing {
    Main,
    Aside,
    Loose,
}

type Key = (ParaId, Version);
type Body = Arc<Vec<Arc<Paragraph>>>;

/// 記録を番号の順に当てた結果。
///
/// 中身は `Arc` で共有しているので、複製は軽い。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// 端末ごとの、当てた最後の記録
    pub seen: BTreeMap<DeviceId, Last>,
    pub work: Work,
    pub nodes: BTreeMap<NodeId, Arc<Node>>,
    /// ゴミ箱にある、節に入っていない文章
    pub loose: BTreeMap<Key, Loose>,
    /// 古い版の中身と、それが最新でなくなった番号。まだ届いていない記録を当てるために要る
    pub history: BTreeMap<Key, (Arc<Content>, u64)>,
    /// 消えた段落。`history` と同じ理由で、しばらく覚えておく
    pub dead: BTreeMap<ParaId, Dead>,
    bodies: BTreeMap<Home, Body>,
    homes: HashMap<ParaId, Home>,
}

impl State {
    // --- 読む ---

    pub fn body(&self, home: Home) -> &[Arc<Paragraph>] {
        self.bodies.get(&home).map_or(&[], |body| body)
    }

    pub fn bodies(&self) -> impl Iterator<Item = (Home, &[Arc<Paragraph>])> {
        self.bodies.iter().map(|(home, body)| (*home, &body[..]))
    }

    pub fn home(&self, para: ParaId) -> Option<Home> {
        self.homes.get(&para).copied()
    }

    pub fn paragraph(&self, para: ParaId) -> Option<&Paragraph> {
        let body = self.bodies.get(self.homes.get(&para)?)?;
        body.iter().find(|p| p.id == para).map(|p| &**p)
    }

    /// 目印が指す場所。本文の順に並べる。空なら、指していた文が本文にもう無い。
    ///
    /// 段落を分けると2つ以上になる。ゴミ箱にある節の中も答えるので、要れば [`Self::is_trashed`] で見る。
    pub fn anchored(&self, anchor: OpId) -> Vec<(ParaId, Range<usize>)> {
        let shown = self.bodies.values().flat_map(|body| body.iter());
        let shown = shown.filter_map(|p| Some((p.id, &p.main.as_ref()?.content)));
        shown
            .flat_map(|(para, content)| {
                let marks = content.marks.iter();
                let marks = marks.filter(|mark| mark.kind == MarkKind::Anchor(anchor));
                marks.map(move |mark| (para, mark.range.clone()))
            })
            .collect()
    }

    /// 節そのものか、上の節がゴミ箱にあるか。
    pub fn is_trashed(&self, node: NodeId) -> bool {
        let mut next = Some(node);
        while let Some(node) = next.and_then(|id| self.nodes.get(&id)) {
            if node.trashed.is_some() {
                return true;
            }
            next = node.parent;
        }
        false
    }

    /// 親をたどると輪になる節があるか。記録を当てるだけなら起きない。読んだデータを使う前に見る。
    pub fn has_cycle(nodes: &BTreeMap<NodeId, Arc<Node>>) -> bool {
        // 根まで行けると分かった節
        let mut clear = HashSet::new();
        for start in nodes.keys() {
            let mut path = HashSet::new();
            let mut next = Some(*start);
            while let Some(id) = next.filter(|id| !clear.contains(id)) {
                if !path.insert(id) {
                    return true;
                }
                next = nodes.get(&id).and_then(|node| node.parent);
            }
            clear.extend(path);
        }
        false
    }

    /// 段落のある版の中身。
    pub fn content(&self, para: ParaId, version: Version) -> Option<&Arc<Content>> {
        self.current(para, version)
            .or_else(|| Some(&self.history.get(&(para, version))?.0))
    }

    /// 本文かゴミ箱に今ある版の中身。
    pub fn current(&self, para: ParaId, version: Version) -> Option<&Arc<Content>> {
        self.paragraph(para)
            .and_then(|p| p.variants().find(|v| v.version == version))
            .map(|v| &v.content)
            .or_else(|| Some(&self.loose.get(&(para, version))?.content))
    }

    /// 段落が今あるか、最後にあった場所。
    pub fn place_of(&self, para: ParaId, version: Version) -> Option<(Home, Order)> {
        if let Some(home) = self.home(para) {
            return Some((home, self.paragraph(para)?.order.clone()));
        }
        let loose = self.loose.get(&(para, version));
        loose
            .map(|loose| (loose.home, loose.order.clone()))
            .or_else(|| {
                let dead = self.dead.get(&para)?;
                Some((dead.home, dead.order.clone()))
            })
    }

    /// 今見えている節と、その下を完全に消す変更。
    pub fn purge(&self, node: NodeId) -> Op {
        let mut nodes = vec![node];
        let mut next = 0;
        while let Some(parent) = nodes.get(next).copied() {
            let below = self.nodes.iter().filter(|(_, n)| n.parent == Some(parent));
            nodes.extend(below.map(|(id, _)| *id));
            next += 1;
        }
        let homes = nodes.iter().flat_map(|node| {
            let node = *node;
            [Part::Body, Part::Synopsis].map(|part| Home { node, part })
        });
        let paragraphs = homes.flat_map(|home| self.body(home));
        let texts = paragraphs.flat_map(|p| p.variants().map(|v| (p.id, v.version)));
        Op::Purge {
            texts: texts.collect(),
            nodes,
        }
    }

    // --- 組み立てる ---

    /// 段落をそのまま置く。まとめを読むときに使う。
    pub fn put(&mut self, home: Home, paragraph: Arc<Paragraph>) {
        let body = Arc::make_mut(self.bodies.entry(home).or_default());
        let key = (&paragraph.order, paragraph.id);
        let at = match body.last() {
            Some(last) if (&last.order, last.id) < key => body.len(),
            _ => body.partition_point(|p| (&p.order, p.id) < key),
        };
        self.homes.insert(paragraph.id, home);
        body.insert(at, paragraph);
    }

    /// `floor` までに最新でなくなった版と、消えた段落を忘れる。
    pub fn prune(&mut self, floor: u64) {
        self.history.retain(|_, (_, at)| *at > floor);
        self.dead.retain(|_, dead| dead.at > floor);
    }

    // --- 当てる ---

    /// 記録を当てる。`at` は確定した番号。まだ無ければ `u64::MAX`。
    pub fn apply(&mut self, batch: &Batch, at: u64, events: &mut Vec<Event>) {
        self.attach(batch, at);
        for (index, op) in batch.ops.iter().enumerate() {
            let id = OpId {
                device: batch.device,
                seq: batch.seq,
                index: index as u32,
            };
            self.apply_op(id, op, at, events);
        }
        let last = self.seen.entry(batch.device).or_default();
        *last = last.then(batch.seq, batch.digest);
    }

    fn attach(&mut self, batch: &Batch, at: u64) {
        for item in batch.attached.iter().filter(|item| item.content.is_valid()) {
            self.remember(item.para, item.version, item.content.clone(), at);
            if !self.homes.contains_key(&item.para) {
                let dead = Dead {
                    home: item.home,
                    order: item.order.clone(),
                    at,
                };
                self.dead.insert(item.para, dead);
            }
        }
    }

    pub fn apply_op(&mut self, id: OpId, op: &Op, at: u64, events: &mut Vec<Event>) {
        if self.try_op(id, op, at, events).is_none() {
            events.push(Event::Broken(id));
        }
    }

    /// 元の中身が見つからないか、範囲が文字に合わないときだけ `None` を返す。相手がもう無い変更は、何もせず `Some` を返す。
    fn try_op(&mut self, id: OpId, op: &Op, at: u64, events: &mut Vec<Event>) -> Option<()> {
        match op {
            Op::Work(field) => match field {
                WorkField::Title(title) => self.work.title.clone_from(title),
                WorkField::Horizontal(horizontal) => self.work.horizontal = *horizontal,
                WorkField::Plugin(plugin, true) => {
                    self.work.plugins.insert(plugin.clone());
                }
                WorkField::Plugin(plugin, false) => {
                    self.work.plugins.remove(plugin);
                }
            },
            Op::CreateNode { kind, place, title } => {
                // 置く所がもう無ければ、消すほうを採ってゴミ箱に作る
                let fits = self.fits(None, kind, place.parent);
                let node = Node {
                    kind: kind.clone(),
                    parent: place.parent.filter(|_| fits),
                    order: place.order.clone(),
                    placed: id,
                    title: title.clone(),
                    locked: false,
                    trashed: (!fits).then_some(id),
                    fields: BTreeMap::new(),
                };
                self.nodes.insert(NodeId(id), Arc::new(node));
            }
            Op::MoveNode { node, place } => self.move_node(id, *node, place),
            Op::Title { node, title } => self.node(*node, |node| node.title.clone_from(title)),
            Op::Lock { node, locked } => self.node(*node, |node| node.locked = *locked),
            Op::Field { node, key, value } => self.node(*node, |node| {
                match value {
                    Some(value) => node.fields.insert(key.clone(), value.clone()),
                    None => node.fields.remove(key),
                };
            }),
            Op::Trash { node } => self.node(*node, |node| {
                node.trashed.get_or_insert(id);
            }),
            Op::Restore { node, place } => {
                self.node(*node, |node| node.trashed = None);
                if let Some(place) = place {
                    self.move_node(id, *node, place);
                }
            }
            Op::Purge { nodes, texts } => self.erase(nodes, texts, at),
            Op::Insert {
                home,
                order,
                content,
            } => {
                if !content.is_valid() {
                    return None;
                }
                let content = Arc::new(content.clone());
                self.insert(id, *home, order.clone(), content, None, events);
            }
            Op::Edit {
                para,
                from,
                changes,
            } => {
                let mut content = self.content(*para, *from)?.clone();
                let edited = Arc::make_mut(&mut content);
                if !changes.iter().all(|change| edited.change(change)) {
                    return None;
                }
                self.write(id, *para, *from, content, at, events)?;
            }
            Op::Anchor { places } => {
                let mut seen = Vec::with_capacity(places.len());
                for (para, from, range) in places {
                    let content = self.content(*para, *from)?.clone();
                    if range.is_empty() || content.text.get(range.clone()).is_none() {
                        return None;
                    }
                    seen.push(content);
                }
                for ((para, from, range), seen) in places.iter().zip(seen) {
                    let Some(paragraph) = self.paragraph_mut(*para) else {
                        continue;
                    };
                    let Paragraph { main, others, .. } = paragraph;
                    let exact = others.iter_mut().find(|variant| variant.version == *from);
                    if let Some(variant) = exact.or(main.as_mut()) {
                        let content = Arc::make_mut(&mut variant.content);
                        let fits = content.anchor(&seen, range, id);
                        debug_assert!(fits, "範囲は上で見た");
                    }
                }
            }
            Op::Split {
                para,
                from,
                at: byte,
                order,
            } => {
                let (head, tail) = self.content(*para, *from)?.split(*byte)?;
                let (home, _) = self.place_of(*para, *from)?;
                let landing = self.write(id, *para, *from, Arc::new(head), at, events)?;
                // 前半がぶつかったら、後半も本文に混ぜない
                let landing = Some(landing);
                self.insert(id, home, order.clone(), Arc::new(tail), landing, events);
            }
            Op::Join {
                para,
                from,
                next,
                next_from,
            } => {
                let next_content = self.content(*next, *next_from)?;
                let joined = Arc::new(self.content(*para, *from)?.join(next_content));
                let mut both = [*para, *next].into_iter();
                let locked = both.find(|para| self.home(*para).is_some_and(|h| self.is_locked(h)));
                if locked.is_none() && self.shows(*para, *from) && self.shows(*next, *next_from) {
                    self.write(id, *para, *from, joined, at, events)?;
                    self.remove(*next, *next_from, at, events);
                } else {
                    // つなぐ変更は文字を足さないので、つながなくても失う文字は無い。横に残すと、
                    // それを選んだときに `next` の文字が二重になる。後に続く変更のために、中身と場所を
                    // 覚えるだけにする
                    if !self.homes.contains_key(para) {
                        let (home, order) = self.place_of(*para, *from)?;
                        self.dead.insert(*para, Dead { home, order, at });
                    }
                    self.remember(*para, id, joined, at);
                    events.extend(locked.map(Event::HeldByLock));
                }
            }
            Op::Remove { para, from } => self.remove(*para, *from, at, events),
            Op::MovePara { para, home, order } => {
                if let Some(old) = self.home(*para)
                    && !self.is_locked(old)
                    && !self.is_locked(*home)
                    && self.nodes.contains_key(&home.node)
                    && let Some(mut paragraph) = self.take(*para)
                {
                    let moved = Arc::make_mut(&mut paragraph);
                    moved.order = order.clone();
                    moved.placed = id;
                    self.put(*home, paragraph);
                }
            }
            Op::Resolve { para, keep, drop } => self.resolve(*para, *keep, drop, at)?,
            Op::RestoreText {
                para,
                version,
                home,
                order,
            } => {
                let content = self.content(*para, *version)?.clone();
                self.forget_loose(*para, *version, at);
                self.insert(id, *home, order.clone(), content, None, events);
            }
            Op::PurgeText { para, version } => self.forget_loose(*para, *version, at),
        }
        Some(())
    }

    // --- 節 ---

    fn node(&mut self, node: NodeId, change: impl FnOnce(&mut Node)) {
        if let Some(node) = self.nodes.get_mut(&node) {
            change(Arc::make_mut(node));
        }
    }

    /// 本文がロックされているか。
    pub fn is_locked(&self, home: Home) -> bool {
        home.part == Part::Body && self.nodes.get(&home.node).is_some_and(|node| node.locked)
    }

    /// その親の下に置けるか。`node` が `None` なら新しい節。
    fn fits(&self, node: Option<NodeId>, kind: &Kind, parent: Option<NodeId>) -> bool {
        let rank = |kind: &Kind| match kind {
            Kind::Chapter => Some(0),
            Kind::Episode => Some(1),
            Kind::Scene => Some(2),
            Kind::Item(_) => None,
        };
        let Some(parent) = parent else {
            return true;
        };
        let Some(above) = self.nodes.get(&parent) else {
            return false;
        };
        match (rank(&above.kind), rank(kind)) {
            (Some(above), Some(below)) => above < below,
            (None, None) if above.kind == *kind => {
                // 項目は同じ種類で重なるので、輪にならないことを見る
                let mut next = Some(parent);
                while let Some(id) = next {
                    if Some(id) == node {
                        return false;
                    }
                    next = self.nodes.get(&id).and_then(|node| node.parent);
                }
                true
            }
            _ => false,
        }
    }

    fn move_node(&mut self, id: OpId, node: NodeId, place: &Place) {
        let Some(kind) = self.nodes.get(&node).map(|node| node.kind.clone()) else {
            return;
        };
        if self.fits(Some(node), &kind, place.parent) {
            self.node(node, |node| {
                node.parent = place.parent;
                node.order = place.order.clone();
                node.placed = id;
            });
        }
    }

    /// 並べた段落のうち、ゴミ箱に残っていて中身が変わっていないものを消し、空になった節を消す。
    fn erase(&mut self, nodes: &[NodeId], texts: &[(ParaId, Version)], at: u64) {
        let nodes: Vec<_> = nodes.iter().filter(|id| self.is_trashed(**id)).collect();
        let texts: HashSet<_> = texts.iter().copied().collect();
        let paras: BTreeSet<_> = texts.iter().map(|(para, _)| *para).collect();
        for para in paras {
            let inside = self.home(para).is_some_and(|h| nodes.contains(&&h.node));
            let same = self
                .paragraph(para)
                .is_some_and(|p| p.variants().all(|v| texts.contains(&(para, v.version))));
            if inside && same {
                self.kill(para, at);
            }
        }
        for id in nodes.into_iter().rev() {
            let part = |part| Home { node: *id, part };
            let empty = [Part::Body, Part::Synopsis]
                .into_iter()
                .all(|p| self.body(part(p)).is_empty());
            if empty && self.nodes.values().all(|node| node.parent != Some(*id)) {
                self.nodes.remove(id);
            }
        }
    }

    // --- 段落 ---

    fn remember(&mut self, para: ParaId, version: Version, content: Arc<Content>, at: u64) {
        self.history.insert((para, version), (content, at));
    }

    /// その版を本文に出しているか。
    fn shows(&self, para: ParaId, version: Version) -> bool {
        let main = self.paragraph(para).and_then(|p| p.main.as_ref());
        main.is_some_and(|main| main.version == version)
    }

    fn paragraph_mut(&mut self, para: ParaId) -> Option<&mut Paragraph> {
        let body = Arc::make_mut(self.bodies.get_mut(self.homes.get(&para)?)?);
        body.iter_mut().find(|p| p.id == para).map(Arc::make_mut)
    }

    fn take(&mut self, para: ParaId) -> Option<Arc<Paragraph>> {
        let home = self.homes.remove(&para)?;
        let body = Arc::make_mut(self.bodies.get_mut(&home)?);
        let at = body.iter().position(|p| p.id == para)?;
        let paragraph = body.remove(at);
        if body.is_empty() {
            self.bodies.remove(&home);
        }
        Some(paragraph)
    }

    /// 段落を消し、中身と場所をしばらく覚えておく。
    fn kill(&mut self, para: ParaId, at: u64) {
        let Some(home) = self.home(para) else { return };
        let Some(paragraph) = self.take(para) else {
            return;
        };
        for variant in paragraph.variants() {
            self.remember(para, variant.version, variant.content.clone(), at);
        }
        let order = paragraph.order.clone();
        self.dead.insert(para, Dead { home, order, at });
    }

    /// 新しい段落を置く。`landing` は、分けた前半が入った所。
    fn insert(
        &mut self,
        id: OpId,
        home: Home,
        order: Order,
        content: Arc<Content>,
        landing: Option<Landing>,
        events: &mut Vec<Event>,
    ) {
        let para = ParaId(id);
        if !self.nodes.contains_key(&home.node) {
            let why = Why::Gone;
            let loose = Loose {
                home,
                order,
                content,
                why,
            };
            self.loose.insert((para, id), loose);
            events.push(Event::PutInTrash(para));
            return;
        }
        let held = self.is_locked(home);
        let variant = Variant {
            version: id,
            content,
        };
        let (main, others) = if held || landing.is_some_and(|landing| landing != Landing::Main) {
            (None, vec![variant])
        } else {
            (Some(variant), Vec::new())
        };
        let paragraph = Paragraph {
            id: para,
            order,
            placed: id,
            main,
            others,
        };
        self.put(home, Arc::new(paragraph));
        if held {
            events.push(Event::HeldByLock(para));
        }
        if self.is_trashed(home.node) {
            events.push(Event::EditedInTrash(para));
        }
    }

    /// `from` を見て書いた中身を置く。`from` が最新なら置き換え、違えば横に残す。
    fn write(
        &mut self,
        id: OpId,
        para: ParaId,
        from: Version,
        content: Arc<Content>,
        at: u64,
        events: &mut Vec<Event>,
    ) -> Option<Landing> {
        let new = Variant {
            version: id,
            content,
        };
        let Some(home) = self.home(para) else {
            return self.write_to_removed(para, from, new, at, events);
        };
        let locked = self.is_locked(home);
        let paragraph = self.paragraph_mut(para)?;
        let mut old = None;
        let landing = match &mut paragraph.main {
            Some(main) if main.version == from && !locked => {
                old = Some(std::mem::replace(main, new));
                Landing::Main
            }
            main => {
                let held = main.as_ref().is_some_and(|main| main.version == from);
                let mut others = paragraph.others.iter_mut();
                if let Some(variant) = others.find(|variant| variant.version == from) {
                    old = Some(std::mem::replace(variant, new));
                } else {
                    paragraph.others.push(new);
                    events.push(if held {
                        Event::HeldByLock(para)
                    } else {
                        Event::Conflict(para)
                    });
                }
                Landing::Aside
            }
        };
        if let Some(old) = old.filter(|old| old.version != id) {
            self.remember(para, old.version, old.content, at);
        }
        if self.is_trashed(home.node) {
            events.push(Event::EditedInTrash(para));
        }
        Some(landing)
    }

    /// もう無い段落に書いた中身を残す。節があれば横に、節も無ければゴミ箱に入れる。
    fn write_to_removed(
        &mut self,
        para: ParaId,
        from: Version,
        new: Variant,
        at: u64,
        events: &mut Vec<Event>,
    ) -> Option<Landing> {
        let (home, order) = self.place_of(para, from)?;
        if self.nodes.contains_key(&home.node) {
            self.dead.remove(&para);
            let paragraph = Paragraph {
                id: para,
                order,
                placed: new.version,
                main: None,
                others: vec![new],
            };
            self.put(home, Arc::new(paragraph));
            events.push(Event::Conflict(para));
            if self.is_trashed(home.node) {
                events.push(Event::EditedInTrash(para));
            }
            return Some(Landing::Aside);
        }
        let key = (para, from);
        if self.loose.get(&key).is_some_and(|l| l.why == Why::Gone) && from != new.version {
            self.forget_loose(para, from, at);
        }
        let loose = Loose {
            home,
            order,
            content: new.content,
            why: Why::Gone,
        };
        self.loose.insert((para, new.version), loose);
        events.push(Event::PutInTrash(para));
        Some(Landing::Loose)
    }

    fn remove(&mut self, para: ParaId, from: Version, at: u64, events: &mut Vec<Event>) {
        let Some(home) = self.home(para) else { return };
        if self.is_locked(home) {
            events.push(Event::HeldByLock(para));
            return;
        }
        let Some(paragraph) = self.paragraph_mut(para) else {
            return;
        };
        let Some(main) = paragraph.main.take() else {
            return;
        };
        if main.version == from {
            if paragraph.others.is_empty() {
                paragraph.main = Some(main);
                self.kill(para, at);
            } else {
                self.remember(para, main.version, main.content, at);
            }
        } else {
            // 知らないうちに直されていた。本文からは外し、直した中身を横に残す
            paragraph.others.push(main);
            events.push(Event::Conflict(para));
        }
    }

    fn resolve(
        &mut self,
        para: ParaId,
        keep: Option<Version>,
        drop: &[Version],
        at: u64,
    ) -> Option<()> {
        let kept = match keep {
            Some(version) => Some(Variant {
                version,
                content: self.content(para, version)?.clone(),
            }),
            None => None,
        };
        // 選んだ人の画面には本文として出ているので、このあとに、これを元にした変更が届く。
        // 本文に入らないときも忘れないよう、ここまで覚えておく
        if let Some(kept) = &kept
            && self.current(para, kept.version).is_none()
        {
            self.remember(para, kept.version, kept.content.clone(), at);
        }
        let Some(home) = self.home(para) else {
            return Some(());
        };
        let locked = self.is_locked(home);
        let paragraph = self.paragraph_mut(para)?;
        let main = paragraph.main.as_ref().map(|main| main.version);
        // ロック中は、今の本文を変えない選び方だけを受ける
        if locked && (main != keep || main.is_some_and(|main| drop.contains(&main))) {
            return Some(());
        }
        let dropped = |version: Version| Some(version) != keep && drop.contains(&version);
        let mut out = Vec::new();
        if main.is_some_and(dropped) {
            out.extend(paragraph.main.take());
        }
        let (gone, left) = paragraph
            .others
            .drain(..)
            .partition::<Vec<_>, _>(|variant| dropped(variant.version));
        paragraph.others = left;
        out.extend(gone);

        if let Some(kept) = kept
            && paragraph.main.is_none()
        {
            let at = paragraph
                .others
                .iter()
                .position(|variant| variant.version == kept.version);
            if let Some(at) = at {
                paragraph.main = Some(paragraph.others.remove(at));
            } else if paragraph.others.is_empty() {
                // 別の端末で反対を選んでいた。後から届いたこちらを採る
                paragraph.main = Some(kept);
            }
        }
        let order = paragraph.order.clone();
        let empty = paragraph.variants().next().is_none();
        for variant in out {
            let loose = Loose {
                home,
                order: order.clone(),
                content: variant.content.clone(),
                why: Why::Dropped,
            };
            self.remember(para, variant.version, variant.content, at);
            self.loose.insert((para, variant.version), loose);
        }
        if empty {
            self.kill(para, at);
        }
        Some(())
    }

    /// ゴミ箱の文章を外す。遅れて届く変更のために、中身と場所はしばらく覚えておく。
    fn forget_loose(&mut self, para: ParaId, version: Version, at: u64) {
        let Some(loose) = self.loose.remove(&(para, version)) else {
            return;
        };
        self.remember(para, version, loose.content, at);
        if !self.homes.contains_key(&para) {
            let Loose { home, order, .. } = loose;
            self.dead.insert(para, Dead { home, order, at });
        }
    }
}
