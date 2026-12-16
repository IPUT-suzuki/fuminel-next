//! 画面から呼ぶ操作と、端末の機能の窓口。
//!
//! 今は、1つの作品を開く・書く・保存するだけ。時計とファイルには触らず、時刻は呼ぶ側が渡す。

mod find;
mod schedule;
mod storage;
mod text;
mod tree;
mod work;

pub use find::{
    Around, Found, FoundKind, ReplaceError, Replaced, Scope, Undo, Undone, around, find, replace,
};
pub use schedule::{ANSWER, IDLE, LONGEST, RETRY, TAKE_OVER};
pub use storage::{Event, Storage, StorageError};
pub use text::{ExportOptions, Exported, SceneBreak, export, import};
pub use tree::{Counts, Created, Restored, TrashRow, TreeRow, trash_rows, tree_rows};
pub use work::{Access, Problem, Work, WriteError};
