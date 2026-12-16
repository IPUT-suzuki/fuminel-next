//! 画面の処理の側。裏の処理に頼み、答えを [`Event`] にして渡す。

use app::{Event, Storage, StorageError};
use sync::Save;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{MessageEvent, Worker, WorkerOptions, WorkerType};

use crate::{
    browser,
    message::{Command, Reply},
    slots,
    store::Store,
};

pub struct WebStorage {
    worker: Worker,
    listeners: Option<(Listener, Listener)>,
}

type Listener = Closure<dyn FnMut(web_sys::Event)>;

impl WebStorage {
    /// 裏の処理を始める。裏の処理は、すぐに `store` を開く。
    pub fn start(worker_url: &str, store: &Store) -> Result<Self, StorageError> {
        let options = WorkerOptions::new();
        options.set_type(WorkerType::Module);
        options.set_name(&store.encode());
        let worker = Worker::new_with_options(worker_url, &options);
        Ok(Self {
            worker: worker.map_err(browser::unavailable)?,
            listeners: None,
        })
    }

    /// 答えの渡し先。[`Self::start`] と同じ呼び出しの中で決める。
    pub fn listen(&mut self, run: impl Fn(Event) + Clone + 'static) {
        let on_message = {
            let run = run.clone();
            Closure::new(move |event: web_sys::Event| {
                let data = event.unchecked_into::<MessageEvent>().data();
                if let Some(event) = Reply::event(&data) {
                    run(event);
                }
            })
        };
        // 裏の処理を読めなかったときと、中で止まったとき
        let on_error = Closure::new(move |event: web_sys::Event| {
            let event = event.dyn_into::<web_sys::ErrorEvent>().ok();
            let text = event.map(|event| event.message()).unwrap_or_default();
            let text = format!("保存の処理が止まった {text}");
            run(Event::Stopped(StorageError::Other(text)));
        });
        let handler = |listener: &Listener| {
            listener
                .as_ref()
                .unchecked_ref::<js_sys::Function>()
                .clone()
        };
        self.worker.set_onmessage(Some(&handler(&on_message)));
        self.worker.set_onerror(Some(&handler(&on_error)));
        self.listeners = Some((on_message, on_error));
    }

    fn send(&self, command: &Command) {
        let packet = command.packet();
        let sent = self
            .worker
            .post_message_with_transfer(&packet.message, &packet.transfer);
        sent.expect("配列とバイト列は、いつも送れる");
    }
}

impl Storage for WebStorage {
    fn save(&mut self, save: Save) {
        self.send(&match save {
            Save::Append(bytes) => Command::Append(bytes),
            Save::Rewrite { file, parts } => Command::Rewrite(slots::pack(&file, &parts)),
        });
    }

    fn release(&mut self) {
        self.send(&Command::Release);
    }

    fn refuse(&mut self) {
        self.send(&Command::Refuse);
    }

    fn take_over(&mut self) {
        self.send(&Command::TakeOver);
    }

    fn read(&mut self) {
        self.send(&Command::Read);
    }

    /// 裏の処理が止まったあとでも、終わらせないと鍵を持ったまま残る。
    fn close(&mut self) {
        self.worker.set_onmessage(None);
        self.worker.set_onerror(None);
        self.worker.terminate();
    }
}

impl Drop for WebStorage {
    fn drop(&mut self) {
        self.close();
    }
}
