use std::{ops::Range, sync::Arc};

use crate::{Change, Content, DeviceId, NodeId, Order, ParaId, Version};

/// 木の節の種類。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 章
    Chapter,
    /// 話
    Episode,
    /// 場面
    Scene,
    /// プラグインの項目。中はプラグインの id
    Item(String),
}

/// 木の中の場所。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub parent: Option<NodeId>,
    pub order: Order,
}

/// 節が持つ文章。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    Body,
    /// あらすじ
    Synopsis,
}

/// 段落の属する所。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Home {
    pub node: NodeId,
    pub part: Part,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkField {
    Title(String),
    /// 横書きにする
    Horizontal(bool),
    /// この作品で使うプラグイン
    Plugin(String, bool),
}

/// 変更1つ。
///
/// `from` は、直した人が見ていた段落の版。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Work(WorkField),

    CreateNode {
        kind: Kind,
        place: Place,
        title: String,
    },
    MoveNode {
        node: NodeId,
        place: Place,
    },
    Title {
        node: NodeId,
        title: String,
    },
    /// 本文のロック
    Lock {
        node: NodeId,
        locked: bool,
    },
    /// プラグインが使う小さな値。文章は段落で持つ
    Field {
        node: NodeId,
        key: String,
        value: Option<Vec<u8>>,
    },
    /// 節を、下にあるものごとゴミ箱へ入れる
    Trash {
        node: NodeId,
    },
    /// ゴミ箱から戻す
    Restore {
        node: NodeId,
        place: Option<Place>,
    },
    /// ゴミ箱の節と、その下を完全に消す。[`State::purge`](crate::State::purge) で作る。
    ///
    /// 消した人が見ていた節と段落の版を並べる。並べていないものは、知らずに消すことになるので残す。
    /// 「どの記録まで見ていたか」では足りない。自分の変更の効き方が、知らない変更のあとで変わるため
    Purge {
        /// 上の節が先
        nodes: Vec<NodeId>,
        texts: Vec<(ParaId, Version)>,
    },

    Insert {
        home: Home,
        order: Order,
        content: Content,
    },
    Edit {
        para: ParaId,
        from: Version,
        changes: Vec<Change>,
    },
    /// 本文の場所に目印を付ける。目印の id は、この変更の id。
    ///
    /// 段落の版は変えない。見ていた版から文字が直されていれば、残った文字の所へ移して付ける
    Anchor {
        places: Vec<(ParaId, Version, Range<usize>)>,
    },
    /// 段落を2つに分ける。後ろの段落の id は、この変更の id
    Split {
        para: ParaId,
        from: Version,
        at: usize,
        order: Order,
    },
    /// `next` を `para` の後ろにつなぎ、`next` を消す。
    ///
    /// どちらかが見ていた版から変わっていたら、つながずに両方をそのまま残す
    Join {
        para: ParaId,
        from: Version,
        next: ParaId,
        next_from: Version,
    },
    Remove {
        para: ParaId,
        from: Version,
    },
    MovePara {
        para: ParaId,
        home: Home,
        order: Order,
    },
    /// ぶつかった段落を選ぶ。`keep` を本文にし、`drop` をゴミ箱へ入れる。
    /// `keep` が `None` なら段落を消す
    Resolve {
        para: ParaId,
        keep: Option<Version>,
        drop: Vec<Version>,
    },
    /// ゴミ箱の文章を、新しい段落として戻す
    RestoreText {
        para: ParaId,
        version: Version,
        home: Home,
        order: Order,
    },
    /// ゴミ箱の文章を完全に消す
    PurgeText {
        para: ParaId,
        version: Version,
    },
}

impl Op {
    /// 当てるときに中身が要る段落の版。
    pub fn needs(&self) -> Vec<(ParaId, Version)> {
        match self {
            Self::Edit { para, from, .. } | Self::Split { para, from, .. } => vec![(*para, *from)],
            Self::Anchor { places } => places.iter().map(|(p, from, _)| (*p, *from)).collect(),
            Self::Join {
                para,
                from,
                next,
                next_from,
            } => vec![(*para, *from), (*next, *next_from)],
            Self::Resolve {
                para,
                keep: Some(keep),
                ..
            } => vec![(*para, *keep)],
            Self::RestoreText { para, version, .. } => vec![(*para, *version)],
            _ => Vec::new(),
        }
    }
}

/// 記録に添える、元にした段落の中身。
///
/// 長く離れていた端末が直した段落は、ほかの端末では元の版がもう捨てられている。
/// そのとき記録に元の中身を添えて、どの端末でも当てられるようにする。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    pub para: ParaId,
    pub version: Version,
    pub home: Home,
    pub order: Order,
    pub content: Arc<Content>,
}

/// ひとまとまりの変更。`device` の `seq` 番目。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub device: DeviceId,
    pub seq: u32,
    /// `ops` の照合値。書きかけの間は0
    pub digest: u64,
    pub attached: Vec<Attached>,
    pub ops: Vec<Op>,
}

/// ある端末の記録を、どこまで当てたか。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Last {
    /// 最後の記録の番号
    pub seq: u32,
    /// 始めからそこまでの記録の照合値をつないだもの。
    ///
    /// 端末のデータが前に戻ると、同じ番号で違う記録を書くことがある。番号が同じでも、これで見分ける
    pub digest: u64,
}

impl Last {
    /// 次の記録を当てたあと。
    #[must_use]
    pub fn then(self, seq: u32, digest: u64) -> Self {
        // 前の値を混ぜてから足し、順番の違いも値に出す（SplitMix64 の混ぜ方）
        let mut mixed = self.digest.wrapping_add(0x9e37_79b9_7f4a_7c15);
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        Self {
            seq,
            digest: (mixed ^ (mixed >> 31)) ^ digest,
        }
    }
}
