//! 困ったことを、利用者への文にする。

use app::{Problem, StorageError};

/// 読めない字の部品が、新しい版に入れ替わって無くなっていたときの知らせ。
pub const NEW_VERSION: &str =
    "新しい版があります。開き直すと、四角で出ている字も読めるようになります。";

/// ロックした場面を開いているときの知らせ。
pub const LOCKED: &str =
    "この場面はロックしています。書くときは、目次の「…」からロックを外してください。";

/// 上の帯のすぐ下に出す知らせ。
pub fn notice(problem: &Problem) -> Option<&'static str> {
    Some(match problem {
        Problem::Stopped(_) => return None,
        Problem::Save(StorageError::Full) => {
            "この端末の空き容量が足りないので、保存できていません。空きを作ると、自動で保存します。"
        }
        Problem::Save(_) => "保存できていません。このまま開いておくと、自動でもう一度保存します。",
        Problem::TakeOver(StorageError::Refused) => {
            "もう一方のタブで保存が終わっていないので、移せませんでした。"
        }
        Problem::TakeOver(_) => {
            "もう一方のタブから返事がないので、移せませんでした。そのタブを閉じてから、もう一度試してください。"
        }
        Problem::NoAnswer => {
            "保存に時間がかかっています。このまま書けますが、保存が済むまで閉じないでください。"
        }
    })
}

/// 作品を開けなかったときの、見出しと文。
pub fn cannot_open(error: &StorageError) -> (&'static str, &'static str) {
    match error {
        StorageError::Data(_) => (
            "文章を読めませんでした",
            "保存してある文章が壊れています。文章のファイルは消さずに残してあります。",
        ),
        StorageError::Gone => (
            "文章が見つかりません",
            "この端末に保存してあった文章が、無くなっています。",
        ),
        _ => (
            "このブラウザでは開けません",
            "文章をこの端末に保存する機能が使えません。新しい Chrome、Edge、Firefox の、ふつうのウィンドウで開いてください。",
        ),
    }
}
