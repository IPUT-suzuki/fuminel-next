//! ブラウザのファイルを、鍵を取らずに読むための道具。裏の処理と、作品の一覧が使う。

use std::time::Duration;

use app::StorageError;
use js_sys::{Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    File, FileSystemDirectoryHandle, FileSystemFileHandle, FileSystemGetDirectoryOptions,
    FileSystemGetFileOptions, FileSystemHandle, FileSystemHandleKind,
};

use crate::{
    browser::{self, failed, sleep},
    slots,
    store::FILES,
};

/// 読んでいる間に書き換わったときに、読み直す間隔と回数。
const READ_AGAIN: Duration = Duration::from_millis(50);
const READS: usize = 40;

/// 置き場が無いときの例外か。
pub fn is_missing(error: &JsValue) -> bool {
    let name = Reflect::get(error, &"name".into()).ok();
    name.and_then(|name| name.as_string()).as_deref() == Some("NotFoundError")
}

/// 根から `path` をたどって開く。無ければ作る。
pub async fn make_directory(path: &[&str]) -> Result<FileSystemDirectoryHandle, JsValue> {
    let options = FileSystemGetDirectoryOptions::new();
    options.set_create(true);
    let mut directory = browser::root().await?;
    for name in path {
        let next = directory.get_directory_handle_with_options(name, &options);
        directory = JsFuture::from(next).await?.unchecked_into();
    }
    Ok(directory)
}

/// 根から `path` をたどって開く。無ければ `None`。何も作らない。
pub async fn find_directory(path: &[&str]) -> Result<Option<FileSystemDirectoryHandle>, JsValue> {
    let mut directory = browser::root().await?;
    for name in path {
        let next = directory.get_directory_handle(name);
        directory = match JsFuture::from(next).await {
            Ok(next) => next.unchecked_into(),
            Err(error) if is_missing(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
    }
    Ok(Some(directory))
}

/// フォルダの中の、フォルダの名前を並べる。ファイルは入れない。
pub async fn directory_names(
    directory: &FileSystemDirectoryHandle,
) -> Result<Vec<String>, JsValue> {
    let entries = directory.values();
    let mut names = Vec::new();
    loop {
        let next: js_sys::IteratorNext = JsFuture::from(entries.next()?).await?.unchecked_into();
        if next.done() {
            return Ok(names);
        }
        let entry: FileSystemHandle = next.value().unchecked_into();
        if entry.kind() == FileSystemHandleKind::Directory {
            names.push(entry.name());
        }
    }
}

pub async fn make_file(
    directory: &FileSystemDirectoryHandle,
    name: &str,
) -> Result<FileSystemFileHandle, JsValue> {
    let options = FileSystemGetFileOptions::new();
    options.set_create(true);
    let file = directory.get_file_handle_with_options(name, &options);
    Ok(JsFuture::from(file).await?.unchecked_into())
}

/// 2つのファイルの、同じ時の写し。
pub struct Copy {
    pub bytes: [Vec<u8>; 2],
    /// 新しいほうの更新時刻（1970年からのミリ秒）。ファイルが無ければ0
    pub modified: f64,
}

/// 読んでいる間に書き換わったら `None`。`create` が偽なら、無いファイルは空として読み、作らない。
///
/// 片方を読んだあとで作り直しが終わると、どちらにも中身が無いように見えるため、
/// 前後で大きさと時刻を比べる。
pub async fn copies(
    directory: &FileSystemDirectoryHandle,
    create: bool,
) -> Result<Option<Copy>, JsValue> {
    let before = look(directory, create).await?;
    let mut bytes = [Vec::new(), Vec::new()];
    for (bytes, file) in bytes.iter_mut().zip(&before) {
        if let Some(file) = file {
            let buffer = JsFuture::from(file.array_buffer()).await?;
            *bytes = Uint8Array::new(&buffer).to_vec();
        }
    }
    let after = look(directory, create).await?;
    let stamp = |file: &Option<File>| {
        file.as_ref()
            .map_or((0., 0.), |f| (f.size(), f.last_modified()))
    };
    let same = before.iter().zip(&after).all(|(a, b)| stamp(a) == stamp(b));
    let modified = before.iter().map(|file| stamp(file).1).fold(0., f64::max);
    Ok(same.then_some(Copy { bytes, modified }))
}

async fn look(
    directory: &FileSystemDirectoryHandle,
    create: bool,
) -> Result<[Option<File>; 2], JsValue> {
    let mut found = [None, None];
    for (found, name) in found.iter_mut().zip(FILES) {
        let handle = if create {
            Some(make_file(directory, name).await?)
        } else {
            let file = directory.get_file_handle(name);
            match JsFuture::from(file).await {
                Ok(handle) => Some(handle.unchecked_into::<FileSystemFileHandle>()),
                Err(error) if is_missing(&error) => None,
                Err(error) => return Err(error),
            }
        };
        if let Some(handle) = handle {
            let file = JsFuture::from(handle.get_file()).await?;
            *found = Some(file.unchecked_into());
        }
    }
    Ok(found)
}

/// 別のタブが書いている間に、今の中身を読む。書き換わり続けていれば、少し待って読み直す。
pub async fn read(
    directory: &FileSystemDirectoryHandle,
    create: bool,
) -> Result<Option<(Vec<u8>, f64)>, StorageError> {
    let mut result = Err(StorageError::Other("読めない".to_owned()));
    for _ in 0..READS {
        result = match copies(directory, create).await {
            Ok(Some(Copy {
                bytes: [a, b],
                modified,
            })) => slots::read([&a, &b]).map(|body| body.map(|body| (body, modified))),
            Ok(None) => Err(StorageError::Other("書き換わり続けている".to_owned())),
            Err(error) => Err(failed(error)),
        };
        if result.is_ok() {
            break;
        }
        sleep(READ_AGAIN).await;
    }
    result
}
