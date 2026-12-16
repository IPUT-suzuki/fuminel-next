//! まとめの形。木と題名の部分（[`Head`]）と、約64KB ずつの部分からなる。

use std::{collections::BTreeMap, sync::Arc};

use model::{
    Content, Dead, Home, Kind, Last, Loose, Node, NodeId, OpId, Order, ParaId, Paragraph, State,
    Variant, Why, Work,
};

use crate::{
    Blob, Error, Stamp,
    codec::{FORMAT, Reader, Writer},
    pack::{pack, unpack},
};

/// 1つの部分の目安の大きさ（圧縮する前）。
const TARGET: usize = 64 << 10;
/// これを超えたら分ける。
const LARGEST: usize = 96 << 10;
/// 隣と合わせてこれより小さければ、1つにする。
const SMALLEST: usize = 48 << 10;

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
    /// 封じた番号。中身が同じ間は、同じものを使い回す
    id: Stamp,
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
    head: Blob,
    parts: Vec<Part>,
}

/// 木と題名の部分。これだけで木を出せて、場面に要る部分が分かる。
#[derive(Clone, Debug)]
pub struct Head {
    pub number: u64,
    pub floor: u64,
    pub seen: BTreeMap<u16, Last>,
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
        let head = Self {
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
        };
        if State::has_cycle(&head.nodes) {
            return Err(Error::Malformed);
        }
        Ok(head)
    }

    pub fn parts(&self) -> impl Iterator<Item = (Stamp, &PartKind)> {
        self.parts.iter().map(|entry| (entry.id, &entry.kind))
    }

    /// 節の文章が入っている部分。
    pub fn parts_of(&self, node: NodeId) -> Vec<Stamp> {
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
    /// 新しく封じる部分ごとに、`stamp` から番号を取る。
    /// 作ったものを開き直し、元と同じ中身になることまで確かめる。
    pub fn make(
        state: &State,
        number: u64,
        floor: u64,
        previous: Option<&Self>,
        stamp: &mut dyn FnMut() -> Stamp,
    ) -> Result<Self, Error> {
        let mut pruned = state.clone();
        pruned.prune(floor);
        let state = &pruned;
        let old = previous.map_or(&[][..], |previous| &previous.parts);
        let mut builder = Builder {
            old,
            parts: Vec::new(),
            stamp,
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
            let starts = old
                .iter()
                .filter(|part| part.entry.kind == kind)
                .filter_map(|part| part.entry.start.as_ref());
            for chunk in chunks(paragraphs, starts, paragraph_reached, paragraph_size) {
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
        let loose: Vec<_> = state.loose.iter().collect();
        let starts = builder.starts(&PartKind::Trash, first_loose);
        for chunk in chunks(&loose, starts, loose_reached, loose_size) {
            builder.add(PartKind::Trash, None, write_trash(chunk));
        }
        let history = state
            .history
            .iter()
            .map(|(key, kept)| Recent::History(key, kept));
        let dead = state
            .dead
            .iter()
            .map(|(para, dead)| Recent::Dead(para, dead));
        let recent: Vec<_> = history.chain(dead).collect();
        let starts = builder.starts(&PartKind::Recent, first_recent);
        for chunk in chunks(&recent, starts, recent_reached, recent_size) {
            builder.add(PartKind::Recent, None, write_recent(chunk));
        }

        let Builder { parts, stamp, .. } = builder;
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
            head: (stamp(), pack(&w.bytes)),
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
    pub fn read(head: Blob, parts: Vec<Blob>) -> Result<Self, Error> {
        let parsed = Head::read(&head.1)?;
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

    pub fn head(&self) -> &Blob {
        &self.head
    }

    pub fn parts(&self) -> impl Iterator<Item = (Stamp, &[u8])> {
        self.parts
            .iter()
            .map(|part| (part.entry.id, &part.packed[..]))
    }

    /// 全部を読んで、記録を当てられる形にする。
    pub fn state(&self) -> Result<State, Error> {
        let head = Head::read(&self.head.1)?;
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
                PartKind::Trash => state.loose.extend(r.list(read_loose)?),
                PartKind::Recent => {
                    state.history.extend(r.list(read_history)?);
                    state.dead.extend(r.list(read_dead)?);
                }
            }
        }
        if State::has_cycle(&state.nodes) {
            return Err(Error::Malformed);
        }
        Ok(state)
    }
}

struct Builder<'a> {
    old: &'a [Part],
    parts: Vec<Part>,
    stamp: &'a mut dyn FnMut() -> Stamp,
}

impl Builder<'_> {
    /// 前の同じ種類の部分の切れ目。`first` は、部分の中身から最初の項目の鍵を読む。
    fn starts<K>(&self, kind: &PartKind, first: fn(&[u8]) -> Option<K>) -> impl Iterator<Item = K> {
        let parts = self.old.iter().filter(|part| part.entry.kind == *kind);
        parts.filter_map(move |part| first(&part.raw))
    }

    fn add(&mut self, kind: PartKind, start: Option<Key>, raw: Vec<u8>) {
        let same = self
            .old
            .iter()
            .find(|part| part.entry.kind == kind && *part.raw == *raw);
        self.parts.push(match same {
            Some(part) => part.clone(),
            None => {
                let id = (self.stamp)();
                Part {
                    entry: Entry { id, kind, start },
                    packed: pack(&raw).into(),
                    raw: raw.into(),
                }
            }
        });
    }
}

/// 並んだ項目を部分に分ける。前の切れ目を保ち、直した所の近くだけが変わるようにする。
///
/// `starts` は前の部分の最初の項目の鍵。鍵の順に並んでいる前提で使うが、
/// 並んでいなくても、止まったり項目を落としたりはしない。
/// `reached(鍵, 項目)` は、項目が鍵の位置かその後ろにあるとき真。
/// `size` は項目の大きさ（圧縮する前の見積もり）。1項目は途中で分けない。
fn chunks<T, K>(
    items: &[T],
    starts: impl IntoIterator<Item = K>,
    reached: impl Fn(&K, &T) -> bool,
    size: impl Fn(&T) -> usize,
) -> Vec<&[T]> {
    let mut cuts = starts.into_iter().peekable();
    // (始まり, 大きさ)
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let mut cut = pieces.is_empty();
        while cuts.next_if(|start| reached(start, item)).is_some() {
            cut = true;
        }
        if cut {
            pieces.push((index, 0));
        }
        pieces.last_mut().expect("最初の項目で必ず作る").1 += size(item);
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
            let end = pieces.get(at + 1).map_or(items.len(), |next| next.0);
            let mut filled = 0;
            for (index, item) in (*start..end).zip(&items[*start..end]) {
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
    let ends = ends.chain([items.len()]);
    let ranges = starts.iter().zip(ends);
    ranges
        .map(|((start, _), end)| &items[*start..end])
        .filter(|chunk| !chunk.is_empty())
        .collect()
}

type Paragraphed<'a> = (Home, &'a Arc<Paragraph>);

fn paragraph_reached((home, order, id): &&Key, (at, paragraph): &Paragraphed) -> bool {
    (*home, order, *id) <= (*at, &paragraph.order, paragraph.id)
}

fn paragraph_size((_, paragraph): &Paragraphed) -> usize {
    24 + paragraph
        .variants()
        .map(|v| content_size(&v.content))
        .sum::<usize>()
}

/// 文字のバイト数と、飾り1つ16バイト。
fn content_size(content: &Content) -> usize {
    content.text.len() + content.marks.len() * 16
}

type LooseKey = (ParaId, OpId);

fn loose_reached(start: &LooseKey, (key, _): &(&LooseKey, &Loose)) -> bool {
    start <= *key
}

fn loose_size((_, loose): &(&LooseKey, &Loose)) -> usize {
    48 + content_size(&loose.content)
}

/// 前の `Trash` の部分の、最初の項目の鍵。読めなければ、切れ目は無いものとする。
fn first_loose(raw: &[u8]) -> Option<LooseKey> {
    let mut r = Reader::new(raw);
    if r.number::<usize>().ok()? == 0 {
        return None;
    }
    Some((r.para().ok()?, r.id().ok()?))
}

/// 少し前の版の並びの中の位置。`history` が先、`dead` が後。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Spot {
    History(ParaId, OpId),
    Dead(ParaId),
}

/// 少し前の版の部分の項目。
enum Recent<'a> {
    History(&'a LooseKey, &'a (Arc<Content>, u64)),
    Dead(&'a ParaId, &'a Dead),
}

impl Recent<'_> {
    fn spot(&self) -> Spot {
        match self {
            Recent::History((para, version), _) => Spot::History(*para, *version),
            Recent::Dead(para, _) => Spot::Dead(**para),
        }
    }
}

fn recent_reached(start: &Spot, item: &Recent) -> bool {
    *start <= item.spot()
}

fn recent_size(item: &Recent) -> usize {
    match item {
        Recent::History(_, (content, _)) => 48 + content_size(content),
        Recent::Dead(..) => 48,
    }
}

/// 前の `Recent` の部分の、最初の項目の位置。読めなければ、切れ目は無いものとする。
fn first_recent(raw: &[u8]) -> Option<Spot> {
    let mut r = Reader::new(raw);
    if r.number::<usize>().ok()? > 0 {
        return Some(Spot::History(r.para().ok()?, r.id().ok()?));
    }
    if r.number::<usize>().ok()? > 0 {
        return Some(Spot::Dead(r.para().ok()?));
    }
    None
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
    w.stamp(entry.id);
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
        id: r.stamp()?,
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

fn write_trash(items: &[(&LooseKey, &Loose)]) -> Vec<u8> {
    let mut w = Writer::new();
    w.size(items.len());
    for ((para, version), loose) in items {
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

/// `history` の項目、`dead` の項目の順に並んだ項目を書く。片方が0個でもよい。
fn write_recent(items: &[Recent]) -> Vec<u8> {
    let history = items
        .iter()
        .filter(|item| matches!(item, Recent::History(..)));
    let dead = items.iter().filter(|item| matches!(item, Recent::Dead(..)));
    let mut w = Writer::new();
    w.size(history.clone().count());
    for item in history {
        if let Recent::History((para, version), (content, at)) = item {
            w.id(para.0);
            w.id(*version);
            w.content(content);
            w.number(*at);
        }
    }
    w.size(dead.clone().count());
    for item in dead {
        if let Recent::Dead(para, dead) = item {
            w.id(para.0);
            w.home(dead.home);
            w.order(&dead.order);
            w.number(dead.at);
        }
    }
    w.bytes
}

fn read_history(r: &mut Reader) -> Result<(LooseKey, (Arc<Content>, u64)), Error> {
    let key = (r.para()?, r.id()?);
    Ok((key, (Arc::new(r.content()?), r.number()?)))
}

fn read_dead(r: &mut Reader) -> Result<(ParaId, Dead), Error> {
    let para = r.para()?;
    let (home, order, at) = (r.home()?, r.order()?, r.number()?);
    Ok((para, Dead { home, order, at }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(starts: &[u32], count: u32, size: usize) -> Vec<Vec<u32>> {
        let items: Vec<u32> = (0..count).collect();
        let parts = chunks(&items, starts.iter().copied(), |s, i| s <= i, |_| size);
        parts.into_iter().map(<[u32]>::to_vec).collect()
    }

    /// 前の切れ目が順に並んでいなくても、止まらず、項目を落とさず、重ねもしない。
    #[test]
    fn chunks_keep_every_item_when_the_old_cuts_are_out_of_order() {
        for starts in [
            vec![],
            vec![30, 10, 20],
            vec![90, 5, 5, 1000],
            vec![0, 0, 0],
            vec![99, 98, 97, 0],
        ] {
            for size in [1, 5_000, 70_000, 200_000] {
                let parts = cut(&starts, 100, size);
                let all: Vec<u32> = parts.concat();
                assert_eq!(all, (0..100).collect::<Vec<_>>(), "{starts:?} {size}");
                assert!(parts.iter().all(|part| !part.is_empty()));
            }
        }
    }

    #[test]
    fn chunks_of_nothing_is_nothing() {
        assert!(cut(&[1, 2], 0, 10).is_empty());
    }

    /// 読めない部分から、切れ目は読まない。
    #[test]
    fn a_broken_part_gives_no_cut() {
        for raw in [&[][..], &[0], &[1], &[1, 0x80], &[0xff; 20], &[0, 3]] {
            assert!(first_loose(raw).is_none(), "{raw:?}");
            assert!(first_recent(raw).is_none(), "{raw:?}");
        }
    }
}
