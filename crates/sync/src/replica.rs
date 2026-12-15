use std::{collections::HashSet, sync::Arc};

use model::{Attached, Batch, DeviceId, Event, Op, OpId, State};

use crate::{
    Blob, Error, Record, Sealed, Snapshot, Stamp, ToDevice, ToServer, Upload,
    codec::{Reader, Writer, digest},
    file::{Entry, Start, frame, frames, read_entries, read_start, write_entries, write_start},
};

/// まだ確定していない記録。
#[derive(Clone)]
struct Waiting {
    record: Record,
    sealed: Arc<Sealed>,
    /// サーバーが付けた仮の番号
    number: Option<u64>,
    sent: bool,
}

/// 書いている途中の保存。書き終えたときに、ここにある分だけを済みにする。
#[derive(Clone)]
struct Saving {
    /// `unsaved` の始めからの数
    entries: usize,
    stamped: u64,
}

/// 端末に保存するもの。
#[derive(Clone, Debug)]
pub enum Save {
    /// 今のファイルの後ろに足す
    Append(Vec<u8>),
    /// 部分のファイルと新しいファイルを書ききってから、今のファイルと入れ替える
    Rewrite { file: Vec<u8>, parts: Vec<Blob> },
}

/// 端末から読んだもの。
#[derive(Clone, Debug)]
pub struct Stored {
    pub file: Vec<u8>,
    pub parts: Vec<Blob>,
}

/// 1つの作品の、1台の端末での姿。
///
/// 確定した記録だけを当てた状態と、その上に仮の記録・送っていない記録・書きかけを
/// 当てた画面用の状態を持つ。後から番号が変わったら、確定した状態から当て直す。
#[derive(Clone)]
pub struct Replica {
    device: DeviceId,
    confirmed: State,
    /// `confirmed` に当てた最後の番号
    number: u64,
    /// 1つ前に確定の知らせを受けたときの番号
    previous: u64,
    /// これより前を元にした記録は、サーバーが受けない
    floor: u64,
    /// `snapshot` のあとに確定した記録
    log: Vec<(u64, Arc<Sealed>)>,
    /// 番号の付いたものが先、付いていないものが後
    waiting: Vec<Waiting>,
    draft: Option<Record>,
    view: State,
    /// 端末のファイルの土台にしているまとめ
    snapshot: Option<Snapshot>,
    /// 送ろうとしているか、送って返事を待っているまとめ
    offered: Option<Snapshot>,
    /// 番号を保存し終えたら送るまとめ
    upload: Option<Upload>,
    /// 封じるのに使った最後の番号
    stamped: u64,
    /// 封じたもののうち、ここまでは端末に残っている。これより後のものは送らない
    durable: u64,
    /// サーバーの今のまとめの番号
    latest: Option<u64>,
    online: bool,
    /// 断られたので、送り直す前に [`ToServer::Resume`] を送る
    resume: bool,
    /// 同期を止めた理由。開き直すまで、送りも受け取りもしない
    stopped: Option<Error>,
    unsaved: Vec<Entry>,
    saving: Option<Saving>,
    rewrite: bool,
    stale: bool,
    events: Vec<Event>,
}

impl Waiting {
    fn new(record: Record, sealed: Sealed) -> Self {
        Self {
            record,
            sealed: Arc::new(sealed),
            number: None,
            sent: false,
        }
    }
}

impl Replica {
    /// 新しく始める。`now` は [`Self::open`] と同じ。
    pub fn new(device: DeviceId, now: u64) -> Self {
        Self {
            device,
            confirmed: State::default(),
            number: 0,
            previous: 0,
            floor: 0,
            log: Vec::new(),
            waiting: Vec::new(),
            draft: None,
            view: State::default(),
            snapshot: None,
            offered: None,
            upload: None,
            stamped: now,
            durable: now,
            latest: None,
            online: false,
            resume: false,
            stopped: None,
            unsaved: Vec::new(),
            saving: None,
            rewrite: true,
            stale: false,
            events: Vec::new(),
        }
    }

    // --- 見る ---

    pub fn device(&self) -> DeviceId {
        self.device
    }

    /// 画面に出す状態。
    pub fn view(&self) -> &State {
        &self.view
    }

    /// 確定した記録だけを当てた状態。
    pub fn confirmed(&self) -> &State {
        &self.confirmed
    }

    pub fn number(&self) -> u64 {
        self.number
    }

    pub fn floor(&self) -> u64 {
        self.floor
    }

    /// 送っていない変更も、確定を待つ記録も無いか。
    pub fn is_settled(&self) -> bool {
        self.waiting.is_empty() && self.draft.is_none()
    }

    /// 同期を止めた理由。手元の変更は残っていて、書き続けることもできる。
    pub fn stopped(&self) -> Option<&Error> {
        self.stopped.as_ref()
    }

    /// 確定した記録を当てたときの知らせを受け取る。
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    // --- 書く ---

    /// 変更を1つ書く。続けて打った文字は1つの変更にまとめる。
    pub fn push(&mut self, op: Op) -> Result<OpId, Error> {
        let (id, _) = self.next_op(&op);
        let mut events = Vec::new();
        self.view.apply_op(id, &op, u64::MAX, &mut events);
        if events.contains(&Event::Broken(id)) {
            return Err(Error::Malformed);
        }
        self.unsaved.push(Entry::Op(op.clone()));
        self.add_to_draft(op);
        Ok(id)
    }

    /// 次の変更の id と、前の変更にまとめるか。
    fn next_op(&self, op: &Op) -> (OpId, bool) {
        let mut id = OpId {
            device: self.device,
            seq: self.next_seq(),
            index: 0,
        };
        let Some(draft) = &self.draft else {
            return (id, false);
        };
        id.index = draft.batch.ops.len() as u32;
        if let (Some(Op::Edit { para: last, .. }), Op::Edit { para, from, .. }) =
            (draft.batch.ops.last(), op)
        {
            let before = OpId {
                index: id.index - 1,
                ..id
            };
            if last == para && *from == before {
                return (before, true);
            }
        }
        (id, false)
    }

    /// 書きかけか、次に作る記録の番号。
    fn next_seq(&self) -> u32 {
        match &self.draft {
            Some(draft) => draft.batch.seq,
            None => self.last_seq() + 1,
        }
    }

    /// 閉じた記録の、最後の番号。
    fn last_seq(&self) -> u32 {
        let own = self.waiting.iter().map(|waiting| waiting.record.id());
        let own = own.filter(|(device, _)| *device == self.device);
        let confirmed = self.confirmed.seen.get(&self.device);
        let confirmed = confirmed.map(|last| last.seq);
        own.map(|(_, seq)| seq).chain(confirmed).max().unwrap_or(0)
    }

    fn draft_mut(&mut self) -> &mut Record {
        let (device, seq, base) = (self.device, self.next_seq(), self.number);
        self.draft.get_or_insert_with(|| Record {
            base,
            batch: Batch {
                device,
                seq,
                digest: 0,
                attached: Vec::new(),
                ops: Vec::new(),
            },
        })
    }

    fn add_to_draft(&mut self, op: Op) {
        let (_, joins) = self.next_op(&op);
        let ops = &mut self.draft_mut().batch.ops;
        match (ops.last_mut(), op) {
            (Some(Op::Edit { changes, .. }), Op::Edit { changes: more, .. }) if joins => {
                for change in more {
                    if !changes.last_mut().is_some_and(|last| last.absorb(&change)) {
                        changes.push(change);
                    }
                }
            }
            (_, op) => ops.push(op),
        }
    }

    /// 書きかけを1つの記録として閉じ、送れるようにする。
    pub fn seal(&mut self) {
        if let Some(mut record) = self.draft.take() {
            record.batch.digest = digest(&record.batch.ops);
            let last = self.view.seen.entry(self.device).or_default();
            *last = last.then(record.batch.seq, record.batch.digest);
            let sealed = record.seal(self.stamp());
            self.unsaved.push(Entry::Seal(sealed.clone()));
            self.waiting.push(Waiting::new(record, sealed));
        }
    }

    fn stamp(&mut self) -> Stamp {
        self.stamped += 1;
        Stamp {
            device: self.device,
            number: self.stamped,
        }
    }

    // --- 端末に保存する ---

    /// 保存するもの。電源が落ちても残る所まで書けたら [`Self::saved`] を、
    /// 書けなかったら [`Self::save_failed`] を呼ぶ。
    ///
    /// 書いている間に足した変更は、次の保存に入る。書き終えるまでは、次の保存を渡さない。
    pub fn to_save(&mut self) -> Option<Save> {
        if self.saving.is_some() || !self.has_unsaved() {
            return None;
        }
        self.saving = Some(Saving {
            entries: self.unsaved.len(),
            stamped: self.stamped,
        });
        if std::mem::take(&mut self.rewrite) {
            let (head, parts) = match &self.snapshot {
                Some(snapshot) => {
                    let parts = snapshot.parts().map(|(id, bytes)| (id, bytes.to_vec()));
                    (Some(snapshot.head().clone()), parts.collect())
                }
                None => (None, Vec::new()),
            };
            let start = Start {
                device: self.device,
                stamped: self.stamped,
                head,
                parts: parts.iter().map(|(id, _)| *id).collect(),
                entries: self.entries(),
            };
            let file = frame(&write_start(&start));
            return Some(Save::Rewrite { file, parts });
        }
        let mut w = Writer::new();
        write_entries(&mut w, &self.unsaved);
        Some(Save::Append(frame(&w.bytes)))
    }

    /// まだ端末に書き始めていない変更があるか。
    pub fn has_unsaved(&self) -> bool {
        self.rewrite || !self.unsaved.is_empty()
    }

    /// 直前の [`Self::to_save`] の分が、電源が落ちても残る所まで書けた。
    pub fn saved(&mut self) {
        if let Some(saving) = self.saving.take() {
            self.unsaved.drain(..saving.entries);
            self.durable = saving.stamped;
        }
    }

    /// 直前の [`Self::to_save`] の分を書けなかった。
    ///
    /// ファイルの終わりに書きかけが残っているかもしれないので、次は全部を書き直す。
    pub fn save_failed(&mut self) {
        if self.saving.take().is_some() {
            self.rewrite = true;
        }
    }

    /// `snapshot` から今の状態になるまでの出来事。
    fn entries(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        for (number, sealed) in &self.log {
            entries.push(Entry::Got((**sealed).clone()));
            entries.push(Entry::Confirm {
                number: *number,
                device: sealed.device,
                seq: sealed.seq,
            });
        }
        let waiting = self.waiting.iter();
        entries.extend(waiting.map(|waiting| Entry::Got((*waiting.sealed).clone())));
        if let Some(draft) = &self.draft {
            entries.push(Entry::Rebase {
                base: draft.base,
                attached: draft.batch.attached.clone(),
            });
            entries.extend(draft.batch.ops.iter().cloned().map(Entry::Op));
        }
        entries
    }

    /// ファイルを開くのに要る、まとめの部分。
    pub fn parts_needed(file: &[u8]) -> Result<Vec<Stamp>, Error> {
        let (frames, _) = frames(file)?;
        let first = frames.first().ok_or(Error::Malformed)?;
        Ok(read_start(first)?.parts)
    }

    /// ファイルから開く。正しく読めた長さも返す。ファイルはその長さに切ってから足す。
    ///
    /// `now` は今の時刻（1970年からのマイクロ秒）。封じる番号を、ここまで進めてから使う。
    /// ファイルが前の状態に戻っていると、保存してある番号の次は、もう使っているかもしれない。
    /// 番号は1回封じるごとに1つしか進まないので、時刻を追い越すことはない。
    pub fn open(stored: Stored, now: u64) -> Result<(Self, usize), Error> {
        let (frames, size) = frames(&stored.file)?;
        let (first, rest) = frames.split_first().ok_or(Error::Malformed)?;
        let start = read_start(first)?;
        let mut replica = Self::new(start.device, start.stamped);
        replica.rewrite = false;
        if let Some(head) = start.head {
            let snapshot = Snapshot::read(head, stored.parts)?;
            replica.confirmed = snapshot.state()?;
            replica.number = snapshot.number;
            replica.previous = snapshot.number;
            replica.floor = snapshot.floor;
            replica.latest = Some(snapshot.number);
            replica.snapshot = Some(snapshot);
        }
        for entry in start.entries {
            replica.load(entry)?;
        }
        for payload in rest {
            for entry in read_entries(&mut Reader::new(payload))? {
                replica.load(entry)?;
            }
        }
        replica.stamped = replica.stamped.max(now);
        replica.durable = replica.stamped;
        replica.events.clear();
        replica.rebuild();
        Ok((replica, size))
    }

    fn load(&mut self, entry: Entry) -> Result<(), Error> {
        match entry {
            Entry::Op(op) => self.add_to_draft(op),
            Entry::Seal(sealed) => {
                self.draft = None;
                self.load_sealed(sealed)?;
            }
            Entry::Stamped(number) => self.stamped = self.stamped.max(number),
            Entry::Rebase { base, attached } => {
                let draft = self.draft_mut();
                draft.base = base;
                draft.batch.attached = attached;
            }
            Entry::Got(sealed) => self.load_sealed(sealed)?,
            Entry::Confirm {
                number,
                device,
                seq,
            } => {
                let at = self.position((device, seq)).ok_or(Error::Malformed)?;
                let waiting = self.waiting.remove(at);
                self.settle(number, waiting);
            }
        }
        Ok(())
    }

    fn load_sealed(&mut self, sealed: Sealed) -> Result<(), Error> {
        if sealed.stamp.device == self.device {
            self.stamped = self.stamped.max(sealed.stamp.number);
        }
        let new = Waiting::new(Record::open(&sealed)?, sealed);
        match self.position(new.record.id()) {
            Some(at) => self.waiting[at] = new,
            None => self.waiting.push(new),
        }
        Ok(())
    }

    // --- 同期 ---

    /// つなぐときに送るもの。
    pub fn connect(&self) -> ToServer {
        ToServer::Connect {
            number: self.number,
        }
    }

    /// 接続が切れた。仮の番号はすべて無かったことにする。
    pub fn disconnected(&mut self) {
        self.online = false;
        self.resume = false;
        (self.offered, self.upload) = (None, None);
        for waiting in &mut self.waiting {
            waiting.number = None;
            waiting.sent = false;
        }
    }

    /// 送る記録とまとめ。自分で封じたものは、端末に保存し終えてから送る。
    ///
    /// サーバーが落ちて消えたほかの端末の記録も、番号の順に送り直す。自分の記録は
    /// その上に書いたものかもしれず、先に届かないと当てられない。
    pub fn outgoing(&mut self) -> Vec<ToServer> {
        if !self.online {
            return Vec::new();
        }
        let mut outgoing = Vec::new();
        if std::mem::take(&mut self.resume) {
            outgoing.push(ToServer::Resume);
        }
        let (device, durable) = (self.device, self.durable);
        let kept = |stamp: Stamp| stamp.device != device || stamp.number <= durable;
        for waiting in self.waiting.iter_mut().filter(|w| w.number.is_none()) {
            // 順番を保つため、保存していないものの後ろも待つ
            if !kept(waiting.sealed.stamp) {
                break;
            }
            if !std::mem::replace(&mut waiting.sent, true) {
                outgoing.push(ToServer::Send((*waiting.sealed).clone()));
            }
        }
        // 頭の部分は最後に封じるので、これが残っていれば全部残っている
        let upload = self.upload.take_if(|upload| kept(upload.head.0));
        outgoing.extend(upload.map(ToServer::Upload));
        outgoing
    }

    /// サーバーから届いたものを取り込む。
    ///
    /// 失敗したら、この作品の同期を止める。手元の変更は残り、開き直すまで何も送らない。
    pub fn receive(&mut self, message: ToDevice) -> Result<(), Error> {
        if let Some(error) = &self.stopped {
            return Err(error.clone());
        }
        // 途中で失敗したときに、取り込む前へ戻せるようにする。中身は共有しているので軽い
        let light = matches!(
            message,
            ToDevice::Record(..) | ToDevice::Accepted { .. } | ToDevice::Confirmed(_)
        );
        let before = (!light).then(|| self.clone());
        let result = self.take_in(message);
        if let Err(error) = &result {
            if let Some(before) = before {
                let stamped = self.stamped;
                *self = before;
                self.stamped = stamped;
            }
            self.disconnected();
            self.stopped = Some(error.clone());
        }
        if self.stale {
            self.rebuild();
        }
        result
    }

    fn take_in(&mut self, message: ToDevice) -> Result<(), Error> {
        match message {
            ToDevice::Welcome {
                snapshot,
                latest,
                floor,
                records,
                confirmed,
                stamped,
            } => {
                // 端末のデータが前に戻っている。このまま封じると、同じ番号を2度使う
                if stamped > self.stamped {
                    return Err(Error::IdentityReused);
                }
                self.latest = latest;
                if let Some((head, parts)) = snapshot {
                    self.adopt(Snapshot::read(head, parts)?)?;
                }
                self.raise_floor(floor)?;
                for (number, sealed) in records {
                    self.arrive(number, sealed)?;
                }
                self.confirm(confirmed)?;
                self.online = true;
            }
            ToDevice::Record(number, sealed) => self.arrive(number, sealed)?,
            ToDevice::Accepted {
                number,
                device,
                seq,
            } => {
                self.expect(number)?;
                let at = self.position((device, seq)).ok_or(Error::Malformed)?;
                let mut waiting = self.waiting.remove(at);
                waiting.number = Some(number);
                let numbered = self.numbered();
                self.stale |= at != numbered;
                self.waiting.insert(numbered, waiting);
            }
            ToDevice::Confirmed(upto) => self.confirm(upto)?,
            ToDevice::Compacted { number, floor, own } => {
                self.latest = Some(number);
                self.raise_floor(floor)?;
                if own && let Some(snapshot) = self.offered.take() {
                    self.rest_on(snapshot);
                }
            }
            ToDevice::Rejected { floor } => {
                self.raise_floor(floor)?;
                for waiting in self.waiting.iter_mut().filter(|w| w.number.is_none()) {
                    waiting.sent = false;
                }
                self.resume = true;
            }
            ToDevice::Refused => self.offered = None,
            ToDevice::Snapshot(head, parts) => {
                let snapshot = Snapshot::read(head, parts)?;
                let newer = |old: &Snapshot| old.number < snapshot.number;
                if snapshot.number <= self.number && self.snapshot.as_ref().is_none_or(newer) {
                    self.rest_on(snapshot);
                }
            }
        }
        Ok(())
    }

    fn position(&self, id: (DeviceId, u32)) -> Option<usize> {
        self.waiting.iter().position(|w| w.record.id() == id)
    }

    fn numbered(&self) -> usize {
        let numbered = self.waiting.iter().take_while(|w| w.number.is_some());
        numbered.count()
    }

    fn expect(&self, got: u64) -> Result<(), Error> {
        let last = self.waiting.iter().rev().find_map(|w| w.number);
        let expected = last.unwrap_or(self.number) + 1;
        if got == expected {
            Ok(())
        } else {
            Err(Error::Gap { expected, got })
        }
    }

    /// 番号の付いた記録が届いた。
    fn arrive(&mut self, number: u64, sealed: Sealed) -> Result<(), Error> {
        self.expect(number)?;
        let record = Record::open(&sealed)?;
        let (device, seq) = record.id();
        let at = self.position((device, seq));
        // 保存してから送るので、自分の記録は必ず手元にある。無ければ、端末のデータが前に戻っている。
        // ほかの端末の記録でも、同じ番号で中身が違えば、どちらかが戻っている
        let known = match at {
            Some(at) => self.waiting[at].record.batch.ops == record.batch.ops,
            None => device != self.device,
        };
        if !known {
            return Err(Error::IdentityReused);
        }
        let numbered = self.numbered();
        let mut new = Waiting::new(record, sealed);
        (new.number, new.sent) = (Some(number), true);
        match at {
            Some(at) => {
                // 中身を添え直す前のものが受け取られていることがある。ほかの端末と同じものを使う
                let old = self.waiting.remove(at);
                if old.sealed != new.sealed {
                    self.unsaved.push(Entry::Got((*new.sealed).clone()));
                }
                self.stale |= at != numbered || old.record != new.record;
            }
            None => {
                self.unsaved.push(Entry::Got((*new.sealed).clone()));
                if self.draft.is_some() || numbered < self.waiting.len() {
                    self.stale = true;
                } else if !self.stale {
                    self.view
                        .apply(&new.record.batch, u64::MAX, &mut Vec::new());
                }
            }
        }
        self.waiting.insert(numbered, new);
        Ok(())
    }

    /// `upto` までを確定する。
    fn confirm(&mut self, upto: u64) -> Result<(), Error> {
        self.previous = self.number;
        while self.number < upto {
            let expected = self.number + 1;
            let next = self.waiting.first().and_then(|w| w.number);
            if next != Some(expected) {
                let got = next.unwrap_or(0);
                return Err(Error::Gap { expected, got });
            }
            let waiting = self.waiting.remove(0);
            let (device, seq) = waiting.record.id();
            self.unsaved.push(Entry::Confirm {
                number: expected,
                device,
                seq,
            });
            self.settle(expected, waiting);
        }
        if self.is_settled() && self.previous < self.number {
            self.view = self.confirmed.clone();
            self.stale = false;
        }
        Ok(())
    }

    fn settle(&mut self, number: u64, waiting: Waiting) {
        self.confirmed
            .apply(&waiting.record.batch, number, &mut self.events);
        self.number = number;
        self.log.push((number, waiting.sealed));
    }

    /// 確定した状態から、画面用の状態を作り直す。
    fn rebuild(&mut self) {
        self.view = self.confirmed.clone();
        let mut events = Vec::new();
        for waiting in &self.waiting {
            self.view
                .apply(&waiting.record.batch, u64::MAX, &mut events);
        }
        if let Some(draft) = &self.draft {
            // 書きかけは、閉じるまで「当てた記録」に数えない
            let seen = self.view.seen.clone();
            self.view.apply(&draft.batch, u64::MAX, &mut events);
            self.view.seen = seen;
        }
        self.stale = false;
        let broken = events.into_iter().filter(|e| matches!(e, Event::Broken(_)));
        self.events.extend(broken);
    }

    // --- まとめ直し ---

    /// 新しいまとめを作る。送るのは、封じるのに使った番号を保存してから [`Self::outgoing`] で。
    /// 今は作れなければ `false` を返す。
    ///
    /// `floor` は、これより前の版を捨てたい番号。届く途中の記録が元にしているものがあれば、
    /// それより手前にする。`erase` では手前にせず、あきらめる。
    pub fn compact(&mut self, floor: u64, erase: bool) -> Result<bool, Error> {
        let base = self.snapshot.as_ref().map(|snapshot| snapshot.number);
        let free = self.online && self.offered.is_none();
        if !free || self.latest != base || self.number <= base.unwrap_or(0) {
            return Ok(false);
        }
        let waiting = self.waiting.iter();
        let bases = waiting.filter(|w| !erase || w.number.is_some());
        let oldest = bases.map(|w| w.record.base).min().unwrap_or(u64::MAX);
        let wanted = floor.min(self.number);
        let floor = wanted.min(oldest).max(self.floor);
        if erase && floor < wanted {
            return Ok(false);
        }
        let (device, before) = (self.device, self.stamped);
        let mut stamp = || {
            self.stamped += 1;
            Stamp {
                device,
                number: self.stamped,
            }
        };
        let snapshot = Snapshot::make(
            &self.confirmed,
            self.number,
            floor,
            self.snapshot.as_ref(),
            &mut stamp,
        )?;
        self.unsaved.push(Entry::Stamped(self.stamped));
        let fresh = |id: &Stamp| id.device == device && id.number > before;
        let parts = snapshot.parts();
        let (new, kept): (Vec<_>, Vec<_>) = parts.partition(|(id, _)| fresh(id));
        self.upload = Some(Upload {
            previous: base,
            number: self.number,
            floor,
            head: snapshot.head().clone(),
            kept: kept.into_iter().map(|(id, _)| id).collect(),
            new: new.into_iter().map(|(id, b)| (id, b.to_vec())).collect(),
            erase,
        });
        self.offered = Some(snapshot);
        Ok(true)
    }

    /// まとめ直しで指定する、ふだんの `floor`。1つ前の確定までに書かれた記録は当てられるようにする。
    pub fn usual_floor(&self) -> u64 {
        self.previous
    }

    /// 端末のファイルの土台を新しいまとめに替え、その前の記録を捨てる。
    fn rest_on(&mut self, snapshot: Snapshot) {
        self.log.retain(|(number, _)| *number > snapshot.number);
        self.latest = self.latest.max(Some(snapshot.number));
        self.snapshot = Some(snapshot);
        self.rewrite = true;
    }

    /// 離れている間に記録が捨てられていた。新しいまとめの上に、送っていない変更を当て直す。
    fn adopt(&mut self, snapshot: Snapshot) -> Result<(), Error> {
        let state = snapshot.state()?;
        self.check_same(&state)?;
        let seen = |device: DeviceId| state.seen.get(&device).map_or(0, |last| last.seq);
        self.waiting.retain(|waiting| {
            let (device, seq) = waiting.record.id();
            seq > seen(device)
        });
        self.number = snapshot.number;
        self.previous = snapshot.number;
        self.confirmed = state;
        self.raise_floor(snapshot.floor)?;
        self.rest_on(snapshot);
        self.stale = true;
        Ok(())
    }

    /// 手元で待っている記録と、まとめに入っている同じ番号の記録が、同じものかを見る。
    ///
    /// 違うのに「もう入っている」とみなして捨てると、書いた文が黙って消える。
    fn check_same(&self, state: &State) -> Result<(), Error> {
        for (device, last) in &state.seen {
            let own = self.waiting.iter().map(|waiting| &waiting.record.batch);
            let own = own.filter(|batch| batch.device == *device && batch.seq <= last.seq);
            let before = self.confirmed.seen.get(device).copied();
            let here = own.fold(before.unwrap_or_default(), |here, batch| {
                here.then(batch.seq, batch.digest)
            });
            // ほかの端末の続きの記録は、手元に無いことがある
            let comparable = here.seq == last.seq || *device == self.device;
            if comparable && here != *last {
                return Err(Error::IdentityReused);
            }
        }
        // 元にした段落が、同じ id で違う中身になっていないか。目印は版を変えずに付くので、
        // まだ届いていない分が違ってよい
        let records = self.waiting.iter().map(|waiting| &waiting.record);
        let ops = records.chain(&self.draft).flat_map(|r| &r.batch.ops);
        for (para, version) in ops.flat_map(Op::needs) {
            let there = state.content(para, version).map(|c| c.without_anchors());
            let here = self
                .view
                .content(para, version)
                .map(|c| c.without_anchors());
            if there.is_some() && here.is_some() && there != here {
                return Err(Error::IdentityReused);
            }
        }
        Ok(())
    }

    /// `floor` までの古い版を捨てる。送っていない記録がそれを元にしていたら、中身を添える。
    fn raise_floor(&mut self, floor: u64) -> Result<(), Error> {
        if floor <= self.floor {
            return Ok(());
        }
        let mut earlier = HashSet::new();
        for at in 0..self.waiting.len() {
            let waiting = &mut self.waiting[at];
            let id = waiting.record.id();
            if waiting.number.is_none() && waiting.record.base < floor {
                let record = &mut waiting.record;
                attach(record, &earlier, &self.confirmed, &self.view, floor)?;
                // 中身が変わるので、新しい番号で封じ直す
                let stamp = self.stamp();
                let sealed = self.waiting[at].record.seal(stamp);
                self.unsaved.push(Entry::Got(sealed.clone()));
                self.waiting[at].sealed = Arc::new(sealed);
            }
            earlier.insert(id);
        }
        if let Some(draft) = self.draft.as_mut().filter(|draft| draft.base < floor) {
            attach(draft, &earlier, &self.confirmed, &self.view, floor)?;
            self.unsaved.push(Entry::Rebase {
                base: draft.base,
                attached: draft.batch.attached.clone(),
            });
        }
        self.floor = floor;
        self.confirmed.prune(floor);
        self.view.prune(floor);
        Ok(())
    }
}

/// 記録が元にした版のうち、`floor` より後の状態に無いものを添える。
fn attach(
    record: &mut Record,
    earlier: &HashSet<(DeviceId, u32)>,
    confirmed: &State,
    view: &State,
    floor: u64,
) -> Result<(), Error> {
    let own = record.id();
    let needs: Vec<_> = record.batch.ops.iter().flat_map(Op::needs).collect();
    for (para, version) in needs {
        let made = (version.device, version.seq);
        let recent = |at: u64| at > floor;
        let there = made == own
            || earlier.contains(&made)
            || confirmed.current(para, version).is_some()
            || confirmed
                .history
                .get(&(para, version))
                .is_some_and(|(_, at)| recent(*at))
            || record
                .batch
                .attached
                .iter()
                .any(|item| (item.para, item.version) == (para, version));
        if there {
            continue;
        }
        let content = view.content(para, version).ok_or(Error::Malformed)?.clone();
        let (home, order) = view.place_of(para, version).ok_or(Error::Malformed)?;
        record.batch.attached.push(Attached {
            para,
            version,
            home,
            order,
            content,
        });
    }
    record.base = floor;
    Ok(())
}
