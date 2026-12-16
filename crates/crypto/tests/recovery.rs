//! 24語の復元コード。BIP-0039 の公式の試験データ（`tests/vectors/bip39-trezor.txt`）と、
//! 日本語の入力方式で打たれたときの読み取り。

mod common;

use common::{SeedRng, os_rng, read_vectors, unhex};
use crypto::Error;
use crypto::recovery::{RecoveryCode, WORD_COUNT, word_list};
use sha2::{Digest, Sha256};

#[test]
fn word_list_is_the_official_bip39_english_list() {
    let words = word_list();
    assert_eq!(words.len(), 2048);
    let digest = hex::encode(Sha256::digest(include_bytes!("../src/bip39_english.txt")));
    assert_eq!(
        digest,
        "2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda"
    );
    assert!(
        words.windows(2).all(|pair| pair[0] < pair[1]),
        "辞書順で重複なし"
    );
    assert!(
        words
            .iter()
            .all(|w| (3..=8).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_lowercase()))
    );
}

/// 4文字の接頭辞の入力を許す前提：先頭4文字で語が1つに決まる。
#[test]
fn first_four_letters_identify_every_word() {
    let mut seen = std::collections::HashSet::new();
    for word in word_list() {
        let prefix: String = word.chars().take(4).collect();
        assert!(seen.insert(prefix.clone()), "{prefix} が複数の語の先頭");
    }
}

#[test]
fn official_vectors_256_bit() {
    let mut checked = 0;
    for line in read_vectors("bip39-trezor.txt").lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let (entropy, words) = line.split_once(' ').unwrap();
        let entropy = unhex(entropy);
        if words.split(' ').count() != WORD_COUNT {
            // 12語・18語は、この crate では受け付けない
            assert_eq!(
                RecoveryCode::parse(words).err(),
                Some(Error::RecoveryWordCount)
            );
            continue;
        }
        let code = RecoveryCode::from_entropy(entropy.clone().try_into().unwrap());
        assert_eq!(code.to_words().as_str(), words);
        let parsed = RecoveryCode::parse(words).unwrap();
        assert_eq!(
            parsed.master_key().expose_secret(),
            code.master_key().expose_secret()
        );
        assert_eq!(parsed.to_words().as_str(), words);
        checked += 1;
    }
    assert_eq!(checked, 8, "256 ビットの公式データは8件");
}

#[test]
fn generated_code_round_trips_and_is_random() {
    let mut rng = os_rng();
    let a = RecoveryCode::generate(&mut rng);
    let b = RecoveryCode::generate(&mut rng);
    assert_ne!(a.to_words().as_str(), b.to_words().as_str());
    let words = a.to_words();
    assert_eq!(words.split(' ').count(), WORD_COUNT);
    let parsed = RecoveryCode::parse(&words).unwrap();
    assert_eq!(
        parsed.master_key().expose_secret(),
        a.master_key().expose_secret()
    );
    assert_ne!(
        a.master_key().expose_secret(),
        b.master_key().expose_secret()
    );
    // 乱数をそのまま使う（固定の乱数なら、固定のコード）
    let mut fixed = SeedRng::new(vec![0u8; 32]);
    assert!(
        RecoveryCode::generate(&mut fixed)
            .to_words()
            .starts_with("abandon abandon")
    );
}

fn sample() -> String {
    // BIP-0039 の公式データの、256 ビットが全部 0 のもの
    let code = RecoveryCode::from_entropy([0; 32]);
    code.to_words().to_string()
}

#[test]
fn accepts_how_japanese_users_type() {
    let words = sample();
    assert!(words.ends_with("art"));
    let expected = RecoveryCode::parse(&words).unwrap().master_key();
    let same = |input: &str| {
        assert_eq!(
            RecoveryCode::parse(input)
                .unwrap()
                .master_key()
                .expose_secret(),
            expected.expose_secret(),
            "{input}"
        );
    };
    same(&words.to_uppercase());
    same(&words.replace(' ', "\n"));
    same(&words.replace(' ', "　")); // 全角の空白
    same(&words.replace(' ', ", "));
    same(&words.replace(' ', "、"));
    same(&format!("  {words}  "));
    // 全角の英字
    let wide: String = words
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() {
                char::from_u32(u32::from(c) + 0xFEE0).unwrap()
            } else {
                c
            }
        })
        .collect();
    assert_ne!(wide, words);
    same(&wide);
    // 先頭4文字だけ
    let short: Vec<String> = words
        .split(' ')
        .map(|w| w.chars().take(4).collect())
        .collect();
    same(&short.join(" "));
}

#[test]
fn rejects_wrong_input_with_a_clear_reason() {
    let words = sample();
    let parts: Vec<&str> = words.split(' ').collect();
    // 語の数
    assert_eq!(
        RecoveryCode::parse("").err(),
        Some(Error::RecoveryWordCount)
    );
    assert_eq!(
        RecoveryCode::parse(&parts[..23].join(" ")).err(),
        Some(Error::RecoveryWordCount)
    );
    assert_eq!(
        RecoveryCode::parse(&format!("{words} abandon")).err(),
        Some(Error::RecoveryWordCount)
    );
    // 一覧に無い語・3文字以下の接頭辞・ひらがな
    for bad in ["zzzzzz", "aba", "あばんどん", "abandonn", "aband0n"] {
        let mut changed = parts.clone();
        changed[3] = bad;
        assert_eq!(
            RecoveryCode::parse(&changed.join(" ")).err(),
            Some(Error::RecoveryUnknownWord),
            "{bad}"
        );
    }
    // 検査の値：最後の語を、別の語に替える（正しい語どうしでも、検査が合わない）
    let mut changed = parts.clone();
    changed[23] = "zoo";
    assert_eq!(
        RecoveryCode::parse(&changed.join(" ")).err(),
        Some(Error::RecoveryChecksum)
    );
}

/// 1語を別の語に替えると、検査の 8 ビットで約 255/256 が見つかる。
///
/// 決まったコードで、1語だけ違う打ち間違いをすべて試すので、結果は毎回同じになる。
#[test]
fn single_word_typos_are_caught_by_the_checksum() {
    let entropy = Sha256::digest("1語の打ち間違い").into();
    let words = RecoveryCode::from_entropy(entropy).to_words().to_string();
    let parts: Vec<&str> = words.split(' ').collect();
    let (mut missed, mut total) = (0, 0);
    for position in 0..WORD_COUNT {
        for word in word_list().iter().filter(|word| **word != parts[position]) {
            let mut changed = parts.clone();
            changed[position] = word;
            total += 1;
            match RecoveryCode::parse(&changed.join(" ")) {
                Ok(_) => missed += 1,
                Err(error) => assert_eq!(error, Error::RecoveryChecksum),
            }
        }
    }
    assert_eq!(total, WORD_COUNT * 2047);
    assert!(missed * 200 < total, "見逃し {missed}/{total}");
}
