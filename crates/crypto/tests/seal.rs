//! 記録・まとめの封じ方と、作品の鍵の包み方の動作。

mod common;

use common::os_rng;
use crypto::seal::{Kind, MAX_PLAINTEXT, Opener, Sealer};
use crypto::wrap::{WRAPPED_LEN, unwrap_work_key, wrap_work_key};
use crypto::{DeviceId, Error, MasterKey, WorkId, WorkKey};

const WORK: WorkId = WorkId::from_bytes([1; 16]);
const OTHER_WORK: WorkId = WorkId::from_bytes([2; 16]);
const DEVICE: DeviceId = DeviceId::from_bytes([10; 16]);
const OTHER_DEVICE: DeviceId = DeviceId::from_bytes([11; 16]);

fn key(byte: u8) -> WorkKey {
    WorkKey::from_bytes([byte; 32])
}

fn japanese(chars: usize) -> Vec<u8> {
    "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。"
        .chars()
        .cycle()
        .take(chars)
        .collect::<String>()
        .into_bytes()
}

/// 圧縮しにくい（ほぼ乱数の）バイト列。
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x1234_5678_9abc_def0u64;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
}

#[test]
fn round_trip_for_every_kind_and_size() {
    for kind in [Kind::Record, Kind::Snapshot, Kind::Account] {
        let mut sealer = Sealer::new(&key(7), WORK, DEVICE, 0);
        let mut opener = Opener::new(key(7), WORK);
        for plaintext in [
            Vec::new(),
            vec![0u8],
            japanese(15),
            japanese(10_000),
            noise(1),
            noise(495),
            noise(496),
            noise(512),
            noise(65_536),
        ] {
            let (seq, sealed) = sealer.seal_next(kind, &plaintext).unwrap();
            assert_eq!(sealed.len() % kind.block(), 0, "長さは単位の倍数");
            assert_eq!(opener.open(DEVICE, seq, kind, &sealed).unwrap(), plaintext);
        }
    }
}

#[test]
fn record_of_15_chars_is_one_block_of_512_bytes() {
    let mut sealer = Sealer::new(&key(7), WORK, DEVICE, 0);
    let (_, sealed) = sealer.seal_next(Kind::Record, &japanese(15)).unwrap();
    assert_eq!(sealed.len(), 512);
}

#[test]
fn padding_hides_the_length_inside_a_block() {
    let mut sealer = Sealer::new(&key(7), WORK, DEVICE, 0);
    let sizes: Vec<usize> = [0, 1, 20, 100, 300, 486]
        .iter()
        .map(|len| {
            sealer
                .seal_next(Kind::Record, &noise(*len))
                .unwrap()
                .1
                .len()
        })
        .collect();
    // 中身が 486 バイト以下の記録は、すべて 512 バイト（版 1・検査の値 16・中身の頭 9 を足して 512 以内）
    assert!(sizes.iter().all(|size| *size == 512), "{sizes:?}");
    let (_, big) = sealer.seal_next(Kind::Record, &noise(487)).unwrap();
    assert_eq!(big.len(), 1024);
}

#[test]
fn compression_shrinks_japanese_text() {
    let mut sealer = Sealer::new(&key(7), WORK, DEVICE, 0);
    let text = japanese(21_000); // 約 63KB
    let (_, sealed) = sealer.seal_next(Kind::Snapshot, &text).unwrap();
    assert!(
        sealed.len() < text.len() / 4,
        "{} → {}",
        text.len(),
        sealed.len()
    );
}

#[test]
fn opening_needs_the_exact_work_device_seq_kind_and_key() {
    let mut sealer = Sealer::new(&key(7), WORK, DEVICE, 5);
    let (seq, sealed) = sealer.seal_next(Kind::Record, b"secret").unwrap();
    assert_eq!(seq, 5);
    let mut ok = Opener::new(key(7), WORK);
    assert_eq!(
        ok.open(DEVICE, 5, Kind::Record, &sealed).unwrap(),
        b"secret"
    );

    let wrong = [
        (
            "別の鍵",
            Opener::new(key(8), WORK).open(DEVICE, 5, Kind::Record, &sealed),
        ),
        (
            "別の作品",
            Opener::new(key(7), OTHER_WORK).open(DEVICE, 5, Kind::Record, &sealed),
        ),
        ("別の端末", ok.open(OTHER_DEVICE, 5, Kind::Record, &sealed)),
        ("別の番号", ok.open(DEVICE, 6, Kind::Record, &sealed)),
        ("別の番号（前）", ok.open(DEVICE, 4, Kind::Record, &sealed)),
        // 長さの単位が同じ種類（記録とアカウントは 512 バイト）の取り違え
        ("別の種類", ok.open(DEVICE, 5, Kind::Account, &sealed)),
    ];
    for (name, result) in wrong {
        assert_eq!(result, Err(Error::Authentication), "{name}");
    }
}

#[test]
fn swapping_two_sealed_records_is_detected() {
    let mut sealer = Sealer::new(&key(7), WORK, DEVICE, 0);
    let (a, first) = sealer.seal_next(Kind::Record, b"first").unwrap();
    let (b, second) = sealer.seal_next(Kind::Record, b"second").unwrap();
    let mut opener = Opener::new(key(7), WORK);
    assert!(opener.open(DEVICE, a, Kind::Record, &first).is_ok());
    assert!(opener.open(DEVICE, b, Kind::Record, &second).is_ok());
    assert!(opener.open(DEVICE, a, Kind::Record, &second).is_err());
    assert!(opener.open(DEVICE, b, Kind::Record, &first).is_err());
}

#[test]
fn every_single_byte_change_is_detected() {
    let mut sealer = Sealer::new(&key(7), WORK, DEVICE, 0);
    let (seq, sealed) = sealer
        .seal_next(Kind::Record, "原稿の一節".as_bytes())
        .unwrap();
    let mut opener = Opener::new(key(7), WORK);
    for at in 0..sealed.len() {
        let mut bad = sealed.clone();
        bad[at] ^= 0x01;
        assert!(
            opener.open(DEVICE, seq, Kind::Record, &bad).is_err(),
            "{at}バイト目"
        );
    }
}

// ---- nonce を使い回さない

#[test]
fn counter_never_goes_back_or_repeats() {
    let mut sealer = Sealer::new(&key(7), WORK, DEVICE, 10);
    assert_eq!(sealer.next_seq(), 10);
    assert_eq!(
        sealer.seal(Kind::Record, 9, b"x"),
        Err(Error::CounterReused)
    );
    assert!(sealer.seal(Kind::Record, 10, b"x").is_ok());
    assert_eq!(sealer.next_seq(), 11);
    // 同じ番号を、同じ種類でも別の種類でも、2度は使えない
    assert_eq!(
        sealer.seal(Kind::Record, 10, b"y"),
        Err(Error::CounterReused)
    );
    assert_eq!(
        sealer.seal(Kind::Snapshot, 10, b"y"),
        Err(Error::CounterReused)
    );
    // 飛ばすのはよい（同期の層が先に番号を決める場合）
    assert!(sealer.seal(Kind::Record, 20, b"x").is_ok());
    assert_eq!(sealer.next_seq(), 21);
    assert_eq!(
        sealer.seal(Kind::Record, 15, b"x"),
        Err(Error::CounterReused)
    );
}

#[test]
fn counter_is_used_up_before_the_end_and_never_wraps() {
    let mut sealer = Sealer::new(&key(7), WORK, DEVICE, u64::MAX);
    assert_eq!(
        sealer.seal_next(Kind::Record, b"x"),
        Err(Error::CounterExhausted)
    );
    assert_eq!(
        sealer.seal(Kind::Record, u64::MAX, b"x"),
        Err(Error::CounterExhausted)
    );
}

#[test]
fn rejected_input_does_not_burn_a_number_but_ciphertexts_are_all_distinct() {
    let mut sealer = Sealer::new(&key(7), WORK, DEVICE, 0);
    let too_big = vec![0u8; MAX_PLAINTEXT + 1];
    assert_eq!(
        sealer.seal_next(Kind::Record, &too_big),
        Err(Error::TooLarge)
    );
    assert_eq!(sealer.next_seq(), 0);

    // 同じ中身を何度封じても、番号が進み、暗号文は毎回違う（同じ nonce を使っていない）
    let mut seen = std::collections::HashSet::new();
    for expected in 0..2000u64 {
        let (seq, sealed) = sealer.seal_next(Kind::Record, b"same").unwrap();
        assert_eq!(seq, expected);
        assert!(seen.insert(sealed), "同じ暗号文が2度できた");
    }
}

#[test]
fn different_devices_use_different_keys_even_with_the_same_number() {
    let mut a = Sealer::new(&key(7), WORK, DEVICE, 0);
    let mut b = Sealer::new(&key(7), WORK, OTHER_DEVICE, 0);
    let (_, from_a) = a.seal_next(Kind::Record, b"same").unwrap();
    let (_, from_b) = b.seal_next(Kind::Record, b"same").unwrap();
    // 番号・種類・中身が同じでも、端末が違えば鍵が違うので、暗号文が違う
    assert_ne!(from_a[1..], from_b[1..]);
}

// ---- 主鍵による作品の鍵の包み

#[test]
fn work_key_wrap_round_trip() {
    let mut rng = os_rng();
    let master = MasterKey::generate(&mut rng);
    let work_key = WorkKey::generate(&mut rng);
    let wrapped = wrap_work_key(&master, WORK, &work_key, &mut rng).unwrap();
    assert_eq!(wrapped.len(), WRAPPED_LEN);
    let opened = unwrap_work_key(&master, WORK, &wrapped).unwrap();
    assert_eq!(opened.expose_secret(), work_key.expose_secret());
    // 包むたびに別の塩を使うので、同じ鍵でも包みは毎回違う
    let again = wrap_work_key(&master, WORK, &work_key, &mut rng).unwrap();
    assert_ne!(wrapped, again);
}

#[test]
fn work_key_wrap_rejects_wrong_master_wrong_work_and_changes() {
    let mut rng = os_rng();
    let master = MasterKey::generate(&mut rng);
    let work_key = WorkKey::generate(&mut rng);
    let wrapped = wrap_work_key(&master, WORK, &work_key, &mut rng).unwrap();
    assert_eq!(
        unwrap_work_key(&MasterKey::generate(&mut rng), WORK, &wrapped).err(),
        Some(Error::Authentication)
    );
    assert_eq!(
        unwrap_work_key(&master, OTHER_WORK, &wrapped).err(),
        Some(Error::Authentication)
    );
    for at in 0..wrapped.len() {
        let mut bad = wrapped.clone();
        bad[at] ^= 0x80;
        assert!(
            unwrap_work_key(&master, WORK, &bad).is_err(),
            "{at}バイト目"
        );
    }
}

#[test]
fn sealed_work_data_opens_with_an_unwrapped_key() {
    // 流れ全体：主鍵 → 作品の鍵を包む → 開ける → 原稿を封じる・開ける
    let mut rng = os_rng();
    let master = MasterKey::generate(&mut rng);
    let work_key = WorkKey::generate(&mut rng);
    let wrapped = wrap_work_key(&master, WORK, &work_key, &mut rng).unwrap();
    let (_, sealed) = Sealer::new(&work_key, WORK, DEVICE, 0)
        .seal_next(Kind::Record, "本文".as_bytes())
        .unwrap();
    let recovered = unwrap_work_key(&master, WORK, &wrapped).unwrap();
    assert_eq!(
        Opener::new(recovered, WORK)
            .open(DEVICE, 0, Kind::Record, &sealed)
            .unwrap(),
        "本文".as_bytes()
    );
}
