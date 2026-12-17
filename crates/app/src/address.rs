//! アドレスの `?work=<名前>`。無いか、使えない名前なら本棚を指す。
//!
//! 文字列だけを扱う。ブラウザの履歴には触らない。

use crate::is_name;

const KEY: &str = "work";

/// アドレスの検索部（`?a=1&work=x` など）が指す作品の名前。無いか、使えない名前なら `None`（本棚）。
///
/// 同じ指定が2つあるときは、先のものだけを見る。
pub fn work_in(search: &str) -> Option<String> {
    let asked = search
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| pair.strip_prefix("work="))?;
    is_name(asked).then(|| asked.to_owned())
}

/// 検索部の `work` だけを替えたもの。ほかの指定と、その順は変えない。`None` なら `work` を外す。
///
/// 先頭に `?` を付けて返す。指定が1つも残らなければ空。`work` が無かったときは、最後に足す。
pub fn with_work(search: &str, work: Option<&str>) -> String {
    let mut pairs: Vec<String> = Vec::new();
    let mut placed = false;
    let rest = search.trim_start_matches('?').split('&');
    for pair in rest.filter(|pair| !pair.is_empty()) {
        if pair.split('=').next() != Some(KEY) {
            pairs.push(pair.to_owned());
        } else if !placed && let Some(work) = work {
            placed = true;
            pairs.push(format!("{KEY}={work}"));
        }
    }
    if let (false, Some(work)) = (placed, work) {
        pairs.push(format!("{KEY}={work}"));
    }
    if pairs.is_empty() {
        String::new()
    } else {
        format!("?{}", pairs.join("&"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_usable_names() {
        assert_eq!(work_in("?work=abc123"), Some("abc123".to_owned()));
        assert_eq!(work_in("?check&work=abc"), Some("abc".to_owned()));
        assert_eq!(work_in("work=abc"), Some("abc".to_owned()));
        assert_eq!(work_in(""), None);
        assert_eq!(work_in("?check"), None);
        assert_eq!(work_in("?work="), None);
        assert_eq!(work_in("?work=ABC"), None);
        assert_eq!(work_in("?work=a/b"), None);
        assert_eq!(work_in("?work=../x"), None);
        assert_eq!(work_in("?work=%61"), None);
        assert_eq!(work_in("?work=あ"), None);
        assert_eq!(work_in(&format!("?work={}", "a".repeat(65))), None);
        assert_eq!(
            work_in(&format!("?work={}", "a".repeat(64))),
            Some("a".repeat(64))
        );
        // 先のものだけを見る
        assert_eq!(work_in("?work=Bad&work=ok"), None);
        assert_eq!(work_in("?awork=ok"), None);
    }

    #[test]
    fn changes_only_work() {
        assert_eq!(with_work("", Some("a")), "?work=a");
        assert_eq!(with_work("?check", Some("a")), "?check&work=a");
        assert_eq!(with_work("?work=a&check", Some("b")), "?work=b&check");
        assert_eq!(with_work("?times&work=a&check", None), "?times&check");
        assert_eq!(with_work("?work=a", None), "");
        assert_eq!(with_work("", None), "");
        assert_eq!(with_work("?check", None), "?check");
        // 重なった指定は1つにする
        assert_eq!(with_work("?work=a&x&work=b", Some("c")), "?work=c&x");
        // 値の無い `work` も、同じものとして替える
        assert_eq!(with_work("?work&x", Some("a")), "?work=a&x");
    }

    #[test]
    fn what_is_written_reads_back() {
        for search in ["", "?check", "?a=1&work=x&b", "?work=q"] {
            for work in [None, Some("abc"), Some("a1")] {
                assert_eq!(work_in(&with_work(search, work)), work.map(str::to_owned));
            }
        }
    }
}
