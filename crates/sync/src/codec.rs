//! 数を短く書くバイト列の形。記録・まとめ・端末のファイルで共通に使う。

use std::{collections::BTreeMap, ops::Range, sync::Arc};

use model::{
    Attached, Batch, Change, Content, Home, Kind, Last, Mark, MarkKind, NodeId, Op, OpId, Order,
    ParaId, Part, Place, WorkField,
};

use crate::{Error, Stamp};

/// 記録とまとめの形の版。形か、記録を当てる処理を変えたら上げる。
pub(crate) const FORMAT: u8 = 2;

/// id は、直前に書いた id と同じ記録のものなら番号だけを書く。
pub(crate) struct Writer {
    pub bytes: Vec<u8>,
    last: (u16, u32),
}

impl Writer {
    pub fn new() -> Self {
        Self::about(0, 0)
    }

    /// `device` の `seq` 番目の記録を書く。
    pub fn about(device: u16, seq: u32) -> Self {
        Self {
            bytes: Vec::new(),
            last: (device, seq),
        }
    }

    /// id を、`device` の `seq` 番目の記録から見て書き始める。
    pub fn start(&mut self, device: u16, seq: u32) {
        self.last = (device, seq);
    }

    pub fn byte(&mut self, byte: u8) {
        self.bytes.push(byte);
    }

    pub fn flag(&mut self, flag: bool) {
        self.byte(u8::from(flag));
    }

    pub fn number(&mut self, mut number: u64) {
        while number >= 0x80 {
            self.bytes.push(number as u8 | 0x80);
            number >>= 7;
        }
        self.bytes.push(number as u8);
    }

    pub fn size(&mut self, size: usize) {
        self.number(size as u64);
    }

    pub fn blob(&mut self, bytes: &[u8]) {
        self.size(bytes.len());
        self.bytes.extend_from_slice(bytes);
    }

    pub fn text(&mut self, text: &str) {
        self.blob(text.as_bytes());
    }

    pub fn id(&mut self, id: OpId) {
        if (id.device, id.seq) == self.last {
            self.number(0);
        } else {
            self.last = (id.device, id.seq);
            self.number(u64::from(id.device) + 1);
            self.number(u64::from(id.seq));
        }
        self.number(u64::from(id.index));
    }

    pub fn stamp(&mut self, stamp: Stamp) {
        self.number(u64::from(stamp.device));
        self.number(stamp.number);
    }

    pub fn option<T>(&mut self, value: Option<T>, write: impl FnOnce(&mut Self, T)) {
        self.flag(value.is_some());
        if let Some(value) = value {
            write(self, value);
        }
    }

    pub fn order(&mut self, order: &Order) {
        self.size(order.digits().len());
        for digit in order.digits() {
            self.number(u64::from(*digit));
        }
    }

    pub fn home(&mut self, home: Home) {
        self.flag(home.part == Part::Synopsis);
        self.id(home.node.0);
    }

    pub fn kind(&mut self, kind: &Kind) {
        match kind {
            Kind::Chapter => self.byte(0),
            Kind::Episode => self.byte(1),
            Kind::Scene => self.byte(2),
            Kind::Item(plugin) => {
                self.byte(3);
                self.text(plugin);
            }
        }
    }

    fn range(&mut self, range: &Range<usize>) {
        self.size(range.start);
        self.size(range.end - range.start);
    }

    fn mark(&mut self, mark: &Mark) {
        self.range(&mark.range);
        match &mark.kind {
            MarkKind::Emphasis => self.byte(0),
            MarkKind::Upright => self.byte(1),
            MarkKind::Ruby(reading) => {
                self.byte(2);
                self.text(reading);
            }
            MarkKind::Anchor(id) => {
                self.byte(3);
                self.id(*id);
            }
        }
    }

    pub fn content(&mut self, content: &Content) {
        self.text(&content.text);
        self.size(content.marks.len());
        for mark in &content.marks {
            self.mark(mark);
        }
    }

    fn change(&mut self, change: &Change) {
        match change {
            Change::Splice { at, delete, insert } => {
                self.byte(0);
                self.size(*at);
                self.size(*delete);
                self.text(insert);
            }
            Change::Mark(mark) => {
                self.byte(1);
                self.mark(mark);
            }
            Change::Unmark(range) => {
                self.byte(2);
                self.range(range);
            }
        }
    }

    pub fn place(&mut self, place: &Place) {
        self.option(place.parent, |w, parent| w.id(parent.0));
        self.order(&place.order);
    }

    pub fn seen(&mut self, seen: &BTreeMap<u16, Last>) {
        self.size(seen.len());
        for (device, last) in seen {
            self.number(u64::from(*device));
            self.number(u64::from(last.seq));
            self.bytes.extend(last.digest.to_le_bytes());
        }
    }

    pub fn op(&mut self, op: &Op) {
        match op {
            Op::Work(WorkField::Title(title)) => {
                self.byte(0);
                self.text(title);
            }
            Op::Work(WorkField::Horizontal(horizontal)) => {
                self.byte(1);
                self.flag(*horizontal);
            }
            Op::Work(WorkField::Plugin(plugin, on)) => {
                self.byte(2);
                self.text(plugin);
                self.flag(*on);
            }
            Op::CreateNode { kind, place, title } => {
                self.byte(3);
                self.kind(kind);
                self.place(place);
                self.text(title);
            }
            Op::MoveNode { node, place } => {
                self.byte(4);
                self.id(node.0);
                self.place(place);
            }
            Op::Title { node, title } => {
                self.byte(5);
                self.id(node.0);
                self.text(title);
            }
            Op::Lock { node, locked } => {
                self.byte(6);
                self.id(node.0);
                self.flag(*locked);
            }
            Op::Field { node, key, value } => {
                self.byte(7);
                self.id(node.0);
                self.text(key);
                self.option(value.as_deref(), Self::blob);
            }
            Op::Trash { node } => {
                self.byte(8);
                self.id(node.0);
            }
            Op::Restore { node, place } => {
                self.byte(9);
                self.id(node.0);
                self.option(place.as_ref(), Self::place);
            }
            Op::Purge { nodes, texts } => {
                self.byte(10);
                self.size(nodes.len());
                for node in nodes {
                    self.id(node.0);
                }
                self.size(texts.len());
                for (para, version) in texts {
                    self.id(para.0);
                    self.id(*version);
                }
            }
            Op::Insert {
                home,
                order,
                content,
            } => {
                self.byte(11);
                self.home(*home);
                self.order(order);
                self.content(content);
            }
            Op::Edit {
                para,
                from,
                changes,
            } => {
                self.byte(12);
                self.id(para.0);
                self.id(*from);
                self.size(changes.len());
                for change in changes {
                    self.change(change);
                }
            }
            Op::Split {
                para,
                from,
                at,
                order,
            } => {
                self.byte(13);
                self.id(para.0);
                self.id(*from);
                self.size(*at);
                self.order(order);
            }
            Op::Join {
                para,
                from,
                next,
                next_from,
            } => {
                self.byte(14);
                self.id(para.0);
                self.id(*from);
                self.id(next.0);
                self.id(*next_from);
            }
            Op::Remove { para, from } => {
                self.byte(15);
                self.id(para.0);
                self.id(*from);
            }
            Op::MovePara { para, home, order } => {
                self.byte(16);
                self.id(para.0);
                self.home(*home);
                self.order(order);
            }
            Op::Resolve { para, keep, drop } => {
                self.byte(17);
                self.id(para.0);
                self.option(*keep, Self::id);
                self.size(drop.len());
                for version in drop {
                    self.id(*version);
                }
            }
            Op::RestoreText {
                para,
                version,
                home,
                order,
            } => {
                self.byte(18);
                self.id(para.0);
                self.id(*version);
                self.home(*home);
                self.order(order);
            }
            Op::PurgeText { para, version } => {
                self.byte(19);
                self.id(para.0);
                self.id(*version);
            }
            Op::Anchor { places } => {
                self.byte(20);
                self.size(places.len());
                for (para, from, range) in places {
                    self.id(para.0);
                    self.id(*from);
                    self.range(range);
                }
            }
        }
    }

    pub fn batch(&mut self, batch: &Batch) {
        self.attached(&batch.attached);
        self.size(batch.ops.len());
        for op in &batch.ops {
            self.op(op);
        }
    }

    pub fn attached(&mut self, attached: &[Attached]) {
        self.size(attached.len());
        for item in attached {
            self.id(item.para.0);
            self.id(item.version);
            self.home(item.home);
            self.order(&item.order);
            self.content(&item.content);
        }
    }
}

/// 変更の照合値（FNV-1a）。添えた中身や封じ方が変わっても、変更が同じなら同じになる。
///
/// 偽造を防ぐのは暗号の役目で、これは自分の端末どうしの取り違えを見つけるためのもの。
pub(crate) fn digest(ops: &[Op]) -> u64 {
    let mut w = Writer::new();
    for op in ops {
        w.op(op);
    }
    w.bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    last: (u16, u32),
}

type Read<T> = Result<T, Error>;

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self::about(bytes, 0, 0)
    }

    pub fn about(bytes: &'a [u8], device: u16, seq: u32) -> Self {
        Self {
            bytes,
            last: (device, seq),
        }
    }

    pub fn start(&mut self, device: u16, seq: u32) {
        self.last = (device, seq);
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn byte(&mut self) -> Read<u8> {
        let (byte, rest) = self.bytes.split_first().ok_or(Error::Malformed)?;
        self.bytes = rest;
        Ok(*byte)
    }

    pub fn flag(&mut self) -> Read<bool> {
        match self.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::Malformed),
        }
    }

    pub fn number<T: TryFrom<u64>>(&mut self) -> Read<T> {
        let mut number = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            number |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return T::try_from(number).map_err(|_| Error::Malformed);
            }
        }
        Err(Error::Malformed)
    }

    pub fn blob(&mut self) -> Read<&'a [u8]> {
        let size = self.number()?;
        let (blob, rest) = self.bytes.split_at_checked(size).ok_or(Error::Malformed)?;
        self.bytes = rest;
        Ok(blob)
    }

    pub fn text(&mut self) -> Read<String> {
        let text = str::from_utf8(self.blob()?).map_err(|_| Error::Malformed)?;
        Ok(text.to_owned())
    }

    pub fn list<T>(&mut self, mut read: impl FnMut(&mut Self) -> Read<T>) -> Read<Vec<T>> {
        let size: usize = self.number()?;
        // どの要素も1バイト以上ある
        if size > self.bytes.len() {
            return Err(Error::Malformed);
        }
        // 件数は信じず、読めた分だけ場所を広げる。広げられなくても、落ちずにエラーにする
        let mut items = Vec::new();
        for _ in 0..size {
            let item = read(self)?;
            items.try_reserve(1).map_err(|_| Error::Malformed)?;
            items.push(item);
        }
        Ok(items)
    }

    pub fn option<T>(&mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<Option<T>> {
        Ok(if self.flag()? {
            Some(read(self)?)
        } else {
            None
        })
    }

    pub fn id(&mut self) -> Read<OpId> {
        let device: u32 = self.number()?;
        if let Some(device) = device.checked_sub(1) {
            let device = u16::try_from(device).map_err(|_| Error::Malformed)?;
            self.last = (device, self.number()?);
        }
        Ok(OpId {
            device: self.last.0,
            seq: self.last.1,
            index: self.number()?,
        })
    }

    pub fn stamp(&mut self) -> Read<Stamp> {
        Ok(Stamp {
            device: self.number()?,
            number: self.number()?,
        })
    }

    pub fn para(&mut self) -> Read<ParaId> {
        Ok(ParaId(self.id()?))
    }

    pub fn node(&mut self) -> Read<NodeId> {
        Ok(NodeId(self.id()?))
    }

    pub fn order(&mut self) -> Read<Order> {
        Ok(Order::from_digits(self.list(Self::number)?))
    }

    pub fn home(&mut self) -> Read<Home> {
        let part = if self.flag()? {
            Part::Synopsis
        } else {
            Part::Body
        };
        let node = self.node()?;
        Ok(Home { node, part })
    }

    pub fn kind(&mut self) -> Read<Kind> {
        Ok(match self.byte()? {
            0 => Kind::Chapter,
            1 => Kind::Episode,
            2 => Kind::Scene,
            3 => Kind::Item(self.text()?),
            _ => return Err(Error::Malformed),
        })
    }

    fn range(&mut self) -> Read<Range<usize>> {
        let start: usize = self.number()?;
        let size: usize = self.number()?;
        Ok(start..start.checked_add(size).ok_or(Error::Malformed)?)
    }

    fn mark(&mut self) -> Read<Mark> {
        let range = self.range()?;
        let kind = match self.byte()? {
            0 => MarkKind::Emphasis,
            1 => MarkKind::Upright,
            2 => MarkKind::Ruby(self.text()?),
            3 => MarkKind::Anchor(self.id()?),
            _ => return Err(Error::Malformed),
        };
        Ok(Mark { range, kind })
    }

    pub fn content(&mut self) -> Read<Content> {
        let content = Content {
            text: self.text()?,
            marks: self.list(Self::mark)?,
        };
        if content.is_valid() {
            Ok(content)
        } else {
            Err(Error::Malformed)
        }
    }

    fn change(&mut self) -> Read<Change> {
        Ok(match self.byte()? {
            0 => Change::Splice {
                at: self.number()?,
                delete: self.number()?,
                insert: self.text()?,
            },
            1 => Change::Mark(self.mark()?),
            2 => Change::Unmark(self.range()?),
            _ => return Err(Error::Malformed),
        })
    }

    pub fn place(&mut self) -> Read<Place> {
        Ok(Place {
            parent: self.option(Self::node)?,
            order: self.order()?,
        })
    }

    pub fn seen(&mut self) -> Read<BTreeMap<u16, Last>> {
        let seen = self.list(|r| {
            let (device, seq) = (r.number()?, r.number()?);
            let (digest, rest) = r.bytes.split_first_chunk().ok_or(Error::Malformed)?;
            r.bytes = rest;
            let digest = u64::from_le_bytes(*digest);
            Ok((device, Last { seq, digest }))
        })?;
        Ok(seen.into_iter().collect())
    }

    pub fn op(&mut self) -> Read<Op> {
        Ok(match self.byte()? {
            0 => Op::Work(WorkField::Title(self.text()?)),
            1 => Op::Work(WorkField::Horizontal(self.flag()?)),
            2 => Op::Work(WorkField::Plugin(self.text()?, self.flag()?)),
            3 => Op::CreateNode {
                kind: self.kind()?,
                place: self.place()?,
                title: self.text()?,
            },
            4 => Op::MoveNode {
                node: self.node()?,
                place: self.place()?,
            },
            5 => Op::Title {
                node: self.node()?,
                title: self.text()?,
            },
            6 => Op::Lock {
                node: self.node()?,
                locked: self.flag()?,
            },
            7 => Op::Field {
                node: self.node()?,
                key: self.text()?,
                value: self.option(|r| Ok(r.blob()?.to_vec()))?,
            },
            8 => Op::Trash { node: self.node()? },
            9 => Op::Restore {
                node: self.node()?,
                place: self.option(Self::place)?,
            },
            10 => Op::Purge {
                nodes: self.list(Self::node)?,
                texts: self.list(|r| Ok((r.para()?, r.id()?)))?,
            },
            11 => Op::Insert {
                home: self.home()?,
                order: self.order()?,
                content: self.content()?,
            },
            12 => Op::Edit {
                para: self.para()?,
                from: self.id()?,
                changes: self.list(Self::change)?,
            },
            13 => Op::Split {
                para: self.para()?,
                from: self.id()?,
                at: self.number()?,
                order: self.order()?,
            },
            14 => Op::Join {
                para: self.para()?,
                from: self.id()?,
                next: self.para()?,
                next_from: self.id()?,
            },
            15 => Op::Remove {
                para: self.para()?,
                from: self.id()?,
            },
            16 => Op::MovePara {
                para: self.para()?,
                home: self.home()?,
                order: self.order()?,
            },
            17 => Op::Resolve {
                para: self.para()?,
                keep: self.option(Self::id)?,
                drop: self.list(Self::id)?,
            },
            18 => Op::RestoreText {
                para: self.para()?,
                version: self.id()?,
                home: self.home()?,
                order: self.order()?,
            },
            19 => Op::PurgeText {
                para: self.para()?,
                version: self.id()?,
            },
            20 => Op::Anchor {
                places: self.list(|r| Ok((r.para()?, r.id()?, r.range()?)))?,
            },
            _ => return Err(Error::Malformed),
        })
    }

    pub fn attached(&mut self) -> Read<Vec<Attached>> {
        self.list(|r| {
            Ok(Attached {
                para: r.para()?,
                version: r.id()?,
                home: r.home()?,
                order: r.order()?,
                content: Arc::new(r.content()?),
            })
        })
    }

    pub fn batch(&mut self, device: u16, seq: u32) -> Read<Batch> {
        let attached = self.attached()?;
        let ops = self.list(Self::op)?;
        Ok(Batch {
            device,
            seq,
            digest: digest(&ops),
            attached,
            ops,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 件数の分の場所を先に取ると、確保できずに落ちる。
    #[test]
    fn a_list_does_not_trust_its_count() {
        const COUNT: usize = 1 << 26;
        let mut w = Writer::new();
        w.size(COUNT);
        w.bytes.resize(w.bytes.len() + COUNT, 0);
        let found = Reader::new(&w.bytes).list(|_| Err::<[u64; 1 << 13], _>(Error::Malformed));
        assert_eq!(found.err(), Some(Error::Malformed));

        // 残りの長さを超える件数は、1つも読まない
        w.bytes.pop();
        let found = Reader::new(&w.bytes).list(|_| -> Read<()> { panic!("読もうとした") });
        assert_eq!(found, Err(Error::Malformed));
    }
}
