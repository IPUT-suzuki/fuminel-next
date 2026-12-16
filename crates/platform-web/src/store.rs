//! 端末に保存する記録の置き場。作品ごとと、本棚。

/// 作品のフォルダを入れる所。本棚は、この外の `shelf/` に置く。
pub const WORKS: &str = "works";
const SHELF: &str = "shelf";
/// 記録を交互に書く2つのファイル。
pub const FILES: [&str; 2] = ["a", "b"];

/// 1つの記録の置き場。書ける所は、置き場ごとに1つのタブだけ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Store {
    /// `works/<名前>/`
    Work(String),
    /// `shelf/`。作品の一覧
    Shelf,
}

impl Store {
    /// 裏の処理の `name` に入れる形。
    pub fn encode(&self) -> String {
        match self {
            Self::Work(name) => format!("work:{name}"),
            Self::Shelf => "shelf".to_owned(),
        }
    }

    pub fn decode(name: &str) -> Option<Self> {
        match name.strip_prefix("work:") {
            Some(name) => Some(Self::Work(name.to_owned())),
            None => (name == "shelf").then_some(Self::Shelf),
        }
    }

    /// 端末の置き場の根からの道。
    pub fn path(&self) -> Vec<&str> {
        match self {
            Self::Work(name) => vec![WORKS, name],
            Self::Shelf => vec![SHELF],
        }
    }

    /// 書く権利の鍵と、ほかのタブとの相談に使う BroadcastChannel の名前。置き場ごとに違う。
    pub fn key(&self) -> String {
        match self {
            Self::Work(name) => format!("fuminel-work:{name}"),
            Self::Shelf => "fuminel-shelf".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_do_not_share_names() {
        let work = Store::Work("shelf".to_owned());
        assert_ne!(work.key(), Store::Shelf.key());
        assert_ne!(work.path(), Store::Shelf.path());
        assert_ne!(work.encode(), Store::Shelf.encode());
        for store in [work, Store::Shelf, Store::Work(String::new())] {
            assert_eq!(Store::decode(&store.encode()), Some(store));
        }
        assert_eq!(Store::decode("work"), None);
        assert_eq!(Store::decode(""), None);
    }

    #[test]
    fn the_works_keep_their_names() {
        // 作品の保存の形と鍵の名前は、本棚を足しても変えない
        let work = Store::Work("w1".to_owned());
        assert_eq!(work.key(), "fuminel-work:w1");
        assert_eq!(work.path(), ["works", "w1"]);
    }
}
