use crate::{Sealed, Stamp};

/// まとめの部分1つ。封じた番号を id に使う。
pub type Blob = (Stamp, Vec<u8>);

/// 端末からサーバーへ。
#[derive(Clone, Debug)]
pub enum ToServer {
    /// つなぐ。`number` は、端末で確定している番号
    Connect {
        number: u64,
    },
    Send(Sealed),
    /// 断られたことが分かった。ここから先は、断られた所から送り直したもの
    Resume,
    Upload(Upload),
    /// 今のまとめを求める
    Fetch,
}

/// 新しいまとめ。前と同じ部分は id だけを送る。
#[derive(Clone, Debug)]
pub struct Upload {
    /// 元にしたまとめの番号。サーバーの今のまとめと違えば受けない
    pub previous: Option<u64>,
    /// この番号までの記録を当てた
    pub number: u64,
    /// これより前を元にした記録は、もう当てられない
    pub floor: u64,
    pub head: Blob,
    pub kept: Vec<Stamp>,
    pub new: Vec<Blob>,
    /// 前のまとめと記録も残さない（完全に消すとき）
    pub erase: bool,
}

/// サーバーから端末へ。
#[derive(Clone, Debug)]
pub enum ToDevice {
    /// つないだ答え。`records` は確定した分と仮の分を、番号の順に並べたもの
    Welcome {
        /// 端末の番号が今のまとめより古いときだけ入る
        snapshot: Option<(Blob, Vec<Blob>)>,
        /// 今のまとめの番号
        latest: Option<u64>,
        floor: u64,
        records: Vec<(u64, Sealed)>,
        confirmed: u64,
        /// この端末が封じたもののうち、サーバーが知っている最後の番号
        stamped: u64,
    },
    /// ほかの端末の記録。まだ仮
    Record(u64, Sealed),
    /// 送った記録に番号が付いた。まだ仮
    Accepted {
        number: u64,
        device: u16,
        seq: u32,
    },
    /// 記録が `floor` より前を元にしていて、受けられなかった。
    ///
    /// あとに続く記録は、断った記録の上に書いたものかもしれない。サーバーは
    /// [`ToServer::Resume`] が届くまで、この接続の記録を受けずに捨てる
    Rejected {
        floor: u64,
    },
    /// ここまでデータベースに書けた
    Confirmed(u64),
    /// まとめが新しくなった
    Compacted {
        number: u64,
        floor: u64,
        /// この接続で送ったまとめを受け取ったか。2台が同じ番号でまとめることがあり、
        /// 番号だけで見分けると、断られたほうを土台にしてしまう
        own: bool,
    },
    /// 送ったまとめを受け取らなかった
    Refused,
    Snapshot(Blob, Vec<Blob>),
}
