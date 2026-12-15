use model::{Batch, DeviceId};

use crate::{
    Error,
    codec::{FORMAT, Reader, Writer},
    pack::{pack, unpack},
};

/// 変更の記録。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// この番号まで確定した状態を見て書いた。
    /// 元にした段落の版は、この番号の時点かそのあとにあるか、記録に添えてある
    pub base: u64,
    pub batch: Batch,
}

/// どの端末が、何回目に封じたものか。暗号の nonce の元にする。
///
/// 同じ値で違う中身を封じると暗号が破れる。記録の番号（`seq`）は、元の中身を添え直しても
/// 変わらないので、nonce には使えない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp {
    pub device: DeviceId,
    pub number: u64,
}

/// 端末とサーバーの間でやり取りする記録。`body` は暗号文になる部分で、サーバーは読めない。
///
/// 送り直すときも、ほかの端末の分を送り直すときも、同じものをそのまま送る。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sealed {
    /// 封じた端末。ほかの端末が元の中身を添え直すと、書いた端末と違う
    pub stamp: Stamp,
    pub device: DeviceId,
    pub seq: u32,
    pub base: u64,
    pub body: Vec<u8>,
}

impl Record {
    pub fn id(&self) -> (u16, u32) {
        (self.batch.device, self.batch.seq)
    }

    pub fn seal(&self, stamp: Stamp) -> Sealed {
        let (device, seq) = self.id();
        let mut writer = Writer::about(device, seq);
        writer.byte(FORMAT);
        writer.batch(&self.batch);
        Sealed {
            stamp,
            device,
            seq,
            base: self.base,
            body: pack(&writer.bytes),
        }
    }

    pub fn open(sealed: &Sealed) -> Result<Self, Error> {
        let bytes = unpack(&sealed.body)?;
        let mut reader = Reader::about(&bytes, sealed.device, sealed.seq);
        if reader.byte()? != FORMAT {
            return Err(Error::Format);
        }
        Ok(Self {
            base: sealed.base,
            batch: reader.batch(sealed.device, sealed.seq)?,
        })
    }
}
