//! 端末のファイルの形。後ろに足すだけで、前は書き換えない。
//!
//! 1回の保存を1つの枠にする。枠は「印・長さ・検査の値・中身」で、電源が落ちて
//! 壊れるのは書いている途中の最後の枠だけになる。

use model::{Attached, Op};

use crate::{
    Blob, Error, Sealed, Stamp,
    codec::{FORMAT, Reader, Writer},
};

const MAGIC: [u8; 2] = [0xf5, 0xa7];
const HEADER: usize = 10;

/// ファイルの途中が壊れている。途中で切れた最後の枠と違い、電源が落ちただけでは起きない。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damaged {
    /// 壊れた枠の位置
    pub at: usize,
    /// 壊れた枠の次に読めた枠の位置
    pub resumes: usize,
}

pub(crate) fn frame(payload: &[u8]) -> Vec<u8> {
    let size = u32::try_from(payload.len()).expect("1回の保存は4GB より小さい");
    let mut bytes = Vec::with_capacity(HEADER + payload.len());
    bytes.extend_from_slice(&MAGIC);
    bytes.extend_from_slice(&size.to_le_bytes());
    bytes.extend_from_slice(&checksum(size, payload).to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

fn checksum(size: u32, payload: &[u8]) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(&size.to_le_bytes());
    hasher.update(payload);
    hasher.finalize()
}

fn frame_at(bytes: &[u8]) -> Option<&[u8]> {
    let (header, rest) = bytes.split_at_checked(HEADER)?;
    let word = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().expect("4バイト"));
    let payload = rest.get(..word(2) as usize)?;
    (header[..2] == MAGIC && checksum(word(2), payload) == word(6)).then_some(payload)
}

/// 枠を読む。最後の1つが途中で切れていたら捨て、正しい所までの長さと一緒に返す。
pub(crate) fn frames(bytes: &[u8]) -> Result<(Vec<&[u8]>, usize), Error> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let Some(payload) = frame_at(&bytes[at..]) else {
            // 後ろに読める枠があれば、途中が壊れている。黙って捨てない
            let resumes = (at + 1..bytes.len()).find(|next| frame_at(&bytes[*next..]).is_some());
            if let Some(resumes) = resumes {
                return Err(Error::Damaged(Damaged { at, resumes }));
            }
            break;
        };
        found.push(payload);
        at += HEADER + payload.len();
    }
    Ok((found, at))
}

/// 正しく読めた所までの長さ。電源が落ちて切れた最後の1回分は含めない。
///
/// ファイルはこの長さに切ってから足す。途中が壊れていたらエラーを返す。
pub fn readable(file: &[u8]) -> Result<usize, Error> {
    frames(file).map(|(_, size)| size)
}

/// ファイルに足す、1つずつの出来事。
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Entry {
    /// 書きかけの記録に足した変更
    Op(Op),
    /// 書きかけの記録を閉じて封じた。送り直すときも、ここに残したものをそのまま送る
    Seal(Sealed),
    /// まとめのために、この番号まで封じるのに使った
    Stamped(u64),
    /// 書きかけの記録に、元の中身を添えた
    Rebase { base: u64, attached: Vec<Attached> },
    /// まだ確定していない記録。同じ id のものがあれば置き換える
    Got(Sealed),
    /// 番号が確定した
    Confirm { number: u64, device: u16, seq: u32 },
}

/// ファイルの最初の枠。土台のまとめと、部分のファイルの名前。
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Start {
    pub device: u16,
    /// 封じるのに使った最後の番号
    pub stamped: u64,
    pub head: Option<Blob>,
    pub parts: Vec<Stamp>,
    pub entries: Vec<Entry>,
}

pub(crate) fn write_start(start: &Start) -> Vec<u8> {
    let mut w = Writer::new();
    w.byte(FORMAT);
    w.number(u64::from(start.device));
    w.number(start.stamped);
    w.option(start.head.as_ref(), |w, (stamp, head)| {
        w.stamp(*stamp);
        w.blob(head);
    });
    w.size(start.parts.len());
    for part in &start.parts {
        w.stamp(*part);
    }
    write_entries(&mut w, &start.entries);
    w.bytes
}

pub(crate) fn read_start(payload: &[u8]) -> Result<Start, Error> {
    let mut r = Reader::new(payload);
    if r.byte()? != FORMAT {
        return Err(Error::Format);
    }
    let device = r.number()?;
    let stamped = r.number()?;
    let head = r.option(|r| Ok((r.stamp()?, r.blob()?.to_vec())))?;
    let parts = r.list(Reader::stamp)?;
    Ok(Start {
        device,
        stamped,
        head,
        parts,
        entries: read_entries(&mut r)?,
    })
}

pub(crate) fn write_entries(w: &mut Writer, entries: &[Entry]) {
    for entry in entries {
        match entry {
            Entry::Op(op) => {
                w.start(0, 0);
                w.byte(0);
                w.op(op);
            }
            Entry::Seal(sealed) => {
                w.byte(1);
                write_sealed(w, sealed);
            }
            Entry::Rebase { base, attached } => {
                w.start(0, 0);
                w.byte(2);
                w.number(*base);
                w.attached(attached);
            }
            Entry::Got(sealed) => {
                w.byte(3);
                write_sealed(w, sealed);
            }
            Entry::Confirm {
                number,
                device,
                seq,
            } => {
                w.byte(4);
                w.number(*number);
                w.number(u64::from(*device));
                w.number(u64::from(*seq));
            }
            Entry::Stamped(number) => {
                w.byte(5);
                w.number(*number);
            }
        }
    }
}

fn write_sealed(w: &mut Writer, sealed: &Sealed) {
    w.stamp(sealed.stamp);
    w.number(u64::from(sealed.device));
    w.number(u64::from(sealed.seq));
    w.number(sealed.base);
    w.blob(&sealed.body);
}

fn read_sealed(r: &mut Reader) -> Result<Sealed, Error> {
    Ok(Sealed {
        stamp: r.stamp()?,
        device: r.number()?,
        seq: r.number()?,
        base: r.number()?,
        body: r.blob()?.to_vec(),
    })
}

pub(crate) fn read_entries(r: &mut Reader) -> Result<Vec<Entry>, Error> {
    let mut entries = Vec::new();
    while !r.is_empty() {
        r.start(0, 0);
        entries.push(match r.byte()? {
            0 => Entry::Op(r.op()?),
            1 => Entry::Seal(read_sealed(r)?),
            2 => Entry::Rebase {
                base: r.number()?,
                attached: r.attached()?,
            },
            3 => Entry::Got(read_sealed(r)?),
            4 => Entry::Confirm {
                number: r.number()?,
                device: r.number()?,
                seq: r.number()?,
            },
            5 => Entry::Stamped(r.number()?),
            _ => return Err(Error::Malformed),
        });
    }
    Ok(entries)
}
