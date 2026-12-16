//! 画面の処理と裏の処理の間で渡すもの。`[種類, 中身…]` の配列にする。

use app::{Event, StorageError};
use js_sys::{Array, Uint8Array};
use sync::{Damaged, Error};
use wasm_bindgen::{JsCast, JsValue};

use crate::slots;

/// 画面の処理から、裏の処理へ。
pub enum Command {
    Append(Vec<u8>),
    /// [`slots::pack`] したもの
    Rewrite(Vec<u8>),
    Release,
    Refuse,
    TakeOver,
    Read,
}

/// 裏の処理から、画面の処理へ。
pub enum Reply {
    Opened {
        writable: bool,
        body: Option<Vec<u8>>,
    },
    Changed,
    Read(Option<Vec<u8>>),
    Saved,
    SaveFailed(StorageError),
    Asked {
        /// 頼んだタブが諦める時刻（`Date.now()`）
        until: f64,
    },
    TakeOverFailed(StorageError),
    Stopped(StorageError),
}

/// 送るものと、写さずに渡すもの。
pub struct Packet {
    pub message: Array,
    pub transfer: Array,
}

impl Packet {
    fn new(kind: &str) -> Self {
        Self {
            message: Array::of1(&kind.into()),
            transfer: Array::new(),
        }
    }

    fn bytes(mut self, bytes: &[u8]) -> Self {
        let bytes = Uint8Array::from(bytes);
        self.transfer.push(&bytes.buffer());
        self = self.value(bytes);
        self
    }

    fn value(self, value: impl Into<JsValue>) -> Self {
        self.message.push(&value.into());
        self
    }

    fn error(self, error: &StorageError) -> Self {
        match error {
            StorageError::Unsupported(text) => self.value("unsupported").value(text),
            StorageError::Full => self.value("full"),
            StorageError::Data(Error::Damaged(damaged)) => self
                .value("damaged")
                .value(damaged.at as f64)
                .value(damaged.resumes as f64),
            StorageError::Data(_) => self.value("malformed"),
            StorageError::Gone => self.value("gone"),
            StorageError::NoAnswer => self.value("no-answer"),
            StorageError::Refused => self.value("refused"),
            StorageError::Other(text) => self.value("other").value(text),
        }
    }
}

impl Command {
    pub fn packet(&self) -> Packet {
        match self {
            Self::Append(bytes) => Packet::new("append").bytes(bytes),
            Self::Rewrite(body) => Packet::new("rewrite").bytes(body),
            Self::Release => Packet::new("release"),
            Self::Refuse => Packet::new("refuse"),
            Self::TakeOver => Packet::new("take-over"),
            Self::Read => Packet::new("read"),
        }
    }

    pub fn read(data: &JsValue) -> Option<Self> {
        let message = data.dyn_ref::<Array>()?;
        Some(match &*message.get(0).as_string()? {
            "append" => Self::Append(bytes(&message.get(1))?),
            "rewrite" => Self::Rewrite(bytes(&message.get(1))?),
            "release" => Self::Release,
            "refuse" => Self::Refuse,
            "take-over" => Self::TakeOver,
            "read" => Self::Read,
            _ => return None,
        })
    }
}

impl Reply {
    pub fn packet(&self) -> Packet {
        match self {
            Self::Opened { writable, body } => {
                let packet = Packet::new("opened").value(*writable);
                match body {
                    Some(body) => packet.bytes(body),
                    None => packet,
                }
            }
            Self::Changed => Packet::new("changed"),
            Self::Read(body) => {
                let packet = Packet::new("read");
                match body {
                    Some(body) => packet.bytes(body),
                    None => packet,
                }
            }
            Self::Saved => Packet::new("saved"),
            Self::SaveFailed(error) => Packet::new("save-failed").error(error),
            Self::Asked { until } => Packet::new("asked").value(*until),
            Self::TakeOverFailed(error) => Packet::new("take-over-failed").error(error),
            Self::Stopped(error) => Packet::new("stopped").error(error),
        }
    }

    /// 画面の処理が受け取る形にする。
    pub fn event(data: &JsValue) -> Option<Event> {
        let message = data.dyn_ref::<Array>()?;
        Some(match &*message.get(0).as_string()? {
            "opened" => {
                let stored = bytes(&message.get(2)).map(|body| slots::unpack(&body));
                match stored.transpose() {
                    Ok(stored) => Event::Opened {
                        writable: message.get(1).is_truthy(),
                        stored,
                        at: now(),
                    },
                    Err(error) => Event::Stopped(error),
                }
            }
            "changed" => Event::Changed,
            "read" => Event::Read {
                stored: bytes(&message.get(1)).and_then(|body| slots::unpack(&body).ok()),
                at: now(),
            },
            "saved" => Event::Saved,
            "save-failed" => Event::SaveFailed(error(message)?),
            // 画面の処理が止まっていた間に、頼んだタブが諦めていることがある
            "asked" if js_sys::Date::now() < message.get(1).as_f64()? => Event::Asked,
            "take-over-failed" => Event::TakeOverFailed(error(message)?),
            "stopped" => Event::Stopped(error(message)?),
            _ => return None,
        })
    }
}

/// 1970年からのマイクロ秒。
fn now() -> u64 {
    (js_sys::Date::now() * 1000.) as u64
}

fn bytes(value: &JsValue) -> Option<Vec<u8>> {
    value.dyn_ref::<Uint8Array>().map(Uint8Array::to_vec)
}

fn error(message: &Array) -> Option<StorageError> {
    let text = || message.get(2).as_string().unwrap_or_default();
    let number = |index| message.get(index).as_f64().unwrap_or_default() as usize;
    Some(match &*message.get(1).as_string()? {
        "unsupported" => StorageError::Unsupported(text()),
        "full" => StorageError::Full,
        "damaged" => StorageError::Data(Error::Damaged(Damaged {
            at: number(2),
            resumes: number(3),
        })),
        "malformed" => StorageError::Data(Error::Malformed),
        "gone" => StorageError::Gone,
        "no-answer" => StorageError::NoAnswer,
        "refused" => StorageError::Refused,
        _ => StorageError::Other(text()),
    })
}
