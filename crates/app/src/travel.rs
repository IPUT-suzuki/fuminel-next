//! 本棚と作品の行き来の判断。画面にも履歴にも触らず、「いま何をするか」だけを返す。
//!
//! 作品を閉じるには、書いたものが全部端末に残ってからでなければならず、その間に、また別の行き先を頼まれる
//! ことがある。その判断（最後の頼みだけを行き先にする、同じ作品なら残る、手放してよいか）をここに持つ。
//! 呼ぶ側は、返された [`Step`] を、画面・履歴・非同期の処理に、順に当てる。
//!
//! 行き先は `Option<String>`：`None` は本棚、`Some(名前)` は作品。

/// 履歴の足し方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    /// 「戻る」で今の所に戻れるよう、新しく足す
    Push,
    /// 今の項目を書き換える。アドレスを、画面に合わせ直すとき
    Replace,
}

/// 今いる場所。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Here {
    Shelf,
    Work(String),
}

impl Here {
    fn of(target: Option<String>) -> Self {
        target.map_or(Self::Shelf, Self::Work)
    }
}

/// 呼ぶ側が当てる動作。返された順に当てる。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// 作品の画面に、閉じる流れをやめて残ると伝える
    Stay,
    /// 作品の画面に、閉じる流れを始めると伝える（保存などを済ませてから、画面が知らせを返す）
    Leave,
    /// アドレスを替える。`None` は本棚
    Address {
        target: Option<String>,
        history: History,
    },
    /// 今の場所の画面を手放し、行き先の画面を出す
    Open { target: Option<String> },
}

/// 最後に頼まれた行き先。閉じる流れが済んだら、そこへ行く。
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pending {
    target: Option<String>,
    /// 行き先を押して頼んだ。済んだときにアドレスを足す。「戻る」「進む」なら、アドレスはもう替わっている
    pushes: bool,
}

/// 行き来の状態。今いる場所と、閉じる途中の頼みと、新しい版への開き直しの頼み。
#[derive(Clone, Debug)]
pub struct Travel {
    here: Here,
    pending: Option<Pending>,
    /// 本棚で「開き直す」を押した。本棚の記録が保存し終えたら読み直す
    renewing: bool,
}

impl Travel {
    pub fn new(at: Option<String>) -> Self {
        Self {
            here: Here::of(at),
            pending: None,
            renewing: false,
        }
    }

    pub fn here(&self) -> &Here {
        &self.here
    }

    /// 閉じる途中の頼みがあるか。
    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// `target` へ行く頼み。作品の中なら、まず閉じる流れで保存を済ませる。
    ///
    /// `pushes` は、利用者が押して頼んだとき真。行き先に着いたらアドレスを足す。「戻る」「進む」では、アドレスは
    /// もう替わっている。閉じる間に、また頼まれたら、あとのものだけを行き先にする。
    pub fn go(&mut self, target: Option<String>, pushes: bool) -> Vec<Step> {
        match &self.here {
            Here::Shelf => {
                self.pending = None;
                match target {
                    Some(_) => self.arrive(target, pushes),
                    // 本棚にいて、本棚へ。アドレスだけを合わせる
                    None => vec![Step::Address {
                        target: None,
                        history: History::Replace,
                    }],
                }
            }
            Here::Work(name) => {
                if target.as_deref() == Some(name.as_str()) {
                    // この作品に残る。閉じる途中だったら、やめる
                    self.pending = None;
                    return vec![
                        Step::Stay,
                        Step::Address {
                            target,
                            history: History::Replace,
                        },
                    ];
                }
                self.pending = Some(Pending { target, pushes });
                vec![Step::Leave]
            }
        }
    }

    /// 作品の画面が「残る」と知らせた。「戻る」で替わったアドレスは、作品に戻す。
    pub fn stayed(&mut self) -> Vec<Step> {
        if self.pending.take().is_some()
            && let Here::Work(name) = &self.here
        {
            return vec![Step::Address {
                target: Some(name.clone()),
                history: History::Replace,
            }];
        }
        Vec::new()
    }

    /// 作品の画面が「閉じる流れが済んだ」と知らせ、手放す番になった。
    ///
    /// `current` は、知らせた画面がいま出している作品の画面であるとき真。`can_release` は、知らせてから今までの間に
    /// 打った字や変換の途中の字が無く、手放してよいとき真。
    pub fn release(&mut self, current: bool, can_release: bool) -> Vec<Step> {
        if !current || !matches!(self.here, Here::Work(_)) {
            return Vec::new();
        }
        let Some(pending) = self.pending.take() else {
            return Vec::new();
        };
        // 知らせてから手放すまでの間に、打った字や変換の途中の字があれば、もう一度済ませてから
        if !can_release {
            self.pending = Some(pending);
            return vec![Step::Leave];
        }
        self.arrive(pending.target, pending.pushes)
    }

    /// 行き先に着く。作品の画面を手放したあと、または本棚から作品を開くとき。
    fn arrive(&mut self, target: Option<String>, pushes: bool) -> Vec<Step> {
        let mut steps = Vec::new();
        if pushes {
            steps.push(Step::Address {
                target: target.clone(),
                history: History::Push,
            });
        }
        self.renewing = false;
        self.here = Here::of(target.clone());
        steps.push(Step::Open { target });
        steps
    }

    /// 本棚で「開き直す」が押された。
    pub fn renew_asked(&mut self) {
        self.renewing = true;
    }

    /// 本棚の記録が変わった、または押された。読み直してよいなら真（1度だけ）。
    ///
    /// `settled` は、本棚の記録が保存し終えた、または止まっているとき真。
    pub fn should_reload(&mut self, settled: bool) -> bool {
        if !self.renewing || self.here != Here::Shelf {
            return false;
        }
        if settled {
            self.renewing = false;
        }
        settled
    }
}

/// 切り替えた直後の、連打の続きの押しを断る決まり。
///
/// gpui の Web の層は、押しの数え（`click_count`）をウィンドウに1つだけ持つ。本棚の行を続けて押すと、1回目で
/// 作品が開き、残りの押しは、開いたばかりの本文への2回目・3回目の押しとして届く。本文は2回目で単語を、3回目で
/// 段落を選ぶので、次に打った字が選択を置き換え、書いた原稿が消える（#319）。
///
/// 場所を替えたら [`Carry::moved`] を呼ぶ。あとは、数え直した押し（`click_count == 1`）が来るまで、連打の続き
/// （`click_count > 1`）を [`Carry::accepts`] が断る。間を空けて押し直した押しは、ふつうに効く。
#[derive(Clone, Copy, Debug, Default)]
pub struct Carry {
    /// 場所を替えてから、数え直した押しがまだ来ていない
    waiting: bool,
}

impl Carry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 場所を替えた。
    pub fn moved(&mut self) {
        self.waiting = true;
    }

    /// この押し始めを、画面に届けてよいか。
    pub fn accepts(&mut self, click_count: usize) -> bool {
        if click_count <= 1 {
            self.waiting = false;
        }
        !self.waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(name: &str) -> Option<String> {
        Some(name.to_owned())
    }

    fn address(target: Option<&str>, history: History) -> Step {
        Step::Address {
            target: target.map(str::to_owned),
            history,
        }
    }

    fn open(target: Option<&str>) -> Step {
        Step::Open {
            target: target.map(str::to_owned),
        }
    }

    /// 作品 `name` を開いている。
    fn in_work(name: &str) -> Travel {
        Travel::new(work(name))
    }

    #[test]
    fn starts_where_the_address_points() {
        assert_eq!(*Travel::new(None).here(), Here::Shelf);
        assert_eq!(*in_work("a").here(), Here::Work("a".to_owned()));
        assert!(!in_work("a").is_pending());
    }

    // --- 本棚から ---

    #[test]
    fn shelf_opens_a_work_and_pushes_the_address() {
        let mut travel = Travel::new(None);
        assert_eq!(
            travel.go(work("a"), true),
            [address(Some("a"), History::Push), open(Some("a"))]
        );
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
        assert!(!travel.is_pending());
    }

    #[test]
    fn shelf_opens_a_work_without_pushing_when_the_address_already_moved() {
        // 「進む」では、アドレスはもう替わっている
        let mut travel = Travel::new(None);
        assert_eq!(travel.go(work("a"), false), [open(Some("a"))]);
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
    }

    #[test]
    fn shelf_to_shelf_only_fixes_the_address() {
        let mut travel = Travel::new(None);
        assert_eq!(
            travel.go(None, true),
            [address(None, History::Replace)],
            "押しても足さない"
        );
        assert_eq!(*travel.here(), Here::Shelf);
    }

    #[test]
    fn repeated_asks_for_the_open_work_open_it_once_and_then_stay() {
        // 1回目で作品に入る。2回目からは同じ作品なので、残る
        let mut travel = Travel::new(None);
        assert_eq!(travel.go(work("a"), true).len(), 2);
        for _ in 0..9 {
            assert_eq!(
                travel.go(work("a"), true),
                [Step::Stay, address(Some("a"), History::Replace)]
            );
            assert!(!travel.is_pending());
        }
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
    }

    // --- 作品から ---

    #[test]
    fn work_asked_to_go_elsewhere_starts_leaving_and_waits() {
        let mut travel = in_work("a");
        assert_eq!(travel.go(None, true), [Step::Leave]);
        assert!(travel.is_pending());
        // まだ作品のまま。アドレスも足さない
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
    }

    #[test]
    fn released_work_arrives_at_the_ask_and_pushes() {
        let mut travel = in_work("a");
        travel.go(None, true);
        assert_eq!(
            travel.release(true, true),
            [address(None, History::Push), open(None)]
        );
        assert_eq!(*travel.here(), Here::Shelf);
        assert!(!travel.is_pending());
    }

    #[test]
    fn back_button_does_not_push_when_it_arrives() {
        let mut travel = in_work("a");
        travel.go(None, false);
        assert_eq!(travel.release(true, true), [open(None)]);
    }

    #[test]
    fn only_the_last_ask_becomes_the_destination() {
        let mut travel = in_work("a");
        assert_eq!(travel.go(None, true), [Step::Leave]);
        assert_eq!(travel.go(work("b"), false), [Step::Leave]);
        // あとの頼みだけが、行き先と足し方を決める
        assert_eq!(travel.release(true, true), [open(Some("b"))]);
        assert_eq!(*travel.here(), Here::Work("b".to_owned()));
    }

    #[test]
    fn asking_for_the_same_work_while_leaving_cancels_the_leaving() {
        // 保存を待つ間に「戻る」を押してすぐ「進む」を押す
        let mut travel = in_work("a");
        travel.go(None, false);
        assert!(travel.is_pending());
        assert_eq!(
            travel.go(work("a"), false),
            [Step::Stay, address(Some("a"), History::Replace)]
        );
        assert!(!travel.is_pending());
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
        // 遅れて閉じる知らせが届いても、動かない
        assert_eq!(travel.release(true, true), []);
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
    }

    #[test]
    fn asking_for_the_same_work_without_leaving_still_fixes_the_address() {
        let mut travel = in_work("a");
        assert_eq!(
            travel.go(work("a"), true),
            [Step::Stay, address(Some("a"), History::Replace)]
        );
    }

    #[test]
    fn unsaved_or_composing_text_sends_it_back_to_leaving() {
        let mut travel = in_work("a");
        travel.go(None, true);
        // 知らせてから手放すまでの間に字が入った。頼みは残したまま、もう一度閉じる流れへ
        assert_eq!(travel.release(true, false), [Step::Leave]);
        assert!(travel.is_pending());
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
        // 今度は済んだ。最初の頼みのまま着く
        assert_eq!(
            travel.release(true, true),
            [address(None, History::Push), open(None)]
        );
    }

    #[test]
    fn a_late_ask_while_retrying_replaces_the_destination() {
        let mut travel = in_work("a");
        travel.go(None, true);
        travel.release(true, false);
        travel.go(work("b"), true);
        assert_eq!(
            travel.release(true, true),
            [address(Some("b"), History::Push), open(Some("b"))]
        );
    }

    #[test]
    fn release_from_an_old_screen_does_nothing() {
        let mut travel = in_work("a");
        travel.go(None, true);
        // 知らせた画面が、いま出している画面ではない
        assert_eq!(travel.release(false, true), []);
        assert!(travel.is_pending(), "頼みは残る");
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
    }

    #[test]
    fn release_without_an_ask_does_nothing() {
        let mut travel = in_work("a");
        assert_eq!(travel.release(true, true), []);
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
    }

    #[test]
    fn release_on_the_shelf_does_nothing() {
        let mut travel = Travel::new(None);
        assert_eq!(travel.release(true, true), []);
    }

    #[test]
    fn repeated_presses_of_the_shelf_button_arrive_on_the_shelf_once() {
        let mut travel = in_work("a");
        for _ in 0..10 {
            assert_eq!(travel.go(None, true), [Step::Leave]);
        }
        // 閉じる知らせは、画面ごとに1度。着いたあとの2度目は、何もしない
        assert_eq!(
            travel.release(true, true),
            [address(None, History::Push), open(None)]
        );
        assert_eq!(travel.release(true, true), []);
        assert_eq!(*travel.here(), Here::Shelf);
    }

    #[test]
    fn back_then_forward_while_saving_ends_on_the_work() {
        // 「戻る」で本棚へ、まだ保存中に「進む」で作品へ。何度重ねても、最後の頼みで決まる
        let mut travel = in_work("a");
        for _ in 0..5 {
            assert_eq!(travel.go(None, false), [Step::Leave]);
            assert_eq!(
                travel.go(work("a"), false),
                [Step::Stay, address(Some("a"), History::Replace)]
            );
        }
        assert!(!travel.is_pending());
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
    }

    #[test]
    fn address_pushes_only_for_asks_that_were_pressed() {
        // 押した頼みだけがアドレスを足す。「戻る」「進む」は足さない（履歴の数が合う）
        for pressed in [true, false] {
            let mut travel = in_work("a");
            travel.go(work("b"), pressed);
            let steps = travel.release(true, true);
            assert_eq!(steps.contains(&address(Some("b"), History::Push)), pressed);
            assert_eq!(steps.last(), Some(&open(Some("b"))));
        }
    }

    // --- 残る知らせ ---

    #[test]
    fn stayed_after_a_pending_ask_puts_the_address_back_on_the_work() {
        // 保存できなくて、作品に残った。「戻る」で替わったアドレスを、作品に戻す
        let mut travel = in_work("a");
        travel.go(None, false);
        assert_eq!(travel.stayed(), [address(Some("a"), History::Replace)]);
        assert!(!travel.is_pending());
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
    }

    #[test]
    fn stayed_without_a_pending_ask_changes_nothing() {
        let mut travel = in_work("a");
        assert_eq!(travel.stayed(), []);
        let mut travel = Travel::new(None);
        assert_eq!(travel.stayed(), []);
    }

    #[test]
    fn can_ask_again_after_staying() {
        let mut travel = in_work("a");
        travel.go(None, true);
        travel.stayed();
        assert_eq!(travel.go(None, true), [Step::Leave]);
        assert_eq!(
            travel.release(true, true),
            [address(None, History::Push), open(None)]
        );
    }

    // --- 行き来を重ねる ---

    #[test]
    fn shelf_work_shelf_work_round_trip() {
        let mut travel = Travel::new(None);
        travel.go(work("a"), true);
        travel.go(None, true);
        travel.release(true, true);
        assert_eq!(*travel.here(), Here::Shelf);
        travel.go(work("b"), true);
        assert_eq!(*travel.here(), Here::Work("b".to_owned()));
        travel.go(work("a"), true);
        travel.release(true, true);
        assert_eq!(*travel.here(), Here::Work("a".to_owned()));
    }

    #[test]
    fn arriving_on_the_shelf_clears_a_stale_ask() {
        // 本棚に着いてからの頼みは、前の頼みを引き継がない
        let mut travel = in_work("a");
        travel.go(None, true);
        travel.release(true, true);
        assert!(!travel.is_pending());
        travel.go(work("b"), false);
        assert!(!travel.is_pending());
    }

    // --- 開き直し ---

    #[test]
    fn renew_reloads_once_when_the_shelf_record_has_settled() {
        let mut travel = Travel::new(None);
        assert!(!travel.should_reload(true), "頼まれていない");
        travel.renew_asked();
        assert!(!travel.should_reload(false), "保存し終えるまで待つ");
        assert!(travel.should_reload(true));
        assert!(!travel.should_reload(true), "1度だけ");
    }

    #[test]
    fn renew_is_ignored_inside_a_work() {
        let mut travel = in_work("a");
        travel.renew_asked();
        assert!(!travel.should_reload(true));
    }

    #[test]
    fn renew_is_dropped_when_a_work_is_opened() {
        let mut travel = Travel::new(None);
        travel.renew_asked();
        travel.go(work("a"), true);
        travel.go(None, true);
        travel.release(true, true);
        assert!(!travel.should_reload(true), "作品を開いたら、頼みは消える");
    }

    // --- 切り替えた直後の連打 ---

    #[test]
    fn carry_accepts_any_press_before_moving() {
        let mut carry = Carry::new();
        for count in [1, 2, 3, 10] {
            assert!(carry.accepts(count), "{count}回目");
        }
    }

    #[test]
    fn carry_refuses_the_rest_of_a_mash_after_moving_then_accepts_a_fresh_press() {
        let mut carry = Carry::new();
        carry.moved();
        for count in [2, 3, 10] {
            assert!(!carry.accepts(count), "{count}回目の続きは断る");
        }
        assert!(carry.accepts(1), "数え直した押しは受ける");
        assert!(carry.accepts(2), "間を空けて押し直したあとの2回押しは効く");
        assert!(carry.accepts(3));
    }

    #[test]
    fn carry_keeps_refusing_after_moving_twice_until_a_fresh_press() {
        let mut carry = Carry::new();
        carry.moved();
        assert!(!carry.accepts(2));
        carry.moved();
        assert!(!carry.accepts(3));
        assert!(carry.accepts(1));
        assert!(carry.accepts(2));
    }
}
