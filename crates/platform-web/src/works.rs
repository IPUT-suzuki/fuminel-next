//! 端末にある作品のフォルダを、鍵を取らずに見る・消す。本棚（[`app::Shelf`]）の頼みを受ける。
//!
//! 作品の保存は裏の処理がするが、ここは画面の側で動く。ファイルを読むだけなので、
//! 書いている最中のタブがあっても止めない。

use std::{cell::RefCell, future::Future, rc::Rc, time::Duration};

use app::{EraseError, Look, StorageError, Works, WorksEvent, is_name, summarize};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{FileSystemDirectoryHandle, FileSystemHandle, FileSystemHandleKind};

use crate::{
    browser::{self, Lock, failed, sleep, unavailable},
    files, slots,
    store::{FILES, Store, WORKS},
};

/// 落ちた処理がファイルを手放すのを待つ時間。
const HANDLES: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_millis(50);

/// 作品のフォルダの名前。使える名前だけ。`works/` が無ければ空。何も作らない。
pub async fn names() -> Result<Vec<String>, StorageError> {
    let works = files::find_directory(&[WORKS]).await;
    let Some(works) = works.map_err(unavailable)? else {
        return Ok(Vec::new());
    };
    let entries = works.values();
    let mut names = Vec::new();
    loop {
        let next = JsFuture::from(entries.next().map_err(failed)?).await;
        let next: js_sys::IteratorNext = next.map_err(failed)?.unchecked_into();
        if next.done() {
            return Ok(names);
        }
        let entry: FileSystemHandle = next.value().unchecked_into();
        if entry.kind() == FileSystemHandleKind::Directory && is_name(&entry.name()) {
            names.push(entry.name());
        }
    }
}

/// 作品を、読むだけで開く。ファイルもフォルダも作らない。
pub async fn look(name: &str) -> Result<Look, StorageError> {
    let wrong = || StorageError::Other("作品の名前に使えない".to_owned());
    if !is_name(name) {
        return Err(wrong());
    }
    let store = Store::Work(name.to_owned());
    let directory = files::find_directory(&store.path()).await;
    let Some(directory) = directory.map_err(failed)? else {
        return Ok(Look::Empty);
    };
    let unreadable = |changed| Look::Found {
        title: String::new(),
        count: None,
        changed,
    };
    let (body, modified) = match files::read(&directory, false).await {
        Ok(Some(read)) => read,
        Ok(None) => return Ok(Look::Empty),
        // 壊れていても、あることは一覧に出す。開くときに知らせる
        Err(StorageError::Data(_)) => return Ok(unreadable(0)),
        Err(error) => return Err(error),
    };
    let changed = (modified * 1000.) as u64;
    let at = (js_sys::Date::now() * 1000.) as u64;
    let opened = slots::unpack(&body)
        .and_then(|stored| sync::Replica::open(stored, at).map_err(StorageError::Data));
    Ok(match opened {
        Ok((replica, _)) => {
            let summary = summarize(replica.view());
            Look::Found {
                title: summary.title,
                count: Some(summary.count),
                changed,
            }
        }
        Err(_) => unreadable(changed),
    })
}

/// 作品のフォルダを消す。作品の鍵を取れなければ、何も消さずに [`EraseError::Busy`]。
///
/// ファイルを1つずつ消してから、フォルダを消す。途中で落ちると片方のファイルだけが残るが、
/// 本棚の節は残るので、もう1度消せる。
pub async fn erase(name: &str) -> Result<(), EraseError> {
    if !is_name(name) {
        let error = StorageError::Other("作品の名前に使えない".to_owned());
        return Err(EraseError::Failed(error));
    }
    let key = Store::Work(name.to_owned()).key();
    let lock = Lock::try_take(&key)
        .await
        .map_err(|error| EraseError::Failed(unavailable(error)))?;
    let Some(lock) = lock else {
        return Err(EraseError::Busy);
    };
    let removed = remove(name).await;
    lock.release();
    removed.map_err(EraseError::Failed)
}

async fn remove(name: &str) -> Result<(), StorageError> {
    let works = files::find_directory(&[WORKS]).await;
    let Some(works) = works.map_err(failed)? else {
        return Ok(());
    };
    let folder = works.get_directory_handle(name);
    let folder: FileSystemDirectoryHandle = match JsFuture::from(folder).await {
        Ok(folder) => folder.unchecked_into(),
        Err(error) if files::is_missing(&error) => return Ok(()),
        Err(error) => return Err(failed(error)),
    };
    for file in FILES {
        entry(&folder, file, false).await?;
    }
    entry(&works, name, true).await
}

/// ファイルかフォルダを消す。無ければ何もしない。落ちた処理がまだ手放していなければ、少し待つ。
async fn entry(
    directory: &FileSystemDirectoryHandle,
    name: &str,
    recursive: bool,
) -> Result<(), StorageError> {
    let until = browser::clock() + HANDLES;
    loop {
        let options = web_sys::FileSystemRemoveOptions::new();
        options.set_recursive(recursive);
        let removing = directory.remove_entry_with_options(name, &options);
        match JsFuture::from(removing).await {
            Ok(_) => return Ok(()),
            Err(error) if files::is_missing(&error) => return Ok(()),
            Err(error) if browser::clock() > until => return Err(failed(error)),
            Err(_) => sleep(RETRY).await,
        }
    }
}

type Listener = Rc<RefCell<Option<Rc<dyn Fn(WorksEvent)>>>>;

/// [`Works`] の Web 版。
#[derive(Default)]
pub struct WebWorks {
    listener: Listener,
}

impl WebWorks {
    /// 結果の渡し先。結果は、頼んだ呼び出しが戻ったあとで届く。
    pub fn listen(&self, run: impl Fn(WorksEvent) + 'static) {
        *self.listener.borrow_mut() = Some(Rc::new(run));
    }

    fn answer(&self, event: impl Future<Output = WorksEvent> + 'static) {
        let listener = self.listener.clone();
        spawn_local(async move {
            let event = event.await;
            let run = listener.borrow().clone();
            if let Some(run) = run {
                run(event);
            }
        });
    }
}

impl Works for WebWorks {
    fn new_name(&mut self) -> String {
        browser::random_name().unwrap_or_else(|| {
            // 乱数の機能が無いブラウザでも、使える名前を返す
            (0..32)
                .map(|_| char::from_digit((js_sys::Math::random() * 16.) as u32, 16).unwrap_or('0'))
                .collect()
        })
    }

    fn list(&mut self) {
        self.answer(async { WorksEvent::Listed(names().await) });
    }

    fn look(&mut self, name: &str) {
        let name = name.to_owned();
        self.answer(async move {
            let look = look(&name).await;
            WorksEvent::Looked { name, look }
        });
    }

    fn erase(&mut self, name: &str) {
        let name = name.to_owned();
        self.answer(async move {
            let result = erase(&name).await;
            WorksEvent::Erased { name, result }
        });
    }
}
