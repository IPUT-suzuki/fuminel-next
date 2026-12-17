use std::collections::BTreeMap;

use model::{
    Change, Content, Event, Home, Kind, Mark, MarkKind, NodeId, Op, OpId, Order, ParaId, Paragraph,
    Part, Place, State, WorkField,
};
use sync::{Author, Error, Pos, Replica, Save, Stamp, Stored, anchor, append_paragraph, replace};

use super::{Random, ledger::Ledger};

/// 落ちても残る、端末のファイル。
#[derive(Clone, Default)]
pub struct Disk {
    pub file: Vec<u8>,
    pub parts: BTreeMap<Stamp, Vec<u8>>,
}

impl Disk {
    fn write(&mut self, save: Save) {
        match save {
            Save::Append(bytes) => self.file.extend(bytes),
            Save::Rewrite { file, parts } => {
                self.file = file;
                self.parts = parts.into_iter().collect();
            }
        }
    }

    pub fn stored(&self) -> Result<Stored, Error> {
        let needed = Replica::parts_needed(&self.file)?;
        Ok(Stored {
            file: self.file.clone(),
            parts: needed
                .into_iter()
                .map(|id| (id, self.parts[&id].clone()))
                .collect(),
        })
    }
}

pub struct Device {
    pub replica: Replica,
    pub disk: Disk,
    /// 書いている途中の保存
    writing: Option<Save>,
    /// 前に取っておいたファイルと、そのときの控えの長さ。端末のデータが戻るときに使う
    pub copy: Option<(Disk, usize)>,
    /// 送った記録を失ったまま、同じ番号で書き続けている。次につながると、同期が止まる。
    /// その後に書いたものは、全員の控えとは分けて控える
    pub forked: Option<Ledger>,
    /// 戻ったあと、失った記録と同じ中身だったのでつながり直せたときの、最後の記録の番号。
    /// これが端末に残る前に電源が落ちると、また戻った所から始まる
    pub rejoined: u32,
    cursor: Option<(Home, Pos)>,
    pub torn: usize,
    /// 書いている間に、続きが書かれた保存
    pub overlapped: usize,
    pub failed_saves: usize,
    pub conflicts: usize,
    pub held: usize,
    pub put_in_trash: usize,
    pub edited_in_trash: usize,
    pub anchors: usize,
}

/// 書いたものを控えに写しながら書く。
pub struct Pen<'a> {
    pub replica: &'a mut Replica,
    pub ledger: &'a mut Ledger,
}

impl Author for Pen<'_> {
    fn device(&self) -> u16 {
        self.replica.device()
    }

    fn view(&self) -> &State {
        self.replica.view()
    }

    fn push(&mut self, op: Op) -> Result<OpId, Error> {
        let id = self.replica.push(op.clone())?;
        self.ledger.note(id, &op);
        Ok(id)
    }
}

impl Device {
    pub fn new(device: u16, now: u64) -> Self {
        Self {
            replica: Replica::new(device, now),
            disk: Disk::default(),
            writing: None,
            copy: None,
            forked: None,
            rejoined: 0,
            cursor: None,
            torn: 0,
            overlapped: 0,
            failed_saves: 0,
            conflicts: 0,
            held: 0,
            put_in_trash: 0,
            edited_in_trash: 0,
            anchors: 0,
        }
    }

    pub fn pen<'a>(&'a mut self, ledger: &'a mut Ledger) -> Pen<'a> {
        Pen {
            replica: &mut self.replica,
            ledger,
        }
    }

    /// 全部を保存し終える。
    pub fn save(&mut self, ledger: &mut Ledger) {
        self.finish_save(ledger);
        self.start_save(ledger);
        self.finish_save(ledger);
        assert!(!self.replica.has_unsaved());
    }

    /// 保存を始める。書き終えるまでの間も、書いたり届いたりする。
    pub fn start_save(&mut self, ledger: &mut Ledger) {
        if self.writing.is_some() {
            assert!(self.replica.to_save().is_none(), "2つの保存を同時に渡した");
            return;
        }
        self.writing = self.replica.to_save();
        if self.writing.is_some() {
            ledger.saving(self.replica.device());
        }
    }

    pub fn finish_save(&mut self, ledger: &mut Ledger) {
        if let Some(save) = self.writing.take() {
            self.disk.write(save);
            self.overlapped += usize::from(self.replica.has_unsaved());
            self.replica.saved();
            ledger.saved(self.replica.device());
        }
    }

    /// 容量が足りないなどで、書けなかった。
    pub fn fail_save(&mut self, random: &mut Random, ledger: &mut Ledger) {
        if let Some(save) = self.writing.take() {
            self.write_some(&save, random);
            self.replica.save_failed();
            ledger.save_failed(self.replica.device());
            self.failed_saves += 1;
        }
    }

    /// 途中まで書く。
    fn write_some(&mut self, save: &Save, random: &mut Random) {
        match save {
            Save::Append(bytes) => {
                let written = random.below(bytes.len());
                self.disk.file.extend(&bytes[..written]);
                // 大きさだけ伸びて、中身が書かれていないこともある
                let hole = random.below(bytes.len() - written);
                self.disk.file.extend(std::iter::repeat_n(0, hole));
                self.torn += usize::from(written + hole > 0);
            }
            Save::Rewrite { file, .. } => {
                // 途中までの新しいファイルは開けず、古いほうを使う
                let written = random.below(file.len());
                assert!(Replica::parts_needed(&file[..written]).is_err());
                self.torn += 1;
            }
        }
    }

    /// 電源が落ちて、開き直す。保存の途中なら、最後の枠が途中で切れる。
    pub fn power_off(&mut self, random: &mut Random, ledger: &mut Ledger, now: u64) {
        let device = self.replica.device();
        if random.chance(50) {
            self.start_save(ledger);
        }
        match self.writing.take() {
            // 書ききった直後に落ちた。アプリは知らないが、残っている
            Some(save) if random.chance(40) => {
                self.disk.write(save);
                ledger.saved(device);
            }
            Some(save) if random.chance(80) => self.write_some(&save, random),
            _ => {}
        }
        ledger.lost(device);
        self.reopen(now);
    }

    /// ファイルから開き直す。
    pub fn reopen(&mut self, now: u64) {
        (self.cursor, self.writing) = (None, None);
        self.replica = if self.disk.file.is_empty() {
            Replica::new(self.replica.device(), now)
        } else {
            let stored = self.disk.stored().expect("ファイルを読める");
            let (replica, size) = Replica::open(stored, now).expect("ファイルを開ける");
            self.disk.file.truncate(size);
            replica
        };
        self.check_events();
    }

    /// 閉じた記録の、最後の番号。
    pub fn last_seq(&self) -> u32 {
        let seen = &self.replica.view().seen;
        seen.get(&self.replica.device()).map_or(0, |last| last.seq)
    }

    pub fn check_events(&mut self) {
        for event in self.replica.take_events() {
            match event {
                Event::Broken(id) => panic!("当てられない記録：{id:?}"),
                Event::Conflict(_) => self.conflicts += 1,
                Event::HeldByLock(_) => self.held += 1,
                Event::PutInTrash(_) => self.put_in_trash += 1,
                Event::EditedInTrash(_) => self.edited_in_trash += 1,
            }
        }
    }

    // --- でたらめな利用者 ---

    pub fn act(&mut self, random: &mut Random, ledger: &mut Ledger) {
        let chosen = random.below(100);
        let done = match chosen {
            0..45 => self.type_on(random, ledger),
            45..60 => self.replace_range(random, ledger),
            60..63 => self.decorate(random, ledger),
            63..66 => self.point(random, ledger),
            66..72 => self.settle_conflict(random, ledger),
            72..76 => self.move_paragraph(random, ledger),
            76..80 => self.use_trash(random, ledger),
            _ => self.arrange(random, ledger),
        };
        done.unwrap_or_else(|error| panic!("変更を書けない（{chosen}）：{error:?}"));
    }

    /// 利用者が書ける所。ゴミ箱の中と、ロックした本文は書けない。
    fn writable(&self) -> Vec<Home> {
        let view = self.replica.view();
        let nodes = view.nodes.iter().filter(|(id, _)| !view.is_trashed(**id));
        let homes = nodes.flat_map(|(id, node)| {
            let body = matches!(node.kind, Kind::Scene | Kind::Item(_)) && !node.locked;
            let home = |part| Home { node: *id, part };
            let body = body.then(|| home(Part::Body));
            body.into_iter().chain([home(Part::Synopsis)])
        });
        // 本文を多めに選ぶ
        let homes: Vec<_> = homes.collect();
        let bodies = homes.iter().filter(|home| home.part == Part::Body);
        bodies
            .cycle()
            .take(homes.len() * 3)
            .chain(&homes)
            .copied()
            .collect()
    }

    fn type_on(&mut self, random: &mut Random, ledger: &mut Ledger) -> Result<(), Error> {
        let homes = self.writable();
        let kept = self.cursor.filter(|(home, at)| {
            let paragraph = self.replica.view().paragraph(at.para);
            let main = paragraph.and_then(|p| p.main.as_ref());
            homes.contains(home)
                && self.replica.view().home(at.para) == Some(*home)
                && main.is_some_and(|main| main.content.text.is_char_boundary(at.byte))
        });
        let (home, at) = match kept {
            Some(kept) if random.chance(75) => kept,
            _ => {
                let Some(home) = random.pick(&homes).copied() else {
                    return Ok(());
                };
                let shown = shown(self.replica.view(), home);
                let Some(para) = random.pick(&shown).copied() else {
                    let content = Content::plain(words(random));
                    append_paragraph(&mut self.pen(ledger), home, content)?;
                    return Ok(());
                };
                (home, self.place_in(random, para))
            }
        };
        let mut text = words(random);
        if random.chance(15) {
            text.push('\n');
            text.push_str(&words(random));
        }
        let at = replace(&mut self.pen(ledger), home, at, at, &text)?;
        self.cursor = Some((home, at));
        Ok(())
    }

    fn place_in(&self, random: &mut Random, para: ParaId) -> Pos {
        let paragraph = self.replica.view().paragraph(para).expect("今見た段落");
        let text = &paragraph.main.as_ref().expect("本文の段落").content.text;
        let byte = boundary(random, text);
        Pos { para, byte }
    }

    fn replace_range(&mut self, random: &mut Random, ledger: &mut Ledger) -> Result<(), Error> {
        let Some(home) = random.pick(&self.writable()).copied() else {
            return Ok(());
        };
        let shown = shown(self.replica.view(), home);
        if shown.is_empty() {
            return Ok(());
        }
        let first = random.below(shown.len());
        let last = (first + random.below(3)).min(shown.len() - 1);
        let mut start = self.place_in(random, shown[first]);
        let mut end = self.place_in(random, shown[last]);
        if first == last && end.byte < start.byte {
            std::mem::swap(&mut start, &mut end);
        }
        let text = match random.below(3) {
            0 => String::new(),
            1 => words(random),
            _ => format!("{}\n{}\n{}", words(random), words(random), words(random)),
        };
        let at = replace(&mut self.pen(ledger), home, start, end, &text)?;
        self.cursor = Some((home, at));
        Ok(())
    }

    fn decorate(&mut self, random: &mut Random, ledger: &mut Ledger) -> Result<(), Error> {
        let Some(home) = random.pick(&self.writable()).copied() else {
            return Ok(());
        };
        let shown = shown(self.replica.view(), home);
        let Some(para) = random.pick(&shown).copied() else {
            return Ok(());
        };
        let (a, b) = (self.place_in(random, para), self.place_in(random, para));
        let range = a.byte.min(b.byte)..a.byte.max(b.byte);
        if range.is_empty() {
            return Ok(());
        }
        let change = match random.below(4) {
            0 => Change::Unmark(range),
            kind => Change::Mark(Mark {
                range,
                kind: match kind {
                    1 => MarkKind::Ruby("るび".to_owned()),
                    2 => MarkKind::Emphasis,
                    _ => MarkKind::Upright,
                },
            }),
        };
        let from = self.replica.view().paragraph(para).expect("今見た段落");
        let op = Op::Edit {
            para,
            from: from.main.as_ref().expect("本文の段落").version,
            changes: vec![change],
        };
        self.pen(ledger).push(op).map(|_| ())
    }

    /// 本文の一節に目印を付ける。段落をまたぐこともある。
    fn point(&mut self, random: &mut Random, ledger: &mut Ledger) -> Result<(), Error> {
        let Some(home) = random.pick(&self.writable()).copied() else {
            return Ok(());
        };
        let shown = shown(self.replica.view(), home);
        if shown.is_empty() {
            return Ok(());
        }
        let first = random.below(shown.len());
        let last = (first + random.below(2)).min(shown.len() - 1);
        let mut start = self.place_in(random, shown[first]);
        let mut end = self.place_in(random, shown[last]);
        if first == last && end.byte < start.byte {
            std::mem::swap(&mut start, &mut end);
        }
        match anchor(&mut self.pen(ledger), home, start, end) {
            Ok(id) => {
                assert!(!self.replica.view().anchored(id).is_empty());
                self.anchors += 1;
                Ok(())
            }
            // 文字の無い範囲だった
            Err(Error::Malformed) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// ぶつかった段落を選ぶか、横に残ったほうを書き続ける。
    fn settle_conflict(&mut self, random: &mut Random, ledger: &mut Ledger) -> Result<(), Error> {
        let view = self.replica.view();
        let bodies = view
            .bodies()
            .filter(|(home, _)| !view.is_trashed(home.node));
        let waiting: Vec<_> = bodies
            .flat_map(|(_, body)| body)
            .filter(|p| !p.others.is_empty())
            .cloned()
            .collect();
        let Some(paragraph) = random.pick(&waiting) else {
            return Ok(());
        };
        let para = paragraph.id;
        let op = if random.chance(40) {
            let other = random.pick(&paragraph.others).expect("空でない");
            let text = &other.content.text;
            let change = Change::Splice {
                at: boundary(random, text),
                delete: 0,
                insert: words(random),
            };
            Op::Edit {
                para,
                from: other.version,
                changes: vec![change],
            }
        } else {
            let versions: Vec<_> = paragraph.variants().map(|v| v.version).collect();
            let keep = random
                .pick(&versions)
                .copied()
                .filter(|_| random.chance(85));
            let mut drop = versions;
            drop.retain(|version| Some(*version) != keep);
            Op::Resolve { para, keep, drop }
        };
        self.pen(ledger).push(op).map(|_| ())
    }

    fn move_paragraph(&mut self, random: &mut Random, ledger: &mut Ledger) -> Result<(), Error> {
        let homes = self.writable();
        let (Some(from), Some(home)) = (random.pick(&homes), random.pick(&homes).copied()) else {
            return Ok(());
        };
        let shown = shown(self.replica.view(), *from);
        let Some(para) = random.pick(&shown).copied() else {
            return Ok(());
        };
        let order = self.slot(random, home);
        let op = Op::MovePara { para, home, order };
        self.pen(ledger).push(op).map(|_| ())
    }

    fn slot(&self, random: &mut Random, home: Home) -> Order {
        let body = self.replica.view().body(home);
        let at = random.below(body.len() + 1);
        let before = at.checked_sub(1).map(|index| &body[index].order);
        Order::between(
            before,
            body.get(at).map(|p| &p.order),
            self.replica.device(),
        )
    }

    fn use_trash(&mut self, random: &mut Random, ledger: &mut Ledger) -> Result<(), Error> {
        let loose: Vec<_> = self.replica.view().loose.keys().copied().collect();
        let Some((para, version)) = random.pick(&loose).copied() else {
            return Ok(());
        };
        let home = random.pick(&self.writable()).copied();
        let op = match home {
            Some(home) if random.chance(70) => Op::RestoreText {
                para,
                version,
                home,
                order: self.slot(random, home),
            },
            _ => Op::PurgeText { para, version },
        };
        self.pen(ledger).push(op).map(|_| ())
    }

    /// 木と題名を変える。
    fn arrange(&mut self, random: &mut Random, ledger: &mut Ledger) -> Result<(), Error> {
        let view = self.replica.view();
        let (trashed, live): (Vec<_>, Vec<_>) = view
            .nodes
            .keys()
            .copied()
            .partition(|id| view.is_trashed(*id));
        let kind = match random.below(6) {
            0 => Kind::Chapter,
            1 => Kind::Episode,
            2 => Kind::Item("notes".to_owned()),
            _ => Kind::Scene,
        };
        let place = Place {
            parent: random.pick(&live).copied().filter(|_| random.chance(70)),
            order: Order::between(None, None, self.replica.device()),
        };
        // 合わない親を選ぶと、作った節がゴミ箱に入る。利用者はそう操作できない
        let fits = |parent: NodeId| match (&view.nodes[&parent].kind, &kind) {
            (Kind::Item(above), Kind::Item(below)) => above == below,
            (Kind::Chapter, Kind::Episode | Kind::Scene) | (Kind::Episode, Kind::Scene) => true,
            _ => false,
        };
        let place = Place {
            parent: place.parent.filter(|parent| fits(*parent)),
            ..place
        };
        let node = random.pick(&live).copied();
        let roots: Vec<_> = trashed
            .iter()
            .filter(|id| view.nodes[id].trashed.is_some())
            .copied()
            .collect();
        let root = random.pick(&roots).copied();
        let op = match (random.below(20), node, root) {
            (0..5, ..) => Some(Op::CreateNode {
                kind,
                place,
                title: words(random),
            }),
            (5..7, Some(node), _) => Some(Op::MoveNode { node, place }),
            (7..9, Some(node), _) => Some(Op::Title {
                node,
                title: words(random),
            }),
            (9..12, Some(node), _) => Some(Op::Lock {
                node,
                locked: !view.nodes[&node].locked,
            }),
            (12, Some(node), _) => Some(Op::Field {
                node,
                key: "色".to_owned(),
                value: random.chance(70).then(|| words(random).into_bytes()),
            }),
            (13..16, Some(node), _) => Some(Op::Trash { node }),
            (16..18, _, Some(node)) => Some(Op::Restore {
                node,
                place: random.chance(50).then_some(place),
            }),
            (18, _, Some(node)) => Some(view.purge(node)),
            (19, ..) => Some(Op::Work(match random.below(3) {
                0 => WorkField::Title(words(random)),
                1 => WorkField::Horizontal(random.chance(50)),
                _ => WorkField::Plugin("notes".to_owned(), random.chance(50)),
            })),
            _ => None,
        };
        if let Some(op) = op {
            self.pen(ledger).push(op)?;
        }
        Ok(())
    }
}

fn shown(view: &State, home: Home) -> Vec<ParaId> {
    let shown = view
        .body(home)
        .iter()
        .filter(|p: &&std::sync::Arc<Paragraph>| p.main.is_some());
    shown.map(|p| p.id).collect()
}

fn boundary(random: &mut Random, text: &str) -> usize {
    let mut places: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
    places.push(text.len());
    places[random.below(places.len())]
}

/// どの文字がどこから来たか分かるように、ばらばらの文字を使う。
fn words(random: &mut Random) -> String {
    let length = 1 + random.below(5);
    let letter = |_| char::from_u32(0x4e00 + random.below(5000) as u32).expect("漢字の範囲");
    (0..length).map(letter).collect()
}
