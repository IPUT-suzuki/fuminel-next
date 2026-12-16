//! 1つの作品を、2つのファイルに交互に書く。
//!
//! 足すときは今のファイルの後ろに書く。作り直すときは、もう一方に全部を書き終えてから印を付け、
//! そこで切り替わったことにする。途中で落ちても、印の無いほうは捨てて前のほうを開く。
//!
//! 作り直すたびに新しいファイルを作って古いものを消すと、電源断で両方を失うことがある。
//! Chromium は、ファイルの名前と実物の対応を、書き終えるのを待たずに記録するため（#27）。
//! 2つのファイルを始めに作って使い続ければ、対応は変わらない。
//!
//! ```text
//! ファイル = 印（MAGIC・世代・検査の値）、まとめの部分（長さ・検査の値・中身）、記録
//! ```

use app::StorageError;
use sync::{Blob, Error, Stamp, Stored, readable};

const MAGIC: [u8; 4] = *b"FMN1";
/// 印の大きさ。書ききるまでは全部 0 のまま残る
const MARK: usize = 16;
/// まとめの部分の、長さと検査の値
const PARTS: usize = 8;

type Result<T> = std::result::Result<T, StorageError>;

/// 1つのファイル。`flush` が返ったら、それまでに書いた分は電源が落ちても残る。
pub trait Disk {
    fn read(&self) -> Result<Vec<u8>>;
    /// 全部を書けなければエラーにする。
    fn write(&mut self, at: u64, bytes: &[u8]) -> Result<()>;
    fn truncate(&mut self, size: u64) -> Result<()>;
    fn flush(&mut self) -> Result<()>;
}

struct Current {
    index: usize,
    generation: u64,
    end: u64,
}

pub struct Slots<D> {
    files: [D; 2],
    current: Option<Current>,
}

impl<D: Disk> Slots<D> {
    /// 保存してあるものを読み、続きを書けるようにする。新しい作品なら `None` を返す。
    pub fn open(mut files: [D; 2]) -> Result<(Self, Option<Vec<u8>>)> {
        let read = [files[0].read()?, files[1].read()?];
        let Some(found) = find([&read[0], &read[1]])? else {
            let current = None;
            return Ok((Self { files, current }, None));
        };
        let Found {
            index,
            generation,
            size,
        } = found;
        let end = (MARK + size) as u64;
        if read[index].len() as u64 > end {
            files[index].truncate(end)?;
        }
        if !read[1 - index].is_empty() {
            files[1 - index].truncate(0)?;
        }
        let current = Some(Current {
            index,
            generation,
            end,
        });
        let body = read[index][MARK..MARK + size].to_vec();
        Ok((Self { files, current }, Some(body)))
    }

    /// 後ろに足す。失敗したら、次は [`Self::rewrite`] を呼ぶ。
    pub fn append(&mut self, bytes: &[u8]) -> Result<()> {
        let current = self.current.as_mut();
        let current = current.ok_or_else(|| StorageError::Other("足す先が無い".to_owned()))?;
        let file = &mut self.files[current.index];
        file.write(current.end, bytes)?;
        file.flush()?;
        current.end += bytes.len() as u64;
        Ok(())
    }

    /// [`pack`] したもので、全部を作り直す。失敗しても前の中身は残る。
    pub fn rewrite(&mut self, body: &[u8]) -> Result<()> {
        let (index, generation) = match &self.current {
            Some(current) => (1 - current.index, current.generation + 1),
            None => (0, 1),
        };
        if let Err(error) = write_all(&mut self.files[index], generation, body) {
            // 容量が足りないときに、書きかけで場所をふさがない
            let _ = self.files[index].truncate(0);
            return Err(error);
        }
        let end = (MARK + body.len()) as u64;
        let current = Current {
            index,
            generation,
            end,
        };
        if let Some(old) = self.current.replace(current) {
            // 消した文章を残さないため。失敗しても、世代の新しいほうを開くので困らない
            let _ = self.files[old.index].truncate(0);
        }
        Ok(())
    }

    pub fn into_files(self) -> [D; 2] {
        self.files
    }
}

fn write_all(file: &mut impl Disk, generation: u64, body: &[u8]) -> Result<()> {
    file.truncate(0)?;
    file.write(MARK as u64, body)?;
    // 中身が残ったと分かってから印を付ける。順番が入れ替わると、壊れたほうを選んでしまう
    file.flush()?;
    file.write(0, &mark(generation))?;
    file.flush()
}

fn mark(generation: u64) -> [u8; MARK] {
    let mut mark = [0; MARK];
    mark[..4].copy_from_slice(&MAGIC);
    mark[4..12].copy_from_slice(&generation.to_le_bytes());
    let check = crc32fast::hash(&mark[..12]);
    mark[12..].copy_from_slice(&check.to_le_bytes());
    mark
}

struct Found {
    index: usize,
    generation: u64,
    /// 印の後ろの、読めた長さ
    size: usize,
}

/// 2つのファイルから、今の中身を探す。
fn find(files: [&[u8]; 2]) -> Result<Option<Found>> {
    let generations = [generation(files[0])?, generation(files[1])?];
    let newest = (0..2).filter_map(|index| Some((generations[index]?, index)));
    let Some((generation, index)) = newest.max() else {
        return Ok(None);
    };
    let body = &files[index][MARK..];
    let (_, journal) = split(body)?;
    let size = readable(journal).map_err(StorageError::Data)?;
    if size == 0 {
        // 印は全部を書き終えてから付けるので、始めの1つは必ず読める
        return Err(StorageError::Data(Error::Malformed));
    }
    Ok(Some(Found {
        index,
        generation,
        size: body.len() - journal.len() + size,
    }))
}

/// 読むだけのときに、2つのファイルの写しから今の中身を取り出す。
pub fn read(files: [&[u8]; 2]) -> Result<Option<Vec<u8>>> {
    let found = find(files)?;
    Ok(found.map(|found| files[found.index][MARK..MARK + found.size].to_vec()))
}

/// 印の世代。書き終えていなければ `None`。
fn generation(file: &[u8]) -> Result<Option<u64>> {
    let start = &file[..file.len().min(MARK)];
    if start.iter().all(|byte| *byte == 0) {
        return Ok(None);
    }
    let found = start.get(4..12).and_then(|bytes| bytes.try_into().ok());
    let found = found.map(u64::from_le_bytes);
    // 印は16バイトで、途中までだけ書かれることは無い。読めなければ、後から壊れている
    match found.filter(|generation| start == mark(*generation)) {
        Some(generation) => Ok(Some(generation)),
        None => Err(StorageError::Data(Error::Malformed)),
    }
}

/// まとめの部分と記録を、1つの並びにする。
pub fn pack(file: &[u8], parts: &[Blob]) -> Vec<u8> {
    let size = parts.iter().map(|(_, bytes)| 14 + bytes.len()).sum();
    let mut body = Vec::with_capacity(PARTS + size + file.len());
    body.extend_from_slice(&length(size));
    body.extend_from_slice(&[0; 4]);
    for (stamp, bytes) in parts {
        body.extend_from_slice(&stamp.device.to_le_bytes());
        body.extend_from_slice(&stamp.number.to_le_bytes());
        body.extend_from_slice(&length(bytes.len()));
        body.extend_from_slice(bytes);
    }
    let check = crc32fast::hash(&body[PARTS..]);
    body[4..PARTS].copy_from_slice(&check.to_le_bytes());
    body.extend_from_slice(file);
    body
}

fn length(size: usize) -> [u8; 4] {
    let size = u32::try_from(size).expect("1つの作品は4GB より小さい");
    size.to_le_bytes()
}

/// 開けるか。壊れていれば [`StorageError::Data`]。
pub fn validate(body: &[u8]) -> Result<()> {
    let stored = unpack(body)?;
    let opened = sync::Replica::open(stored, 0);
    opened.map(|_| ()).map_err(StorageError::Data)
}

pub fn unpack(body: &[u8]) -> Result<Stored> {
    let (mut rest, journal) = split(body)?;
    let mut parts = Vec::new();
    while !rest.is_empty() {
        let device = u16::from_le_bytes(take(&mut rest)?);
        let number = u64::from_le_bytes(take(&mut rest)?);
        let size = u32::from_le_bytes(take(&mut rest)?) as usize;
        let (bytes, after) = rest.split_at_checked(size).ok_or_else(malformed)?;
        parts.push((Stamp { device, number }, bytes.to_vec()));
        rest = after;
    }
    Ok(Stored {
        file: journal.to_vec(),
        parts,
    })
}

/// まとめの部分と、記録に分ける。
fn split(body: &[u8]) -> Result<(&[u8], &[u8])> {
    let mut rest = body;
    let size = u32::from_le_bytes(take(&mut rest)?) as usize;
    let check = u32::from_le_bytes(take(&mut rest)?);
    let parts = rest.split_at_checked(size);
    let parts = parts.filter(|(parts, _)| crc32fast::hash(parts) == check);
    parts.ok_or_else(malformed)
}

fn take<const N: usize>(rest: &mut &[u8]) -> Result<[u8; N]> {
    let (taken, after) = rest.split_first_chunk().ok_or_else(malformed)?;
    *rest = after;
    Ok(*taken)
}

fn malformed() -> StorageError {
    StorageError::Data(Error::Malformed)
}
