//! 画面の「範囲を置き換える」を、変更の記録にする。

use std::ops::Range;

pub use model::Pos;
use model::{
    Change, Content, Edit, Home, Mark, Op, OpId, Order, ParaId, State, Version, difference,
};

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
    let rewrites = text_in(author, home, start, end)? != edit.text;
    if rewrites {
        end = replace(author, home, start, end, &edit.text)?;
    }
    let paras = span(author, home, start.para, end.para)?;
    for (line, para) in paras.iter().copied().enumerate() {
        let (from, size) = main(author, para)?;
        let first = if line == 0 { start.byte } else { 0 };
        let last = if para == end.para { end.byte } else { size };
        let wanted = marks.iter().filter(|(at, _)| *at == line);
        let paragraph = author.view().paragraph(para);
        let shown = paragraph.and_then(|p| p.main.as_ref());
        let before = &shown.ok_or(Error::Malformed)?.content;
        let wanted = wanted.map(|(_, mark)| mark);
        let after = if rewrites {
            rewritten(before, first..last, wanted)
        } else {
            restyled(before, first..last, wanted)
        };
        let changes = changes(before, &after);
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

/// 1つの段落を、`content` の文字と飾りに書き換える。書いたあとの版を返す。
///
/// 文字は [`model::difference`] の違う所だけを書き、飾りは足りないものを足し、余るものを外す。
/// 目印は外さず、`content` の目印は見ない。`seen` が今の版と違えば、何も書かずに [`Error::Stale`] を返す。
pub fn rewrite(
    author: &mut impl Author,
    para: ParaId,
    seen: Version,
    content: &Content,
) -> Result<Version, Error> {
    let now = shown(author, para, seen)?;
    let hunk = difference(&now.text, &content.text);
    let hunks: Vec<_> = hunk.into_iter().collect();
    rewrite_by(author, para, seen, &hunks, content)
}

/// [`rewrite`] の、文字を書く場所を指定するもの。`hunks` は今の文字の、重ならない範囲と入れる文字。
///
/// 範囲の間の文字にかかる目印を、まとめて消さないために使う。書いたあとの文字が `content` と違えば、
/// 何も書かずに [`Error::Malformed`] を返す。
pub fn rewrite_by(
    author: &mut impl Author,
    para: ParaId,
    seen: Version,
    hunks: &[(Range<usize>, &str)],
    content: &Content,
) -> Result<Version, Error> {
    let mut now = shown(author, para, seen)?;
    let mut changes = Vec::new();
    let mut ordered: Vec<_> = hunks.iter().collect();
    ordered.sort_by_key(|(range, _)| range.start);
    if ordered.windows(2).any(|w| w[0].0.end > w[1].0.start) {
        return Err(Error::Malformed);
    }
    for (range, insert) in ordered.into_iter().rev() {
        let change = Change::Splice {
            at: range.start,
            delete: range.len(),
            insert: (*insert).to_owned(),
        };
        if !now.change(&change) {
            return Err(Error::Malformed);
        }
        changes.push(change);
    }
    if now.text != content.text {
        return Err(Error::Malformed);
    }
    let wanted = content.without_anchors();
    changes.extend(self::changes(&now, &wanted));
    if changes.is_empty() {
        return Ok(seen);
    }
    author.push(Op::Edit {
        para,
        from: seen,
        changes,
    })?;
    Ok(main(author, para)?.0)
}

/// 本文に出している中身。段落が無い、本文に出していない、ロックされている、版が違うときはエラー。
fn shown(author: &impl Author, para: ParaId, seen: Version) -> Result<Content, Error> {
    let view = author.view();
    let home = view.home(para).ok_or(Error::Malformed)?;
    if view.is_locked(home) {
        return Err(Error::Locked);
    }
    let main = view.paragraph(para).and_then(|p| p.main.as_ref());
    let main = main.ok_or(Error::Malformed)?;
    if main.version != seen {
        return Err(Error::Stale);
    }
    Ok((*main.content).clone())
}

/// 範囲にかかる飾りを `wanted` にしたもの。文字に合わない飾りは付けない。
fn restyled<'a>(
    before: &Content,
    range: Range<usize>,
    wanted: impl Iterator<Item = &'a Mark>,
) -> Content {
    let mut after = before.clone();
    let _ = after.change(&Change::Unmark(range));
    for mark in wanted {
        let _ = after.change(&Change::Mark(mark.clone()));
    }
    after
}

/// 範囲の文字を入れたあとに、`wanted` の飾りを足したもの。今ある飾りを縮めるか外すものは付けない。
///
/// 範囲の外の文字の飾りは減らさない。入れた文字の傍点は、`wanted` のとおりにする。
fn rewritten<'a>(
    before: &Content,
    range: Range<usize>,
    wanted: impl Iterator<Item = &'a Mark>,
) -> Content {
    let mut after = before.clone();
    let _ = after.emphasize(range, false);
    for mark in wanted {
        let mut next = after.clone();
        let fits = next.change(&Change::Mark(mark.clone()));
        let covers = |old: &Mark| {
            let inside = mark.range.start <= old.range.start && old.range.end <= mark.range.end;
            old.kind == mark.kind && inside
        };
        let mut lost = after.marks.iter().filter(|old| !next.marks.contains(old));
        // 目印は、重なっていてもつながるだけで、減らない
        if fits && (mark.kind.is_anchor() || lost.all(covers)) {
            after = next;
        }
    }
    after
}

/// 文字の同じ2つの中身の、飾りの違いを埋める変更。目印は外せない。
fn changes(before: &Content, after: &Content) -> Vec<Change> {
    let mut now = before.clone();
    let mut changes = Vec::new();
    let missing = |now: &Content| -> Vec<Change> {
        let missing = after.marks.iter().filter(|mark| !now.marks.contains(mark));
        missing.cloned().map(Change::Mark).collect()
    };
    let mut apply = |now: &mut Content, new: Vec<Change>| {
        for change in new {
            if now.change(&change) {
                changes.push(change);
            }
        }
    };
    let new = missing(&now);
    apply(&mut now, new);
    let extra = now.marks.iter().filter(|mark| !after.marks.contains(mark));
    let extra = extra.filter(|mark| !mark.kind.is_anchor());
    let extra = extra
        .map(|mark| Change::Unmark(mark.range.clone()))
        .collect();
    apply(&mut now, extra);
    // 外したときに、重なっていたほかの飾りも外れている
    let new = missing(&now);
    apply(&mut now, new);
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
    let mut orders = room(author, home, index, rest.len())?.into_iter();
    let between: Vec<_> = orders.by_ref().take(middle.len()).collect();
    let split = Op::Split {
        para: at.para,
        from: main(author, at.para)?.0,
        at: at.byte,
        order: orders.next().ok_or(Error::Malformed)?,
    };
    at.para = ParaId(author.push(split)?);
    for (line, order) in middle.iter().zip(between) {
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

/// 本文の `index` 番目の段落のすぐ後ろに入る鍵を、`count` 個作る。
///
/// 後ろに同じ鍵の段落が続いていると、間に入る鍵が無いので、その段落の鍵を付け直す。
fn room(
    author: &mut impl Author,
    home: Home,
    index: usize,
    count: usize,
) -> Result<Vec<Order>, Error> {
    let body = &author.view().body(home)[index..];
    let first = &body[0].order;
    let same = body[1..].iter().take_while(|p| p.order == *first);
    let same: Vec<_> = same.map(|p| p.id).collect();
    let next = body.get(1 + same.len()).map(|p| p.order.clone());
    let mut orders = vec![first.clone()];
    for _ in 0..count + same.len() {
        orders.push(order(author, home, orders.last(), next.as_ref()));
    }
    for (para, order) in same.into_iter().zip(orders.split_off(1 + count)) {
        author.push(Op::MovePara { para, home, order })?;
    }
    Ok(orders.split_off(1))
}

/// `before` と `after` の間の、消えた段落も使っていない鍵。
///
/// 同じ所で段落を消して作ると、同じ鍵になる。消えた段落は、ほかの端末が直していると戻ってくる。
fn order(author: &impl Author, home: Home, before: Option<&Order>, after: Option<&Order>) -> Order {
    let dead = &author.view().dead;
    let mut order = Order::between(before, after, author.device());
    while dead.values().any(|d| d.home == home && d.order == order) {
        order = Order::between(Some(&order), after, author.device());
    }
    order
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
    let order = order(author, home, last.as_ref(), None);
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
