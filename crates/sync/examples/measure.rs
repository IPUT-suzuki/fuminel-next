//! 20万字・100場面の作品で、記録とまとめの大きさと時間を測る。
//!
//! `cargo run --release -p sync --example measure -- <本文のファイル>`
//!
//! ファイルは `《》` のルビ付きでよい。省くと `docs/design.md` の文をつないで使う。

use std::{collections::BTreeMap, time::Instant};

use model::{
    Change, Content, Event, Home, Kind, Mark, MarkKind, NodeId, Op, Order, ParaId, Part, Place,
    State,
};
use sync::{
    Head, Pos, Record, Replica, Save, Snapshot, Stamp, Stored, ToDevice, append_paragraph, replace,
    sealed_size,
};

const LETTERS: usize = 200_000;
const SCENES: usize = 100;
/// 5秒ぶんの字数。1日ぶんは1万字とする
const BURST: usize = 15;
const DAY: usize = 10_000;

type Ruby = (std::ops::Range<usize>, String);

/// 保存し終えたことにする。
fn store(replica: &mut Replica) {
    replica.to_save();
    replica.saved();
}

fn main() {
    let source = match std::env::args().nth(1) {
        Some(path) => std::fs::read_to_string(path).expect("本文のファイルを読む"),
        None => include_str!("../../../docs/design.md").repeat(40),
    };
    let lines = source.lines().filter(|line| !line.trim().is_empty());
    let lines = lines.flat_map(shorten);
    let mut left = LETTERS;
    let mut paragraphs = Vec::new();
    for (text, marks) in lines.map(parse) {
        let text: String = text.chars().take(left).collect();
        left -= text.chars().count();
        let marks: Vec<_> = marks
            .into_iter()
            .filter(|(range, _)| range.end <= text.len())
            .collect();
        paragraphs.push((text, marks));
        if left == 0 {
            break;
        }
    }
    assert_eq!(left, 0, "本文が20万字に足りない");
    let rubies: usize = paragraphs.iter().map(|(_, marks)| marks.len()).sum();
    println!(
        "本文：{LETTERS}字、{}段落、{SCENES}場面、ルビ{rubies}個\n",
        paragraphs.len()
    );

    // 5秒ごとに1つの記録を作りながら、始めから終わりまで書く
    let mut author = Replica::new(1, 0);
    let mut records = Vec::new();
    let mut number = 0;
    author.receive(welcome()).unwrap();
    let mut commit = |author: &mut Replica| {
        author.seal();
        store(author);
        for message in author.outgoing() {
            let sync::ToServer::Send(sealed) = message else {
                continue;
            };
            number += 1;
            let (device, seq) = (sealed.device, sealed.seq);
            author
                .receive(ToDevice::Accepted {
                    number,
                    device,
                    seq,
                })
                .unwrap();
            records.push(sealed);
        }
        author.receive(ToDevice::Confirmed(number)).unwrap();
        store(author);
    };
    let mut scenes: Vec<NodeId> = Vec::new();
    let mut order = None;
    let mut written = 0;
    for (text, marks) in &paragraphs {
        while scenes.len() <= (written * SCENES / LETTERS).min(SCENES - 1) {
            order = Some(Order::between(order.as_ref(), None, 1));
            let place = Place {
                parent: None,
                order: order.clone().unwrap(),
            };
            let (kind, title) = (Kind::Scene, format!("場面{}", scenes.len() + 1));
            let op = Op::CreateNode { kind, place, title };
            scenes.push(NodeId(author.push(op).unwrap()));
        }
        let home = Home {
            node: *scenes.last().unwrap(),
            part: Part::Body,
        };
        let para = append_paragraph(&mut author, home, Content::default()).unwrap();
        let mut at = Pos { para, byte: 0 };
        let letters: Vec<char> = text.chars().collect();
        for burst in letters.chunks(BURST) {
            // 変換の確定を3字ごととみなす
            for word in burst.chunks(3) {
                let word: String = word.iter().collect();
                at = replace(&mut author, home, at, at, &word).unwrap();
            }
            let done: Vec<_> = marks
                .iter()
                .filter(|(range, _)| {
                    range.end <= at.byte && at.byte - range.end < BURST * 4 && {
                        let content = shown(author.view(), para);
                        !content.marks.iter().any(|mark| mark.range == *range)
                    }
                })
                .cloned()
                .collect();
            for (range, reading) in done {
                let kind = MarkKind::Ruby(reading);
                let op = Op::Edit {
                    para,
                    from: version(author.view(), para),
                    changes: vec![Change::Mark(Mark { range, kind })],
                };
                author.push(op).unwrap();
            }
            commit(&mut author);
        }
        written += letters.len();
    }

    println!("## 送る大きさ（15字を1つの記録にしたもの）\n");
    let mut sizes: Vec<_> = records.iter().map(|record| record.body.len()).collect();
    sizes.sort_unstable();
    let middle = sizes[sizes.len() / 2];
    let largest = *sizes.last().unwrap();
    println!("| | 中身 | 暗号の枠と詰め物を入れて |\n|---|---:|---:|");
    println!("| 中央 | {middle}B | {}B |", sealed_size(middle));
    let high = sizes[sizes.len() * 99 / 100];
    println!("| 99% | {high}B | {}B |", sealed_size(high));
    println!("| 最大 | {largest}B | {}B |", sealed_size(largest));
    for (name, size) in samples(&author, &scenes) {
        println!("| {name} | {size}B | {}B |", sealed_size(size));
    }

    let day = DAY / BURST;
    let today = &records[records.len() - day..];
    println!("\n## 1日ぶん（1万字、{day}記録）\n");
    let raw: usize = today.iter().map(|record| record.body.len()).sum();
    let sealed: usize = today.iter().map(|r| sealed_size(r.body.len())).sum();
    println!("- 中身 {}、詰め物を入れて {}", kb(raw), kb(sealed));
    let until = (256 << 10) / sealed_size(middle);
    println!(
        "- 記録が256KB になるまで：詰め物を入れて数えると{until}記録（書き続けて{}分）、中身で数えると{}記録（{}分）",
        until * 5 / 60,
        (256 << 10) / middle,
        (256 << 10) / middle * 5 / 60,
    );

    println!("\n## 記録を当てる時間\n");
    let opened: Vec<Record> = records.iter().map(|r| Record::open(r).unwrap()).collect();
    let mut events: Vec<Event> = Vec::new();
    let mut whole = State::default();
    let start = Instant::now();
    for (index, record) in opened.iter().enumerate() {
        whole.apply(&record.batch, index as u64 + 1, &mut events);
    }
    let all = ms(start);
    assert!(events.is_empty());
    let each = all / opened.len() as f64 * 1000.;
    println!(
        "- 始めから全部（{}記録）：{all:.1}ms、1記録 {each:.2}µs",
        opened.len()
    );
    let last = records.len() as u64;
    let before = last - day as u64;
    let mut base = State::default();
    for (index, record) in opened[..before as usize].iter().enumerate() {
        base.apply(&record.batch, index as u64 + 1, &mut events);
    }
    base.prune(before);
    let apply = median(20, || {
        let mut state = base.clone();
        for (record, number) in opened[before as usize..].iter().zip(before + 1..) {
            state.apply(&record.batch, number, &mut events);
        }
        state
    });
    println!("- 1日ぶん（{day}記録）：{apply:.2}ms");
    let copy = median(50, || whole.clone());
    println!("- 状態の複製（仮の記録の当て直しで1回ずつ起きる）：{copy:.3}ms");

    println!("\n## まとめ\n");
    let first = make(&base, before, before, None);
    let head = first.head().1.len();
    let raw_size = head + first.parts().map(|(_, part)| part.len()).sum::<usize>();
    let sealed: usize = first.parts().map(|(_, part)| sealed_size(part.len())).sum();
    println!(
        "- 圧縮して {}（木と題名の部分 {}、ほかに{}部分）、詰め物を入れて {}",
        kb(raw_size),
        kb(head),
        first.parts().count(),
        kb(sealed + sealed_size(head)),
    );
    let time = median(10, || make(&base, before, before, None));
    println!("- 始めて作る（圧縮と、開き直しての確かめを含む）：{time:.1}ms");
    let floor = last - 12;
    let second = make(&whole, last, floor, Some(&first));
    let old: Vec<_> = first.parts().map(|(id, _)| id).collect();
    let new: Vec<_> = second.parts().filter(|(id, _)| !old.contains(id)).collect();
    let size: usize = new.iter().map(|(_, part)| part.len()).sum();
    println!(
        "- 1日ぶん書いたあとに作り直して送る：{}部分、{}（木と題名の部分 {} を含む）",
        new.len(),
        kb(size + second.head().1.len()),
        kb(second.head().1.len()),
    );
    let time = median(10, || make(&whole, last, floor, Some(&first)));
    println!("- 作り直す：{time:.1}ms");
    let time = median(10, || {
        let mut state = whole.clone();
        state.prune(floor);
        state
    });
    println!("- そのうち、画面を止めて状態を写すだけなら：{time:.2}ms");

    println!("\n## 開く\n");
    let parts: BTreeMap<_, _> = first.parts().collect();
    let scene = scenes[SCENES / 2];
    let light = median(50, || {
        let head = Head::read(&first.head().1).unwrap();
        let needed = head.parts_of(scene);
        let read = needed.iter().map(|id| Head::paragraphs(parts[id]).unwrap());
        let read: Vec<_> = read.flatten().filter(|(h, _)| h.node == scene).collect();
        assert!(!read.is_empty());
        (head, read)
    });
    println!("- 木と1場面だけ：{light:.2}ms");
    let packed: Vec<_> = parts
        .iter()
        .map(|(id, part)| (*id, part.to_vec()))
        .collect();
    let full = median(20, || {
        let snapshot = Snapshot::read(first.head().clone(), packed.clone()).unwrap();
        snapshot.state().unwrap()
    });
    println!("- まとめの全部：{full:.2}ms");

    // まとめの上に1日ぶんの記録が載った、端末のファイルから開く
    let mut device = Replica::new(2, 0);
    device
        .receive(ToDevice::Welcome {
            snapshot: Some((first.head().clone(), packed)),
            latest: Some(before),
            floor: before,
            records: Vec::new(),
            confirmed: before,
            stamped: 0,
        })
        .unwrap();
    let Some(Save::Rewrite { mut file, parts }) = device.to_save() else {
        panic!("始めは全部を書く");
    };
    device.saved();
    let start_size = file.len();
    for (record, number) in today.iter().zip(before + 1..) {
        device
            .receive(ToDevice::Record(number, record.clone()))
            .unwrap();
        device.receive(ToDevice::Confirmed(number)).unwrap();
        if let Some(Save::Append(bytes)) = device.to_save() {
            file.extend(bytes);
        }
        device.saved();
    }
    println!(
        "- 端末のファイルに足した1日ぶん：{}",
        kb(file.len() - start_size)
    );
    let stored = Stored { file, parts };
    let open = median(10, || Replica::open(stored.clone(), 0).unwrap());
    println!("- 端末のファイルの全部（まとめと1日ぶんの記録）：{open:.2}ms");
}

/// ふだんと違う書き方の大きさ。
fn samples(author: &Replica, scenes: &[NodeId]) -> Vec<(&'static str, usize)> {
    let home = Home {
        node: scenes[SCENES / 2],
        part: Part::Body,
    };
    let longest = author.view().body(home).iter();
    let longest = longest.max_by_key(|p| p.main.as_ref().unwrap().content.text.len());
    let para = longest.unwrap().id;
    let text = shown(author.view(), para).text.clone();
    let middle = text.char_indices().nth(text.chars().count() / 2).unwrap().0;
    let at = Pos { para, byte: middle };
    let bodies = author.view().bodies().flat_map(|(_, body)| body);
    let letters = bodies.flat_map(|p| p.main.as_ref().unwrap().content.text.chars());
    let thousand: String = letters.skip(50_000).take(1000).collect();
    let size = |write: &dyn Fn(&mut Replica)| {
        let mut replica = copy(author);
        write(&mut replica);
        replica.seal();
        store(&mut replica);
        match replica.outgoing().pop() {
            Some(sync::ToServer::Send(sealed)) => sealed.body.len(),
            _ => panic!("送るものが無い"),
        }
    };
    let insert = |text: &str| {
        let text = text.to_owned();
        size(&move |replica| {
            replace(replica, home, at, at, &text).unwrap();
        })
    };
    vec![
        ("1秒ぶん（3字）", insert("猫である")),
        ("長い段落の途中で改行", insert("\n")),
        ("20か所を1字ずつ直す", {
            size(&|replica| {
                let ids: Vec<_> = replica.view().body(home).iter().map(|p| p.id).collect();
                for para in ids.iter().cycle().take(20) {
                    let at = Pos {
                        para: *para,
                        byte: 0,
                    };
                    replace(replica, home, at, at, "直").unwrap();
                }
            })
        }),
        ("1000字を貼り付ける", insert(&thousand)),
    ]
}

/// 同じ中身の、つながっている端末を作る。
fn copy(author: &Replica) -> Replica {
    let number = author.number();
    let snapshot = make(author.confirmed(), number, number, None);
    let parts = snapshot.parts().map(|(id, part)| (id, part.to_vec()));
    let mut replica = Replica::new(2, 0);
    replica
        .receive(ToDevice::Welcome {
            snapshot: Some((snapshot.head().clone(), parts.collect())),
            latest: Some(number),
            floor: number,
            records: Vec::new(),
            confirmed: number,
            stamped: 0,
        })
        .unwrap();
    replica
}

fn make(state: &State, number: u64, floor: u64, previous: Option<&Snapshot>) -> Snapshot {
    // 番号が重ならないよう、まとめの番号から始める
    let mut last = number << 20;
    let mut stamp = || {
        last += 1;
        Stamp {
            device: 3,
            number: last,
        }
    };
    Snapshot::make(state, number, floor, previous, &mut stamp).expect("開き直して確かめる")
}

fn welcome() -> ToDevice {
    ToDevice::Welcome {
        snapshot: None,
        latest: None,
        floor: 0,
        records: Vec::new(),
        confirmed: 0,
        stamped: 0,
    }
}

fn shown(state: &State, para: ParaId) -> &Content {
    let paragraph = state.paragraph(para).unwrap();
    &paragraph.main.as_ref().unwrap().content
}

fn version(state: &State, para: ParaId) -> model::Version {
    let paragraph = state.paragraph(para).unwrap();
    paragraph.main.as_ref().unwrap().version
}

/// 古い作品は1段落がとても長いので、今の小説に合わせて40字を超えた文の終わりで分ける。
fn shorten(line: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let (mut start, mut letters) = (0, 0);
    for (at, ch) in line.char_indices() {
        letters += 1;
        if ch == '。' && letters >= 40 {
            let end = at + ch.len_utf8();
            found.push(&line[start..end]);
            (start, letters) = (end, 0);
        }
    }
    if start < line.len() {
        found.push(&line[start..]);
    }
    found
}

/// `漢字《かんじ》` をルビとして読む。`｜` は始まりを示す。
fn parse(line: &str) -> (String, Vec<Ruby>) {
    let (mut text, mut marks) = (String::new(), Vec::new());
    let mut start = None;
    let mut rest = line;
    while let Some(ch) = rest.chars().next() {
        rest = &rest[ch.len_utf8()..];
        match ch {
            '｜' => start = Some(text.len()),
            '《' => {
                let Some((reading, after)) = rest.split_once('》') else {
                    continue;
                };
                rest = after;
                let kanji = |ch: &(usize, char)| matches!(ch.1, '\u{3400}'..='\u{9fff}' | '々');
                let begin = start.take().or_else(|| {
                    let before = text.char_indices().rev().take_while(kanji);
                    before.last().map(|(at, _)| at)
                });
                if let Some(begin) = begin.filter(|begin| *begin < text.len()) {
                    marks.push((begin..text.len(), reading.to_owned()));
                }
            }
            ch => text.push(ch),
        }
    }
    (text, marks)
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

fn median<T>(times: usize, mut work: impl FnMut() -> T) -> f64 {
    let mut taken: Vec<_> = (0..times)
        .map(|_| {
            let start = Instant::now();
            let result = work();
            let time = ms(start);
            drop(result);
            time
        })
        .collect();
    taken.sort_by(f64::total_cmp);
    taken[times / 2]
}

fn kb(bytes: usize) -> String {
    format!("{:.1}KB", bytes as f64 / 1024.)
}
