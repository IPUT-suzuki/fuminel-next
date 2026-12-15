//! いつ保存するか。

use std::time::Duration;

/// 手を止めてから保存するまで。
pub const IDLE: Duration = Duration::from_millis(500);
/// 打ち続けていても、保存しないでおく最長の時間。
pub const LONGEST: Duration = Duration::from_secs(2);
/// 書けなかったとき、打たなくてもやり直すまで。
pub const RETRY: Duration = Duration::from_secs(2);
/// 窓口の答えが来ないと、利用者に知らせるまで。
pub const ANSWER: Duration = Duration::from_secs(10);
/// 編集を移すよう頼んで、相手の答えを待つ時間。
pub const TAKE_OVER: Duration = Duration::from_secs(10);

/// 時刻は、始まりを問わない、戻らない時計で渡す。時計合わせで戻ると、保存が遅れるため。
#[derive(Debug, Default)]
pub(crate) struct Schedule {
    /// まだ保存を始めていない、最初の変更の時刻
    first: Option<Duration>,
    due: Option<Duration>,
}

impl Schedule {
    pub fn edited(&mut self, now: Duration) {
        let first = *self.first.get_or_insert(now);
        self.due = Some((now + IDLE).min(first + LONGEST));
    }

    pub fn failed(&mut self, now: Duration) {
        self.first = Some(now);
        self.due = Some(now + RETRY);
    }

    /// 保存を始めた。このあとの変更は、次の保存に入る。
    pub fn started(&mut self) {
        *self = Self::default();
    }

    pub fn due(&self) -> Option<Duration> {
        self.due
    }
}
