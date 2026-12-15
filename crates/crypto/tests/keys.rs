//! 鍵の受け渡し（ML-KEM-768 + X25519）と、署名（ML-DSA-65 + Ed25519）の動作。

mod common;

use common::os_rng;
use crypto::{Error, exchange, sign};
use sign::Purpose;

// ---------------------------------------------------------------- 鍵の受け渡し

#[test]
fn exchange_shared_secret_matches_on_both_sides() {
    let mut rng = os_rng();
    let (secret, public) = exchange::SecretKey::generate(&mut rng);
    let (ct, sender) = exchange::encapsulate(&public, &mut rng);
    assert_eq!(ct.len(), exchange::CIPHERTEXT_LEN);
    let receiver = secret.decapsulate(&ct).unwrap();
    assert_eq!(sender.expose_secret(), receiver.expose_secret());
    // 別の暗号文からは、別の秘密ができる
    let (_, other) = exchange::encapsulate(&public, &mut rng);
    assert_ne!(sender.expose_secret(), other.expose_secret());
}

#[test]
fn exchange_keys_round_trip_through_bytes() {
    let mut rng = os_rng();
    let (secret, public) = exchange::SecretKey::generate(&mut rng);
    let bytes = public.to_bytes();
    assert_eq!(bytes.len(), exchange::PUBLIC_KEY_LEN);
    assert_eq!(exchange::PublicKey::from_bytes(&bytes).unwrap(), public);
    let restored = exchange::SecretKey::from_seed(*secret.expose_seed());
    assert_eq!(restored.public_key(), public);
}

#[test]
fn exchange_wrong_key_gets_no_secret() {
    let mut rng = os_rng();
    let (_, public) = exchange::SecretKey::generate(&mut rng);
    let (other, _) = exchange::SecretKey::generate(&mut rng);
    let (ct, sender) = exchange::encapsulate(&public, &mut rng);
    // ML-KEM は暗黙の拒否：エラーにせず、別の秘密を返す
    let wrong = other.decapsulate(&ct).unwrap();
    assert_ne!(sender.expose_secret(), wrong.expose_secret());
}

#[test]
fn exchange_rejects_non_contributory_x25519_point() {
    let mut rng = os_rng();
    let (secret, public) = exchange::SecretKey::generate(&mut rng);
    let (mut ct, _) = exchange::encapsulate(&public, &mut rng);
    // X25519 の部分（末尾の 32 バイト）を、位数の小さい点（全部 0）にすり替える
    ct[1088..].fill(0);
    assert_eq!(secret.decapsulate(&ct).err(), Some(Error::Authentication));
}

#[test]
fn exchange_seal_to_round_trip_and_binding() {
    let mut rng = os_rng();
    let (secret, public) = exchange::SecretKey::generate(&mut rng);
    let context = b"fuminel/test/approve-device account=1 device=2";
    let message = [0x5Au8; 32 + 32 + 7];
    let sealed = exchange::seal_to(&public, context, &message, &mut rng).unwrap();
    assert_eq!(
        sealed.len(),
        1 + exchange::CIPHERTEXT_LEN + message.len() + 16
    );
    assert_eq!(
        exchange::open_from(&secret, context, &sealed).unwrap(),
        message
    );

    // 文脈が違う
    assert_eq!(
        exchange::open_from(&secret, b"fuminel/test/other", &sealed).err(),
        Some(Error::Authentication)
    );
    // 別の人の鍵
    let (other, _) = exchange::SecretKey::generate(&mut rng);
    assert_eq!(
        exchange::open_from(&other, context, &sealed).err(),
        Some(Error::Authentication)
    );
    // 1バイトでも変えると開かない（版・鍵の暗号文・暗号文・検査の値のどこでも）
    for at in (0..sealed.len())
        .step_by(7)
        .chain([0, 1, 1088, 1089, 1120, 1121, sealed.len() - 1])
    {
        let mut bad = sealed.clone();
        bad[at] ^= 0x10;
        assert!(
            exchange::open_from(&secret, context, &bad).is_err(),
            "{at}バイト目"
        );
    }
    // 同じ内容でも、送るたびに別の暗号文
    let again = exchange::seal_to(&public, context, &message, &mut rng).unwrap();
    assert_ne!(sealed, again);
}

#[test]
fn exchange_rejects_invalid_public_keys() {
    assert_eq!(
        exchange::PublicKey::from_bytes(&[]).err(),
        Some(Error::InvalidKey)
    );
    assert_eq!(
        exchange::PublicKey::from_bytes(&[0u8; 1215]).err(),
        Some(Error::InvalidKey)
    );
    assert_eq!(
        exchange::PublicKey::from_bytes(&[0u8; 1217]).err(),
        Some(Error::InvalidKey)
    );
    // ML-KEM の公開鍵の係数が範囲外（全部 0xFF）：FIPS 203 の検査に通らない
    assert_eq!(
        exchange::PublicKey::from_bytes(&[0xFFu8; 1216]).err(),
        Some(Error::InvalidKey)
    );
}

// ---------------------------------------------------------------- 署名

fn pair() -> (sign::SecretKey, sign::PublicKey) {
    sign::SecretKey::generate(&mut os_rng())
}

#[test]
fn signature_round_trip_for_every_purpose() {
    let (secret, public) = pair();
    let mut rng = os_rng();
    for purpose in [
        Purpose::Connect,
        Purpose::ApproveDevice,
        Purpose::RemoveDevice,
        Purpose::DeleteAccount,
    ] {
        for message in [&b""[..], b"challenge", &[0u8; 5000]] {
            let sig = secret.sign(purpose, message, &mut rng).unwrap();
            assert_eq!(sig.len(), sign::SIGNATURE_LEN);
            public.verify(purpose, message, &sig).unwrap();
        }
    }
}

#[test]
fn signature_is_bound_to_purpose_message_and_key() {
    let (secret, public) = pair();
    let (_, other_public) = pair();
    let mut rng = os_rng();
    let sig = secret.sign(Purpose::Connect, b"nonce-1", &mut rng).unwrap();
    assert!(public.verify(Purpose::Connect, b"nonce-1", &sig).is_ok());
    assert_eq!(
        public.verify(Purpose::ApproveDevice, b"nonce-1", &sig),
        Err(Error::InvalidSignature)
    );
    assert_eq!(
        public.verify(Purpose::Connect, b"nonce-2", &sig),
        Err(Error::InvalidSignature)
    );
    assert_eq!(
        other_public.verify(Purpose::Connect, b"nonce-1", &sig),
        Err(Error::InvalidSignature)
    );
}

#[test]
fn signature_needs_both_algorithms() {
    let (secret, public) = pair();
    let mut rng = os_rng();
    let sig = secret.sign(Purpose::Connect, b"m", &mut rng).unwrap();
    // ML-DSA の部分だけが壊れている
    let mut bad_ml = sig;
    bad_ml[100] ^= 1;
    assert_eq!(
        public.verify(Purpose::Connect, b"m", &bad_ml),
        Err(Error::InvalidSignature)
    );
    // Ed25519 の部分だけが壊れている
    let mut bad_ed = sig;
    bad_ed[3309 + 10] ^= 1;
    assert_eq!(
        public.verify(Purpose::Connect, b"m", &bad_ed),
        Err(Error::InvalidSignature)
    );
    // 別の鍵の、正しい片方に置き換える
    let (other, _) = pair();
    let other_sig = other.sign(Purpose::Connect, b"m", &mut rng).unwrap();
    let mut mixed = sig;
    mixed[..3309].copy_from_slice(&other_sig[..3309]);
    assert_eq!(
        public.verify(Purpose::Connect, b"m", &mixed),
        Err(Error::InvalidSignature)
    );
    let mut mixed = sig;
    mixed[3309..].copy_from_slice(&other_sig[3309..]);
    assert_eq!(
        public.verify(Purpose::Connect, b"m", &mixed),
        Err(Error::InvalidSignature)
    );
}

#[test]
fn signature_keys_round_trip_through_bytes() {
    let (secret, public) = pair();
    assert_eq!(public.to_bytes().len(), sign::PUBLIC_KEY_LEN);
    assert_eq!(
        sign::PublicKey::from_bytes(&public.to_bytes()).unwrap(),
        public
    );
    let restored = sign::SecretKey::from_seed(*secret.expose_seed());
    assert_eq!(restored.public_key(), public);
    let sig = restored
        .sign(Purpose::Connect, b"m", &mut os_rng())
        .unwrap();
    assert!(public.verify(Purpose::Connect, b"m", &sig).is_ok());
}

#[test]
fn ml_dsa_part_is_hedged_and_ed25519_part_is_deterministic() {
    let (secret, _) = pair();
    let mut rng = os_rng();
    let a = secret.sign(Purpose::Connect, b"m", &mut rng).unwrap();
    let b = secret.sign(Purpose::Connect, b"m", &mut rng).unwrap();
    assert_ne!(a[..3309], b[..3309], "ML-DSA は乱数を混ぜる");
    assert_eq!(a[3309..], b[3309..], "Ed25519（RFC 8032）は決定的");
}

#[test]
fn signature_public_key_rejects_bad_bytes() {
    assert_eq!(
        sign::PublicKey::from_bytes(&[]).err(),
        Some(Error::InvalidKey)
    );
    assert_eq!(
        sign::PublicKey::from_bytes(&[0u8; 1983]).err(),
        Some(Error::InvalidKey)
    );
    assert_eq!(
        sign::PublicKey::from_bytes(&[0u8; 1985]).err(),
        Some(Error::InvalidKey)
    );
    // Ed25519 の公開鍵が曲線上の点でない：y を小さい値から探して、そうなるものを使う
    let invalid_y = (2u8..200)
        .find(|y| {
            let mut bytes = [0u8; 32];
            bytes[0] = *y;
            ed25519_dalek::VerifyingKey::from_bytes(&bytes).is_err()
        })
        .expect("曲線上にない y がある");
    let (_, public) = pair();
    let mut bytes = public.to_bytes();
    bytes[1952..].fill(0);
    bytes[1952] = invalid_y;
    assert_eq!(
        sign::PublicKey::from_bytes(&bytes).err(),
        Some(Error::InvalidKey)
    );
}

#[test]
fn 空の文脈では包まず開けもしない() {
    let mut rng = os_rng();
    let (secret, public) = exchange::SecretKey::generate(&mut rng);
    let sealed = exchange::seal_to(&public, b"", b"x", &mut rng);
    assert_eq!(sealed.err(), Some(Error::InvalidContext));
    let opened = exchange::open_from(&secret, b"", &[0; 2000]);
    assert_eq!(opened.err(), Some(Error::InvalidContext));
}
