use std::collections::{BTreeMap, BTreeSet};

use model::{Change, Op, OpId, ParaId, State, Version};

type Key = (ParaId, Version);

enum Note {
    Wrote(Key, String),
    /// 利用者が見たうえで、直した・消した
    Used(Key),
}

/// 利用者が書いた文字の控え。
///
/// 記録を当てる処理とは別に、直した人が見ていた文字からつなぐ。誰も直しも消しもしていない
/// 中身は、最後に必ずどこか（本文・ぶつかった段落・ゴミ箱）に、そのままの形で残る。
#[derive(Default)]
pub struct Ledger {
    texts: BTreeMap<Key, String>,
    used: BTreeSet<Key>,
    /// 端末ごとの、まだ保存していない分。電源が落ちたら消える
    unsaved: BTreeMap<u16, Vec<Note>>,
}

impl Ledger {
    fn text(&self, device: u16, key: Key) -> String {
        let notes = self.unsaved.get(&device).into_iter().flatten().rev();
        let recent = notes.filter_map(|note| match note {
            Note::Wrote(wrote, text) if *wrote == key => Some(text),
            _ => None,
        });
        let text = recent.chain(self.texts.get(&key)).next();
        text.unwrap_or_else(|| panic!("控えに無い中身を直した：{key:?}"))
            .clone()
    }

    pub fn note(&mut self, id: OpId, op: &Op) {
        let device = id.device;
        let new = (ParaId(id), id);
        let mut notes = Vec::new();
        match op {
            Op::Edit {
                para,
                from,
                changes,
            } => {
                let mut text = self.text(device, (*para, *from));
                for change in changes {
                    if let Change::Splice { at, delete, insert } = change {
                        text = format!("{}{insert}{}", &text[..*at], &text[at + delete..]);
                    }
                }
                if *from != id {
                    notes.push(Note::Used((*para, *from)));
                }
                notes.push(Note::Wrote((*para, id), text));
            }
            Op::Insert { content, .. } => notes.push(Note::Wrote(new, content.text.clone())),
            Op::Split { para, from, at, .. } => {
                let text = self.text(device, (*para, *from));
                notes.push(Note::Used((*para, *from)));
                notes.push(Note::Wrote((*para, id), text[..*at].to_owned()));
                notes.push(Note::Wrote(new, text[*at..].to_owned()));
            }
            Op::Join {
                para,
                from,
                next,
                next_from,
            } => {
                let text =
                    self.text(device, (*para, *from)) + &self.text(device, (*next, *next_from));
                notes.push(Note::Used((*para, *from)));
                notes.push(Note::Used((*next, *next_from)));
                notes.push(Note::Wrote((*para, id), text));
            }
            Op::Remove { para, from } => notes.push(Note::Used((*para, *from))),
            Op::RestoreText { para, version, .. } => {
                let text = self.text(device, (*para, *version));
                notes.push(Note::Used((*para, *version)));
                notes.push(Note::Wrote(new, text));
            }
            Op::PurgeText { para, version } => notes.push(Note::Used((*para, *version))),
            Op::Purge { texts, .. } => notes.extend(texts.iter().copied().map(Note::Used)),
            _ => {}
        }
        self.unsaved.entry(device).or_default().extend(notes);
    }

    pub fn saved(&mut self, device: u16) {
        for note in self.unsaved.remove(&device).into_iter().flatten() {
            match note {
                Note::Wrote(key, text) => {
                    self.texts.insert(key, text);
                }
                Note::Used(key) => {
                    self.used.insert(key);
                }
            }
        }
    }

    pub fn lost(&mut self, device: u16) {
        self.unsaved.remove(&device);
    }

    /// 最後の状態に、書いた文字がすべて残っていることを確かめる。確かめた数を返す。
    pub fn check(&self, state: &State) -> Result<usize, (ParaId, String)> {
        let mut checked = 0;
        for (key, text) in &self.texts {
            if self.used.contains(key) {
                continue;
            }
            match state.current(key.0, key.1) {
                None => return Err((key.0, format!("失われた：{key:?}「{text}」"))),
                Some(found) if found.text != *text => {
                    return Err((key.0, format!("変わった：{key:?}「{text}」")));
                }
                Some(_) => {}
            }
            checked += 1;
        }
        let shown = state.bodies().flat_map(|(_, body)| body);
        let shown = shown.flat_map(|p| p.variants().map(|v| ((p.id, v.version), &v.content)));
        let loose = state.loose.iter().map(|(key, l)| (*key, &l.content));
        for (key, content) in shown.chain(loose) {
            if self.texts.get(&key) != Some(&content.text) {
                let text = &content.text;
                return Err((key.0, format!("控えに無い：{key:?}「{text}」")));
            }
        }
        Ok(checked)
    }
}
