use model::Batch;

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

/// 端末とサーバーの間でやり取りする記録。`body` は暗号文になる部分で、サーバーは読めない。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sealed {
    pub device: u16,
    pub seq: u32,
    pub base: u64,
    pub body: Vec<u8>,
}

impl Record {
    pub fn id(&self) -> (u16, u32) {
        (self.batch.device, self.batch.seq)
    }

    pub fn seal(&self) -> Sealed {
        let (device, seq) = self.id();
        let mut writer = Writer::about(device, seq);
        writer.byte(FORMAT);
        writer.batch(&self.batch);
        Sealed {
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
