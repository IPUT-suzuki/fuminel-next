use std::time::Duration;

use model::{
    Content, DeviceId, Edit, Home, Kind, NodeId, Op, OpId, Order, ParaId, Part, Place, State,
};
use sync::{Pos, Replica};

use crate::{ANSWER, Event, Machine, Storage, StorageError, TAKE_OVER, schedule::Schedule};

/// 開いている1つの作品。
///
/// 窓口から届いた出来事を [`Self::handle`] に渡し、[`Self::wake_at`] の時刻に [`Self::tick`] を呼ぶ。
/// `now` は、始まりを問わない、戻らない時計の時刻。
pub struct Work<S> {
    storage: S,
    /// 新しい作品に使う端末の番号。保存してある作品は、その中の番号を使う
    device: DeviceId,
    replica: Option<Replica>,
    access: Access,
    schedule: Schedule,
    saving: bool,
    /// 書いている間に、すぐ保存するよう頼まれた
    hurry: bool,
    /// 窓口の答えを待つ期限。過ぎたら知らせるだけで、答えは待ち続ける
    answer_by: Option<Duration>,
    /// 保存したものを読んだか、保存したことがある。無くなったか壊れたと分かったら偽に戻す
    on_disk: bool,
    /// 別の所が保存したものを、まだ読み直していない
    outdated: bool,
    reading: bool,
    problem: Option<Problem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Opening,
    Writing,
    /// 別の所へ編集を移すため、残りを保存している。もう書けない
    HandingOver,
    ReadOnly,
    /// 編集が移ってくるのを待っている。まだ書けない
    TakingOver,
    /// 窓口が動かない。`view` に残っているものは読める
    Stopped,
}

/// 利用者に知らせること。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// 開けない、または保存が動かなくなった
    Stopped(StorageError),
    /// 保存できていない。次に保存できたら消える
    Save(StorageError),
    /// 編集を移せなかった
    TakeOver(StorageError),
    /// 開く・保存する頼みに、窓口が答えない。答えが届いたら消える
    NoAnswer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// 今は書けない。[`Work::access`] を見る
    NotWriting,
    Edit(sync::Error),
    /// 置けない所、または並べる基準の節が同じ親の下に無い。何も書いていない
    Misplaced,
    /// 節か文章が無い。何も書いていない
    Missing,
    /// 節か、その親がゴミ箱にある。何も書いていない
    Trashed,
    /// ゴミ箱に無い節を、戻すか完全に消そうとした。何も書いていない
    NotTrashed,
    /// ゴミ箱の文章の元の場面が使えない。置く所を渡して呼び直す。何も書いていない
    NoHome,
}

/// 場面の節に、最後に書いた所を残す値の名前。
const CURSOR: &str = "cursor";

fn cursor_bytes(pos: Pos) -> Vec<u8> {
    let OpId { device, seq, index } = pos.para.0;
    let mut bytes = Vec::with_capacity(18);
    bytes.extend(device.to_le_bytes());
    bytes.extend(seq.to_le_bytes());
    bytes.extend(index.to_le_bytes());
    bytes.extend((pos.byte as u64).to_le_bytes());
    bytes
}

fn cursor_pos(bytes: &[u8]) -> Option<Pos> {
    let bytes: &[u8; 18] = bytes.try_into().ok()?;
    let device = u16::from_le_bytes(bytes[0..2].try_into().ok()?);
    let seq = u32::from_le_bytes(bytes[2..6].try_into().ok()?);
    let index = u32::from_le_bytes(bytes[6..10].try_into().ok()?);
    let byte = u64::from_le_bytes(bytes[10..18].try_into().ok()?);
    Some(Pos {
        para: ParaId(OpId { device, seq, index }),
        byte: usize::try_from(byte).ok()?,
    })
}

pub(crate) fn body(node: NodeId) -> Home {
    Home {
        node,
        part: Part::Body,
    }
}

impl<S: Storage> Work<S> {
    /// `storage` は開き始めていて、結果が [`Event::Opened`] か [`Event::Stopped`] で届く。
    pub fn new(storage: S, device: DeviceId, now: Duration) -> Self {
        Self {
            storage,
            device,
            replica: None,
            access: Access::Opening,
            schedule: Schedule::default(),
            saving: false,
            hurry: false,
            answer_by: Some(now + ANSWER),
            on_disk: false,
            outdated: false,
            reading: false,
            problem: None,
        }
    }

    // --- 見る ---

    /// 画面に出す状態。開くまでは `None`。
    pub fn view(&self) -> Option<&State> {
        self.replica.as_ref().map(Replica::view)
    }

    /// はじめの場面の本文。場面が無ければ `None`。
    pub fn scene(&self) -> Option<Home> {
        let nodes = self.view()?.nodes.iter();
        let scenes = nodes.filter(|(_, node)| node.kind == Kind::Scene && node.trashed.is_none());
        let first = scenes.min_by_key(|(id, node)| (&node.order, **id));
        first.map(|(id, _)| body(*id))
    }

    /// 作品を開き直したときにカーソルを置く所。`home` の場面に残してある、最後に書いた所。
    ///
    /// 残していないか、その段落がもう無ければ（ほかの端末で消えたなど）、場面の最後の段落の終わり。
    /// 段落が1つも無ければ `None`。字の途中を指していれば、手前の字の切れ目に直す。
    pub fn resume(&self, home: Home) -> Option<Pos> {
        let state = self.view()?;
        let body = state.body(home);
        let saved = state.nodes.get(&home.node);
        let saved = saved.and_then(|node| cursor_pos(node.fields.get(CURSOR)?));
        let saved = saved.and_then(|pos| {
            let para = body.iter().find(|para| para.id == pos.para)?;
            let text = para.main.as_ref()?.content.text.as_str();
            let mut byte = pos.byte.min(text.len());
            while !text.is_char_boundary(byte) {
                byte -= 1;
            }
            Some(Pos { byte, ..pos })
        });
        saved.or_else(|| {
            let last = body.iter().rfind(|para| para.main.is_some())?;
            let text = last.main.as_ref()?.content.text.as_str();
            Some(Pos {
                para: last.id,
                byte: text.len(),
            })
        })
    }

    /// 最後に書いた所を、場面の節に残す。同じ所なら何もしない。
    pub fn remember(&mut self, home: Home, pos: Pos, now: Duration) -> Result<(), WriteError> {
        let value = Some(cursor_bytes(pos));
        let known = self.view().and_then(|state| state.nodes.get(&home.node));
        match known {
            Some(node) if node.fields.get(CURSOR) != value.as_ref() => {}
            _ => return Ok(()),
        }
        let op = Op::Field {
            node: home.node,
            key: CURSOR.to_owned(),
            value,
        };
        self.push(op, now).map(|_| ())
    }

    pub fn access(&self) -> Access {
        self.access
    }

    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// ここで書いたものが、すべて端末に残っているか。残っていると言えないときは偽。
    pub fn is_saved(&self) -> bool {
        let written = !self.saving && !self.has_unsaved();
        match self.access {
            // 読むだけの新しい作品は、まだファイルが無いだけで、失うものは無い
            Access::ReadOnly | Access::TakingOver => true,
            Access::Stopped => self.on_disk && written,
            Access::Opening | Access::Writing | Access::HandingOver => written,
        }
    }

    fn has_unsaved(&self) -> bool {
        self.replica.as_ref().is_some_and(Replica::has_unsaved)
    }

    // --- 書く ---

    /// 場面を1つ作る。
    pub fn create_scene(&mut self, now: Duration) -> Result<Home, WriteError> {
        let place = Place {
            parent: None,
            order: Order::between(None, None, self.device),
        };
        let create = Op::CreateNode {
            kind: Kind::Scene,
            place,
            title: String::new(),
        };
        Ok(body(NodeId(self.push(create, now)?)))
    }

    /// 本文のエディタが作った置き換えを書く。終わりの位置を返す。
    pub fn edit(&mut self, home: Home, edit: &Edit, now: Duration) -> Result<Pos, WriteError> {
        self.write(now, |replica| sync::edit(replica, home, edit))
    }

    /// 本文の範囲を置き換える。終わりの位置を返す。
    pub fn replace(
        &mut self,
        home: Home,
        start: Pos,
        end: Pos,
        text: &str,
        now: Duration,
    ) -> Result<Pos, WriteError> {
        self.write(now, |replica| {
            sync::replace(replica, home, start, end, text)
        })
    }

    /// 節の終わりに段落を足す。
    pub fn append_paragraph(
        &mut self,
        home: Home,
        content: Content,
        now: Duration,
    ) -> Result<ParaId, WriteError> {
        self.write(now, |replica| {
            sync::append_paragraph(replica, home, content)
        })
    }

    pub fn push(&mut self, op: Op, now: Duration) -> Result<OpId, WriteError> {
        self.write(now, |replica| replica.push(op))
    }

    fn write<T>(
        &mut self,
        now: Duration,
        edit: impl FnOnce(&mut Replica) -> Result<T, sync::Error>,
    ) -> Result<T, WriteError> {
        self.write_with(now, |replica| edit(replica).map_err(WriteError::Edit))
    }

    /// 書けるときだけ `edit` を呼ぶ。変更をいくつも書くときは、`edit` の中で、先に失敗する条件を全部確かめる。
    pub(crate) fn write_with<T>(
        &mut self,
        now: Duration,
        edit: impl FnOnce(&mut Replica) -> Result<T, WriteError>,
    ) -> Result<T, WriteError> {
        let replica = self.replica.as_mut();
        let replica = replica.filter(|_| self.access == Access::Writing);
        let result = edit(replica.ok_or(WriteError::NotWriting)?);
        self.schedule.edited(now);
        result
    }

    // --- 保存する ---

    /// 次に [`Self::tick`] を呼ぶ時刻。
    pub fn wake_at(&self) -> Option<Duration> {
        self.save_at().into_iter().chain(self.answer_by).min()
    }

    fn save_at(&self) -> Option<Duration> {
        let waiting = self.access == Access::Writing && !self.saving;
        self.schedule.due().filter(|_| waiting)
    }

    pub fn tick(&mut self, now: Duration) {
        if self.answer_by.is_some_and(|by| by <= now) {
            self.answer_by = None;
            self.problem = Some(Problem::NoAnswer);
            match self.access {
                // 頼んだ所はもう諦めている。書けないまま待たせない
                Access::HandingOver => {
                    self.storage.refuse();
                    self.access = Access::Writing;
                }
                // もう一度頼めるようにする。遅れて移ってきたら、そのときに書けるようになる
                Access::TakingOver => {
                    self.access = Access::ReadOnly;
                    self.problem = Some(Problem::TakeOver(StorageError::NoAnswer));
                }
                _ => {}
            }
        }
        if self.save_at().is_some_and(|due| due <= now) {
            self.save(now);
        }
        self.read_again();
    }

    /// 時刻を待たずに保存する。画面が隠れるときや、閉じるときに呼ぶ。
    ///
    /// 書いている途中なら、書き終えてすぐに続きを保存する。隠れたタブでは、次の時刻に
    /// 起きられるとは限らない。
    pub fn save_now(&mut self, now: Duration) {
        if self.access == Access::Writing {
            self.hurry = self.saving;
            self.save(now);
        }
    }

    fn save(&mut self, now: Duration) {
        // 書いている間に打った分の時刻を、消さずに残す
        if self.saving {
            return;
        }
        let save = self.replica.as_mut().and_then(Replica::to_save);
        self.schedule.started();
        self.hurry = false;
        if let Some(save) = save {
            self.saving = true;
            self.answer_by = Some(now + ANSWER);
            self.storage.save(save);
        }
    }

    // --- 別の所と、編集を移す ---

    /// 読むだけで開いているとき、ここで書けるようにする。
    pub fn take_over(&mut self, now: Duration) {
        if self.access == Access::ReadOnly {
            self.access = Access::TakingOver;
            self.problem = None;
            // 相手を待つ時間に、開く時間を足す
            self.answer_by = Some(now + TAKE_OVER + ANSWER);
            self.storage.take_over();
        }
    }

    /// 残りをすべて保存してから手放す。
    fn hand_over(&mut self, now: Duration) {
        if self.saving || self.has_unsaved() {
            self.save(now);
        } else {
            self.storage.release();
            self.access = Access::ReadOnly;
        }
    }

    /// 別の所が保存していたら読み直す。編集が移るのを待つ間は、移ったときに全部を読むので待つ。
    fn read_again(&mut self) {
        if self.outdated && !self.reading && self.access == Access::ReadOnly {
            self.outdated = false;
            self.reading = true;
            self.storage.read();
        }
    }

    // --- 窓口から届いたもの ---

    /// [`Event::Asked`] を渡すと、すぐに書けなくなる。変換の途中なら、画面は確定してから渡す。
    pub fn handle(&mut self, event: Event, now: Duration) {
        if self.access == Access::Stopped {
            return;
        }
        match event {
            Event::Opened {
                writable,
                stored,
                at,
            } => self.opened(writable, stored, at, now),
            Event::Changed => self.outdated = true,
            Event::Read { stored, at } => {
                self.reading = false;
                let reader = matches!(self.access, Access::ReadOnly | Access::TakingOver);
                // 読めなければ、今の画面のまま次の知らせを待つ
                let stored = stored.filter(|_| reader);
                if let Some(Ok((replica, _))) = stored.map(|stored| Replica::open(stored, at)) {
                    self.replica = Some(replica);
                    self.on_disk = true;
                }
            }
            Event::Saved => {
                if !std::mem::take(&mut self.saving) {
                    return;
                }
                self.answer_by = None;
                self.on_disk = true;
                if let Some(replica) = &mut self.replica {
                    replica.saved();
                }
                self.problem = None;
                if self.access == Access::HandingOver {
                    self.hand_over(now);
                } else if self.hurry {
                    self.save(now);
                } else {
                    self.tick(now);
                }
            }
            Event::SaveFailed(error) => {
                if !self.save_failed() {
                    return;
                }
                self.schedule.failed(now);
                self.problem = Some(Problem::Save(error));
                if self.access == Access::HandingOver {
                    self.storage.refuse();
                    self.access = Access::Writing;
                }
            }
            Event::Asked => {
                if self.access == Access::Writing {
                    self.access = Access::HandingOver;
                    self.hand_over(now);
                }
            }
            Event::TakeOverFailed(error) => {
                if self.access == Access::TakingOver {
                    self.answer_by = None;
                    self.access = Access::ReadOnly;
                    self.problem = Some(Problem::TakeOver(error));
                }
            }
            Event::Stopped(error) => {
                self.save_failed();
                self.stop(error);
            }
        }
        self.read_again();
    }

    fn opened(&mut self, writable: bool, stored: Option<sync::Stored>, at: u64, now: Duration) {
        let replica = match stored {
            Some(stored) => Replica::open(stored, at)
                .map(|(replica, _)| replica)
                .map_err(StorageError::Data),
            // 空の作品として始めると、画面に残っている文を消してしまう
            None if self.on_disk => Err(StorageError::Gone),
            None => Ok(Replica::new(self.device, at)),
        };
        match replica {
            Ok(replica) => {
                self.answer_by = None;
                self.on_disk |= !replica.has_unsaved();
                self.replica = Some(replica);
                self.problem = None;
                self.reading = false;
                self.access = if writable {
                    self.outdated = false;
                    Access::Writing
                } else {
                    Access::ReadOnly
                };
                // 新しい作品は、まだ何も打たなくても保存する
                if writable && self.has_unsaved() {
                    self.schedule.edited(now);
                }
            }
            Err(error) => self.stop(error),
        }
    }

    fn save_failed(&mut self) -> bool {
        let saving = std::mem::take(&mut self.saving);
        if saving {
            self.answer_by = None;
        }
        if let Some(replica) = self.replica.as_mut().filter(|_| saving) {
            replica.save_failed();
        }
        saving
    }

    fn stop(&mut self, error: StorageError) {
        self.storage.close();
        self.access = Access::Stopped;
        self.answer_by = None;
        if matches!(error, StorageError::Gone | StorageError::Data(_)) {
            self.on_disk = false;
        }
        self.problem = Some(Problem::Stopped(error));
    }
}

impl<S: Storage> Machine for Work<S> {
    fn handle(&mut self, event: Event, now: Duration) {
        Work::handle(self, event, now);
    }

    fn tick(&mut self, now: Duration) {
        Work::tick(self, now);
    }

    fn wake_at(&self) -> Option<Duration> {
        Work::wake_at(self)
    }

    fn save_now(&mut self, now: Duration) {
        Work::save_now(self, now);
    }

    fn shown(&self) -> (Access, Option<Problem>) {
        (self.access(), self.problem().cloned())
    }
}
