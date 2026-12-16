//! 20万字の作品を作り、記録を当てる・まとめ直す・開く時間を測る入口。
//!
//! 作り方は `crates/sync/examples/measure.rs` に合わせる。5秒ぶん（15字）を1つの記録にして、
//! 100場面に分けながら、始めから終わりまで書く。文章は `text` が決まった種から作るので、
//! 何度作っても同じ作品になる。時計は呼び出し側から受け取り、ブラウザの `performance.now` を渡す。

use std::hint::black_box;

use crypto::seal::{Kind, Opener, Sealer};
use crypto::{DeviceId as KeyDevice, WorkId, WorkKey};
use model::{
    Change, Content, Home, Kind as NodeKind, Mark, MarkKind, NodeId, Op, Order, ParaId, Part,
    Place, State,
};
use sync::{
    Blob, Pos, Record, Replica, Save, Sealed, Snapshot, Stamp, Stored, ToDevice, append_paragraph,
    replace,
};

use crate::text::{self, Paragraph};

/// 作る作品の大きさ。
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub letters: usize,
    pub scenes: usize,
    /// まとめのあとに載せる記録の数
    pub tail: u64,
}

impl Spec {
    /// 設計書3章の「20万字の作品」。
    pub const FULL: Self = Self {
        letters: 200_000,
        scenes: 100,
        tail: TAIL,
    };
}

/// 5秒ぶんの字数。
const BURST: usize = 15;
/// 設計書3章の作品で、まとめのあとに載せる記録の数。「届いた記録を当てる（1,000件）」と同じ。
pub const TAIL: u64 = 1000;
/// 記録を作った端末と、まとめを作った端末。
const AUTHOR: u16 = 1;
const PACKER: u16 = 3;
const SEED: u64 = 34;

/// 時計。ミリ秒を返す。
pub type Clock<'a> = &'a dyn Fn() -> f64;

/// 数の分布。
#[derive(Clone, Copy, Debug, Default)]
pub struct Spread {
    pub median: usize,
    pub p95: usize,
    pub max: usize,
}

fn spread(mut values: Vec<usize>) -> Spread {
    values.sort_unstable();
    let at = |rate: usize| values[(values.len() * rate / 100).min(values.len() - 1)];
    Spread {
        median: at(50),
        p95: at(95),
        max: *values.last().unwrap_or(&0),
    }
}

/// 作った作品の、時間ではない数。
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub letters: usize,
    pub paragraphs: usize,
    pub scenes: usize,
    pub rubies: usize,
    pub records: usize,
    pub tail: usize,
    /// 記録の中身（圧縮したあと、暗号にする前）
    pub record_body: Spread,
    /// 記録を暗号にした大きさ（送る大きさ）
    pub record_sealed: Spread,
    pub snapshot_parts: usize,
    pub snapshot_packed: usize,
    pub snapshot_sealed: usize,
    /// 1場面だけ変わったあとのまとめ直しで、新しく送る部分の数と、暗号にした大きさ
    pub rebuilt_parts: usize,
    pub rebuilt_sealed: usize,
    pub device_file: usize,
}

struct Sealed1 {
    head: Blob,
    parts: Vec<Blob>,
}

pub struct Work {
    key: WorkKey,
    id: WorkId,
    last: u64,
    first: Snapshot,
    /// まとめの番号まで受け取った端末
    base: Replica,
    /// 暗号にした、まとめと、そのあとの記録
    encrypted: Sealed1,
    encrypted_tail: Vec<(u64, Sealed)>,
    /// 端末のファイル（まとめと、そのあとの記録）
    stored: Stored,
    /// 最後まで書いた状態
    whole: State,
    /// 1場面だけ書き足した状態と、書き足す前のまとめ
    changed: State,
    changed_number: u64,
    current: Snapshot,
    facts: Facts,
}

fn key_device(device: u16) -> KeyDevice {
    let mut bytes = [0u8; 16];
    bytes[..2].copy_from_slice(&device.to_le_bytes());
    KeyDevice::from_bytes(bytes)
}

fn store(replica: &mut Replica) {
    replica.to_save();
    replica.saved();
}

fn shown(state: &State, para: ParaId) -> &Content {
    &state
        .paragraph(para)
        .unwrap()
        .main
        .as_ref()
        .unwrap()
        .content
}

fn version(state: &State, para: ParaId) -> model::Version {
    state
        .paragraph(para)
        .unwrap()
        .main
        .as_ref()
        .unwrap()
        .version
}

/// 木と、全部の場面の本文（文字と飾り）が同じか。古い版の持ち方は見ない。
fn same_text(a: &State, b: &State) -> bool {
    let bodies = |state: &State| -> Vec<_> {
        let paragraphs = |body: &[std::sync::Arc<model::Paragraph>]| -> Vec<_> {
            let main = |p: &model::Paragraph| p.main.as_ref().map(|m| m.content.clone());
            body.iter().map(|p| (p.id, main(p))).collect()
        };
        state
            .bodies()
            .map(|(home, body)| (home, paragraphs(body)))
            .collect()
    };
    a.nodes == b.nodes && bodies(a) == bodies(b)
}

fn welcome(
    snapshot: Option<(Blob, Vec<Blob>)>,
    number: u64,
    records: Vec<(u64, Sealed)>,
) -> ToDevice {
    let floor = if records.is_empty() {
        number
    } else {
        number - records.len() as u64
    };
    ToDevice::Welcome {
        latest: snapshot.as_ref().map(|_| floor),
        snapshot,
        floor,
        records,
        confirmed: number,
        stamped: 0,
    }
}

/// 記録を封じて確定させ、保存し終えたことにする。送った記録を返す。
fn commit(author: &mut Replica, number: &mut u64, records: &mut Vec<Sealed>) {
    author.seal();
    store(author);
    for message in author.outgoing() {
        let sync::ToServer::Send(sealed) = message else {
            continue;
        };
        *number += 1;
        let (device, seq) = (sealed.device, sealed.seq);
        author
            .receive(ToDevice::Accepted {
                number: *number,
                device,
                seq,
            })
            .unwrap();
        records.push(sealed);
    }
    author.receive(ToDevice::Confirmed(*number)).unwrap();
    store(author);
}

/// まとめを作る。番号が重ならないよう、まとめの番号から始める。
fn make(state: &State, number: u64, floor: u64, previous: Option<&Snapshot>) -> Snapshot {
    let mut last = number << 20;
    let mut stamp = || {
        last += 1;
        Stamp {
            device: PACKER,
            number: last,
        }
    };
    Snapshot::make(state, number, floor, previous, &mut stamp).expect("開き直して確かめる")
}

fn seal_all(key: &WorkKey, id: WorkId, kind: Kind, blobs: &[Blob]) -> Vec<Blob> {
    let mut order: Vec<&Blob> = blobs.iter().collect();
    order.sort_by_key(|(stamp, _)| (stamp.device, stamp.number));
    let mut sealers: Vec<(u16, Sealer)> = Vec::new();
    order
        .into_iter()
        .map(|(stamp, bytes)| {
            let at = match sealers
                .iter()
                .position(|(device, _)| *device == stamp.device)
            {
                Some(at) => at,
                None => {
                    let sealer = Sealer::new(key, id, key_device(stamp.device), 0);
                    sealers.push((stamp.device, sealer));
                    sealers.len() - 1
                }
            };
            let sealed = sealers[at].1.seal(kind, stamp.number, bytes).unwrap();
            (*stamp, sealed)
        })
        .collect()
}

fn open_all(opener: &mut Opener, kind: Kind, blobs: &[Blob]) -> Vec<Blob> {
    blobs
        .iter()
        .map(|(stamp, bytes)| {
            let plain = opener
                .open(key_device(stamp.device), stamp.number, kind, bytes)
                .unwrap();
            (*stamp, plain)
        })
        .collect()
}

impl Work {
    /// 作品を作る。時間はかかるが、測る時間には入れない。
    pub fn build(spec: Spec) -> Self {
        let paragraphs = text::novel(SEED, spec.letters);
        let rubies: usize = paragraphs.iter().map(|p| p.marks.len()).sum();
        let key = WorkKey::from_bytes([7; 32]);
        let id = WorkId::from_bytes([1; 16]);

        let mut author = Replica::new(AUTHOR, 0);
        let mut records = Vec::new();
        let mut number = 0;
        author.receive(welcome(None, 0, Vec::new())).unwrap();
        let mut scenes: Vec<NodeId> = Vec::new();
        let mut order = None;
        let mut written = 0;
        for Paragraph { text, marks } in &paragraphs {
            while scenes.len() <= (written * spec.scenes / spec.letters).min(spec.scenes - 1) {
                order = Some(Order::between(order.as_ref(), None, 1));
                let place = Place {
                    parent: None,
                    order: order.clone().unwrap(),
                };
                let title = format!("場面{}", scenes.len() + 1);
                let op = Op::CreateNode {
                    kind: NodeKind::Scene,
                    place,
                    title,
                };
                scenes.push(NodeId(author.push(op).unwrap()));
            }
            let home = Home {
                node: *scenes.last().unwrap(),
                part: Part::Body,
            };
            let para = append_paragraph(&mut author, home, Content::default()).unwrap();
            let mut at = Pos { para, byte: 0 };
            let letters: Vec<char> = text.chars().collect();
            for burst in letters.chunks(BURST) {
                // 変換の確定を3字ごととみなす
                for word in burst.chunks(3) {
                    let word: String = word.iter().collect();
                    at = replace(&mut author, home, at, at, &word).unwrap();
                }
                let done: Vec<_> = marks
                    .iter()
                    .filter(|(range, _)| {
                        range.end <= at.byte && at.byte - range.end < BURST * 4 && {
                            let content = shown(author.view(), para);
                            !content.marks.iter().any(|mark| mark.range == *range)
                        }
                    })
                    .cloned()
                    .collect();
                for (range, reading) in done {
                    let kind = MarkKind::Ruby(reading);
                    let op = Op::Edit {
                        para,
                        from: version(author.view(), para),
                        changes: vec![Change::Mark(Mark { range, kind })],
                    };
                    author.push(op).unwrap();
                }
                commit(&mut author, &mut number, &mut records);
            }
            written += letters.len();
        }
        let last = number;
        let before = last - spec.tail;

        // 最後まで書いた状態と、まとめ。まとめは、あとに `TAIL` 件の記録が続く所で作る
        let whole = author.confirmed().clone();
        let mut base_state = State::default();
        let mut events = Vec::new();
        for (index, sealed) in records[..before as usize].iter().enumerate() {
            let record = Record::open(sealed).unwrap();
            base_state.apply(&record.batch, index as u64 + 1, &mut events);
        }
        base_state.prune(before);
        let first = make(&base_state, before, before, None);
        let packed: Vec<Blob> = first
            .parts()
            .map(|(id, part)| (id, part.to_vec()))
            .collect();
        let head = first.head().clone();

        let mut base = Replica::new(2, 0);
        base.receive(welcome(
            Some((head.clone(), packed.clone())),
            before,
            Vec::new(),
        ))
        .unwrap();

        // 端末のファイル：まとめと、そのあとの記録
        let mut device = Replica::new(2, 0);
        device
            .receive(welcome(
                Some((head.clone(), packed.clone())),
                before,
                Vec::new(),
            ))
            .unwrap();
        let Some(Save::Rewrite { mut file, parts }) = device.to_save() else {
            panic!("始めは全部を書く");
        };
        device.saved();
        let tail: Vec<(u64, Sealed)> = records[before as usize..]
            .iter()
            .cloned()
            .zip(before + 1..)
            .map(|(sealed, number)| (number, sealed))
            .collect();
        for (number, sealed) in &tail {
            device
                .receive(ToDevice::Record(*number, sealed.clone()))
                .unwrap();
            device.receive(ToDevice::Confirmed(*number)).unwrap();
            if let Some(Save::Append(bytes)) = device.to_save() {
                file.extend(bytes);
            }
            device.saved();
        }
        let stored = Stored { file, parts };

        // 暗号にした、まとめと記録
        let encrypted = Sealed1 {
            head: seal_all(&key, id, Kind::Snapshot, std::slice::from_ref(&head))
                .pop()
                .unwrap(),
            parts: seal_all(&key, id, Kind::Snapshot, &packed),
        };
        let mut sealer = Sealer::new(&key, id, key_device(AUTHOR), 0);
        let mut seal_record = |sealed: &Sealed| {
            let mut sealed = sealed.clone();
            sealed.body = sealer
                .seal(Kind::Record, sealed.stamp.number, &sealed.body)
                .unwrap();
            sealed
        };
        let all_sealed: Vec<Sealed> = records.iter().map(&mut seal_record).collect();
        let encrypted_tail: Vec<(u64, Sealed)> = all_sealed[before as usize..]
            .iter()
            .cloned()
            .zip(before + 1..)
            .map(|(sealed, number)| (number, sealed))
            .collect();

        // 1場面だけ書き足したときのまとめ直し
        let current = make(&whole, last, last - 12, None);
        let home = Home {
            node: scenes[spec.scenes / 2],
            part: Part::Body,
        };
        let para = append_paragraph(&mut author, home, Content::default()).unwrap();
        let mut at = Pos { para, byte: 0 };
        let mut extra = Vec::new();
        let mut changed_number = last;
        for _ in 0..4 {
            for word in ["猫である", "名前はまだ", "無い。", "どこで"] {
                at = replace(&mut author, home, at, at, word).unwrap();
            }
            commit(&mut author, &mut changed_number, &mut extra);
        }
        let changed = author.confirmed().clone();
        let rebuilt = make(
            &changed,
            changed_number,
            changed_number - 12,
            Some(&current),
        );
        let old: Vec<Stamp> = current.parts().map(|(id, _)| id).collect();
        let new: Vec<Blob> = rebuilt
            .parts()
            .filter(|(id, _)| !old.contains(id))
            .map(|(id, part)| (id, part.to_vec()))
            .collect();
        let rebuilt_sealed: usize = seal_all(&key, id, Kind::Snapshot, &new)
            .iter()
            .map(|(_, bytes)| bytes.len())
            .sum();

        let facts = Facts {
            letters: spec.letters,
            paragraphs: paragraphs.len(),
            scenes: spec.scenes,
            rubies,
            records: records.len(),
            tail: tail.len(),
            record_body: spread(records.iter().map(|r| r.body.len()).collect()),
            record_sealed: spread(all_sealed.iter().map(|r| r.body.len()).collect()),
            snapshot_parts: packed.len(),
            snapshot_packed: head.1.len() + packed.iter().map(|(_, b)| b.len()).sum::<usize>(),
            snapshot_sealed: encrypted.head.1.len()
                + encrypted.parts.iter().map(|(_, b)| b.len()).sum::<usize>(),
            rebuilt_parts: new.len(),
            rebuilt_sealed,
            device_file: stored.file.len()
                + stored.parts.iter().map(|(_, b)| b.len()).sum::<usize>(),
        };
        Self {
            key,
            id,
            last,
            first,
            base,
            encrypted,
            encrypted_tail,
            stored,
            whole,
            changed,
            changed_number,
            current,
            facts,
        }
    }

    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    fn opener(&self) -> Opener {
        Opener::new(WorkKey::from_bytes(*self.key.expose_secret()), self.id)
    }

    /// 暗号にした作品を開く。複号して、木と本文にするまで。
    fn open_cloud(&self, opener: &mut Opener) -> Replica {
        let head = open_all(
            opener,
            Kind::Snapshot,
            std::slice::from_ref(&self.encrypted.head),
        )
        .pop()
        .unwrap();
        let parts = open_all(opener, Kind::Snapshot, &self.encrypted.parts);
        let records: Vec<(u64, Sealed)> = self
            .encrypted_tail
            .iter()
            .map(|(number, sealed)| {
                let mut sealed = sealed.clone();
                sealed.body = opener
                    .open(
                        key_device(sealed.stamp.device),
                        sealed.stamp.number,
                        Kind::Record,
                        &sealed.body,
                    )
                    .unwrap();
                (*number, sealed)
            })
            .collect();
        let mut replica = Replica::new(2, 0);
        replica
            .receive(welcome(Some((head, parts)), self.last, records))
            .unwrap();
        replica
    }

    /// 組んだ作品が、記録を始めから当てた結果と同じか確かめる。
    pub fn check(&self) -> Result<(), String> {
        let replica = self.open_cloud(&mut self.opener());
        if !same_text(replica.confirmed(), &self.whole) {
            return Err("暗号から開いた作品が、書いた作品と違う".into());
        }
        let (replica, _) = Replica::open(self.stored.clone(), 0).map_err(|e| format!("{e:?}"))?;
        if !same_text(replica.confirmed(), &self.whole) {
            return Err("端末のファイルから開いた作品が、書いた作品と違う".into());
        }
        Ok(())
    }

    /// `op` を `iters` 回まわし、かかった時間（ミリ秒）の合計を返す。準備の時間は含めない。
    pub fn run(&self, op: &str, iters: u32, now: Clock) -> Result<f64, String> {
        let mut total = 0.;
        let mut timed = |body: &mut dyn FnMut()| {
            let start = now();
            body();
            total += now() - start;
        };
        match op {
            "open_cloud" => {
                let mut opener = self.opener();
                for _ in 0..iters {
                    timed(&mut || {
                        black_box(self.open_cloud(&mut opener));
                    });
                }
            }
            "open_device" => {
                for _ in 0..iters {
                    let mut stored = Some(self.stored.clone());
                    timed(&mut || {
                        black_box(Replica::open(stored.take().unwrap(), 0).unwrap());
                    });
                }
            }
            "receive_1" | "receive_1000" | "decrypt_1000" => {
                let mut opener = self.opener();
                let tail = &self.encrypted_tail;
                // 1件ずつは、1,000件を使い切るたびに、まとめの番号の端末に戻す（戻す時間は測らない）
                let (size, mut left) = match op {
                    "receive_1" => (1, iters as usize),
                    _ => (tail.len(), iters as usize * tail.len()),
                };
                let mut replica = self.base.clone();
                let mut done = 0;
                while left > 0 {
                    if done == tail.len() {
                        replica = self.base.clone();
                        done = 0;
                    }
                    let count = if op == "receive_1" {
                        left.min(tail.len() - done)
                    } else {
                        size
                    };
                    let batch = &tail[done..done + count];
                    timed(&mut || {
                        for (number, sealed) in batch {
                            let mut sealed = sealed.clone();
                            sealed.body = opener
                                .open(
                                    key_device(sealed.stamp.device),
                                    sealed.stamp.number,
                                    Kind::Record,
                                    &sealed.body,
                                )
                                .unwrap();
                            if op == "decrypt_1000" {
                                black_box(sealed);
                            } else {
                                replica.receive(ToDevice::Record(*number, sealed)).unwrap();
                                replica.receive(ToDevice::Confirmed(*number)).unwrap();
                            }
                        }
                    });
                    left -= count;
                    done += count;
                    if op != "receive_1" {
                        done = tail.len();
                    }
                }
                black_box(replica);
            }
            "rebuild_all" => {
                for _ in 0..iters {
                    timed(&mut || {
                        let number = self.changed_number;
                        black_box(make(&self.changed, number, number - 12, None));
                    });
                }
            }
            "rebuild_scene" | "rebuild_scene_sealed" => {
                for _ in 0..iters {
                    let number = self.changed_number;
                    timed(&mut || {
                        let rebuilt = make(&self.changed, number, number - 12, Some(&self.current));
                        if op == "rebuild_scene_sealed" {
                            let old: Vec<Stamp> = self.current.parts().map(|(id, _)| id).collect();
                            let mut new: Vec<Blob> = rebuilt
                                .parts()
                                .filter(|(id, _)| !old.contains(id))
                                .map(|(id, part)| (id, part.to_vec()))
                                .collect();
                            new.push(rebuilt.head().clone());
                            black_box(seal_all(&self.key, self.id, Kind::Snapshot, &new));
                        } else {
                            black_box(rebuilt);
                        }
                    });
                }
            }
            "copy_state" => {
                for _ in 0..iters {
                    timed(&mut || {
                        let mut state = self.changed.clone();
                        state.prune(self.changed_number - 12);
                        black_box(state);
                    });
                }
            }
            "seal_snapshot_all" => {
                let blobs: Vec<Blob> = self
                    .first
                    .parts()
                    .map(|(id, part)| (id, part.to_vec()))
                    .chain([self.first.head().clone()])
                    .collect();
                for _ in 0..iters {
                    timed(&mut || {
                        black_box(seal_all(&self.key, self.id, Kind::Snapshot, &blobs));
                    });
                }
            }
            "open_snapshot_all" => {
                let mut blobs = self.encrypted.parts.clone();
                blobs.push(self.encrypted.head.clone());
                let mut opener = self.opener();
                for _ in 0..iters {
                    timed(&mut || {
                        black_box(open_all(&mut opener, Kind::Snapshot, &blobs));
                    });
                }
            }
            _ => return Err(format!("知らない測定：{op}")),
        }
        Ok(total)
    }
}
