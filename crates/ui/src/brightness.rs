//! 明るさの選び方。端末に残す字との変換と、使う暗さの求め方。

/// 利用者が選んだ明るさ。選ぶまでは `System`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Theme {
    Light,
    Dark,
    /// OS の明暗に合わせる
    #[default]
    System,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::Light, Theme::Dark, Theme::System];

    /// 端末に残す字。
    pub fn id(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::System => "system",
        }
    }

    /// 端末に残した字から。`light`・`dark` だけがそのまま。ほか（無い・`system`・壊れた値）は `System`。
    pub fn from_stored(text: Option<&str>) -> Theme {
        match text {
            Some("light") => Theme::Light,
            Some("dark") => Theme::Dark,
            _ => Theme::System,
        }
    }

    /// 画面が使う暗さ。`system_dark` は OS の今の値。
    pub fn dark(self, system_dark: bool) -> bool {
        match self {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => system_dark,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_text_round_trips() {
        for theme in Theme::ALL {
            assert_eq!(Theme::from_stored(Some(theme.id())), theme);
        }
    }

    #[test]
    fn missing_and_broken_values_follow_the_device() {
        for text in [None, Some(""), Some("Dark"), Some("auto"), Some("1")] {
            assert_eq!(Theme::from_stored(text), Theme::System, "{text:?}");
        }
    }

    #[test]
    fn only_system_follows_the_device() {
        for system in [false, true] {
            assert!(!Theme::Light.dark(system));
            assert!(Theme::Dark.dark(system));
            assert_eq!(Theme::System.dark(system), system);
        }
    }
}
