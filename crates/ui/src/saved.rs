//! 見た目の組み合わせ。名前を付けて端末に残し、あとで呼び出す（#470）。
//!
//! 残すのは、見た目の種類と調整（色・角・動き・部品の大きさ・部品ごとの差し替え）。明るさは残さない。
//! 端末に残す文字は1行に1つ：`<見た目の id>\t<調整の文字>\t<名前>`。読めない行は、その行だけ飛ばす。

use crate::look::{Kind, Tuning};

/// 端末ごとに残せる数。
pub const SAVED_MAX: usize = 20;

/// 名前を付けて残した組み合わせ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub name: String,
    pub kind: Kind,
    pub tuning: Tuning,
}

/// 名前を付けようとしたときの結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    /// 付けられる
    Fine,
    /// 空（空白だけを含む）
    Empty,
    /// 同じ名前がある
    Taken,
    /// もう `SAVED_MAX` 個ある
    Full,
}

/// 端末に残す文字にする。
pub fn encode_saved(items: &[Saved]) -> String {
    items
        .iter()
        .take(SAVED_MAX)
        .map(|item| {
            format!(
                "{}\t{}\t{}",
                item.kind.id(),
                item.tuning.encode(),
                clean_name(&item.name)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `encode_saved` の逆。読めない行（見た目の id が無い、区切りが足りない、名前が空）と、前に同じ名前の行がある行は飛ばし、
/// `SAVED_MAX` 個より後ろは読まない。名前が同じ行は、窓で付けられない（`Naming::Taken`）ため、壊れた保存の中にだけある。
pub fn decode_saved(text: &str) -> Vec<Saved> {
    let mut seen = std::collections::HashSet::new();
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let (kind, tuning, name) = (parts.next()?, parts.next()?, parts.next()?);
            let name = clean_name(name);
            if name.is_empty() || seen.contains(&name) {
                return None;
            }
            let kind = Kind::from_id(kind)?;
            seen.insert(name.clone());
            Some(Saved {
                name,
                kind,
                tuning: Tuning::decode(tuning),
            })
        })
        .take(SAVED_MAX)
        .collect()
}

/// 名前をそろえる。タブ・改行・制御文字は空白にし、前後の空白を除く。
pub fn clean_name(name: &str) -> String {
    name.chars()
        .map(|char| if char.is_control() { ' ' } else { char })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// `name` を、残してある `items` のあとに足せるか。数の上限、空、同じ名前の順に見る。`except` は、名前を変えるときの、
/// 変える相手の番号（自分の今の名前とは、同じでもよい）。
pub fn check_name(items: &[Saved], name: &str, except: Option<usize>) -> Naming {
    if except.is_none() && items.len() >= SAVED_MAX {
        return Naming::Full;
    }
    let name = clean_name(name);
    if name.is_empty() {
        return Naming::Empty;
    }
    let taken = items
        .iter()
        .enumerate()
        .any(|(at, item)| Some(at) != except && item.name == name);
    if taken { Naming::Taken } else { Naming::Fine }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{Corner, Part, Size};

    fn saved(name: &str, kind: Kind) -> Saved {
        Saved {
            name: name.to_owned(),
            kind,
            tuning: Tuning::default(),
        }
    }

    #[test]
    fn what_is_written_is_read_back() {
        let mut tuning = Tuning {
            accent: Some(0x2438ff),
            corner: Corner::Round,
            size: Size::Large,
            ..Tuning::default()
        };
        tuning.parts[Part::Book.index()] = Some(Kind::Dot);
        let items = vec![
            saved("夜の机", Kind::Machine),
            Saved {
                name: "ドットの本".to_owned(),
                kind: Kind::Margin,
                tuning,
            },
        ];
        assert_eq!(decode_saved(&encode_saved(&items)), items);
        assert_eq!(decode_saved(&encode_saved(&[])), []);
    }

    #[test]
    fn only_the_broken_lines_are_skipped() {
        let good = encode_saved(&[saved("残る", Kind::Cursor)]);
        let text = format!(
            "{good}\n名前だけ\nnone\t\t知らない見た目\nmachine\t\t\n\nmachine\tcorner=round\t残る2"
        );
        let names: Vec<String> = decode_saved(&text).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["残る", "残る2"]);
    }

    #[test]
    fn a_line_with_a_name_already_read_is_skipped() {
        let text = "machine\t\t夜\nmorph\t\t夜\nmorph\t\t朝";
        let read = decode_saved(text);
        assert_eq!(
            read.iter()
                .map(|s| (s.name.as_str(), s.kind))
                .collect::<Vec<_>>(),
            [("夜", Kind::Machine), ("朝", Kind::Morph)]
        );
    }

    #[test]
    fn nothing_is_lost_to_a_name_with_tabs_and_line_breaks() {
        let name = clean_name("  夜\tの\n机\r\u{7}  ");
        assert_eq!(name, "夜 の 机");
        let items = vec![saved(&name, Kind::Dot), saved("次", Kind::Morph)];
        assert_eq!(decode_saved(&encode_saved(&items)), items);
    }

    #[test]
    fn the_twenty_first_line_is_not_read() {
        let items: Vec<Saved> = (0..SAVED_MAX + 1)
            .map(|n| saved(&format!("組み合わせ{n}"), Kind::ALL[n % 5]))
            .collect();
        let read = decode_saved(&encode_saved(&items));
        assert_eq!(read.len(), SAVED_MAX);
        assert_eq!(read.last().map(|s| s.name.as_str()), Some("組み合わせ19"));
    }

    #[test]
    fn a_name_can_be_added_unless_empty_taken_or_full() {
        let items = vec![saved("甲", Kind::Machine), saved("乙", Kind::Dot)];
        assert_eq!(check_name(&items, "丙", None), Naming::Fine);
        assert_eq!(check_name(&items, "", None), Naming::Empty);
        assert_eq!(check_name(&items, " \t ", None), Naming::Empty);
        assert_eq!(check_name(&items, "甲", None), Naming::Taken);
        assert_eq!(check_name(&items, " 甲\n", None), Naming::Taken);
        let full: Vec<Saved> = (0..SAVED_MAX)
            .map(|n| saved(&format!("名前{n}"), Kind::Margin))
            .collect();
        assert_eq!(check_name(&full, "新しい名前", None), Naming::Full);
    }

    #[test]
    fn renaming_may_keep_its_own_name_but_not_take_another() {
        let items = vec![saved("甲", Kind::Machine), saved("乙", Kind::Dot)];
        assert_eq!(check_name(&items, "甲", Some(0)), Naming::Fine);
        assert_eq!(check_name(&items, "乙", Some(0)), Naming::Taken);
        assert_eq!(check_name(&items, "", Some(0)), Naming::Empty);
        // 20個あっても、名前を変えることはできる
        let full: Vec<Saved> = (0..SAVED_MAX)
            .map(|n| saved(&format!("名前{n}"), Kind::Margin))
            .collect();
        assert_eq!(check_name(&full, "別の名前", Some(3)), Naming::Fine);
    }
}
