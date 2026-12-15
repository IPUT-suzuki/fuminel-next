/// アカウントの中で端末に付ける番号。サーバーが1つずつ割り当て、使い回さない。
pub type DeviceId = u16;

/// 変更1つの id。どの端末の、何番目の記録の、何番目の変更か。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpId {
    pub device: DeviceId,
    pub seq: u32,
    pub index: u32,
}

/// 段落の中身の版。その中身を作った変更の id。
pub type Version = OpId;

/// 木の節の id。作った変更の id と同じ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub OpId);

/// 段落の id。作った変更の id と同じ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ParaId(pub OpId);

/// 並び順の鍵。2つの間にいつでも挿せる。
///
/// 最後の桁は端末の番号なので、2台が同じ場所に同時に挿しても同じ鍵にならない。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Order(Vec<u16>);

impl Order {
    /// 続けて挿すときに空けておく幅。大きいほど、後から間に挿しても鍵が伸びにくい。
    const STEP: u32 = 16;

    /// `before` と `after` の間の鍵を作る。`None` は端を指す。
    ///
    /// 同じ鍵の2つの間は作れないので、両方の後ろになる。間に入れるには、後ろのほうの鍵を付け直す。
    pub fn between(before: Option<&Self>, after: Option<&Self>, device: DeviceId) -> Self {
        let low = before.map_or(&[][..], |order| &order.0);
        let mut high = after.map(|order| &order.0[..]).filter(|high| low < *high);
        let mut digits = Vec::with_capacity(low.len() + 2);
        for index in 0.. {
            let from = low.get(index).copied().map_or(0, u32::from);
            let to = high
                .and_then(|high| high.get(index))
                .map_or(1 << 16, |digit| u32::from(*digit));
            if to > from + 1 {
                let step = ((to - from) / 2).min(Self::STEP);
                digits.push((from + step) as u16);
                break;
            }
            digits.push(from as u16);
            if to != from {
                high = None;
            }
        }
        digits.push(device.saturating_add(1));
        Self(digits)
    }

    pub fn digits(&self) -> &[u16] {
        &self.0
    }

    pub fn from_digits(digits: Vec<u16>) -> Self {
        Self(digits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_fits_anywhere() {
        let mut keys: Vec<Order> = Vec::new();
        let mut random = 7u64;
        for step in 0..4000 {
            random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
            let at = match step % 4 {
                0 => 0,
                1 => keys.len(),
                _ => (random >> 33) as usize % (keys.len() + 1),
            };
            let before = at.checked_sub(1).map(|index| &keys[index]);
            let key = Order::between(before, keys.get(at), (random >> 60) as u16);
            assert!(before.is_none_or(|before| *before < key));
            assert!(keys.get(at).is_none_or(|after| key < *after));
            keys.insert(at, key);
        }
    }

    #[test]
    fn order_stays_short_when_writing_forward() {
        let mut last = None;
        for _ in 0..10_000 {
            last = Some(Order::between(last.as_ref(), None, 3));
        }
        assert!(last.unwrap().0.len() <= 5);
    }

    #[test]
    fn equal_orders_do_not_panic() {
        let key = Order::between(None, None, 1);
        assert!(Order::between(Some(&key), Some(&key), 2) > key);
    }
}
