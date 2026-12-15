//! この crate が返すエラー。
//!
//! 理由は大まかな分類だけにする。復号や署名の確認が失敗した理由を細かく返すと、
//! 攻撃する側の手がかりになるため、「認証に失敗した」の1つにまとめている。

use core::fmt;

/// 暗号の処理で起きるエラー。どの入力でもパニックせず、このエラーで返す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// 入力の長さが、決まった形と合わない（短すぎる、長すぎる、大きさの単位が違う）
    InvalidLength,
    /// 入力が大きすぎる。壊れた入力や、長さを偽った入力で、メモリを使い切らせないための上限
    TooLarge,
    /// 形式の版や中身の並びが知らないもの
    InvalidFormat,
    /// 認証に失敗した。鍵・作品・端末・番号・種類のどれかが違うか、中身が書き換えられている
    Authentication,
    /// 展開に失敗した（認証を通った後でも、書き込んだ側の不具合で起こりうる）
    Decompress,
    /// 端末ごとの番号が前に使った値以下。nonce を使い回さないために、封じるのを断った
    CounterReused,
    /// 端末ごとの番号が最大に達した
    CounterExhausted,
    /// 鍵として正しくない（長さ、または点・鍵の検査に通らない）
    InvalidKey,
    /// 署名が正しくない。ML-DSA と Ed25519 の、どちらか一方でも通らなければこうなる
    InvalidSignature,
    /// 文脈の文字列が長すぎる、または空
    InvalidContext,
    /// 復元コードの語の数が24でない
    RecoveryWordCount,
    /// 復元コードに、単語の一覧に無い語、または2つ以上に当てはまる語がある
    RecoveryUnknownWord,
    /// 復元コードの検査の値が合わない（打ち間違い）
    RecoveryChecksum,
    /// 乱数が取れなかった
    Random,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Error::InvalidLength => "入力の長さが合いません",
            Error::TooLarge => "入力が大きすぎます",
            Error::InvalidFormat => "形式が正しくありません",
            Error::Authentication => "認証に失敗しました",
            Error::Decompress => "展開に失敗しました",
            Error::CounterReused => "端末ごとの番号が前の値以下です",
            Error::CounterExhausted => "端末ごとの番号が最大に達しました",
            Error::InvalidKey => "鍵が正しくありません",
            Error::InvalidSignature => "署名が正しくありません",
            Error::InvalidContext => "文脈の文字列が正しくありません",
            Error::RecoveryWordCount => "復元コードは24語です",
            Error::RecoveryUnknownWord => "復元コードに、一覧に無い語があります",
            Error::RecoveryChecksum => "復元コードの検査が合いません。打ち間違いがあります",
            Error::Random => "乱数が取れませんでした",
        })
    }
}

impl core::error::Error for Error {}

/// この crate の `Result`。
pub type Result<T> = core::result::Result<T, Error>;
