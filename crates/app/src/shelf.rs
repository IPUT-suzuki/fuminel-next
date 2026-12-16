//! 本棚。端末にある作品の一覧を、作品と同じ形の記録（[`Replica`]）で持つ。
//!
//! 一覧は写しで、題名と本文の正しいものはいつも作品の側にある。食い違ったら作品に合わせるので、
//! 本棚への書き込みが遅れても、失敗しても、失うものは無い。端末にある作品のフォルダを正しいものとし、
//! 本棚に無ければ足す（[`Shelf::new`] のあとに自動で行う）。
//!
//! 本棚の記録に書けるタブも1つに限る。書く用事があるタブが [`Work::take_over`] と同じ手順で権利を頼み、
//! 持っているタブは保存し終えてすぐ渡す。頼む前の変更は列にためておき、書けるようになったら当てて保存する。
//! 移らなかったら列に残し、次に用事ができたときに頼み直す。利用者には知らせない。
//!
//! 作品のフォルダを消すよう頼むのは、ゴミ箱に入れた記録が端末に残ってから。保存し終えるまで待つ間に、
//! 保存が失敗するか答えなければ、何も消さずに失敗を返す。書く権利を頼まれたら、待たせずに渡し、取り直して
//! ゴミ箱にあるかを見直してから続ける。
//!
//! 作品のフォルダを消すよう頼んだら、答えが届くまで本棚に書く権利を渡さない。渡すと、別のタブが
//! 作品を戻したあとで、戻した作品のフォルダが消える。答えが届いたら、節を消す変更を保存してから渡す。
//!
//! 時計とファイルには触らない。端末にある作品のフォルダへの頼みは [`Works`]、本棚の記録の保存は
//! [`Storage`] に任せ、時刻は呼ぶ側が渡す。

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    time::Duration,
};

use model::{DeviceId, Kind, NodeId, Op, OpId, Order, Place, State};
use sync::Replica;

use crate::{Access, Counts, Event, Machine, Problem, Storage, StorageError, Work, WriteError};

/// 作品の名前（端末のフォルダの名前と、アドレスの `?work=`）の長さの上限。
pub const NAME_LEN: usize = 64;
/// 書き続けている間に、一覧の字数と時刻を写し直す間隔。
pub const MIRROR_EVERY: Duration = Duration::from_secs(5 * 60);
/// 壊れた本棚を、別の名前に残して作り直す回数の上限。直らないときに回り続けないため。
const REBUILDS: u8 = 2;

/// 本棚の節の種類（`Kind::Item` の中）。
const PLUGIN: &str = "work";
const NAME: &str = "name";
const COUNT: &str = "count";
const CHANGED: &str = "changed";
const OPENED: &str = "opened";

/// 作品の名前として使えるか。英小文字と数字だけの64字まで。パスに使うので、ほかは受けない。
pub fn is_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=NAME_LEN).contains(&bytes.len())
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// 一覧に写す、作品の題名と字数。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub title: String,
    pub count: usize,
}

/// 作品の題名と、本文の字数（ゴミ箱の節は数えない）。
pub fn summarize(state: &State) -> Summary {
    Summary {
        title: state.work.title.clone(),
        count: total(state, &mut Counts::default()),
    }
}

fn total(state: &State, counts: &mut Counts) -> usize {
    counts.update(state);
    let top = state.nodes.iter().filter(|(_, node)| {
        let tree = matches!(node.kind, Kind::Chapter | Kind::Episode | Kind::Scene);
        tree && node.parent.is_none() && node.trashed.is_none()
    });
    top.map(|(id, _)| counts.characters(*id)).sum()
}

// --- 窓口 ---

/// 端末にある作品のフォルダへの頼み。どれもすぐに戻り、結果は [`WorksEvent`] で返す。
pub trait Works {
    /// 新しい作品の名前。[`is_name`] に合い、端末のほかの作品と重ならない。
    fn new_name(&mut self) -> String;

    /// 作品のフォルダの名前を並べる。結果は [`WorksEvent::Listed`]。
    fn list(&mut self);

    /// 作品を、読むだけで1度だけ開いて、題名と字数を取る。空のファイルを作らない。結果は [`WorksEvent::Looked`]。
    fn look(&mut self, name: &str);

    /// 作品のフォルダを消す。作品の鍵を取れなければ何も消さない。結果は [`WorksEvent::Erased`]。
    fn erase(&mut self, name: &str);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    /// 保存した中身がまだ無い（作っている途中、または空のフォルダ）
    Empty,
    /// 読めなければ、題名は空で、字数は無い
    Found {
        title: String,
        count: Option<usize>,
        /// 最後に書いた時刻（1970年からのマイクロ秒）。ファイルの更新時刻から取る
        changed: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EraseError {
    /// 作品の鍵を取れない。別のタブで開いている
    Busy,
    Failed(StorageError),
}

#[derive(Clone, Debug)]
pub enum WorksEvent {
    Listed(Result<Vec<String>, StorageError>),
    Looked {
        name: String,
        look: Result<Look, StorageError>,
    },
    Erased {
        name: String,
        result: Result<(), EraseError>,
    },
}

/// [`Shelf::erase`] の結果。[`Shelf::take_outcomes`] で受け取る。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Erase {
    /// 作品のフォルダも、本棚の節も消えた
    Done,
    /// 別のタブで開いている。何も消していない
    Busy,
    /// ゴミ箱に無かった（戻されたか、本棚に無い）。何も消していない
    NotTrashed,
    /// 本棚に書く権利を取れないか、フォルダを消せなかった。何も消していないか、フォルダだけ消えている
    Failed(StorageError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfError {
    /// 作品の名前に使えない
    Name,
    /// 本棚に無い
    Missing,
    /// すでにゴミ箱にある
    Trashed,
    /// ゴミ箱に無い
    NotTrashed,
    /// 完全に消すよう頼み終えている。戻せない
    Erasing,
}

// --- 読む ---

/// 一覧の1行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// 作品のフォルダの名前
    pub name: String,
    pub title: String,
    /// 本文の字数。読めない値なら `None`
    pub count: Option<usize>,
    /// 最後に書いた時刻（1970年からのマイクロ秒）。読めない値なら0
    pub changed: u64,
    /// 最後に開いた時刻。読めない値や、開いたことが無ければ `None`
    pub opened: Option<u64>,
    /// 本棚にあるが、端末にフォルダが無い。本棚からは消さない
    pub missing: bool,
}

/// 入れた順。記録の番号（端末ごとの通し番号）で決める。
type When = (u32, u32, DeviceId);

fn when(id: OpId) -> When {
    (id.seq, id.index, id.device)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    name: String,
    title: String,
    count: Option<usize>,
    changed: u64,
    /// 作るときだけ使う
    opened: Option<u64>,
}

#[derive(Clone, Debug)]
struct Item {
    /// この名前の節。使う節が先。まだ当てていない変更で足した分は空
    nodes: Vec<NodeId>,
    entry: Entry,
    trashed: Option<When>,
}

fn number(fields: &BTreeMap<String, Vec<u8>>, key: &str) -> Option<u64> {
    let bytes = fields.get(key)?;
    Some(u64::from_le_bytes(bytes.as_slice().try_into().ok()?))
}

/// 本棚の節を、名前ごとに読む。同じ名前の節が2つあれば、`placed` の早いほうだけを使う。
fn items(state: &State) -> BTreeMap<String, Item> {
    let mut found: BTreeMap<String, Vec<(When, NodeId)>> = BTreeMap::new();
    for (id, node) in &state.nodes {
        if node.parent.is_some() || node.kind != Kind::Item(PLUGIN.to_owned()) {
            continue;
        }
        let name = node.fields.get(NAME);
        let name = name.and_then(|bytes| std::str::from_utf8(bytes).ok());
        if let Some(name) = name.filter(|name| is_name(name)) {
            found
                .entry(name.to_owned())
                .or_default()
                .push((when(node.placed), *id));
        }
    }
    let mut items = BTreeMap::new();
    for (name, mut nodes) in found {
        nodes.sort();
        let node = &state.nodes[&nodes[0].1];
        let entry = Entry {
            name: name.clone(),
            title: node.title.clone(),
            count: number(&node.fields, COUNT).and_then(|count| usize::try_from(count).ok()),
            changed: number(&node.fields, CHANGED).unwrap_or(0),
            opened: number(&node.fields, OPENED),
        };
        let item = Item {
            nodes: nodes.into_iter().map(|(_, id)| id).collect(),
            entry,
            trashed: node.trashed.map(when),
        };
        items.insert(name, item);
    }
    items
}

// --- 書く ---

/// まだ本棚の記録に当てていない変更。名前で指し、当てるときに節を探す。
#[derive(Clone, Debug)]
enum Change {
    /// 本棚に無いときだけ足す
    Add(Entry),
    /// あれば題名・字数・時刻を直し、無ければ足す
    Mirror(Entry),
    Opened(String, u64),
    Trash(String),
    Restore(String),
    /// 節を消す。同じ名前の節は全部
    Forget(String),
}

/// 読む側が、まだ当てていない変更も含めて見るための写し。
fn overlay(items: &mut BTreeMap<String, Item>, change: &Change) {
    match change {
        Change::Add(entry) => {
            items.entry(entry.name.clone()).or_insert_with(|| Item {
                nodes: Vec::new(),
                entry: entry.clone(),
                trashed: None,
            });
        }
        Change::Mirror(entry) => {
            let item = items.entry(entry.name.clone()).or_insert_with(|| Item {
                nodes: Vec::new(),
                entry: entry.clone(),
                trashed: None,
            });
            item.entry.title.clone_from(&entry.title);
            item.entry.count = entry.count;
            item.entry.changed = entry.changed;
        }
        Change::Opened(name, at) => {
            if let Some(item) = items.get_mut(name) {
                item.entry.opened = Some(*at);
            }
        }
        Change::Trash(name) => {
            if let Some(item) = items.get_mut(name) {
                item.trashed
                    .get_or_insert((u32::MAX, u32::MAX, DeviceId::MAX));
            }
        }
        Change::Restore(name) => {
            if let Some(item) = items.get_mut(name) {
                item.trashed = None;
            }
        }
        Change::Forget(name) => {
            items.remove(name);
        }
    }
}

fn bytes(value: u64) -> Option<Vec<u8>> {
    Some(value.to_le_bytes().to_vec())
}

fn push(replica: &mut Replica, op: Op) -> Result<OpId, WriteError> {
    replica.push(op).map_err(WriteError::Edit)
}

/// 節の値を、違うときだけ書く。
fn set(
    replica: &mut Replica,
    node: NodeId,
    key: &str,
    value: Option<Vec<u8>>,
) -> Result<(), WriteError> {
    let Some(found) = replica.view().nodes.get(&node) else {
        return Ok(());
    };
    if found.fields.get(key) == value.as_ref() {
        return Ok(());
    }
    let key = key.to_owned();
    push(replica, Op::Field { node, key, value }).map(|_| ())
}

fn create(replica: &mut Replica, device: DeviceId, entry: &Entry) -> Result<NodeId, WriteError> {
    let last = replica.view().nodes.values();
    let last = last.filter(|node| node.parent.is_none());
    let last = last.map(|node| &node.order).max();
    let place = Place {
        parent: None,
        order: Order::between(last, None, device),
    };
    let op = Op::CreateNode {
        kind: Kind::Item(PLUGIN.to_owned()),
        place,
        title: entry.title.clone(),
    };
    let node = NodeId(push(replica, op)?);
    set(replica, node, NAME, Some(entry.name.clone().into_bytes()))?;
    set(
        replica,
        node,
        COUNT,
        entry.count.and_then(|n| bytes(n as u64)),
    )?;
    set(replica, node, CHANGED, bytes(entry.changed))?;
    set(replica, node, OPENED, entry.opened.and_then(bytes))?;
    Ok(node)
}

/// 変更を順に当てる。節は、当てる時点の記録から探す。
fn apply(replica: &mut Replica, device: DeviceId, changes: &[Change]) -> Result<(), WriteError> {
    for change in changes {
        let items = items(replica.view());
        match change {
            Change::Add(entry) => {
                if !items.contains_key(&entry.name) {
                    create(replica, device, entry)?;
                }
            }
            Change::Mirror(entry) => match items.get(&entry.name) {
                None => {
                    create(replica, device, entry)?;
                }
                Some(item) => {
                    let node = item.nodes[0];
                    if item.entry.title != entry.title {
                        let title = entry.title.clone();
                        push(replica, Op::Title { node, title })?;
                    }
                    set(
                        replica,
                        node,
                        COUNT,
                        entry.count.and_then(|n| bytes(n as u64)),
                    )?;
                    set(replica, node, CHANGED, bytes(entry.changed))?;
                }
            },
            Change::Opened(name, at) => {
                if let Some(item) = items.get(name) {
                    set(replica, item.nodes[0], OPENED, bytes(*at))?;
                }
            }
            Change::Trash(name) => {
                if let Some(item) = items.get(name).filter(|item| item.trashed.is_none()) {
                    push(
                        replica,
                        Op::Trash {
                            node: item.nodes[0],
                        },
                    )?;
                }
            }
            Change::Restore(name) => {
                if let Some(item) = items.get(name).filter(|item| item.trashed.is_some()) {
                    let op = Op::Restore {
                        node: item.nodes[0],
                        place: None,
                    };
                    push(replica, op)?;
                }
            }
            Change::Forget(name) => {
                for node in items.get(name).map_or(&[][..], |item| &item.nodes) {
                    let op = replica.view().purge(*node);
                    push(replica, op)?;
                }
            }
        }
    }
    Ok(())
}

// --- 本棚 ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reconcile {
    /// 本棚の記録とフォルダの名前がそろうのを待っている
    Pending,
    Done,
}

struct Erasing {
    name: String,
    /// フォルダを消すよう頼んだ
    sent: bool,
}

/// 作品の一覧。窓口から届いた出来事を [`Machine::handle`]（本棚の記録）と [`Self::handle_works`]
/// （作品のフォルダ）に渡し、[`Machine::wake_at`] の時刻に [`Machine::tick`] を呼ぶ。
pub struct Shelf<S, W> {
    record: Work<S>,
    works: W,
    device: DeviceId,
    queue: Vec<Change>,
    /// 書く用事ができたので、書く権利が要る。頼むか、書き終えると偽に戻る
    wanted: bool,
    /// 端末にある作品のフォルダの名前。聞くまでは `None`
    names: Option<BTreeSet<String>>,
    reconcile: Reconcile,
    /// 読むだけで開いて、題名と字数を待っている作品
    looking: HashSet<String>,
    erasing: Vec<Erasing>,
    /// 別のタブに書く権利を頼まれたが、頼んだ削除の答えを待っているので、まだ渡していない
    asked: bool,
    outcomes: Vec<(String, Erase)>,
    /// 作品ごとに、本棚に写した時刻
    mirrored: HashMap<String, Duration>,
    rebuilds: u8,
}

impl<S: Storage, W: Works> Shelf<S, W> {
    /// `storage` は開き始めていて、結果が [`Event::Opened`] か [`Event::Stopped`] で届く。
    /// 作品のフォルダの名前も、すぐに聞き始める。
    pub fn new(storage: S, mut works: W, device: DeviceId, now: Duration) -> Self {
        works.list();
        Self {
            record: Work::new(storage, device, now),
            works,
            device,
            queue: Vec::new(),
            wanted: false,
            names: None,
            reconcile: Reconcile::Pending,
            looking: HashSet::new(),
            erasing: Vec::new(),
            asked: false,
            outcomes: Vec::new(),
            mirrored: HashMap::new(),
            rebuilds: 0,
        }
    }

    pub fn works_mut(&mut self) -> &mut W {
        &mut self.works
    }

    // --- 見る ---

    /// 本棚の記録を読めたか。読めるまで、一覧は空。
    pub fn is_loaded(&self) -> bool {
        self.record.view().is_some()
    }

    pub fn access(&self) -> Access {
        self.record.access()
    }

    /// 利用者に知らせること。書く権利が移らなかったことは、知らせない。
    pub fn problem(&self) -> Option<&Problem> {
        self.record
            .problem()
            .filter(|problem| !matches!(problem, Problem::TakeOver(_)))
    }

    /// 書いたものが、すべて端末に残っているか。
    pub fn is_saved(&self) -> bool {
        self.queue.is_empty() && self.record.is_saved()
    }

    fn items(&self) -> BTreeMap<String, Item> {
        let mut items = self.record.view().map(items).unwrap_or_default();
        for change in &self.queue {
            overlay(&mut items, change);
        }
        items
    }

    fn row(&self, item: &Item) -> Row {
        let missing = self.names.as_ref();
        Row {
            name: item.entry.name.clone(),
            title: item.entry.title.clone(),
            count: item.entry.count,
            changed: item.entry.changed,
            opened: item.entry.opened,
            missing: missing.is_some_and(|names| !names.contains(&item.entry.name)),
        }
    }

    /// ゴミ箱に無い作品を、最後に書いた時刻の新しい順に。
    pub fn rows(&self) -> Vec<Row> {
        let items = self.items();
        let shown = items.values().filter(|item| item.trashed.is_none());
        let mut rows: Vec<Row> = shown.map(|item| self.row(item)).collect();
        rows.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.name.cmp(&b.name)));
        rows
    }

    /// ゴミ箱の作品を、入れた順の新しいものから。
    pub fn trash_rows(&self) -> Vec<Row> {
        let items = self.items();
        let mut shown: Vec<_> = items
            .values()
            .filter_map(|i| Some((i.trashed?, i)))
            .collect();
        shown.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.entry.name.cmp(&b.1.entry.name))
        });
        shown.into_iter().map(|(_, item)| self.row(item)).collect()
    }

    /// [`Self::erase`] の結果を受け取る。
    pub fn take_outcomes(&mut self) -> Vec<(String, Erase)> {
        std::mem::take(&mut self.outcomes)
    }

    // --- 操作 ---

    /// 新しい作品の名前を決める。本棚には足さない。作品を開いて、最初の保存が済んでから
    /// [`Self::mirror`] で足す。
    pub fn create(&mut self) -> String {
        loop {
            let name = self.works.new_name();
            let known = self.items().contains_key(&name);
            if is_name(&name) && !known && !self.names.as_ref().is_some_and(|n| n.contains(&name)) {
                return name;
            }
        }
    }

    /// 開いている作品の題名・字数・時刻を、本棚に写す。写した（またはもう写してある）なら真。
    ///
    /// この作品を書けて、書いたものが全部端末に残っているときだけ写す。呼ぶのは、作品の保存が済んだとき
    /// と、本棚に戻るときと、題名を変えたとき。題名が違うか、本棚に無ければすぐ写す。書き続けている間は、
    /// 前に写してから [`MIRROR_EVERY`] 以上たっていれば写す。`wrote` は、利用者がこの作品を書き換えたか。
    /// `force` で、時間が足りなくても写す。`at` は、1970年からのマイクロ秒。
    pub fn mirror<T: Storage>(
        &mut self,
        name: &str,
        work: &Work<T>,
        wrote: bool,
        force: bool,
        now: Duration,
        at: u64,
    ) -> bool {
        let writing = work.access() == Access::Writing && work.is_saved();
        let (true, true, Some(state)) = (is_name(name), writing, work.view()) else {
            return false;
        };
        if self.record.access() == Access::Stopped {
            return false;
        }
        let known = self.items().remove(name).map(|item| item.entry);
        let since = self.mirrored.get(name).map(|at| now.saturating_sub(*at));
        let time = wrote && (force || since.is_none_or(|since| since >= MIRROR_EVERY));
        let due = known
            .as_ref()
            .is_none_or(|known| known.title != state.work.title || time);
        if !due {
            return true;
        }
        let entry = Entry {
            name: name.to_owned(),
            title: state.work.title.clone(),
            count: Some(summarize(state).count),
            changed: match &known {
                Some(known) if !wrote => known.changed,
                _ => at,
            },
            opened: Some(at),
        };
        self.mirrored.insert(name.to_owned(), now);
        if let Some(names) = &mut self.names {
            names.insert(name.to_owned());
        }
        self.queue.push(Change::Mirror(entry));
        self.wanted = true;
        self.step(now);
        true
    }

    /// 作品を開いた時刻を残す。本棚に無い作品には残さない。
    pub fn opened(&mut self, name: &str, at: u64, now: Duration) {
        if is_name(name) {
            self.queue.push(Change::Opened(name.to_owned(), at));
            self.wanted = true;
            self.step(now);
        }
    }

    /// ゴミ箱に入れる。本棚の節だけを変え、作品のファイルには触らない。
    pub fn trash(&mut self, name: &str, now: Duration) -> Result<(), ShelfError> {
        self.check(name, Some(false))?;
        self.queue.push(Change::Trash(name.to_owned()));
        self.wanted = true;
        self.step(now);
        Ok(())
    }

    /// ゴミ箱から戻す。完全に消すよう頼み終えていれば、戻せない。まだ頼んでいなければ戻せて、
    /// 消すほうは [`Erase::NotTrashed`] になる。
    pub fn restore(&mut self, name: &str, now: Duration) -> Result<(), ShelfError> {
        self.check(name, Some(true))?;
        if self.erasing.iter().any(|e| e.name == name && e.sent) {
            return Err(ShelfError::Erasing);
        }
        self.queue.push(Change::Restore(name.to_owned()));
        self.wanted = true;
        self.step(now);
        Ok(())
    }

    /// ゴミ箱にある作品を、完全に消す。結果は [`Self::take_outcomes`] で受け取る。
    ///
    /// 本棚に書く権利を取り、ゴミ箱にまだあると確かめ、ゴミ箱に入れたことが端末に残ってから、
    /// 作品の鍵を取ってフォルダを消し、そのあとで本棚の節を消す。鍵を取れなければ、何も消さない。
    /// 保存に失敗するか答えが無ければ、何も消さずに [`Erase::Failed`] を返す。
    pub fn erase(&mut self, name: &str, now: Duration) -> Result<(), ShelfError> {
        self.check(name, Some(true))?;
        if !self.erasing.iter().any(|erasing| erasing.name == name) {
            self.erasing.push(Erasing {
                name: name.to_owned(),
                sent: false,
            });
        }
        self.wanted = true;
        self.step(now);
        Ok(())
    }

    /// `trashed` が `Some` なら、ゴミ箱にあるかどうかも確かめる。本棚をまだ読めていなければ通す。
    fn check(&self, name: &str, trashed: Option<bool>) -> Result<(), ShelfError> {
        if !is_name(name) {
            return Err(ShelfError::Name);
        }
        if !self.is_loaded() {
            return Ok(());
        }
        let items = self.items();
        let item = items.get(name).ok_or(ShelfError::Missing)?;
        match (trashed, item.trashed.is_some()) {
            (Some(true), false) => Err(ShelfError::NotTrashed),
            (Some(false), true) => Err(ShelfError::Trashed),
            _ => Ok(()),
        }
    }

    /// 作品のフォルダの名前を聞き直し、本棚に無いものを足す。
    pub fn reconcile(&mut self, now: Duration) {
        self.names = None;
        self.reconcile = Reconcile::Pending;
        self.works.list();
        self.step(now);
    }

    // --- 壊れた本棚 ---

    /// 本棚の記録が壊れて開けないか。真なら、壊れたものを別の名前で残して空にし、
    /// 新しい窓口で [`Self::restart`] を呼ぶ。直らないときに回り続けないよう、数回で偽になる。
    pub fn damaged(&self) -> bool {
        let problem = self.record.problem();
        let damaged = matches!(
            problem,
            Some(Problem::Stopped(StorageError::Data(error))) if *error != sync::Error::Format
        );
        damaged && self.rebuilds < REBUILDS
    }

    /// 新しい窓口で開き直す。ためた変更は残し、フォルダの名前と照らし合わせ直す。
    pub fn restart(&mut self, storage: S, now: Duration) {
        self.record = Work::new(storage, self.device, now);
        self.rebuilds += 1;
        self.wanted = !self.queue.is_empty() || !self.erasing.is_empty();
        self.asked = false;
        self.looking.clear();
        self.mirrored.clear();
        for erasing in &mut self.erasing {
            erasing.sent = false;
        }
        self.reconcile(now);
    }

    // --- 作品のフォルダから届いたもの ---

    pub fn handle_works(&mut self, event: WorksEvent, now: Duration) {
        match event {
            WorksEvent::Listed(Ok(names)) => {
                self.names = Some(names.into_iter().filter(|name| is_name(name)).collect());
            }
            WorksEvent::Listed(Err(_)) => {}
            WorksEvent::Looked { name, look } => {
                if self.looking.remove(&name)
                    && let Ok(Look::Found {
                        title,
                        count,
                        changed,
                    }) = look
                {
                    let entry = Entry {
                        name,
                        title,
                        count,
                        changed,
                        opened: None,
                    };
                    self.queue.push(Change::Add(entry));
                    self.wanted = true;
                }
            }
            WorksEvent::Erased { name, result } => {
                let at = self.erasing.iter().position(|e| e.name == name && e.sent);
                if let Some(at) = at {
                    self.erasing.remove(at);
                    let outcome = match result {
                        Ok(()) => {
                            // フォルダが無くなったあとで、節を消す。ここで落ちても、もう1度消せる
                            self.queue.push(Change::Forget(name.clone()));
                            self.wanted = true;
                            if let Some(names) = &mut self.names {
                                names.remove(&name);
                            }
                            Erase::Done
                        }
                        Err(EraseError::Busy) => Erase::Busy,
                        Err(EraseError::Failed(error)) => Erase::Failed(error),
                    };
                    self.outcomes.push((name, outcome));
                }
            }
        }
        self.step(now);
    }

    // --- 進める ---

    fn step(&mut self, now: Duration) {
        self.start_reconcile();
        if self.record.access() == Access::Writing {
            self.wanted = false;
            if !self.queue.is_empty() {
                self.flush(now);
            }
            self.send_erases();
            self.pass_on(now);
        }
        // 移らなかったあとは、次に用事ができるまで頼み直さない
        if self.record.access() == Access::ReadOnly && self.wanted {
            self.wanted = false;
            self.record.take_over(now);
        }
        self.give_up();
    }

    /// 頼んだ削除の答えが全部届いていれば、待たせていた頼みに応えて、書く権利を渡す。
    /// 節を消す変更は、`flush` が先に保存を始めているので、保存し終えてから渡す。
    /// まだ頼んでいない削除が残っていれば、権利を取り直して続ける。
    fn pass_on(&mut self, now: Duration) {
        if !self.asked || self.erasing.iter().any(|erasing| erasing.sent) {
            return;
        }
        self.asked = false;
        self.record.handle(Event::Asked, now);
        self.wanted = !self.queue.is_empty() || !self.erasing.is_empty();
    }

    /// 本棚の記録とフォルダの名前がそろったら、本棚に無い作品を読みに行く。
    fn start_reconcile(&mut self) {
        let ready = self.reconcile == Reconcile::Pending && self.record.view().is_some();
        let Some(names) = self.names.as_ref().filter(|_| ready) else {
            return;
        };
        if self.record.access() == Access::Stopped {
            return;
        }
        let known = self.items();
        let unknown: Vec<String> = names
            .iter()
            .filter(|name| !known.contains_key(*name))
            .cloned()
            .collect();
        self.reconcile = Reconcile::Done;
        for name in unknown {
            self.works.look(&name);
            self.looking.insert(name);
        }
    }

    /// ためた変更を当てて、すぐ保存する。
    fn flush(&mut self, now: Duration) {
        let queue = std::mem::take(&mut self.queue);
        let device = self.device;
        let applied = self
            .record
            .write_with(now, |replica| apply(replica, device, &queue));
        // 当てきれなかった変更は、本棚が写しなので、次に写すときに直る
        let _ = applied;
        self.record.save_now(now);
    }

    /// ゴミ箱にある作品のフォルダを、消すよう頼む。ゴミ箱に入れたことが端末に残るまでは頼まない。
    /// そのときは、保存し終えた知らせか、失敗の知らせが届くまで待つ。ゴミ箱に無ければ、待たずに返す。
    fn send_erases(&mut self) {
        // 権利を渡すまで、新しく始めない。渡したあと、取り直してから始める
        if self.asked {
            return;
        }
        let items = self.record.view().map(items).unwrap_or_default();
        let saved = self.is_saved();
        for mut erasing in std::mem::take(&mut self.erasing) {
            let trashed = items
                .get(&erasing.name)
                .is_some_and(|item| item.trashed.is_some());
            if erasing.sent {
                self.erasing.push(erasing);
            } else if !trashed {
                self.outcomes.push((erasing.name, Erase::NotTrashed));
            } else {
                if saved {
                    erasing.sent = true;
                    self.works.erase(&erasing.name);
                }
                self.erasing.push(erasing);
            }
        }
    }

    /// まだ頼んでいない削除を、`error` で終える。ゴミ箱に入れた変更は残り、保存はやり直される。
    fn fail_unsent(&mut self, error: &StorageError) {
        let (sent, unsent): (Vec<_>, Vec<_>) = std::mem::take(&mut self.erasing)
            .into_iter()
            .partition(|erasing| erasing.sent);
        self.erasing = sent;
        let failed = unsent
            .into_iter()
            .map(|e| (e.name, Erase::Failed(error.clone())));
        self.outcomes.extend(failed);
    }

    /// 本棚に書く権利を取れなければ、まだ消し始めていない作品は消さずに知らせる。
    fn give_up(&mut self) {
        let error = match (self.record.access(), self.wanted) {
            (Access::ReadOnly, false) => match self.record.problem() {
                Some(Problem::TakeOver(error)) => error.clone(),
                _ => StorageError::NoAnswer,
            },
            (Access::Stopped, _) => match self.record.problem() {
                Some(Problem::Stopped(error)) => error.clone(),
                _ => StorageError::NoAnswer,
            },
            // 開く頼みか、保存の答えが来ない。待たせ続けない
            (Access::Opening | Access::Writing | Access::HandingOver, _)
                if self.record.problem() == Some(&Problem::NoAnswer) =>
            {
                StorageError::NoAnswer
            }
            _ => return,
        };
        self.fail_unsent(&error);
    }
}

impl<S: Storage, W: Works> Machine for Shelf<S, W> {
    fn handle(&mut self, event: Event, now: Duration) {
        let erasing = self.erasing.iter().any(|erasing| erasing.sent);
        let writing = self.record.access() == Access::Writing;
        if matches!(event, Event::Asked) && erasing && writing {
            // 消し終えるまで渡さない。渡すと、別のタブが戻した作品のフォルダが消える
            self.asked = true;
        } else {
            let asked = matches!(event, Event::Asked) && writing;
            let failed = match &event {
                Event::SaveFailed(error) => Some(error.clone()),
                _ => None,
            };
            self.record.handle(event, now);
            if asked {
                // まだ頼んでいない削除は待たせず、渡したあとで取り直して続ける
                self.wanted = !self.queue.is_empty() || !self.erasing.is_empty();
            }
            // 保存に失敗したら、フォルダを消さずに知らせる。もう1度頼めば、保存をやり直したあとで消せる
            let failed = failed.filter(|_| matches!(self.record.problem(), Some(Problem::Save(_))));
            if let Some(error) = failed {
                self.fail_unsent(&error);
            }
        }
        self.step(now);
    }

    fn tick(&mut self, now: Duration) {
        self.record.tick(now);
        self.step(now);
    }

    fn wake_at(&self) -> Option<Duration> {
        self.record.wake_at()
    }

    fn save_now(&mut self, now: Duration) {
        self.record.save_now(now);
    }

    fn shown(&self) -> (Access, Option<Problem>) {
        (self.access(), self.problem().cloned())
    }

    fn wants_restart(&self) -> bool {
        self.damaged()
    }
}
