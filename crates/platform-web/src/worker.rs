//! 裏の処理。1つの記録（作品か、本棚）を開き、書く権利を持つ間だけ保存する。
//!
//! 書く権利は、記録ごとの Web Locks の鍵で表す。鍵はブラウザの中で1つしか無く、持っているタブが
//! 閉じても落ちても返る。ほかのタブとの相談は、記録ごとの BroadcastChannel で行う。
//!
//! 本棚の記録は、開くときに中身まで確かめ、壊れていたら別の名前で残して空にする（作品は、壊れていても
//! 上書きしない）。本棚は作品の写しなので、作り直せる。

use std::{cell::RefCell, rc::Rc, time::Duration};

use app::{StorageError, TAKE_OVER};
use js_sys::Array;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, BroadcastChannel, DedicatedWorkerGlobalScope, FileSystemDirectoryHandle,
    FileSystemReadWriteOptions, FileSystemRemoveOptions, FileSystemSyncAccessHandle, MessageEvent,
};

use crate::{
    browser::{self, Lock, failed, sleep, unavailable},
    files,
    message::{Command, Reply},
    slots::{self, Disk, Slots},
    store::{FILES, Store},
};

/// 鍵が空くのを待つ時間。開き直した直後は、前のページがまだ鍵を返していないことがある。
const REOPEN: Duration = Duration::from_secs(1);
/// 落ちた処理がファイルを手放すのを待つ時間。
const HANDLES: Duration = Duration::from_secs(2);
/// 書く権利を移すよう頼む間隔。
const ASK_EVERY: Duration = Duration::from_secs(1);
/// ファイルを手放すのを待つ間隔。
const READ_AGAIN: Duration = Duration::from_millis(50);

/// 壊れた本棚を残すフォルダの名前の頭。あとに時刻が付く。
const DAMAGED: &str = "shelf-damaged-";

/// `[ASK, 諦める時刻]` の形で送る。
const ASK: &str = "ask";
const REFUSED: &str = "refused";
/// 保存が済んだ。
const SAVED: &str = "saved";
const NO_ANSWER: &str = "no-answer";

struct Desk {
    scope: DedicatedWorkerGlobalScope,
    store: Store,
    channel: BroadcastChannel,
    writer: RefCell<Option<Writer>>,
    /// 権利が移るのを待っている間だけある
    taking: RefCell<Option<AbortController>>,
}

/// 書く権利。
struct Writer {
    slots: Slots<Handle>,
    lock: Lock,
}

/// 裏の処理を始める。置き場は、Worker の名前で受け取る。
pub fn run() {
    let scope: DedicatedWorkerGlobalScope = js_sys::global().unchecked_into();
    let Some(store) = Store::decode(&scope.name()) else {
        let error = StorageError::Other("知らない置き場".to_owned());
        return post(&scope, &Reply::Stopped(error));
    };
    let channel = match BroadcastChannel::new(&store.key()) {
        Ok(channel) => channel,
        Err(error) => return post(&scope, &Reply::Stopped(unavailable(error))),
    };
    let desk = Rc::new(Desk {
        scope,
        store,
        channel,
        writer: RefCell::default(),
        taking: RefCell::default(),
    });

    let target = desk.clone();
    let on_command = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        if let Some(command) = Command::read(&event.data()) {
            target.command(command);
        }
    });
    let on_command = on_command.into_js_value();
    desk.scope.set_onmessage(Some(on_command.unchecked_ref()));

    let target = desk.clone();
    let on_talk = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        target.heard(&event.data().unchecked_into());
    });
    let on_talk = on_talk.into_js_value();
    desk.channel.set_onmessage(Some(on_talk.unchecked_ref()));

    spawn_local(async move {
        if let Err(error) = desk.open().await {
            desk.reply(&Reply::Stopped(error));
        }
    });
}

fn post(scope: &DedicatedWorkerGlobalScope, reply: &Reply) {
    let packet = reply.packet();
    let sent = scope.post_message_with_transfer(&packet.message, &packet.transfer);
    sent.expect("配列とバイト列は、いつも送れる");
}

impl Desk {
    fn reply(&self, reply: &Reply) {
        post(&self.scope, reply);
    }

    async fn open(&self) -> Result<(), StorageError> {
        // 鍵より先に、置き場を使えるかを見る
        let directory = self.directory().await.map_err(unavailable)?;
        match self.lock_soon().await {
            Ok(lock) => self.write_here(&directory, lock).await,
            Err(reason) if reason == NO_ANSWER => {
                let body = files::read(&directory, true).await?;
                let body = body.map(|(body, _)| body);
                let writable = false;
                self.reply(&Reply::Opened { writable, body });
                Ok(())
            }
            Err(error) => Err(unavailable(error)),
        }
    }

    async fn lock(&self, controller: &AbortController) -> Result<Lock, JsValue> {
        Lock::take(&self.store.key(), &controller.signal()).await
    }

    /// 鍵を [`REOPEN`] の間だけ待つ。取れなければ [`NO_ANSWER`] を返す。
    async fn lock_soon(&self) -> Result<Lock, JsValue> {
        let controller = AbortController::new()?;
        let waiting = controller.clone();
        browser::after(REOPEN, move || {
            waiting.abort_with_reason(&NO_ANSWER.into());
        });
        self.lock(&controller).await
    }

    async fn directory(&self) -> Result<FileSystemDirectoryHandle, JsValue> {
        files::make_directory(&self.store.path()).await
    }

    /// 鍵を取ったので、書けるように開く。
    async fn write_here(
        &self,
        directory: &FileSystemDirectoryHandle,
        lock: Lock,
    ) -> Result<(), StorageError> {
        let opened = match open_handles(directory).await {
            Ok(handles) => self
                .open_slots(&handles)
                .await
                .inspect_err(|_| handles.iter().for_each(|h| h.close())),
            Err(error) => Err(error),
        };
        match opened {
            Ok((slots, body)) => {
                *self.writer.borrow_mut() = Some(Writer { slots, lock });
                let writable = true;
                self.reply(&Reply::Opened { writable, body });
                // 取り戻している間に、移すよう頼み始めていたら、もう要らない
                self.stop_taking(NO_ANSWER);
                Ok(())
            }
            Err(error) => {
                lock.release();
                Err(error)
            }
        }
    }

    /// 保存してあるものを読む。本棚は、中身が壊れていたら、別の名前で残して空にする。
    async fn open_slots(
        &self,
        handles: &[FileSystemSyncAccessHandle; 2],
    ) -> Result<(Slots<Handle>, Option<Vec<u8>>), StorageError> {
        let open = || Slots::open(handles.clone().map(Handle));
        let opened = open().and_then(|(slots, body)| {
            let valid = body.as_deref().map_or(Ok(()), slots::validate);
            valid.map(|()| (slots, body))
        });
        match opened {
            Err(StorageError::Data(error))
                if self.store == Store::Shelf && error != sync::Error::Format =>
            {
                self.keep_damaged(handles).await?;
                open()
            }
            opened => opened,
        }
    }

    /// 壊れた本棚を、`shelf-damaged-<時刻>/` に写して、元のファイルを空にする。ほかの写しは消し、
    /// 残すのは新しいものだけ。写しには題名と字数の一覧しか入っていない。
    async fn keep_damaged(
        &self,
        handles: &[FileSystemSyncAccessHandle; 2],
    ) -> Result<(), StorageError> {
        let name = format!("{DAMAGED}{}", js_sys::Date::now() as u64);
        let copy = files::make_directory(&[&name]).await.map_err(unavailable)?;
        for (handle, file) in handles.iter().zip(FILES) {
            let bytes = Handle(handle.clone()).read()?;
            let target = Handle(open_handle(&copy, file).await?);
            let mut target = target;
            let written = target.write(0, &bytes).and_then(|()| target.flush());
            target.0.close();
            written?;
        }
        // 写せたあとで消す
        for handle in handles {
            let mut handle = Handle(handle.clone());
            handle.truncate(0)?;
            handle.flush()?;
        }
        // 古い写しは、新しいものを残せてから消す。消せなくても、本棚は開く
        let _ = remove_older(&name).await;
        Ok(())
    }

    fn command(self: &Rc<Self>, command: Command) {
        match command {
            Command::Append(bytes) => self.save(|slots| slots.append(&bytes)),
            Command::Rewrite(body) => self.save(|slots| slots.rewrite(&body)),
            Command::Release => {
                if let Some(Writer { slots, lock }) = self.writer.take() {
                    // 次に取ったタブがすぐ開けるよう、鍵より先に閉じる
                    slots.into_files().iter().for_each(|file| file.0.close());
                    lock.release();
                    let desk = self.clone();
                    spawn_local(async move { desk.regain().await });
                }
            }
            Command::Refuse => self.tell(&Array::of1(&REFUSED.into())),
            Command::TakeOver => {
                let desk = self.clone();
                spawn_local(async move { desk.take_over().await });
            }
            Command::Read => {
                let desk = self.clone();
                spawn_local(async move { desk.read_again().await });
            }
        }
    }

    async fn read_again(&self) {
        let body = match self.directory().await {
            Ok(directory) => files::read(&directory, true).await.ok().flatten(),
            Err(_) => None,
        };
        let body = body.map(|(body, _)| body);
        // 読んでいる間に書けるようになっていたら、もっと新しい中身を渡し終えている
        if self.writer.borrow().is_none() {
            self.reply(&Reply::Read(body));
        }
    }

    fn save(&self, run: impl FnOnce(&mut Slots<Handle>) -> Result<(), StorageError>) {
        let mut writer = self.writer.borrow_mut();
        let result = match writer.as_mut() {
            Some(writer) => run(&mut writer.slots),
            None => Err(StorageError::Other("書く権利が無い".to_owned())),
        };
        if result.is_ok() {
            self.tell(&Array::of1(&SAVED.into()));
        }
        self.reply(&result.map_or_else(Reply::SaveFailed, |()| Reply::Saved));
    }

    /// 手放した鍵を、頼んだタブが受け取らなければ取り戻す。
    ///
    /// 頼んだタブは、こちらが手放すのと同時に諦めたり、閉じたりする。そのままだと、
    /// 書けるタブが無くなる。鍵は頼んだ順に渡るので、待っているタブより先には取らない。
    async fn regain(&self) {
        if let Ok(lock) = self.lock_soon().await {
            self.write_again(lock).await;
        }
    }

    /// 始めに開いたあとで鍵を取ったので、書けるように開き直す。
    async fn write_again(&self, lock: Lock) {
        let opened = match self.directory().await {
            Ok(directory) => self.write_here(&directory, lock).await,
            Err(error) => {
                lock.release();
                Err(unavailable(error))
            }
        };
        if let Err(error) = opened {
            self.reply(&Reply::Stopped(error));
        }
    }

    fn tell(&self, talk: &Array) {
        let _ = self.channel.post_message(talk);
    }

    /// ほかのタブから届いた。
    fn heard(&self, talk: &Array) {
        match talk.get(0).as_string().as_deref() {
            Some(ASK) if self.writer.borrow().is_some() => {
                let until = talk.get(1).as_f64().unwrap_or_default();
                self.reply(&Reply::Asked { until });
            }
            Some(REFUSED) => self.stop_taking(REFUSED),
            Some(SAVED) if self.writer.borrow().is_none() => self.reply(&Reply::Changed),
            _ => {}
        }
    }

    fn stop_taking(&self, reason: &str) {
        if let Some(controller) = self.taking.take() {
            controller.abort_with_reason(&reason.into());
        }
    }

    /// 鍵の順番を待ちながら、持っているタブに頼む。奪うことはしない。
    async fn take_over(self: &Rc<Self>) {
        let controller = match AbortController::new() {
            Ok(controller) => controller,
            Err(error) => return self.reply(&Reply::TakeOverFailed(unavailable(error))),
        };
        *self.taking.borrow_mut() = Some(controller.clone());
        let desk = self.clone();
        let own = controller.clone();
        spawn_local(async move {
            // 相手が開いている途中だと届かないので、繰り返す
            let until = js_sys::Date::now() + TAKE_OVER.as_secs_f64() * 1000.;
            let talk = Array::of2(&ASK.into(), &until.into());
            for _ in 0..TAKE_OVER.div_duration_f64(ASK_EVERY) as usize {
                if desk.taking.borrow().as_ref() != Some(&own) {
                    return;
                }
                desk.tell(&talk);
                sleep(ASK_EVERY).await;
            }
            if desk.taking.borrow().as_ref() == Some(&own) {
                desk.stop_taking(NO_ANSWER);
            }
        });
        let lock = self.lock(&controller).await;
        // やめたあとに頼み直していたら、そちらは残す
        self.taking
            .borrow_mut()
            .take_if(|taking| *taking == controller);
        let lock = match lock {
            Ok(lock) => lock,
            Err(reason) => {
                let error = match reason.as_string().as_deref() {
                    Some(REFUSED) => StorageError::Refused,
                    Some(NO_ANSWER) => StorageError::NoAnswer,
                    _ => failed(reason),
                };
                return self.reply(&Reply::TakeOverFailed(error));
            }
        };
        self.write_again(lock).await;
    }
}

/// `keep` 以外の、壊れた本棚の写しを消す。1つが消せなくても、残りは消す。
async fn remove_older(keep: &str) -> Result<(), JsValue> {
    let root = browser::root().await?;
    let options = FileSystemRemoveOptions::new();
    options.set_recursive(true);
    for name in files::directory_names(&root).await? {
        if name.starts_with(DAMAGED) && name != keep {
            let _ = JsFuture::from(root.remove_entry_with_options(&name, &options)).await;
        }
    }
    Ok(())
}

async fn open_handles(
    directory: &FileSystemDirectoryHandle,
) -> Result<[FileSystemSyncAccessHandle; 2], StorageError> {
    let first = open_handle(directory, FILES[0]).await?;
    match open_handle(directory, FILES[1]).await {
        Ok(second) => Ok([first, second]),
        Err(error) => {
            first.close();
            Err(error)
        }
    }
}

async fn open_handle(
    directory: &FileSystemDirectoryHandle,
    name: &str,
) -> Result<FileSystemSyncAccessHandle, StorageError> {
    let file = files::make_file(directory, name)
        .await
        .map_err(unavailable)?;
    let until = browser::clock() + HANDLES;
    loop {
        match browser::access_handle(&file).await {
            Ok(handle) => return Ok(handle),
            Err(error) if browser::clock() > until => return Err(unavailable(error)),
            Err(_) => sleep(READ_AGAIN).await,
        }
    }
}

struct Handle(FileSystemSyncAccessHandle);

impl Handle {
    fn size(&self) -> Result<u64, StorageError> {
        let size = self.0.get_size().map_err(failed)?;
        // Chrome 107 までは Promise が返る。`flush` も待てないので、保存済みと言えない
        if size.is_nan() {
            return Err(StorageError::Unsupported("古いブラウザ".to_owned()));
        }
        Ok(size as u64)
    }
}

fn at(at: u64) -> FileSystemReadWriteOptions {
    let options = FileSystemReadWriteOptions::new();
    options.set_at(at as f64);
    options
}

impl Disk for Handle {
    fn read(&self) -> Result<Vec<u8>, StorageError> {
        let mut bytes = vec![0; self.size()? as usize];
        let read = self.0.read_with_u8_array_and_options(&mut bytes, &at(0));
        if read.map_err(failed)? as usize != bytes.len() {
            return Err(StorageError::Other("途中までしか読めない".to_owned()));
        }
        Ok(bytes)
    }

    fn write(&mut self, position: u64, bytes: &[u8]) -> Result<(), StorageError> {
        let options = at(position);
        let written = self.0.write_with_u8_array_and_options(bytes, &options);
        // 一部だけ書けたときは、例外にならず、短い長さが返る
        if written.map_err(failed)? as usize != bytes.len() {
            return Err(StorageError::Full);
        }
        Ok(())
    }

    fn truncate(&mut self, size: u64) -> Result<(), StorageError> {
        self.0.truncate_with_f64(size as f64).map_err(failed)
    }

    fn flush(&mut self) -> Result<(), StorageError> {
        self.0.flush().map_err(failed)
    }
}
