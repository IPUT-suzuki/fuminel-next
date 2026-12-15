use std::time::Duration;

use model::{Content, DeviceId, Home, Op, OpId, ParaId, State};
use sync::{Pos, Replica};

use crate::{Event, Storage, StorageError, schedule::Schedule};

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
    /// 保存したものを読んだか、保存したことがある
    on_disk: bool,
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// 今は書けない。[`Work::access`] を見る
    NotWriting,
    Edit(sync::Error),
}

impl<S: Storage> Work<S> {
    /// `storage` は開き始めていて、結果が [`Event::Opened`] か [`Event::Stopped`] で届く。
    pub fn new(storage: S, device: DeviceId) -> Self {
        Self {
            storage,
            device,
            replica: None,
            access: Access::Opening,
            schedule: Schedule::default(),
            saving: false,
            on_disk: false,
            problem: None,
        }
    }

    // --- 見る ---

    /// 画面に出す状態。開くまでは `None`。
    pub fn view(&self) -> Option<&State> {
        self.replica.as_ref().map(Replica::view)
    }

    pub fn access(&self) -> Access {
        self.access
    }

    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// ここで書いたものが、すべて端末に残っているか。
    pub fn is_saved(&self) -> bool {
        // 読むだけの新しい作品は、まだファイルが無いだけで、失うものは無い
        let reading = matches!(self.access, Access::ReadOnly | Access::TakingOver);
        reading || !self.saving && !self.has_unsaved()
    }

    fn has_unsaved(&self) -> bool {
        self.replica.as_ref().is_some_and(Replica::has_unsaved)
    }

    // --- 書く ---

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
        let replica = self.replica.as_mut();
        let replica = replica.filter(|_| self.access == Access::Writing);
        let result = edit(replica.ok_or(WriteError::NotWriting)?);
        self.schedule.edited(now);
        result.map_err(WriteError::Edit)
    }

    // --- 保存する ---

    /// 次に [`Self::tick`] を呼ぶ時刻。
    pub fn wake_at(&self) -> Option<Duration> {
        let waiting = self.access == Access::Writing && !self.saving;
        self.schedule.due().filter(|_| waiting)
    }

    pub fn tick(&mut self, now: Duration) {
        if self.wake_at().is_some_and(|due| due <= now) {
            self.save();
        }
    }

    /// 時刻を待たずに保存する。画面が隠れるときや、閉じるときに呼ぶ。
    pub fn save_now(&mut self) {
        if self.access == Access::Writing {
            self.save();
        }
    }

    fn save(&mut self) {
        // 書いている間に打った分の時刻を、消さずに残す
        if self.saving {
            return;
        }
        let save = self.replica.as_mut().and_then(Replica::to_save);
        self.schedule.started();
        if let Some(save) = save {
            self.saving = true;
            self.storage.save(save);
        }
    }

    // --- 別の所と、編集を移す ---

    /// 読むだけで開いているとき、ここで書けるようにする。
    pub fn take_over(&mut self) {
        if self.access == Access::ReadOnly {
            self.access = Access::TakingOver;
            self.problem = None;
            self.storage.take_over();
        }
    }

    /// 残りをすべて保存してから手放す。
    fn hand_over(&mut self) {
        if self.saving || self.has_unsaved() {
            self.save();
        } else {
            self.storage.release();
            self.access = Access::ReadOnly;
        }
    }

    // --- 窓口から届いたもの ---

    /// [`Event::Asked`] を渡すと、すぐに書けなくなる。変換の途中なら、画面は確定してから渡す。
    pub fn handle(&mut self, event: Event, now: Duration) {
        match event {
            Event::Opened {
                writable,
                stored,
                at,
            } => self.opened(writable, stored, at, now),
            Event::Saved => {
                if !std::mem::take(&mut self.saving) {
                    return;
                }
                self.on_disk = true;
                if let Some(replica) = &mut self.replica {
                    replica.saved();
                }
                self.problem = None;
                if self.access == Access::HandingOver {
                    self.hand_over();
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
                    self.hand_over();
                }
            }
            Event::TakeOverFailed(error) => {
                if self.access == Access::TakingOver {
                    self.access = Access::ReadOnly;
                    self.problem = Some(Problem::TakeOver(error));
                }
            }
            Event::Stopped(error) => {
                self.save_failed();
                self.stop(error);
            }
        }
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
                self.on_disk |= !replica.has_unsaved();
                self.replica = Some(replica);
                self.problem = None;
                self.access = if writable {
                    Access::Writing
                } else {
                    Access::ReadOnly
                };
                // 新しい作品は、まだ何も打たなくても保存する
                if writable && self.has_unsaved() {
                    self.schedule.edited(now);
                }
            }
            Err(error) => {
                if writable {
                    self.storage.release();
                }
                self.stop(error);
            }
        }
    }

    fn save_failed(&mut self) -> bool {
        let saving = std::mem::take(&mut self.saving);
        if let Some(replica) = self.replica.as_mut().filter(|_| saving) {
            replica.save_failed();
        }
        saving
    }

    fn stop(&mut self, error: StorageError) {
        self.access = Access::Stopped;
        self.problem = Some(Problem::Stopped(error));
    }
}
