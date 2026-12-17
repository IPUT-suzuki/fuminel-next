use std::collections::{BTreeMap, BTreeSet};

use model::{Change, Op, OpId, ParaId, State, Version};

type Key = (ParaId, Version);

#[derive(Clone)]
enum Note {
    Wrote(Key, String),
    /// 利用者が見たうえで、直した・消した
    Used(Key),
    /// 後ろの2つを、始めの1つにつないだ
    Joined(Key, [Key; 2]),
}

/// 1台が書いた分。番号は、書いた記録のもの。
type Notes = Vec<(u32, Note)>;

/// 利用者が書いた文字の控え。
///
/// 記録を当てる処理とは別に、直した人が見ていた文字からつなぐ。誰も直しも消しもしていない
/// 中身は、最後に必ずどこか（本文・ぶつかった段落・ゴミ箱）に、そのままの形で残る。
/// つないだ中身は、つながった形か、つなぐ前の2つの形のどちらかで残る。
#[derive(Clone, Default)]
pub struct Ledger {
    /// 端末に残った分
    stored: BTreeMap<u16, Notes>,
    texts: BTreeMap<Key, String>,
    used: BTreeSet<Key>,
    joined: BTreeMap<Key, [Key; 2]>,
    /// 保存を書いている途中の分。電源が落ちたら、残ることも消えることもある
    writing: BTreeMap<u16, Notes>,
    /// まだ保存を始めていない分。電源が落ちたら消える
    unsaved: BTreeMap<u16, Notes>,
}

impl Ledger {
    fn text(&self, device: u16, key: Key) -> String {
        let notes = |of: &BTreeMap<u16, Notes>| of.get(&device).cloned().unwrap_or_default();
        let fresh = notes(&self.writing).into_iter().chain(notes(&self.unsaved));
        let recent = fresh.rev().find_map(|(_, note)| match note {
            Note::Wrote(wrote, text) if wrote == key => Some(text),
            _ => None,
        });
        let text = recent.or_else(|| self.texts.get(&key).cloned());
        text.unwrap_or_else(|| panic!("控えに無い中身を直した：{key:?}"))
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
                let parts = [(*para, *from), (*next, *next_from)];
                notes.push(Note::Joined((*para, id), parts));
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
        let notes = notes.into_iter().map(|note| (id.seq, note));
        self.unsaved.entry(device).or_default().extend(notes);
    }

    /// 今までに書いた分の保存を始めた。
    pub fn saving(&mut self, device: u16) {
        assert!(!self.writing.contains_key(&device));
        let notes = self.unsaved.remove(&device).unwrap_or_default();
        self.writing.insert(device, notes);
    }

    /// 書いている途中の分が、端末に残った。
    pub fn saved(&mut self, device: u16) {
        let notes = self.writing.remove(&device).unwrap_or_default();
        for (_, note) in &notes {
            self.take(note.clone());
        }
        self.stored.entry(device).or_default().extend(notes);
    }

    /// 書けなかった分を、まだ保存していない分に戻す。
    pub fn save_failed(&mut self, device: u16) {
        let mut notes = self.writing.remove(&device).unwrap_or_default();
        notes.extend(self.unsaved.remove(&device).unwrap_or_default());
        self.unsaved.insert(device, notes);
    }

    /// 端末に残っていない分が消えた。
    pub fn lost(&mut self, device: u16) {
        self.writing.remove(&device);
        self.unsaved.remove(&device);
    }

    fn take(&mut self, note: Note) {
        match note {
            Note::Wrote(key, text) => {
                self.texts.insert(key, text);
            }
            Note::Used(key) => {
                self.used.insert(key);
            }
            Note::Joined(key, parts) => {
                self.joined.insert(key, parts);
            }
        }
    }

    /// 端末に残った分の数。[`Self::rewind`] で戻る先に使う。
    pub fn length(&self, device: u16) -> usize {
        self.stored.get(&device).map_or(0, Vec::len)
    }

    /// その端末が書いた分を、始めから `length` 個までに戻す。
    pub fn rewind(&mut self, device: u16, length: usize) {
        self.keep(device, |index, _| index < length);
    }

    /// その端末が書いた分のうち、サーバーに残っている `seq` 番までの記録だけを残す。
    ///
    /// つながり直したあとで保存する前なら、その分はまだ端末に残った分に入っていない。
    pub fn keep_upto(&mut self, device: u16, seq: u32) {
        self.save_failed(device);
        self.saving(device);
        self.saved(device);
        self.keep(device, |_, made| made <= seq);
    }

    fn keep(&mut self, device: u16, kept: impl Fn(usize, u32) -> bool) {
        self.lost(device);
        if let Some(notes) = self.stored.get_mut(&device) {
            let mut index = 0;
            notes.retain(|(seq, _)| {
                index += 1;
                kept(index - 1, *seq)
            });
        }
        self.recount();
    }

    fn recount(&mut self) {
        (self.texts, self.used, self.joined) = Default::default();
        for (_, note) in self.stored.values().flatten().cloned().collect::<Vec<_>>() {
            self.take(note);
        }
    }

    /// 分けて控えていた端末の分を、全員の控えに入れる。
    ///
    /// 両方にある記録は、同じ中身のはず。違えば、最後の照らし合わせで見つかる。
    pub fn rejoin(&mut self, device: u16, own: &Self) {
        for (here, there) in [
            (&mut self.stored, &own.stored),
            (&mut self.writing, &own.writing),
            (&mut self.unsaved, &own.unsaved),
        ] {
            here.remove(&device);
            here.extend(there.get(&device).map(|notes| (device, notes.clone())));
        }
        self.recount();
    }

    /// 同期が止まった端末の画面に、その端末で書いた文字がすべて残っていることを確かめる。
    pub fn check_own(&self, device: u16, state: &State) {
        assert!(!self.unsaved.contains_key(&device) && !self.writing.contains_key(&device));
        for (_, note) in self.stored.get(&device).into_iter().flatten() {
            if let Note::Wrote(key, _) = note {
                let kept = self.is_kept(*key, state, &mut BTreeSet::new());
                assert!(kept, "止まった端末から失われた：{key:?}");
            }
        }
    }

    /// 中身がどこかに残っているか、利用者が直すか消すかしたか。
    fn is_kept(&self, key: Key, state: &State, seen: &mut BTreeSet<Key>) -> bool {
        if self.used.contains(&key) || state.current(key.0, key.1).is_some() {
            return true;
        }
        if !seen.insert(key) {
            return false;
        }
        let parts = self.joined.get(&key);
        if parts.is_some_and(|parts| parts.iter().all(|part| self.is_kept(*part, state, seen))) {
            return true;
        }
        let mut wholes = self.joined.iter().filter(|(_, parts)| parts.contains(&key));
        wholes.any(|(whole, _)| self.is_kept(*whole, state, seen))
    }

    /// 最後の状態に、書いた文字がすべて残っていることを確かめる。確かめた数を返す。
    pub fn check(&self, state: &State) -> Result<usize, (ParaId, String)> {
        let mut checked = 0;
        for (key, text) in &self.texts {
            if self.used.contains(key) {
                continue;
            }
            if !self.is_kept(*key, state, &mut BTreeSet::new()) {
                return Err((key.0, format!("失われた：{key:?}「{text}」")));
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
