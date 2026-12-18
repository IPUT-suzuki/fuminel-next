//! 画面から呼ぶ操作と、端末の機能の窓口。
//!
//! 1つの作品を開く・書く・保存する（[`Work`]）。端末にある作品の一覧を本棚の記録に持つ（[`Shelf`]）。
//! 時計とファイルには触らず、時刻は呼ぶ側が渡す。

mod address;
mod find;
mod import;
mod schedule;
mod shelf;
mod spots;
mod storage;
mod text;
mod toc;
mod travel;
mod tree;
mod work;

pub use address::{with_work, work_in};
pub use find::{
    Around, Found, FoundKind, ReplaceError, Replaced, Scope, Undo, Undone, around, find, replace,
};
pub use import::{Episode, ImportOptions, Importer, import, title_of_file};
pub use schedule::{ANSWER, IDLE, LONGEST, RETRY, TAKE_OVER};
pub use shelf::{
    EXCERPT_CHARS, Erase, EraseError, Glimpse, Look, MIRROR_EVERY, NAME_LEN, PLACE_CHARS, Row,
    Seed, Shelf, ShelfError, Spot, Summary, Works, WorksEvent, glimpse, is_name, summarize,
};
pub use spots::{SEATS, Seat, Spots};
pub use storage::{Event, Machine, Storage, StorageError};
pub use text::{ExportOptions, Exported, SceneBreak, episode_of, export, file_name};
pub use toc::{
    Add, Banner, Dest, Insert, Landing, Moves, Target, TocLine, TreeSeed, banner, drop_place,
    edge_scroll, fill, insert_place, longest, moves, opening_scene, toc_lines,
};
pub use travel::{Carry, Here, History, Step, Travel};
pub use tree::{Counts, Created, Restored, TrashRow, TreeRow, trash_rows, tree_rows};
pub use work::{Access, Problem, Work, WriteError};
