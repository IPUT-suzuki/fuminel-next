//! 端末に残す、場面ごとの位置と最後に書いていた場面。読めない・書けないブラウザでは、何も覚えない。

use app::Spots;

fn key(work: &str) -> String {
    format!("fuminel-spots-{work}")
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// 読む。無い・壊れている・読めないときは、何も覚えていないものを返す。
pub fn load(work: &str) -> Spots {
    let text = storage().and_then(|storage| storage.get_item(&key(work)).ok().flatten());
    text.map_or_else(Spots::default, |text| Spots::parse(&text))
}

/// 書く。書けなくても何もしない。
pub fn save(work: &str, spots: &Spots) {
    if let Some(storage) = storage() {
        let _ = storage.set_item(&key(work), &spots.text());
    }
}

/// 作品を完全に消したとき、位置も消す。
pub fn forget(work: &str) {
    if let Some(storage) = storage() {
        let _ = storage.remove_item(&key(work));
    }
}
