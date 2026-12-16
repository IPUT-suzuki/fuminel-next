//! 作品の形と、変更の記録を当てる処理。
//!
//! 段落の中身には版（[`Version`]）があり、記録は「どの版を見て直したか」を持つ。
//! 同じ段落・同じ版なら、文字と飾りはどの端末でも同じなので、記録はいつも直した人が見ていた文字に当たる。
//! 見ていた版がもう最新でなければ、ぶつかりとして両方を残す。
//!
//! 本文の場所の目印（[`MarkKind::Anchor`]）だけは別で、付けても版を変えない。付けただけで、ほかの端末の
//! 書き換えとぶつからないようにするため。同じ版でも、まだ届いていない目印の分は端末で違う。確定した記録を
//! 番号の順に当てたあとは、目印も含めて同じになる。

mod clean;
mod content;
mod edit;
mod id;
mod notation;
mod op;
mod state;

pub use clean::clean;
pub use content::{Change, Content, Mark, MarkKind, difference};
pub use edit::{Edit, Pos};
pub use id::{DeviceId, NodeId, OpId, Order, ParaId, Version};
pub use notation::{Style, Written, parse, write};
pub use op::{Attached, Batch, Home, Kind, Last, Op, Part, Place, WorkField};
pub use state::{Dead, Event, Loose, Node, Paragraph, State, Variant, Why, Work};
