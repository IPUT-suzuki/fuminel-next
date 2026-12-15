use std::time::Duration;

use crate::PARTS;

/// 部品ごとの、読み込みの進み具合。`F` は、読んだ部品を描くときに使うもの。
pub struct Parts<F>([State<F>; PARTS]);

#[derive(Clone, Copy)]
enum State<F> {
    Unread,
    Loading,
    Ready(F),
}

/// 部品を使おうとした結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want<F> {
    Ready(F),
    /// 初めて要る。呼んだ側が読み込みを始める
    Start,
    /// もう頼んである
    Loading,
}

impl<F: Copy> Default for Parts<F> {
    fn default() -> Self {
        Self([State::Unread; PARTS])
    }
}

impl<F: Copy> Parts<F> {
    pub fn want(&mut self, part: usize) -> Want<F> {
        match self.0[part] {
            State::Ready(font) => Want::Ready(font),
            State::Loading => Want::Loading,
            State::Unread => {
                self.0[part] = State::Loading;
                Want::Start
            }
        }
    }

    pub fn ready(&mut self, part: usize, font: F) {
        self.0[part] = State::Ready(font);
    }
}

/// 読めるまでやり直す。通信が無い間も諦めず、間を空けて試す。
pub async fn load<T, E>(
    read: impl AsyncFn() -> Result<T, E>,
    rest: impl AsyncFn(Duration, E),
) -> T {
    let mut wait = Duration::from_secs(1);
    loop {
        match read().await {
            Ok(value) => return value,
            Err(error) => rest(wait, error).await,
        }
        wait = (wait * 2).min(Duration::from_secs(30));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[test]
    fn a_part_is_requested_only_once() {
        let mut parts = Parts::default();
        assert_eq!(parts.want(3), Want::Start);
        assert_eq!(parts.want(3), Want::Loading);
        assert_eq!(parts.want(4), Want::Start);
        parts.ready(3, 'a');
        assert_eq!(parts.want(3), Want::Ready('a'));
        assert_eq!(parts.want(4), Want::Loading);
    }

    #[test]
    fn a_failed_read_is_repeated_at_growing_intervals_until_it_succeeds() {
        let (tries, waits) = (Cell::new(0), RefCell::new(Vec::new()));
        let read = async || {
            tries.set(tries.get() + 1);
            if tries.get() <= 7 {
                Err("通信が無い")
            } else {
                Ok("輪郭")
            }
        };
        let rest = async |wait: Duration, _| waits.borrow_mut().push(wait.as_secs());
        assert_eq!(pollster::block_on(load(read, rest)), "輪郭");
        assert_eq!(*waits.borrow(), [1, 2, 4, 8, 16, 30, 30]);
    }
}
