use std::collections::{BTreeMap, VecDeque};

use sync::{Blob, Sealed, Stamp, ToDevice, ToServer, Upload};

/// 1台との接続。切れたら、届いていないものは両方向とも消える。
#[derive(Default)]
pub struct Link {
    pub up: VecDeque<ToServer>,
    pub down: VecDeque<ToDevice>,
    joined: bool,
    /// 記録を断った。`Resume` が届くまで、あとの記録も受けない
    rejecting: bool,
}

#[derive(Clone)]
pub struct Saved {
    pub number: u64,
    pub floor: u64,
    pub head: Blob,
    pub parts: BTreeMap<Stamp, Vec<u8>>,
}

/// 中身を読まないサーバー。見るのは、端末・記録の番号・元にした番号と、大きさだけ。
#[derive(Default)]
pub struct Server {
    // データベース。落ちても残る
    pub records: Vec<(u64, Sealed)>,
    pub snapshot: Option<Saved>,
    pub older: Vec<Saved>,
    pub seqs: BTreeMap<u16, u32>,
    /// 端末ごとの、封じた番号の最後
    stamps: BTreeMap<u16, u64>,
    written: u64,
    /// 試験で照らし合わせるための、すべての記録
    pub archive: Vec<(u64, Sealed)>,

    // メモリ。落ちると消える
    pending: Vec<(u64, Sealed)>,
    pub live_seqs: BTreeMap<u16, u32>,

    pub links: BTreeMap<usize, Link>,
    pub counts: Counts,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub crashes: usize,
    /// 落ちて消えた仮の記録
    pub lost: usize,
    /// 作った端末ではない端末から受け取った記録
    pub relayed: usize,
    pub duplicates: usize,
    /// 元にした番号が古く、受けなかった記録
    pub rejected: usize,
    /// 断ったあと、続きから送り直すまでに捨てた記録
    pub skipped: usize,
    pub compacted: usize,
    /// ほかの端末が先にまとめたか、届く途中の記録が古い版を使うので、受けなかったまとめ
    pub refused: usize,
    pub snapshots_sent: usize,
}

impl Server {
    fn floor(&self) -> u64 {
        self.snapshot.as_ref().map_or(0, |snapshot| snapshot.floor)
    }

    fn last(&self) -> u64 {
        self.pending
            .last()
            .map_or(self.written, |(number, _)| *number)
    }

    fn broadcast(&mut self, except: Option<usize>, message: &ToDevice) {
        for (device, link) in &mut self.links {
            if link.joined && Some(*device) != except {
                link.down.push_back(message.clone());
            }
        }
    }

    fn link(&mut self, device: usize) -> &mut Link {
        self.links.get_mut(&device).expect("今受け取った接続")
    }

    /// 端末から届いたものを1つ処理する。
    pub fn take(&mut self, from: usize) {
        let Some(message) = self.links.get_mut(&from).and_then(|l| l.up.pop_front()) else {
            return;
        };
        match message {
            ToServer::Connect { number } => {
                let snapshot = self.snapshot.as_ref();
                let newer = snapshot.filter(|snapshot| number < snapshot.number);
                let from_number = newer.map_or(number, |snapshot| snapshot.number);
                self.counts.snapshots_sent += usize::from(newer.is_some());
                let records = self.records.iter().chain(&self.pending);
                let welcome = ToDevice::Welcome {
                    snapshot: newer
                        .map(|s| (s.head.clone(), s.parts.clone().into_iter().collect())),
                    latest: snapshot.map(|snapshot| snapshot.number),
                    floor: self.floor(),
                    records: records
                        .filter(|(number, _)| *number > from_number)
                        .cloned()
                        .collect(),
                    confirmed: self.written,
                    stamped: self.stamps.get(&(from as u16 + 1)).copied().unwrap_or(0),
                };
                let link = self.link(from);
                link.down.push_back(welcome);
                link.joined = true;
            }
            ToServer::Send(_) if self.link(from).rejecting => self.counts.skipped += 1,
            ToServer::Send(sealed) => self.number(from, sealed),
            ToServer::Resume => self.link(from).rejecting = false,
            ToServer::Upload(upload) => self.compact(from, upload),
            ToServer::Fetch => {
                if let Some(s) = &self.snapshot {
                    let parts = s.parts.clone().into_iter().collect();
                    let message = ToDevice::Snapshot(s.head.clone(), parts);
                    self.link(from).down.push_back(message);
                }
            }
        }
    }

    fn number(&mut self, from: usize, sealed: Sealed) {
        let (device, seq) = (sealed.device, sealed.seq);
        let last = self.live_seqs.get(&device).copied().unwrap_or(0);
        if seq <= last {
            self.counts.duplicates += 1;
            return;
        }
        if sealed.base < self.floor() {
            self.counts.rejected += 1;
            let floor = self.floor();
            let link = self.link(from);
            link.rejecting = true;
            link.down.push_back(ToDevice::Rejected { floor });
            return;
        }
        assert_eq!(seq, last + 1, "端末{device}の記録が抜けて届いた");
        self.counts.relayed += usize::from(from != usize::from(device) - 1);
        let number = self.last() + 1;
        self.live_seqs.insert(device, seq);
        self.pending.push((number, sealed.clone()));
        self.broadcast(Some(from), &ToDevice::Record(number, sealed));
        let accepted = ToDevice::Accepted {
            number,
            device,
            seq,
        };
        self.link(from).down.push_back(accepted);
    }

    fn compact(&mut self, from: usize, upload: Upload) {
        let now = self.snapshot.as_ref().map(|snapshot| snapshot.number);
        let mut records = self.records.iter().chain(&self.pending);
        let fits = upload.previous == now
            && upload.number <= self.written
            && Some(upload.number) > now
            && upload.floor >= self.floor()
            && records
                .all(|(number, sealed)| *number <= upload.number || sealed.base >= upload.floor);
        if !fits {
            self.counts.refused += 1;
            self.link(from).down.push_back(ToDevice::Refused);
            return;
        }
        self.counts.compacted += 1;
        let last = self.stamps.entry(upload.head.0.device).or_default();
        *last = (*last).max(upload.head.0.number);
        let mut parts: BTreeMap<_, _> = upload.new.into_iter().collect();
        if let Some(old) = &self.snapshot {
            parts.extend(upload.kept.iter().map(|id| (*id, old.parts[id].clone())));
        }
        self.older.extend(self.snapshot.take());
        if upload.erase {
            self.older.clear();
        }
        self.records.retain(|(number, _)| *number > upload.number);
        let (number, floor) = (upload.number, upload.floor);
        self.snapshot = Some(Saved {
            number,
            floor,
            head: upload.head,
            parts,
        });
        for (device, link) in &mut self.links {
            if link.joined {
                let own = *device == from;
                link.down
                    .push_back(ToDevice::Compacted { number, floor, own });
            }
        }
    }

    /// 仮の記録をデータベースへ書く。`announce` が `false` なら、書いた直後に落ちて知らせが出ない。
    pub fn write(&mut self, announce: bool) {
        self.written = self.last();
        self.archive.extend(self.pending.iter().cloned());
        self.records.append(&mut self.pending);
        self.seqs = self.live_seqs.clone();
        for (_, sealed) in &self.records {
            let last = self.stamps.entry(sealed.stamp.device).or_default();
            *last = (*last).max(sealed.stamp.number);
        }
        if announce {
            self.broadcast(None, &ToDevice::Confirmed(self.written));
        }
    }

    /// 落ちて、すぐ立ち上がる。
    pub fn crash(&mut self) {
        self.counts.crashes += 1;
        self.counts.lost += self.pending.len();
        self.pending.clear();
        self.live_seqs = self.seqs.clone();
        self.links.clear();
    }

    pub fn written(&self) -> u64 {
        self.written
    }
}
