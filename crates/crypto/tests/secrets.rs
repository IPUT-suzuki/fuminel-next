//! 秘密の値は、`Debug` で中身を出さず、使い終えたらメモリを消す。

mod common;

use common::os_rng;
use crypto::recovery::RecoveryCode;
use crypto::{MasterKey, SharedSecret, WorkKey, exchange, seal, sign};
use zeroize::{Zeroize, ZeroizeOnDrop};

fn assert_wipes_on_drop<T: ZeroizeOnDrop>() {}

#[test]
fn every_secret_type_wipes_itself_when_dropped() {
    assert_wipes_on_drop::<MasterKey>();
    assert_wipes_on_drop::<WorkKey>();
    assert_wipes_on_drop::<SharedSecret>();
    assert_wipes_on_drop::<exchange::SecretKey>();
    assert_wipes_on_drop::<sign::SecretKey>();
    assert_wipes_on_drop::<RecoveryCode>();
}

#[test]
fn zeroize_clears_the_bytes() {
    let mut key = MasterKey::from_bytes([0xAB; 32]);
    assert_eq!(key.expose_secret(), &[0xAB; 32]);
    key.zeroize();
    assert_eq!(key.expose_secret(), &[0; 32]);
    let mut key = WorkKey::from_bytes([0xCD; 32]);
    key.zeroize();
    assert_eq!(key.expose_secret(), &[0; 32]);
}

#[test]
fn debug_never_shows_secret_bytes() {
    let mut rng = os_rng();
    let master = MasterKey::from_bytes([0xAB; 32]);
    let work = WorkKey::from_bytes([0xCD; 32]);
    let (kem_secret, kem_public) = exchange::SecretKey::generate(&mut rng);
    let (sig_secret, sig_public) = sign::SecretKey::generate(&mut rng);
    let (_, shared) = exchange::encapsulate(&kem_public, &mut rng);
    let recovery = RecoveryCode::from_entropy([0x11; 32]);
    let sealer = seal::Sealer::new(
        &work,
        crypto::WorkId::from_bytes([1; 16]),
        crypto::DeviceId::from_bytes([2; 16]),
        0,
    );
    let opener = seal::Opener::new(
        WorkKey::from_bytes([0xCD; 32]),
        crypto::WorkId::from_bytes([1; 16]),
    );

    let texts = [
        format!("{master:?}"),
        format!("{work:?}"),
        format!("{shared:?}"),
        format!("{kem_secret:?} {kem_public:?}"),
        format!("{sig_secret:?} {sig_public:?}"),
        format!("{recovery:?}"),
        format!("{sealer:?}"),
        format!("{opener:?}"),
        format!("{master:#?} {work:#?} {shared:#?} {kem_secret:#?} {sig_secret:#?} {recovery:#?}"),
    ];
    let secrets = [
        "171".to_string(), // 0xAB
        "205".to_string(), // 0xCD
        format!("{:?}", kem_secret.expose_seed()),
        format!("{:?}", sig_secret.expose_seed()),
        format!("{:?}", shared.expose_secret()),
        "abandon".to_string(),
    ];
    for text in &texts {
        for secret in &secrets {
            assert!(
                !text.contains(secret.as_str()),
                "{text} に {secret} が含まれる"
            );
        }
        for byte_dump in ["0xab", "0xAB", "[171", "abababab", "cdcdcdcd"] {
            assert!(!text.to_lowercase().contains(byte_dump), "{text}");
        }
    }
    assert!(format!("{master:?}").contains("<秘密>"));
    assert!(format!("{recovery:?}").contains("<秘密>"));
}
