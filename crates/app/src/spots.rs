//! この端末で、場面ごとに書いていた位置と、最後に書いていた場面。端末に文字として残す。
//!
//! 位置は画面の大きさと書き方で意味が変わるので、作品には書かず、同期しない。読めない・壊れた文字は
//! 「何も覚えていない」として扱う。

use model::{DeviceId, NodeId, OpId, ParaId, Pos};

/// 場面を残す数。新しく開いた順に残し、古いものから捨てる。
pub const SEATS: usize = 200;

/// 場面ごとの位置。カーソルの範囲と、表示の先頭（段落と、その頭からの送り）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub anchor: Pos,
    pub head: Pos,
    pub top: (ParaId, f32),
}

/// 端末に残す位置の全部。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spots {
    last: Option<NodeId>,
    /// 古いものが先、新しく開いたものが後ろ
    seats: Vec<(NodeId, Seat)>,
}

fn op(text: &str) -> Option<OpId> {
    let mut parts = text.split('.');
    let device: DeviceId = parts.next()?.parse().ok()?;
    let seq = parts.next()?.parse().ok()?;
    let index = parts.next()?.parse().ok()?;
    parts
        .next()
        .is_none()
        .then_some(OpId { device, seq, index })
}

fn show(id: OpId) -> String {
    format!("{}.{}.{}", id.device, id.seq, id.index)
}

fn pos(para: &str, byte: &str) -> Option<Pos> {
    Some(Pos {
        para: ParaId(op(para)?),
        byte: byte.parse().ok()?,
    })
}

impl Spots {
    /// 文字から読む。読めない行は捨てる。
    pub fn parse(text: &str) -> Self {
        let mut spots = Self::default();
        for line in text.lines() {
            let parts: Vec<&str> = line.split(' ').collect();
            match parts[..] {
                ["last", node] => spots.last = op(node).map(NodeId),
                [
                    "seat",
                    node,
                    a_para,
                    a_byte,
                    h_para,
                    h_byte,
                    t_para,
                    t_offset,
                ] => {
                    let seat = (|| {
                        let offset: f32 = t_offset.parse().ok().filter(|v: &f32| v.is_finite())?;
                        Some((
                            NodeId(op(node)?),
                            Seat {
                                anchor: pos(a_para, a_byte)?,
                                head: pos(h_para, h_byte)?,
                                top: (ParaId(op(t_para)?), offset),
                            },
                        ))
                    })();
                    if let Some((node, seat)) = seat {
                        spots.remember(node, seat);
                    }
                }
                _ => {}
            }
        }
        spots
    }

    /// 端末に残す文字。
    pub fn text(&self) -> String {
        let mut text = String::new();
        if let Some(last) = self.last {
            text.push_str(&format!("last {}\n", show(last.0)));
        }
        for (node, seat) in &self.seats {
            text.push_str(&format!(
                "seat {} {} {} {} {} {} {}\n",
                show(node.0),
                show(seat.anchor.para.0),
                seat.anchor.byte,
                show(seat.head.para.0),
                seat.head.byte,
                show(seat.top.0.0),
                seat.top.1,
            ));
        }
        text
    }

    /// この端末で最後に書いていた場面。
    pub fn last(&self) -> Option<NodeId> {
        self.last
    }

    pub fn set_last(&mut self, node: NodeId) {
        self.last = Some(node);
    }

    pub fn seat(&self, node: NodeId) -> Option<Seat> {
        self.seats
            .iter()
            .find(|(known, _)| *known == node)
            .map(|(_, seat)| *seat)
    }

    /// 場面の位置を覚える。新しく開いたものとして後ろに置き、[`SEATS`] を超えたら古いものを捨てる。
    pub fn remember(&mut self, node: NodeId, seat: Seat) {
        self.seats.retain(|(known, _)| *known != node);
        self.seats.push((node, seat));
        let extra = self.seats.len().saturating_sub(SEATS);
        self.seats.drain(..extra);
    }
}
