use std::collections::BTreeMap;

use model::{Content, Home, Kind, NodeId, Op, OpId, Order, Part, Place, State};
use sync::{Author, Record, Replica, Stamp, ToServer, append_paragraph};

use super::{
    device::{Device, Pen},
    ledger::Ledger,
    server::{Link, Server},
};

/// 1つの作品と、それを開く端末とサーバー。
pub struct World {
    pub server: Server,
    pub devices: Vec<Device>,
    pub ledger: Ledger,
    /// 送ったもの。同じ番号で違う中身を封じていないかを見る
    sealed: BTreeMap<Stamp, String>,
}

impl World {
    pub fn new(count: usize) -> Self {
        let mut world = Self {
            server: Server::default(),
            devices: (1..=count)
                .map(|device| Device::new(device as u16))
                .collect(),
            ledger: Ledger::default(),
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

    /// 保存してから、送れるものを送る。
    pub fn flush(&mut self, device: usize) {
        let Some(link) = self.server.links.get_mut(&device) else {
            self.devices[device].save(&mut self.ledger);
            return;
        };
        // 保存する前は、何も送らない
        if self.devices[device].replica.to_save().is_some() {
            assert!(self.devices[device].replica.outgoing().is_empty());
        }
        self.devices[device].save(&mut self.ledger);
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
        if !self.server.take(device) {
            self.cut(device);
        }
    }

    pub fn down(&mut self, device: usize) {
        let link = self.server.links.get_mut(&device);
        if let Some(message) = link.and_then(|link| link.down.pop_front()) {
            let device = &mut self.devices[device];
            device
                .replica
                .receive(message)
                .expect("届いたものを取り込める");
            device.check_events();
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
        for _ in 0..50 {
            for device in 0..self.devices.len() {
                self.devices[device].replica.seal();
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
            for device in 0..self.devices.len() {
                while self
                    .server
                    .links
                    .get(&device)
                    .is_some_and(|link| !link.down.is_empty())
                {
                    self.down(device);
                }
            }
            let quiet = |device: &Device| {
                device.replica.is_settled() && device.replica.number() == self.server.written()
            };
            if self.devices.iter().all(quiet) && self.server.links.len() == self.devices.len() {
                return;
            }
        }
        panic!("送り終わらない");
    }

    pub fn check(&mut self) -> usize {
        self.settle();
        // 最後にもう一度まとめ、それを全員が受け取る
        self.compact(0, self.devices[0].replica.number(), false);
        self.settle();

        let floor = self.devices[0].replica.floor();
        let expected = self.devices[0].replica.confirmed().clone();
        for device in &mut self.devices {
            let name = device.replica.device();
            assert!(
                *device.replica.confirmed() == expected,
                "端末{name}の中身が違う"
            );
            assert!(*device.replica.view() == expected, "端末{name}の画面が違う");
            device.save(&mut self.ledger);
            let stored = device.disk.stored().unwrap();
            let (mut reopened, _) = Replica::open(stored).unwrap();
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
        self.devices.push(Device::new(newcomer as u16 + 1));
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
