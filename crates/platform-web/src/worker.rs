//! 裏の処理。1つの作品を開き、書く権利を持つ間だけ保存する。
//!
//! 書く権利は、作品ごとの Web Locks の鍵で表す。鍵はブラウザの中で1つしか無く、持っているタブが
//! 閉じても落ちても返る。ほかのタブとの相談は、作品ごとの BroadcastChannel で行う。

use std::{cell::RefCell, rc::Rc, time::Duration};

use app::{StorageError, TAKE_OVER};
use js_sys::{Array, Uint8Array};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, BroadcastChannel, DedicatedWorkerGlobalScope, File, FileSystemDirectoryHandle,
    FileSystemFileHandle, FileSystemGetDirectoryOptions, FileSystemGetFileOptions,
    FileSystemReadWriteOptions, FileSystemSyncAccessHandle, MessageEvent,
};

use crate::{
    browser::{self, Lock, failed, sleep, unavailable},
    message::{Command, Reply},
    slots::{self, Disk, Slots},
};

/// 作品のフォルダを入れる所。
const ROOT: &str = "works";
const FILES: [&str; 2] = ["a", "b"];

/// 鍵が空くのを待つ時間。開き直した直後は、前のページがまだ鍵を返していないことがある。
const REOPEN: Duration = Duration::from_secs(1);
/// 落ちた処理がファイルを手放すのを待つ時間。
const HANDLES: Duration = Duration::from_secs(2);
/// 書く権利を移すよう頼む間隔。
const ASK_EVERY: Duration = Duration::from_secs(1);
/// 読んでいる間に書き換わったときに、読み直す間隔と回数。
const READ_AGAIN: Duration = Duration::from_millis(50);
const READS: usize = 40;

/// `[ASK, 諦める時刻]` の形で送る。
const ASK: &str = "ask";
const REFUSED: &str = "refused";
/// 保存が済んだ。
const SAVED: &str = "saved";
const NO_ANSWER: &str = "no-answer";

struct Desk {
    scope: DedicatedWorkerGlobalScope,
    work: String,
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

/// 裏の処理を始める。作品の名前は、Worker の名前で受け取る。
pub fn run() {
    let scope: DedicatedWorkerGlobalScope = js_sys::global().unchecked_into();
    let work = scope.name();
    let channel = match BroadcastChannel::new(&format!("fuminel-work:{work}")) {
        Ok(channel) => channel,
        Err(error) => return post(&scope, &Reply::Stopped(unavailable(error))),
    };
    let desk = Rc::new(Desk {
        scope,
        work,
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
                let body = read(&directory).await?;
                let writable = false;
                self.reply(&Reply::Opened { writable, body });
                Ok(())
            }
            Err(error) => Err(unavailable(error)),
        }
    }

    async fn lock(&self, controller: &AbortController) -> Result<Lock, JsValue> {
        Lock::take(&format!("fuminel-work:{}", self.work), &controller.signal()).await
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
        let options = FileSystemGetDirectoryOptions::new();
        options.set_create(true);
        let mut directory = browser::root().await?;
        for name in [ROOT, &self.work] {
            let next = directory.get_directory_handle_with_options(name, &options);
            directory = JsFuture::from(next).await?.unchecked_into();
        }
        Ok(directory)
    }

    /// 鍵を取ったので、書けるように開く。
    async fn write_here(
        &self,
        directory: &FileSystemDirectoryHandle,
        lock: Lock,
    ) -> Result<(), StorageError> {
        let opened = match open_handles(directory).await {
            Ok(handles) => {
                let files = handles.clone().map(Handle);
                Slots::open(files).inspect_err(|_| handles.iter().for_each(|h| h.close()))
            }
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
            Ok(directory) => read(&directory).await.ok().flatten(),
            Err(_) => None,
        };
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

async fn file(
    directory: &FileSystemDirectoryHandle,
    name: &str,
) -> Result<FileSystemFileHandle, JsValue> {
    let options = FileSystemGetFileOptions::new();
    options.set_create(true);
    let file = directory.get_file_handle_with_options(name, &options);
    Ok(JsFuture::from(file).await?.unchecked_into())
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
    let file = file(directory, name).await.map_err(unavailable)?;
    let until = browser::clock() + HANDLES;
    loop {
        match browser::access_handle(&file).await {
            Ok(handle) => return Ok(handle),
            Err(error) if browser::clock() > until => return Err(unavailable(error)),
            Err(_) => sleep(READ_AGAIN).await,
        }
    }
}

/// 別のタブが書いている間に、今の中身を読む。
async fn read(directory: &FileSystemDirectoryHandle) -> Result<Option<Vec<u8>>, StorageError> {
    let mut result = Err(StorageError::Other("読めない".to_owned()));
    for _ in 0..READS {
        result = match copies(directory).await {
            Ok(Some([a, b])) => slots::read([&a, &b]),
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

/// 2つのファイルの、同じ時の写し。読んでいる間に書き換わったら `None`。
///
/// 片方を読んだあとで作り直しが終わると、どちらにも中身が無いように見えるため、
/// 前後で大きさと時刻を比べる。
async fn copies(directory: &FileSystemDirectoryHandle) -> Result<Option<[Vec<u8>; 2]>, JsValue> {
    let before = look(directory).await?;
    let mut read = [Vec::new(), Vec::new()];
    for (bytes, file) in read.iter_mut().zip(&before) {
        let buffer = JsFuture::from(file.array_buffer()).await?;
        *bytes = Uint8Array::new(&buffer).to_vec();
    }
    let after = look(directory).await?;
    let same =
        |(a, b): (&File, &File)| (a.size(), a.last_modified()) == (b.size(), b.last_modified());
    Ok(before.iter().zip(&after).all(same).then_some(read))
}

async fn look(directory: &FileSystemDirectoryHandle) -> Result<[File; 2], JsValue> {
    let mut found = Vec::new();
    for name in FILES {
        let file = file(directory, name).await?;
        found.push(JsFuture::from(file.get_file()).await?.unchecked_into());
    }
    Ok(found.try_into().expect("2つ"))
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
