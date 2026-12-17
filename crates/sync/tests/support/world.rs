use std::collections::BTreeMap;

use model::{Content, Home, Kind, NodeId, Op, OpId, Order, Part, Place, State};
use sync::{Author, Error, Record, Replica, Stamp, ToServer, append_paragraph};

use super::{
    Random,
    device::{Device, Pen},
    ledger::Ledger,
    server::{Link, Server},
};

/// 1つの作品と、それを開く端末とサーバー。
pub struct World {
    pub server: Server,
    pub devices: Vec<Device>,
    pub ledger: Ledger,
    /// 端末の時計（マイクロ秒）
    pub now: u64,
    /// 1手ごとに進む時間。0なら止まっていて、番号の使い回しはファイルだけで防ぐ
    pub tick: u64,
    pub rewound: usize,
    /// 同期が止まった回数
    pub stopped: usize,
    /// 戻っても、失った記録が無かった回数
    pub rejoined: usize,
    /// 送ったもの。同じ番号で違う中身を封じていないかを見る
    sealed: BTreeMap<Stamp, String>,
}

impl World {
    pub fn new(count: usize) -> Self {
        let mut world = Self {
            server: Server::default(),
            devices: (1..=count)
                .map(|device| Device::new(device as u16, 0))
                .collect(),
            ledger: Ledger::default(),
            now: 0,
            tick: 0,
            rewound: 0,
            stopped: 0,
            rejoined: 0,
            sealed: BTreeMap::new(),
        };
        world.plant();
        world
    }

    /// 1台目で章と場面を作る。
    fn plant(&mut self) {
        let mut pen = self.devices[0].pen(&mut self.ledger);
        let mut order = None;
        let mut create = |kind, parent, pen: &mut Pen| {
            order = Some(Order::between(order.as_ref(), None, 1));
            let place = Place {
                parent,
                order: order.clone().expect("直前に作った"),
            };
            let title = "題".to_owned();
            NodeId(pen.push(Op::CreateNode { kind, place, title }).unwrap())
        };
        let chapter = create(Kind::Chapter, None, &mut pen);
        for scene in 0..2 {
            let node = create(Kind::Scene, Some(chapter), &mut pen);
            let part = Part::Body;
            for index in 0..3 {
                let content = Content::plain(format!("場面{scene}の段落{index}"));
                append_paragraph(&mut pen, Home { node, part }, content).unwrap();
            }
        }
    }

    pub fn cut(&mut self, device: usize) {
        self.server.links.remove(&device);
        self.devices[device].replica.disconnected();
    }

    pub fn connect(&mut self, device: usize) {
        if !self.server.links.contains_key(&device) {
            let mut link = Link::default();
            link.up.push_back(self.devices[device].replica.connect());
            self.server.links.insert(device, link);
        }
    }

    /// その端末と、その端末が書いたものの控え。
    fn parts(&mut self, device: usize) -> (&mut Device, &mut Ledger) {
        let device = &mut self.devices[device];
        (device, &mut self.ledger)
    }

    /// 控えを渡して、端末を動かす。
    pub fn with<T>(&mut self, device: usize, act: impl FnOnce(&mut Device, &mut Ledger) -> T) -> T {
        let (device, shared) = self.parts(device);
        let Some(mut own) = device.forked.take() else {
            return act(device, shared);
        };
        let result = act(device, &mut own);
        device.forked = Some(own);
        result
    }

    /// 保存してから、送れるものを送る。
    pub fn flush(&mut self, device: usize) {
        self.with(device, Device::save);
        self.send(device);
    }

    /// 今送ってよいものを送る。保存の途中でもよい。
    pub fn send(&mut self, device: usize) {
        let Some(link) = self.server.links.get_mut(&device) else {
            return;
        };
        let outgoing = self.devices[device].replica.outgoing();
        for message in &outgoing {
            let sent = match message {
                ToServer::Send(sealed) => vec![(sealed.stamp, format!("{sealed:?}"))],
                ToServer::Upload(upload) => {
                    let blobs = upload.new.iter().chain([&upload.head]);
                    blobs.map(|(id, blob)| (*id, format!("{blob:?}"))).collect()
                }
                _ => Vec::new(),
            };
            for (stamp, sent) in sent {
                let first = self.sealed.entry(stamp).or_insert_with(|| sent.clone());
                assert!(*first == sent, "同じ番号で違う中身を封じた：{stamp:?}");
            }
        }
        link.up.extend(outgoing);
    }

    pub fn up(&mut self, device: usize) {
        self.server.take(device);
    }

    pub fn down(&mut self, device: usize) {
        let link = self.server.links.get_mut(&device);
        if let Some(message) = link.and_then(|link| link.down.pop_front()) {
            let index = device;
            let device = &mut self.devices[index];
            let result = device.replica.receive(message);
            device.check_events();
            if let (Some(own), Ok(())) = (&device.forked, &result) {
                // 戻ったファイルの書きかけが、送った記録と同じ中身だった。失った記録は無い
                self.ledger.rejoin(index as u16 + 1, own);
                device.forked = None;
                device.rejoined = device.last_seq();
                self.rejoined += 1;
            } else if device.forked.is_some() {
                assert_eq!(result, Err(Error::IdentityReused));
                assert_eq!(device.replica.stopped(), Some(&Error::IdentityReused));
                self.stopped += 1;
                self.cut(index);
            } else {
                result.expect("届いたものを取り込める");
            }
        }
    }

    /// 端末のデータが、前に取っておいたものに戻る。戻せなければ `false` を返す。
    ///
    /// その端末の記録が、サーバーのデータベースに書かれる前に戻り、しかも別の端末だけが
    /// それを持っている場合は扱わない（設計書の7章）。
    pub fn rewind(&mut self, device: usize) -> bool {
        let name = device as u16 + 1;
        let written = self.server.seqs.get(&name).copied().unwrap_or(0);
        let live = self.server.live_seqs.get(&name).copied().unwrap_or(0);
        let others = (0..self.devices.len()).filter(|other| *other != device);
        let known = others.filter_map(|other| self.devices[other].replica.view().seen.get(&name));
        let held = known.map(|last| last.seq).max().unwrap_or(0);
        if !self.can_fork()
            || self.devices[device].forked.is_some()
            || live > written
            || held > written
        {
            return false;
        }
        let Some((disk, length)) = self.devices[device].copy.take() else {
            return false;
        };
        self.server.links.remove(&device);
        let now = self.now;
        let (device, ledger) = self.parts(device);
        device.disk = disk;
        device.reopen(now);
        if device.last_seq() < written {
            let mut own = ledger.clone();
            own.rewind(name, length);
            device.forked = Some(own);
            ledger.keep_upto(name, written);
        } else {
            ledger.rewind(name, length);
        }
        self.rewound += 1;
        true
    }

    /// 同期が止まってよい端末を、もう1台増やせるか。
    fn can_fork(&self) -> bool {
        let forked = self.devices.iter().filter(|d| d.forked.is_some()).count();
        forked + 2 < self.devices.len()
    }

    /// 今のファイルを取っておく。
    pub fn copy(&mut self, device: usize) {
        let length = self.ledger.length(device as u16 + 1);
        let device = &mut self.devices[device];
        if device.forked.is_none() && !device.disk.file.is_empty() {
            device.copy = Some((device.disk.clone(), length));
        }
    }

    pub fn power_off(&mut self, device: usize, random: &mut Random) {
        let name = device as u16 + 1;
        let rejoined = self.devices[device].rejoined;
        if rejoined > 0 && !self.can_fork() {
            return;
        }
        self.server.links.remove(&device);
        let now = self.now;
        let before = self.ledger.clone();
        self.with(device, |device, ledger| {
            device.power_off(random, ledger, now)
        });
        let (device, ledger) = self.parts(device);
        if device.forked.is_none() && device.last_seq() < rejoined {
            // つながり直せたことを保存する前だった。送った記録を、また失っている
            device.forked = Some(std::mem::replace(ledger, before));
            let written = self.server.seqs.get(&name).copied().unwrap_or(0);
            self.ledger.keep_upto(name, written);
        }
    }

    /// サーバーが落ちて、立ち上がる。`written` なら、書いた直後で知らせる前に落ちる。
    pub fn crash(&mut self, written: bool) {
        if written {
            self.server.write(false);
        }
        self.server.crash();
        for device in &mut self.devices {
            device.replica.disconnected();
        }
    }

    /// まとめを作る。送るのは、次に保存したあと。
    pub fn compact(&mut self, device: usize, floor: u64, erase: bool) {
        let replica = &mut self.devices[device].replica;
        let made = replica.compact(floor, erase);
        made.expect("まとめを開き直すと同じ中身になる");
    }

    /// 全員がつながり直し、送り終えるまで待つ。
    pub fn settle(&mut self) {
        self.settle_only(&(0..self.devices.len()).collect::<Vec<_>>());
    }

    /// 選んだ端末だけがつながり直し、送り終えるまで待つ。
    pub fn settle_only(&mut self, devices: &[usize]) {
        for _ in 0..50 {
            for device in devices.iter().copied() {
                self.devices[device].replica.seal();
                if self.devices[device].replica.stopped().is_some() {
                    self.flush(device);
                    continue;
                }
                self.connect(device);
                self.flush(device);
                while self
                    .server
                    .links
                    .get(&device)
                    .is_some_and(|link| !link.up.is_empty())
                {
                    self.up(device);
                }
            }
            self.server.write(true);
            for device in devices.iter().copied() {
                while self
                    .server
                    .links
                    .get(&device)
                    .is_some_and(|link| !link.down.is_empty())
                {
                    self.down(device);
                }
            }
            let quiet = |index: &usize| {
                let replica = &self.devices[*index].replica;
                let caught_up = replica.is_settled()
                    && replica.number() == self.server.written()
                    && self.server.links.contains_key(index);
                replica.stopped().is_some() || caught_up
            };
            if devices.iter().all(quiet) {
                return;
            }
        }
        panic!("送り終わらない");
    }

    pub fn check(&mut self) -> usize {
        self.settle();
        // 送った記録を失った端末だけが止まり、その端末で書いた文字は端末に残る
        for device in &self.devices {
            let replica = &device.replica;
            assert_eq!(replica.stopped().is_some(), device.forked.is_some());
            if let Some(own) = &device.forked {
                own.check_own(replica.device(), replica.view());
            }
        }
        let alive = self.devices.iter().position(|d| d.forked.is_none());
        let first = alive.expect("止まらない端末がある");
        // 最後にもう一度まとめ、それを全員が受け取る
        self.compact(first, self.devices[first].replica.number(), false);
        self.settle();

        let floor = self.devices[first].replica.floor();
        let expected = self.devices[first].replica.confirmed().clone();
        for device in &mut self.devices {
            if device.forked.is_some() {
                continue;
            }
            let name = device.replica.device();
            assert!(
                *device.replica.confirmed() == expected,
                "端末{name}の中身が違う"
            );
            assert!(*device.replica.view() == expected, "端末{name}の画面が違う");
            device.save(&mut self.ledger);
            let stored = device.disk.stored().unwrap();
            let (mut reopened, _) = Replica::open(stored, 0).unwrap();
            let mut reopened_state = reopened.confirmed().clone();
            reopened_state.prune(floor);
            same(
                &reopened_state,
                &expected,
                &format!("端末{name}を開き直した"),
            );
            assert!(reopened.is_settled());
            assert!(reopened.to_save().is_none() && reopened.outgoing().is_empty());
        }

        // 新しい端末は、まとめから始めても同じになる
        let newcomer = self.devices.len();
        self.devices
            .push(Device::new(newcomer as u16 + 1, self.now));
        self.settle();
        let joined = self.devices[newcomer].replica.confirmed();
        same(joined, &expected, "新しい端末");

        // まとめを使わず、始めから全部の記録を当てても同じになる
        let mut replayed = self.replay();
        replayed.prune(floor);
        same(&replayed, &expected, "始めから当て直した状態");

        let checked = self.ledger.check(&expected);
        checked.unwrap_or_else(|(para, problem)| {
            let name = format!("{para:?}");
            for (number, sealed) in &self.server.archive {
                let batch = Record::open(sealed).unwrap().batch;
                for (index, op) in batch.ops.iter().enumerate() {
                    if format!("{op:?}").contains(&name) {
                        let (device, seq, base) = (batch.device, batch.seq, sealed.base);
                        eprintln!("{number}：{device}/{seq}/{index}（元 {base}）{op:?}");
                    }
                }
            }
            panic!("{problem}")
        })
    }

    /// 始めから当て直しながら、ロックした本文が変わらないことも見る。
    fn replay(&self) -> State {
        let mut state = State::default();
        let mut events = Vec::new();
        for (number, sealed) in &self.server.archive {
            let batch = Record::open(sealed).unwrap().batch;
            let mut whole = state.clone();
            whole.apply(&batch, *number, &mut events);
            // 添えた中身は、変更を当てずに取り込む
            let mut attached = batch.clone();
            attached.ops.clear();
            state.apply(&attached, *number, &mut events);
            for (index, op) in batch.ops.iter().enumerate() {
                let before = locked(&state);
                let id = OpId {
                    device: batch.device,
                    seq: batch.seq,
                    index: index as u32,
                };
                state.apply_op(id, op, *number, &mut events);
                if !matches!(op, Op::Lock { .. } | Op::Purge { .. }) {
                    assert_eq!(before, locked(&state), "ロックした本文が変わった：{op:?}");
                }
            }
            assert!(state == whole);
        }
        state
    }
}

/// 違えば、違う所を出して止まる。
fn same(found: &State, expected: &State, name: &str) {
    if found == expected {
        return;
    }
    assert_eq!(found.seen, expected.seen, "{name}：当てた記録");
    assert_eq!(found.work, expected.work, "{name}：作品");
    assert_eq!(found.nodes, expected.nodes, "{name}：木");
    let bodies = |state: &State| {
        state
            .bodies()
            .map(|(h, b)| (h, b.to_vec()))
            .collect::<Vec<_>>()
    };
    assert_eq!(bodies(found), bodies(expected), "{name}：段落");
    assert_eq!(found.loose, expected.loose, "{name}：ゴミ箱の文章");
    assert_eq!(found.history, expected.history, "{name}：前の版");
    assert_eq!(found.dead, expected.dead, "{name}：消えた段落");
    panic!("{name}：段落の索引が違う");
}

/// ロックしている節の本文。
fn locked(state: &State) -> Vec<(NodeId, Vec<String>)> {
    let nodes = state.nodes.iter().filter(|(_, node)| node.locked);
    let text = |node: &NodeId| {
        let home = Home {
            node: *node,
            part: Part::Body,
        };
        let main = state.body(home).iter().filter_map(|p| p.main.as_ref());
        main.map(|main| main.content.text.clone()).collect()
    };
    nodes.map(|(id, _)| (*id, text(id))).collect()
}
