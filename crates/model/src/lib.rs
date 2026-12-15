//! 作品の形と、変更の記録を当てる処理。
//!
//! 段落の中身には版（[`Version`]）があり、記録は「どの版を見て直したか」を持つ。
//! 同じ段落・同じ版の中身はどの端末でも同じなので、記録はいつも直した人が見ていた文字に当たる。
//! 見ていた版がもう最新でなければ、ぶつかりとして両方を残す。

mod content;
mod id;
mod op;
mod state;

pub use content::{Change, Content, Mark, MarkKind};
pub use id::{DeviceId, NodeId, OpId, Order, ParaId, Version};
pub use op::{Attached, Batch, Home, Kind, Last, Op, Part, Place, WorkField};
pub use state::{Dead, Event, Loose, Node, Paragraph, State, Variant, Why, Work};
