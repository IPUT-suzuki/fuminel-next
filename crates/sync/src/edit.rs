//! 画面の「範囲を置き換える」を、変更の記録にする。

use std::ops::Range;

pub use model::Pos;
use model::{Change, Content, Edit, Home, Mark, Op, OpId, Order, ParaId, State, Version};

use crate::{Error, Replica};

/// 変更を書き込む相手。
pub trait Author {
    fn device(&self) -> u16;
    fn view(&self) -> &State;
    fn push(&mut self, op: Op) -> Result<OpId, Error>;
}

impl Author for Replica {
    fn device(&self) -> u16 {
        Replica::device(self)
    }

    fn view(&self) -> &State {
        Replica::view(self)
    }

    fn push(&mut self, op: Op) -> Result<OpId, Error> {
        Replica::push(self, op)
    }
}

/// 本文のエディタが作った置き換えを書く。終わりの位置を返す。
///
/// 本文に段落が1つも無ければ、空の段落を足してから書く。そのとき `edit` の位置は見ない。
/// 置き換えられないときは、何も書かずにエラーを返す。
pub fn edit(author: &mut impl Author, home: Home, edit: &Edit) -> Result<Pos, Error> {
    let (mut start, mut end) = (edit.start, edit.end);
    let body = author.view().body(home);
    if body.iter().all(|p| p.main.is_none()) {
        if author.view().is_locked(home) {
            return Err(Error::Locked);
        }
        let para = append_paragraph(author, home, Content::default())?;
        start = Pos { para, byte: 0 };
        end = start;
    }
    let Some(marks) = &edit.marks else {
        return replace(author, home, start, end, &edit.text);
    };
    check(author.view(), home, start, end)?;
    if text_in(author, home, start, end)? != edit.text {
        end = replace(author, home, start, end, &edit.text)?;
    }
    let paras = span(author, home, start.para, end.para)?;
    for (line, para) in paras.iter().copied().enumerate() {
        let (from, size) = main(author, para)?;
        let first = if line == 0 { start.byte } else { 0 };
        let last = if para == end.para { end.byte } else { size };
        let wanted = marks.iter().filter(|(at, _)| *at == line);
        let changes = restyle(author, para, first..last, wanted.map(|(_, mark)| mark));
        if !changes.is_empty() {
            author.push(Op::Edit {
                para,
                from,
                changes,
            })?;
        }
    }
    Ok(end)
}

/// 範囲にかかる飾りを `wanted` にする変更。文字に合わない飾りは付けない。
fn restyle<'a>(
    author: &impl Author,
    para: ParaId,
    range: Range<usize>,
    wanted: impl Iterator<Item = &'a Mark>,
) -> Vec<Change> {
    let main = author.view().paragraph(para).and_then(|p| p.main.as_ref());
    let Some(before) = main.map(|main| &*main.content) else {
        return Vec::new();
    };
    let mut after = before.clone();
    let mut changes = vec![Change::Unmark(range)];
    changes.extend(wanted.cloned().map(Change::Mark));
    changes.retain(|change| {
        let old = after.clone();
        after.change(change) && after != old
    });
    if after == *before {
        return Vec::new();
    }
    changes
}

/// 本文の範囲に目印を付ける。目印の id を返す。場所は [`State::anchored`] で分かる。
pub fn anchor(author: &mut impl Author, home: Home, start: Pos, end: Pos) -> Result<OpId, Error> {
    let body = author.view().body(home);
    let found = |at: Pos| body.iter().position(|p| p.id == at.para);
    let (Some(first), Some(last)) = (found(start), found(end)) else {
        return Err(Error::Malformed);
    };
    let inside = body.get(first..=last).ok_or(Error::Malformed)?;
    let mut places = Vec::new();
    for paragraph in inside {
        let Some(main) = &paragraph.main else {
            continue;
        };
        let from = if paragraph.id == start.para {
            start.byte
        } else {
            0
        };
        let size = main.content.text.len();
        let to = if paragraph.id == end.para {
            end.byte
        } else {
            size
        };
        if from < to {
            places.push((paragraph.id, main.version, from..to));
        }
    }
    if places.is_empty() {
        return Err(Error::Malformed);
    }
    author.push(Op::Anchor { places })
}

/// 本文の範囲を置き換える。`text` の改行で段落を分ける。終わりの位置を返す。
///
/// 段落の分割・結合として書くので、後ろに続く長い文字を送り直さない。
/// 置き換えられないときは、何も書かずにエラーを返す。
pub fn replace(
    author: &mut impl Author,
    home: Home,
    start: Pos,
    end: Pos,
    text: &str,
) -> Result<Pos, Error> {
    check(author.view(), home, start, end)?;
    let mut lines = text.split('\n');
    let first = lines.next().unwrap_or_default();
    let rest: Vec<_> = lines.collect();

    if start.para == end.para {
        let delete = end.byte.checked_sub(start.byte).ok_or(Error::Malformed)?;
        splice(author, start.para, start.byte, delete, first)?;
    } else {
        let (_, size) = main(author, start.para)?;
        let delete = size.checked_sub(start.byte).ok_or(Error::Malformed)?;
        splice(author, start.para, start.byte, delete, first)?;
        let paras = span(author, home, start.para, end.para)?;
        for para in paras[1..paras.len() - 1].iter().copied() {
            let from = main(author, para)?.0;
            author.push(Op::Remove { para, from })?;
        }
        splice(author, end.para, 0, end.byte, "")?;
        let join = Op::Join {
            para: start.para,
            from: main(author, start.para)?.0,
            next: end.para,
            next_from: main(author, end.para)?.0,
        };
        author.push(join)?;
    }
    let mut at = Pos {
        para: start.para,
        byte: start.byte + first.len(),
    };
    let Some((last, middle)) = rest.split_last() else {
        return Ok(at);
    };

    let body = author.view().body(home);
    let index = body.iter().position(|p| p.id == at.para);
    let index = index.ok_or(Error::Malformed)?;
    let next = body.get(index + 1).map(|p| p.order.clone());
    let mut order = body[index].order.clone();
    let mut orders = Vec::with_capacity(rest.len());
    for _ in &rest {
        order = Order::between(Some(&order), next.as_ref(), author.device());
        orders.push(order.clone());
    }
    let split = Op::Split {
        para: at.para,
        from: main(author, at.para)?.0,
        at: at.byte,
        order,
    };
    at.para = ParaId(author.push(split)?);
    for (line, order) in middle.iter().zip(orders) {
        let content = Content::plain(*line);
        author.push(Op::Insert {
            home,
            order,
            content,
        })?;
    }
    splice(author, at.para, 0, 0, last)?;
    at.byte = last.len();
    Ok(at)
}

/// 範囲が、その節の本文に出している文字を、前から後ろへ指しているか。
fn check(view: &State, home: Home, start: Pos, end: Pos) -> Result<(), Error> {
    if view.is_locked(home) {
        return Err(Error::Locked);
    }
    let body = view.body(home);
    let index = |at: Pos| {
        let index = body.iter().position(|p| p.id == at.para)?;
        let main = body[index].main.as_ref()?;
        let inside = main.content.text.is_char_boundary(at.byte);
        inside.then_some(index)
    };
    match (index(start), index(end)) {
        (Some(a), Some(b)) if (a, start.byte) <= (b, end.byte) => Ok(()),
        _ => Err(Error::Malformed),
    }
}

/// 節の終わりに段落を足す。
pub fn append_paragraph(
    author: &mut impl Author,
    home: Home,
    content: Content,
) -> Result<ParaId, Error> {
    let last = author.view().body(home).last().map(|p| p.order.clone());
    let order = Order::between(last.as_ref(), None, author.device());
    let op = Op::Insert {
        home,
        order,
        content,
    };
    author.push(op).map(ParaId)
}

/// 本文に出している版と、その長さ。
fn main(author: &impl Author, para: ParaId) -> Result<(Version, usize), Error> {
    let paragraph = author.view().paragraph(para).ok_or(Error::Malformed)?;
    let main = paragraph.main.as_ref().ok_or(Error::Malformed)?;
    Ok((main.version, main.content.text.len()))
}

fn splice(
    author: &mut impl Author,
    para: ParaId,
    at: usize,
    delete: usize,
    insert: &str,
) -> Result<(), Error> {
    if delete == 0 && insert.is_empty() {
        return Ok(());
    }
    let from = main(author, para)?.0;
    let change = Change::Splice {
        at,
        delete,
        insert: insert.to_owned(),
    };
    author.push(Op::Edit {
        para,
        from,
        changes: vec![change],
    })?;
    Ok(())
}

/// `start` から `end` までの、本文に出している段落。両端を含む。
fn span(
    author: &impl Author,
    home: Home,
    start: ParaId,
    end: ParaId,
) -> Result<Vec<ParaId>, Error> {
    let body = author.view().body(home);
    let find = |para| body.iter().position(|p| p.id == para);
    let (Some(start), Some(end)) = (find(start), find(end)) else {
        return Err(Error::Malformed);
    };
    let inside = body.get(start..=end).ok_or(Error::Malformed)?;
    let shown = inside.iter().filter(|p| p.main.is_some());
    Ok(shown.map(|p| p.id).collect())
}

fn text_in(author: &impl Author, home: Home, start: Pos, end: Pos) -> Result<String, Error> {
    let mut text = String::new();
    for para in span(author, home, start.para, end.para)? {
        let paragraph = author.view().paragraph(para).ok_or(Error::Malformed)?;
        let main = paragraph.main.as_ref().ok_or(Error::Malformed)?;
        let size = main.content.text.len();
        let from = if para == start.para { start.byte } else { 0 };
        let to = if para == end.para { end.byte } else { size };
        if para != start.para {
            text.push('\n');
        }
        text.push_str(main.content.text.get(from..to).ok_or(Error::Malformed)?);
    }
    Ok(text)
}
