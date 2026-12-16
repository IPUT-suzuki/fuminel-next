//! 端末に保存する窓口。

use std::time::Duration;

use sync::{Save, Stored};

use crate::{Access, Problem};

/// 窓口から届いた出来事と、時計で動くもの。[`crate::Work`] と [`crate::Shelf`]。
///
/// 画面の側は、これを通して、タブの出来事と時計をつなぐ。
pub trait Machine {
    fn handle(&mut self, event: Event, now: Duration);
    /// [`Self::wake_at`] の時刻に呼ぶ。
    fn tick(&mut self, now: Duration);
    /// 次に [`Self::tick`] を呼ぶ時刻。
    fn wake_at(&self) -> Option<Duration>;
    /// 時刻を待たずに保存する。
    fn save_now(&mut self, now: Duration);
    /// 画面に出すものが変わったかを見るための、今の書けるかどうかと知らせること。
    fn shown(&self) -> (Access, Option<Problem>);
    /// 窓口を作り直して、開き直す必要があるか。
    fn wants_restart(&self) -> bool {
        false
    }
}

/// 1つの作品の置き場。どの操作もすぐに戻り、結果は [`Event`] で返す。
///
/// 1つの作品を書けるのは、同時に1つの窓口だけにする。
pub trait Storage {
    /// 保存する。電源が落ちても残る所まで書けたら [`Event::Saved`] を、
    /// 書けなければ [`Event::SaveFailed`] を返す。前の結果が返るまで、次は呼ばれない。
    fn save(&mut self, save: Save);

    /// 書く権利を手放す。[`Event::Asked`] への答えで、保存がすべて済んでから呼ばれる。
    ///
    /// 頼んだ所がもう諦めていて誰も受け取らなければ、取り戻して [`Event::Opened`] を返す。
    fn release(&mut self);

    /// 保存できないので書く権利を渡さない。[`Event::Asked`] への答え。
    fn refuse(&mut self);

    /// 書く権利を移すよう、持っている所に頼む。移ったら [`Event::Opened`] で中身を読み直す。
    /// [`crate::TAKE_OVER`] の間に移らなければ [`Event::TakeOverFailed`] を返す。
    fn take_over(&mut self);

    /// 読むだけで開いている作品を読み直す。結果は [`Event::Read`] で返す。
    fn read(&mut self);

    /// もう使わない。書く権利があれば手放す。このあとは何も呼ばれない。
    fn close(&mut self);
}

#[derive(Clone, Debug)]
pub enum Event {
    /// 開けた。始めに開いたときと、書く権利が移ってきたときに届く。
    Opened {
        /// 書く権利があるか。無ければ読むだけにする
        writable: bool,
        /// 保存してあるもの。切れた最後の1回分は除いてある。新しい作品なら `None`
        stored: Option<Stored>,
        /// 開いた時刻（1970年からのマイクロ秒）
        at: u64,
    },
    /// 別の所が保存した。読むだけで開いているときに届く。
    Changed,
    /// [`Storage::read`] の答え。読めなければ `None`
    Read {
        stored: Option<Stored>,
        at: u64,
    },
    Saved,
    SaveFailed(StorageError),
    /// 別の所が、書く権利を移すよう頼んでいる。諦めたあとの頼みは届けない。
    Asked,
    TakeOverFailed(StorageError),
    /// 開けない、または動かなくなった。この窓口ではもう何もできない。
    Stopped(StorageError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageError {
    /// ブラウザに要る機能が無いか、使うことを許していない
    Unsupported(String),
    /// 容量が足りない
    Full,
    /// 読んだものが壊れているか、知らない版の形
    Data(sync::Error),
    /// 前はあった作品が無くなっている
    Gone,
    /// 書く権利を持つ所が答えない
    NoAnswer,
    /// 書く権利を持つ所が、まだ保存できていないので渡せない
    Refused,
    Other(String),
}
