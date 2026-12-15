//! まとめの形。木と題名の部分（[`Head`]）と、約64KB ずつの部分からなる。

use std::{collections::BTreeMap, sync::Arc};

use model::{
    Dead, Home, Kind, Loose, Node, NodeId, OpId, Order, ParaId, Paragraph, State, Variant, Why,
    Work,
};

use crate::{
    Error, Parts,
    codec::{FORMAT, Reader, Writer},
    pack::{pack, unpack},
};

/// 1つの部分の目安の大きさ（圧縮する前）。
const TARGET: usize = 64 << 10;
/// これを超えたら分ける。
const LARGEST: usize = 96 << 10;
/// 隣と合わせてこれより小さければ、1つにする。
const SMALLEST: usize = 48 << 10;

/// 部分の id。作ったまとめの番号と、その中の番号。中身が同じ間は同じ id を使い回す。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PartId {
    pub number: u64,
    pub index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartKind {
    /// 章・話・場面の段落。プラグインの項目の段落なら、その id
    Paragraphs(Option<String>),
    /// プラグインの項目
    Items(String),
    /// ゴミ箱の文章
    Trash,
    /// 遅れて届く記録を当てるための、少し前の版
    Recent,
}

/// 段落の並びの中の位置。部分の切れ目に使う。
type Key = (Home, Order, ParaId);

#[derive(Clone, Debug)]
struct Entry {
    id: PartId,
    kind: PartKind,
    /// 段落の部分の、最初の段落
    start: Option<Key>,
}

#[derive(Clone, Debug)]
struct Part {
    entry: Entry,
    raw: Arc<[u8]>,
    packed: Arc<[u8]>,
}

/// まとめ。
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub number: u64,
    pub floor: u64,
    head: Vec<u8>,
    parts: Vec<Part>,
}

/// 木と題名の部分。これだけで木を出せて、場面に要る部分が分かる。
#[derive(Clone, Debug)]
pub struct Head {
    pub number: u64,
    pub floor: u64,
    pub seen: BTreeMap<u16, u32>,
    pub work: Work,
    /// 章・話・場面
    pub nodes: BTreeMap<NodeId, Arc<Node>>,
    parts: Vec<Entry>,
}

impl Head {
    pub fn read(packed: &[u8]) -> Result<Self, Error> {
        let bytes = unpack(packed)?;
        let mut r = Reader::new(&bytes);
        if r.byte()? != FORMAT {
            return Err(Error::Format);
        }
        Ok(Self {
            number: r.number()?,
            floor: r.number()?,
            seen: r.seen()?,
            work: Work {
                title: r.text()?,
                horizontal: r.flag()?,
                plugins: r.list(Reader::text)?.into_iter().collect(),
            },
            nodes: r.list(read_node)?.into_iter().collect(),
            parts: r.list(read_entry)?,
        })
    }

    pub fn parts(&self) -> impl Iterator<Item = (PartId, &PartKind)> {
        self.parts.iter().map(|entry| (entry.id, &entry.kind))
    }

    /// 節の文章が入っている部分。
    pub fn parts_of(&self, node: NodeId) -> Vec<PartId> {
        let mut found = Vec::new();
        for (index, entry) in self.parts.iter().enumerate() {
            let Some((start, ..)) = &entry.start else {
                continue;
            };
            let next = self.parts.get(index + 1);
            let end = next
                .filter(|next| next.kind == entry.kind)
                .and_then(|next| next.start.as_ref());
            if start.node <= node && end.is_none_or(|(end, ..)| node <= end.node) {
                found.push(entry.id);
            }
        }
        found
    }

    /// 部分から段落を読む。
    pub fn paragraphs(packed: &[u8]) -> Result<Vec<(Home, Arc<Paragraph>)>, Error> {
        read_paragraphs(&unpack(packed)?)
    }
}

impl Snapshot {
    /// まとめを作る。`previous` と同じ中身の部分は使い回す。
    ///
    /// 作ったものを開き直し、元と同じ中身になることまで確かめる。
    pub fn make(
        state: &State,
        number: u64,
        floor: u64,
        previous: Option<&Self>,
    ) -> Result<Self, Error> {
        let mut pruned = state.clone();
        pruned.prune(floor);
        let state = &pruned;
        let old = previous.map_or(&[][..], |previous| &previous.parts);
        let mut builder = Builder {
            number,
            old,
            parts: Vec::new(),
            fresh: 0,
        };

        let plugin = |node: NodeId| match &state.nodes.get(&node)?.kind {
            Kind::Item(plugin) => Some(plugin.as_str()),
            _ => None,
        };
        let mut groups: BTreeMap<Option<&str>, Vec<(Home, &Arc<Paragraph>)>> = BTreeMap::new();
        for (home, body) in state.bodies() {
            let group = groups.entry(plugin(home.node)).or_default();
            group.extend(body.iter().map(|paragraph| (home, paragraph)));
        }
        for (plugin, paragraphs) in &groups {
            let kind = PartKind::Paragraphs(plugin.map(str::to_owned));
            for chunk in chunks(paragraphs, &kind, old) {
                let (home, first) = chunk[0];
                let start = (home, first.order.clone(), first.id);
                builder.add(kind.clone(), Some(start), write_paragraphs(chunk));
            }
        }

        let mut items: BTreeMap<&str, Vec<(&NodeId, &Arc<Node>)>> = BTreeMap::new();
        let mut story = Vec::new();
        for (id, node) in &state.nodes {
            match &node.kind {
                Kind::Item(plugin) => items.entry(plugin).or_default().push((id, node)),
                _ => story.push((id, node)),
            }
        }
        for (plugin, nodes) in items {
            let mut w = Writer::new();
            write_nodes(&mut w, &nodes);
            builder.add(PartKind::Items(plugin.to_owned()), None, w.bytes);
        }
        if !state.loose.is_empty() {
            builder.add(PartKind::Trash, None, write_trash(state));
        }
        if !state.history.is_empty() || !state.dead.is_empty() {
            builder.add(PartKind::Recent, None, write_recent(state));
        }

        let parts = builder.parts;
        let mut w = Writer::new();
        w.byte(FORMAT);
        w.number(number);
        w.number(floor);
        w.seen(&state.seen);
        w.text(&state.work.title);
        w.flag(state.work.horizontal);
        w.size(state.work.plugins.len());
        for plugin in &state.work.plugins {
            w.text(plugin);
        }
        write_nodes(&mut w, &story);
        w.size(parts.len());
        for part in &parts {
            write_entry(&mut w, &part.entry);
        }
        let snapshot = Self {
            number,
            floor,
            head: pack(&w.bytes),
            parts,
        };
        let packed = snapshot.parts().map(|(id, packed)| (id, packed.to_vec()));
        let reopened = Self::read(snapshot.head.clone(), packed.collect())?;
        if reopened.state()? != *state {
            return Err(Error::SnapshotDiffers);
        }
        Ok(snapshot)
    }

    /// 受け取ったまとめを読む。
    pub fn read(head: Vec<u8>, parts: Parts) -> Result<Self, Error> {
        let parsed = Head::read(&head)?;
        let mut bytes: BTreeMap<_, _> = parts.into_iter().collect();
        let parts = parsed.parts.into_iter().map(|entry| {
            let packed = bytes
                .remove(&entry.id)
                .ok_or(Error::MissingPart(entry.id))?;
            Ok(Part {
                raw: unpack(&packed)?.into(),
                packed: packed.into(),
                entry,
            })
        });
        Ok(Self {
            number: parsed.number,
            floor: parsed.floor,
            parts: parts.collect::<Result<_, Error>>()?,
            head,
        })
    }

    pub fn head(&self) -> &[u8] {
        &self.head
    }

    pub fn parts(&self) -> impl Iterator<Item = (PartId, &[u8])> {
        self.parts
            .iter()
            .map(|part| (part.entry.id, &part.packed[..]))
    }

    /// 全部を読んで、記録を当てられる形にする。
    pub fn state(&self) -> Result<State, Error> {
        let head = Head::read(&self.head)?;
        let mut state = State::default();
        (state.seen, state.work, state.nodes) = (head.seen, head.work, head.nodes);
        for part in &self.parts {
            let mut r = Reader::new(&part.raw);
            match part.entry.kind {
                PartKind::Paragraphs(_) => {
                    for (home, paragraph) in read_paragraphs(&part.raw)? {
                        state.put(home, paragraph);
                    }
                }
                PartKind::Items(_) => state.nodes.extend(r.list(read_node)?),
                PartKind::Trash => {
                    state.loose = r.list(read_loose)?.into_iter().collect();
                }
                PartKind::Recent => {
                    let history = r.list(|r| {
                        let key = (r.para()?, r.id()?);
                        Ok((key, (Arc::new(r.content()?), r.number()?)))
                    })?;
                    state.history = history.into_iter().collect();
                    let dead = r.list(|r| {
                        let para = r.para()?;
                        let (home, order, at) = (r.home()?, r.order()?, r.number()?);
                        Ok((para, Dead { home, order, at }))
                    })?;
                    state.dead = dead.into_iter().collect();
                }
            }
        }
        Ok(state)
    }
}

struct Builder<'a> {
    number: u64,
    old: &'a [Part],
    parts: Vec<Part>,
    fresh: u32,
}

impl Builder<'_> {
    fn add(&mut self, kind: PartKind, start: Option<Key>, raw: Vec<u8>) {
        let same = self
            .old
            .iter()
            .find(|part| part.entry.kind == kind && *part.raw == *raw);
        self.parts.push(match same {
            Some(part) => part.clone(),
            None => {
                let id = PartId {
                    number: self.number,
                    index: self.fresh,
                };
                self.fresh += 1;
                Part {
                    entry: Entry { id, kind, start },
                    packed: pack(&raw).into(),
                    raw: raw.into(),
                }
            }
        });
    }
}

/// 段落を部分に分ける。前の切れ目を保ち、直した所の近くだけが変わるようにする。
fn chunks<'a, 'b>(
    paragraphs: &'b [(Home, &'a Arc<Paragraph>)],
    kind: &PartKind,
    old: &[Part],
) -> Vec<&'b [(Home, &'a Arc<Paragraph>)]> {
    let size = |(_, paragraph): &(Home, &Arc<Paragraph>)| {
        let text = |v: &Variant| v.content.text.len() + v.content.marks.len() * 16;
        24 + paragraph.variants().map(text).sum::<usize>()
    };
    let mut cuts = old
        .iter()
        .filter(|part| part.entry.kind == *kind)
        .filter_map(|part| part.entry.start.as_ref())
        .peekable();
    // (始まり, 大きさ)
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    for (index, item) in paragraphs.iter().enumerate() {
        let key = (item.0, &item.1.order, item.1.id);
        let mut cut = pieces.is_empty();
        while cuts
            .next_if(|(home, order, id)| (*home, order, *id) <= key)
            .is_some()
        {
            cut = true;
        }
        if cut {
            pieces.push((index, 0));
        }
        pieces.last_mut().expect("最初の段落で必ず作る").1 += size(item);
    }

    let mut starts: Vec<(usize, usize)> = Vec::new();
    for (at, (start, total)) in pieces.iter().enumerate() {
        if let Some((_, before)) = starts.last_mut()
            && *before + total < SMALLEST
        {
            *before += total;
            continue;
        }
        starts.push((*start, *total));
        if *total > LARGEST {
            let end = pieces.get(at + 1).map_or(paragraphs.len(), |next| next.0);
            let mut filled = 0;
            for (index, item) in (*start..end).zip(&paragraphs[*start..end]) {
                if filled >= TARGET {
                    starts.last_mut().expect("直前に足した").1 = filled;
                    starts.push((index, 0));
                    filled = 0;
                }
                filled += size(item);
            }
            starts.last_mut().expect("直前に足した").1 = filled;
        }
    }
    let ends = starts.iter().skip(1).map(|(start, _)| *start);
    let ends = ends.chain([paragraphs.len()]);
    let ranges = starts.iter().zip(ends);
    ranges
        .map(|((start, _), end)| &paragraphs[*start..end])
        .filter(|chunk| !chunk.is_empty())
        .collect()
}

// --- 部分の形 ---

fn write_entry(w: &mut Writer, entry: &Entry) {
    match &entry.kind {
        PartKind::Paragraphs(plugin) => {
            w.byte(0);
            w.option(plugin.as_deref(), Writer::text);
        }
        PartKind::Items(plugin) => {
            w.byte(1);
            w.text(plugin);
        }
        PartKind::Trash => w.byte(2),
        PartKind::Recent => w.byte(3),
    }
    w.number(entry.id.number);
    w.number(u64::from(entry.id.index));
    w.option(entry.start.as_ref(), |w, (home, order, id)| {
        w.home(*home);
        w.order(order);
        w.id(id.0);
    });
}

fn read_entry(r: &mut Reader) -> Result<Entry, Error> {
    let kind = match r.byte()? {
        0 => PartKind::Paragraphs(r.option(Reader::text)?),
        1 => PartKind::Items(r.text()?),
        2 => PartKind::Trash,
        3 => PartKind::Recent,
        _ => return Err(Error::Malformed),
    };
    Ok(Entry {
        kind,
        id: PartId {
            number: r.number()?,
            index: r.number()?,
        },
        start: r.option(|r| Ok((r.home()?, r.order()?, r.para()?)))?,
    })
}

fn write_nodes(w: &mut Writer, nodes: &[(&NodeId, &Arc<Node>)]) {
    w.size(nodes.len());
    for (id, node) in nodes {
        w.id(id.0);
        w.kind(&node.kind);
        w.option(node.parent, |w, parent| w.id(parent.0));
        w.order(&node.order);
        w.id(node.placed);
        w.text(&node.title);
        w.flag(node.locked);
        w.option(node.trashed, Writer::id);
        w.size(node.fields.len());
        for (key, value) in &node.fields {
            w.text(key);
            w.blob(value);
        }
    }
}

fn read_node(r: &mut Reader) -> Result<(NodeId, Arc<Node>), Error> {
    let id = r.node()?;
    let node = Node {
        kind: r.kind()?,
        parent: r.option(Reader::node)?,
        order: r.order()?,
        placed: r.id()?,
        title: r.text()?,
        locked: r.flag()?,
        trashed: r.option(Reader::id)?,
        fields: r
            .list(|r| Ok((r.text()?, r.blob()?.to_vec())))?
            .into_iter()
            .collect(),
    };
    Ok((id, Arc::new(node)))
}

/// 動かしていない段落と、作ったままの段落では、同じ id を2度書かない。
const PLACED: u8 = 1;
const MAIN: u8 = 2;
const EDITED: u8 = 4;
const OTHERS: u8 = 8;

fn write_paragraphs(paragraphs: &[(Home, &Arc<Paragraph>)]) -> Vec<u8> {
    let mut w = Writer::new();
    for group in paragraphs.chunk_by(|a, b| a.0 == b.0) {
        w.home(group[0].0);
        w.size(group.len());
        for (_, paragraph) in group {
            write_paragraph(&mut w, paragraph);
        }
    }
    w.bytes
}

fn write_paragraph(w: &mut Writer, paragraph: &Paragraph) {
    let id = paragraph.id.0;
    let moved = paragraph.placed != id;
    let main = paragraph.main.as_ref();
    let edited = main.is_some_and(|main| main.version != id);
    let mut flags = 0;
    for (on, flag) in [
        (moved, PLACED),
        (main.is_some(), MAIN),
        (edited, EDITED),
        (!paragraph.others.is_empty(), OTHERS),
    ] {
        flags |= if on { flag } else { 0 };
    }
    w.byte(flags);
    w.id(id);
    w.order(&paragraph.order);
    if moved {
        w.id(paragraph.placed);
    }
    if let Some(main) = main {
        if edited {
            w.id(main.version);
        }
        w.content(&main.content);
    }
    if !paragraph.others.is_empty() {
        w.size(paragraph.others.len());
        for variant in &paragraph.others {
            w.id(variant.version);
            w.content(&variant.content);
        }
    }
}

fn read_paragraphs(raw: &[u8]) -> Result<Vec<(Home, Arc<Paragraph>)>, Error> {
    let mut r = Reader::new(raw);
    let mut found = Vec::new();
    while !r.is_empty() {
        let home = r.home()?;
        let paragraphs = r.list(read_paragraph)?;
        found.extend(paragraphs.into_iter().map(|p| (home, Arc::new(p))));
    }
    Ok(found)
}

fn read_paragraph(r: &mut Reader) -> Result<Paragraph, Error> {
    let flags = r.byte()?;
    let on = |flag: u8| flags & flag != 0;
    let id = r.id()?;
    let order = r.order()?;
    let placed = if on(PLACED) { r.id()? } else { id };
    let variant = |r: &mut Reader, version: OpId| {
        let content = Arc::new(r.content()?);
        Ok::<_, Error>(Variant { version, content })
    };
    let main = if on(MAIN) {
        let version = if on(EDITED) { r.id()? } else { id };
        Some(variant(r, version)?)
    } else {
        None
    };
    let others = if on(OTHERS) {
        r.list(|r| {
            let version = r.id()?;
            variant(r, version)
        })?
    } else {
        Vec::new()
    };
    Ok(Paragraph {
        id: ParaId(id),
        order,
        placed,
        main,
        others,
    })
}

fn write_trash(state: &State) -> Vec<u8> {
    let mut w = Writer::new();
    w.size(state.loose.len());
    for ((para, version), loose) in &state.loose {
        w.id(para.0);
        w.id(*version);
        w.home(loose.home);
        w.order(&loose.order);
        w.content(&loose.content);
        w.flag(loose.why == Why::Gone);
    }
    w.bytes
}

fn read_loose(r: &mut Reader) -> Result<((ParaId, OpId), Loose), Error> {
    let key = (r.para()?, r.id()?);
    let loose = Loose {
        home: r.home()?,
        order: r.order()?,
        content: Arc::new(r.content()?),
        why: if r.flag()? { Why::Gone } else { Why::Dropped },
    };
    Ok((key, loose))
}

fn write_recent(state: &State) -> Vec<u8> {
    let mut w = Writer::new();
    w.size(state.history.len());
    for ((para, version), (content, at)) in &state.history {
        w.id(para.0);
        w.id(*version);
        w.content(content);
        w.number(*at);
    }
    w.size(state.dead.len());
    for (para, dead) in &state.dead {
        w.id(para.0);
        w.home(dead.home);
        w.order(&dead.order);
        w.number(dead.at);
    }
    w.bytes
}
