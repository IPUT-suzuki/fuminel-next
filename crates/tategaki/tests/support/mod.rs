//! 本文の持ち主（`sync` の `Replica`）とエディタを組にしたもの。画面の代わりに動かす。

// 試験のファイルごとに、使うものが違う
#![allow(dead_code)]

use std::{
    collections::VecDeque,
    ops::{Deref, DerefMut, Range},
};

use model::{Content, Home, Kind, NodeId, Op, OpId, Order, Part, Place};
use sync::{Replica, ToDevice, ToServer, append_paragraph};
use tategaki::{Edit, Editor, Metrics, Pos, Typesetter, parse};

pub const FONT: &[u8] =
    include_bytes!("../../../../assets/fonts/noto-serif-jp/NotoSerifJP-Regular.otf");
pub const METRICS: Metrics = Metrics {
    font_size: 20.,
    line_pitch: 34.,
    line_extent: 200.,
    vertical: true,
};

pub const HOME: Home = Home {
    node: NodeId(OpId {
        device: 1,
        seq: 1,
        index: 0,
    }),
    part: Part::Body,
};

pub struct Page {
    pub replica: Replica,
    pub editor: Editor,
    inbox: VecDeque<ToDevice>,
}

impl Deref for Page {
    type Target = Editor;

    fn deref(&self) -> &Editor {
        &self.editor
    }
}

impl DerefMut for Page {
    fn deref_mut(&mut self) -> &mut Editor {
        &mut self.editor
    }
}

/// 記法で書いた文章を開く。
pub fn page(source: &str) -> Page {
    open(&parse(source), METRICS)
}

pub fn open(contents: &[Content], metrics: Metrics) -> Page {
    open_windowed(contents, metrics, None)
}

/// 1回に組む字数を決めて開く。短い段落でも、切れに分けて組ませるために使う。
pub fn open_windowed(contents: &[Content], metrics: Metrics, window: Option<usize>) -> Page {
    let mut replica = Replica::new(1, 0);
    let create = Op::CreateNode {
        kind: Kind::Scene,
        place: Place {
            parent: None,
            order: Order::between(None, None, 1),
        },
        title: String::new(),
    };
    assert_eq!(NodeId(replica.push(create).unwrap()), HOME.node);
    for content in contents {
        append_paragraph(&mut replica, HOME, content.clone()).unwrap();
    }
    Page::new(replica, metrics, window)
}

impl Page {
    fn new(replica: Replica, metrics: Metrics, window: Option<usize>) -> Self {
        let mut typesetter = Typesetter::new(FONT.to_vec(), metrics).unwrap();
        if let Some(window) = window {
            typesetter.set_window(window);
        }
        let editor = Editor::new(replica.view().body(HOME), typesetter);
        Self {
            replica,
            editor,
            inbox: VecDeque::new(),
        }
    }

    pub fn at(&self, index: usize, byte: usize) -> Pos {
        self.document().at(index, byte)
    }

    /// カーソルの段落の番号とバイト位置。
    pub fn place(&self) -> (usize, usize) {
        self.document().locate(self.head())
    }

    pub fn put_caret(&mut self, index: usize, byte: usize) {
        let at = self.at(index, byte);
        self.select(at..at);
    }

    /// 画面に出している文字。
    pub fn text(&self) -> String {
        let document = self.document();
        document.text_in(document.start()..document.end())
    }

    /// 本文に入っている文字。
    pub fn body(&self) -> String {
        let body = self.replica.view().body(HOME).iter();
        let lines = body.filter_map(|p| Some(&*p.main.as_ref()?.content.text));
        lines.collect::<Vec<_>>().join("\n")
    }

    /// エディタの返した書き換えを記録にする。
    pub fn record(&mut self, edit: Option<Edit>) {
        let mut next = edit;
        while let Some(edit) = next {
            let end = sync::edit(&mut self.replica, HOME, &edit).unwrap();
            let body = self.replica.view().body(HOME);
            next = self.editor.done(&edit, end, body);
        }
        self.check();
    }

    pub fn write(&mut self, text: &str) {
        let edit = self.insert(None, text);
        self.record(edit);
    }

    /// 変換中の文字を置く。前の変換を確定したら `true` を返す。
    pub fn compose(
        &mut self,
        range: Option<Range<Pos>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) -> bool {
        let edit = self.editor.compose(range, text, selected);
        let confirmed = edit.is_some();
        self.record(edit);
        confirmed
    }

    pub fn erase(&mut self, forward: bool) {
        let edit = self.delete(forward).unwrap();
        self.record(edit);
    }

    /// 選んだ文字に傍点を付けるか、外す。変わる所があれば `true` を返す。
    pub fn dot(&mut self, on: bool) -> bool {
        let edit = self.emphasize(on).unwrap();
        self.restyled(edit)
    }

    /// 選んだ文字にルビを付けるか、外す。変わる所があれば `true` を返す。
    pub fn read_as(&mut self, reading: &str) -> bool {
        let edit = self.ruby(reading).unwrap();
        self.restyled(edit)
    }

    /// 飾りの書き換えを記録にする。文字も選択も変わらない。
    fn restyled(&mut self, edit: Option<Edit>) -> bool {
        let found = edit.is_some();
        let (text, selection, head) = (self.text(), self.selection(), self.head());
        self.record(edit);
        assert_eq!(self.text(), text);
        assert_eq!((self.selection(), self.head()), (selection, head));
        found
    }

    pub fn undo_once(&mut self) -> bool {
        let edit = self.undo();
        let found = edit.is_some();
        self.record(edit);
        found
    }

    pub fn redo_once(&mut self) -> bool {
        let edit = self.redo();
        let found = edit.is_some();
        self.record(edit);
        found
    }

    /// 画面用の本文と、記録を当てた本文が同じか。変換の途中は、確かめる相手が無い。
    pub fn check(&self) {
        if self.marked().is_some() {
            return;
        }
        let paragraphs = self.document().paragraphs();
        let body = self.replica.view().body(HOME);
        let mut shown = body.iter().filter_map(|p| Some((p.id, p.main.as_ref()?)));
        let mut count = 0;
        for paragraph in paragraphs {
            let Some((id, main)) = shown.next() else {
                break;
            };
            assert_eq!(paragraph.id(), id);
            assert_eq!(paragraph.content(), &main.content);
            assert!(main.content.is_valid());
            count += 1;
        }
        assert!(shown.next().is_none(), "画面に出していない段落がある");
        let placeholder = paragraphs.len() == 1 && paragraphs[0].text().is_empty();
        assert!(count == paragraphs.len() || count == 0 && placeholder);
    }
}

/// つながった2台と、番号を付けて配るだけのサーバー。
pub struct Pair {
    pub pages: [Page; 2],
    number: u64,
}

impl Pair {
    pub fn new(source: &str) -> Self {
        Self::windowed(source, None)
    }

    pub fn windowed(source: &str, window: Option<usize>) -> Self {
        let first = open_windowed(&parse(source), METRICS, window);
        let second = Page::new(Replica::new(2, 0), METRICS, window);
        let mut pair = Self {
            pages: [first, second],
            number: 0,
        };
        for page in &mut pair.pages {
            page.inbox.push_back(ToDevice::Welcome {
                snapshot: None,
                latest: None,
                floor: 0,
                records: Vec::new(),
                confirmed: 0,
                stamped: 0,
            });
        }
        pair.settle();
        pair
    }

    /// `index` 台目の書いた分をサーバーに送る。
    pub fn send(&mut self, index: usize) {
        let page = &mut self.pages[index];
        page.replica.seal();
        if page.replica.to_save().is_some() {
            page.replica.saved();
        }
        for message in page.replica.outgoing() {
            let ToServer::Send(sealed) = message else {
                panic!("記録のほかは送らない");
            };
            self.number += 1;
            let number = self.number;
            self.pages[index].inbox.push_back(ToDevice::Accepted {
                number,
                device: sealed.device,
                seq: sealed.seq,
            });
            let other = &mut self.pages[1 - index];
            other.inbox.push_back(ToDevice::Record(number, sealed));
            for page in &mut self.pages {
                page.inbox.push_back(ToDevice::Confirmed(number));
            }
        }
    }

    /// `index` 台目に届いているものを1つ取り込む。
    pub fn receive(&mut self, index: usize) -> bool {
        let page = &mut self.pages[index];
        let Some(message) = page.inbox.pop_front() else {
            return false;
        };
        page.replica.receive(message).unwrap();
        page.editor.refresh(page.replica.view().body(HOME));
        page.check();
        true
    }

    pub fn settle(&mut self) {
        for _ in 0..2 {
            for index in 0..2 {
                while self.receive(index) {}
                self.send(index);
            }
        }
        for index in 0..2 {
            while self.receive(index) {}
        }
        let view = |page: &Page| page.replica.view().clone();
        assert_eq!(view(&self.pages[0]), view(&self.pages[1]));
    }
}

pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = self.0.wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % limit
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}
