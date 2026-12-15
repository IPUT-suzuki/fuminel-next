//! 壊れた入力・短い入力・長さを偽った入力でも、パニックせずエラーを返す。

mod common;

use aes_gcm::aead::{AeadInOut, Nonce};
use aes_gcm::{Aes256Gcm, KeyInit};
use common::os_rng;
use crypto::recovery::RecoveryCode;
use crypto::seal::{Kind, MAX_PLAINTEXT, Opener, Sealer};
use crypto::wrap::{WRAPPED_LEN, unwrap_work_key};
use crypto::{DeviceId, Error, MasterKey, WorkId, WorkKey, exchange, sign};
use hkdf::Hkdf;
use sha2::Sha256;

const WORK: WorkId = WorkId::from_bytes([1; 16]);
const DEVICE: DeviceId = DeviceId::from_bytes([10; 16]);
const KEY: [u8; 32] = [7; 32];

/// 決まった乱数（試験用の疑似乱数）。
struct Xorshift(u64);

impl Xorshift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| (self.next() >> 32) as u8).collect()
    }
}

/// 認証を通る入れ物を、中身の形を自分で決めて作る。
/// 「認証は通るが、中身の長さの値が嘘」という入力（書いた側の不具合・悪意のある端末）を作るため、
/// 暗号化の鍵の作り方（`seal.rs` の説明）を写している。
fn forge(inner: &[u8], seq: u64) -> Vec<u8> {
    let mut info = b"fuminel/v1/seal-key/aes".to_vec();
    info.extend_from_slice(WORK.as_bytes());
    info.extend_from_slice(DEVICE.as_bytes());
    let mut okm = [0u8; 32];
    Hkdf::<Sha256>::new(None, &KEY)
        .expand(&info, &mut okm)
        .unwrap();
    let cipher = Aes256Gcm::new(&okm.into());
    let mut nonce = [0u8; 12];
    nonce[3] = 1; // Kind::Record
    nonce[4..].copy_from_slice(&seq.to_be_bytes());
    let mut aad = vec![1u8, 1];
    aad.extend_from_slice(WORK.as_bytes());
    aad.extend_from_slice(DEVICE.as_bytes());
    aad.extend_from_slice(&seq.to_be_bytes());
    let mut body = inner.to_vec();
    cipher
        .encrypt_in_place(&Nonce::<Aes256Gcm>::from(nonce), &aad, &mut body)
        .unwrap();
    let mut out = vec![1u8];
    out.extend_from_slice(&body);
    out
}

/// 中身の頭（印・入れた長さ・元の長さ）に、本文と詰め物をつけて、512 バイトの倍数にそろえる。
fn inner(flag: u8, stored: u32, original: u32, data: &[u8], total: usize) -> Vec<u8> {
    let mut out = vec![flag];
    out.extend_from_slice(&stored.to_le_bytes());
    out.extend_from_slice(&original.to_le_bytes());
    out.extend_from_slice(data);
    out.resize(total - 17, 0);
    out
}

fn open_forged(sealed: &[u8]) -> Result<Vec<u8>, Error> {
    Opener::new(WorkKey::from_bytes(KEY), WORK).open(DEVICE, 0, Kind::Record, sealed)
}

#[test]
fn the_forging_helper_matches_the_real_format() {
    // 自作の入れ物が正しければ開く。これが通らないと、以下の「偽の長さ」の試験が意味を持たない
    let good = forge(&inner(0, 5, 5, b"hello", 512), 0);
    assert_eq!(open_forged(&good).unwrap(), b"hello");
    let mut sealer = Sealer::new(&WorkKey::from_bytes(KEY), WORK, DEVICE, 0);
    let (_, real) = sealer.seal_next(Kind::Record, b"hello").unwrap();
    assert_eq!(good.len(), real.len());
}

#[test]
fn lying_length_fields_are_rejected_not_trusted() {
    let cases: Vec<(&str, Vec<u8>, Error)> = vec![
        (
            "入れた長さが入れ物より大きい",
            forge(&inner(0, 1_000_000, 5, b"hello", 512), 0),
            Error::InvalidFormat,
        ),
        (
            "入れた長さが u32 の最大",
            forge(&inner(0, u32::MAX, 5, b"hello", 512), 0),
            Error::InvalidFormat,
        ),
        (
            "入れた長さが元の長さと違う（圧縮なし）",
            forge(&inner(0, 5, 6, b"hello", 512), 0),
            Error::InvalidFormat,
        ),
        (
            "元の長さが上限を超える",
            forge(&inner(0, 5, u32::MAX, b"hello", 512), 0),
            Error::TooLarge,
        ),
        (
            "元の長さが上限より1大きい",
            forge(&inner(0, 5, MAX_PLAINTEXT as u32 + 1, b"hello", 512), 0),
            Error::TooLarge,
        ),
        (
            "知らない圧縮の印",
            forge(&inner(2, 5, 5, b"hello", 512), 0),
            Error::InvalidFormat,
        ),
        (
            "詰め物が 0 でない",
            {
                let mut body = inner(0, 5, 5, b"hello", 512);
                *body.last_mut().unwrap() = 1;
                forge(&body, 0)
            },
            Error::InvalidFormat,
        ),
        ("頭より短い中身", forge(&[0u8; 4], 0), Error::InvalidLength),
        (
            "圧縮の中身が壊れている",
            forge(&inner(1, 5, 100, b"\xff\xff\xff\xff\xff", 512), 0),
            Error::Decompress,
        ),
        (
            "展開すると元の長さより短い",
            {
                let packed = miniz_oxide::deflate::compress_to_vec(b"abc", 6);
                forge(&inner(1, packed.len() as u32, 10, &packed, 512), 0)
            },
            Error::InvalidFormat,
        ),
    ];
    for (name, sealed, expected) in cases {
        assert_eq!(open_forged(&sealed), Err(expected), "{name}");
    }
}

#[test]
fn decompression_bomb_is_stopped_at_the_claimed_length() {
    // 約 20MB の 0 は、数十 KB に縮む。元の長さを小さく偽っても、そこで打ち切る
    let bomb = miniz_oxide::deflate::compress_to_vec(&vec![0u8; 20 * 1024 * 1024], 6);
    assert!(bomb.len() < 60_000);
    let total = (bomb.len() + 26).div_ceil(512) * 512;
    let sealed = forge(&inner(1, bomb.len() as u32, 100, &bomb, total), 0);
    assert_eq!(open_forged(&sealed), Err(Error::TooLarge));
    // 正直な元の長さ（20MB は上限の 16MB を超える）でも断る
    let sealed = forge(
        &inner(1, bomb.len() as u32, 20 * 1024 * 1024, &bomb, total),
        0,
    );
    assert_eq!(open_forged(&sealed), Err(Error::TooLarge));
}

#[test]
fn short_wrong_sized_and_oversized_inputs_return_errors() {
    let mut opener = Opener::new(WorkKey::from_bytes(KEY), WORK);
    let mut open = |bytes: &[u8]| opener.open(DEVICE, 0, Kind::Record, bytes);
    assert_eq!(open(&[]), Err(Error::InvalidLength));
    for len in [1, 2, 16, 17, 25, 26, 100, 511, 513, 1023] {
        assert_eq!(
            open(&vec![1u8; len]),
            Err(Error::InvalidLength),
            "{len}バイト"
        );
    }
    // 長さは合うが、中身が乱数
    assert_eq!(open(&vec![1u8; 512]), Err(Error::Authentication));
    // 版が違う
    assert_eq!(open(&vec![0u8; 512]), Err(Error::InvalidFormat));
    assert_eq!(open(&vec![2u8; 512]), Err(Error::InvalidFormat));
    // 大きすぎる（512 の倍数でも、上限を超えたら読まずに断る）
    assert_eq!(open(&vec![1u8; 20 * 1024 * 1024]), Err(Error::TooLarge));
    // まとめ（4096 バイト単位）の入れ物を、記録として開く
    let mut sealer = Sealer::new(&WorkKey::from_bytes(KEY), WORK, DEVICE, 0);
    let (_, snapshot) = sealer.seal_next(Kind::Snapshot, b"x").unwrap();
    assert_eq!(open(&snapshot[..512]), Err(Error::Authentication));
    assert!(open(&snapshot).is_err());
}

#[test]
fn every_prefix_and_every_extension_of_a_sealed_record_is_an_error() {
    let mut sealer = Sealer::new(&WorkKey::from_bytes(KEY), WORK, DEVICE, 0);
    let (seq, sealed) = sealer
        .seal_next(Kind::Record, "あいうえお".as_bytes())
        .unwrap();
    let mut opener = Opener::new(WorkKey::from_bytes(KEY), WORK);
    for len in 0..sealed.len() {
        assert!(
            opener
                .open(DEVICE, seq, Kind::Record, &sealed[..len])
                .is_err(),
            "{len}"
        );
    }
    for extra in [1, 16, 512] {
        let mut longer = sealed.clone();
        longer.extend(std::iter::repeat_n(0u8, extra));
        assert!(
            opener.open(DEVICE, seq, Kind::Record, &longer).is_err(),
            "+{extra}"
        );
    }
}

#[test]
fn wrapped_work_key_lengths() {
    let master = MasterKey::from_bytes([3; 32]);
    for len in (0..=WRAPPED_LEN + 20).filter(|len| *len != WRAPPED_LEN) {
        assert_eq!(
            unwrap_work_key(&master, WORK, &vec![1u8; len]).err(),
            Some(Error::InvalidLength)
        );
    }
    assert_eq!(
        unwrap_work_key(&master, WORK, &[0u8; WRAPPED_LEN]).err(),
        Some(Error::InvalidFormat)
    );
    assert_eq!(
        unwrap_work_key(&master, WORK, &[1u8; WRAPPED_LEN]).err(),
        Some(Error::Authentication)
    );
}

#[test]
fn exchange_rejects_short_and_wrong_sized_inputs() {
    let mut rng = os_rng();
    let (secret, public) = exchange::SecretKey::generate(&mut rng);
    for len in [0, 1, 1119, 1121, 5000] {
        assert!(
            secret.decapsulate(&vec![9u8; len]).is_err(),
            "鍵の暗号文 {len}"
        );
    }
    let sealed = exchange::seal_to(&public, b"ctx", b"hello", &mut rng).unwrap();
    for len in 0..sealed.len() {
        assert!(
            exchange::open_from(&secret, b"ctx", &sealed[..len]).is_err(),
            "{len}"
        );
    }
    assert_eq!(
        exchange::open_from(&secret, b"ctx", &[0u8; 2000]).err(),
        Some(Error::InvalidFormat)
    );
    // 文脈が長すぎる
    let long = vec![b'x'; exchange::MAX_CONTEXT_LEN + 1];
    assert_eq!(
        exchange::seal_to(&public, &long, b"x", &mut rng).err(),
        Some(Error::InvalidContext)
    );
    assert_eq!(
        exchange::open_from(&secret, &long, &sealed).err(),
        Some(Error::InvalidContext)
    );
}

#[test]
fn signature_verification_rejects_every_wrong_length_and_garbage() {
    let (secret, public) = sign::SecretKey::generate(&mut os_rng());
    let sig = secret
        .sign(sign::Purpose::Connect, b"m", &mut os_rng())
        .unwrap();
    for len in [
        0, 1, 63, 64, 65, 3308, 3309, 3310, 3372, 3374, 4000, 100_000,
    ] {
        assert_eq!(
            public.verify(sign::Purpose::Connect, b"m", &vec![0u8; len]),
            Err(Error::InvalidSignature),
            "{len}バイト"
        );
    }
    for len in 0..sig.len() {
        assert!(
            public
                .verify(sign::Purpose::Connect, b"m", &sig[..len])
                .is_err()
        );
    }
    // 長さは合うが全部 0・全部 0xFF・乱数
    for byte in [0u8, 0xFF] {
        assert!(
            public
                .verify(sign::Purpose::Connect, b"m", &[byte; sign::SIGNATURE_LEN])
                .is_err()
        );
    }
}

#[test]
fn random_garbage_never_panics_in_any_entry_point() {
    let mut rng = Xorshift(0x9E37_79B9_7F4A_7C15);
    let mut opener = Opener::new(WorkKey::from_bytes(KEY), WORK);
    let master = MasterKey::from_bytes([3; 32]);
    let (kem_secret, kem_public) = exchange::SecretKey::generate(&mut os_rng());
    let (_, sig_public) = sign::SecretKey::generate(&mut os_rng());
    for round in 0..300 {
        let len = (rng.next() % 5000) as usize;
        let bytes = rng.bytes(len);
        // 長さを 512 の倍数にして、長さの検査を通す入力も混ぜる
        let aligned = rng.bytes((len / 512 + 1) * 512);
        for input in [&bytes, &aligned] {
            for kind in [Kind::Record, Kind::Snapshot, Kind::Account] {
                let _ = opener.open(DEVICE, rng.next(), kind, input);
            }
            let _ = unwrap_work_key(&master, WORK, input);
            let _ = kem_secret.decapsulate(input);
            let _ = exchange::open_from(&kem_secret, b"c", input);
            let _ = sig_public.verify(sign::Purpose::Connect, input, input);
            let _ = RecoveryCode::parse(&String::from_utf8_lossy(input));
        }
        let _ =
            exchange::PublicKey::from_bytes(&rng.bytes(if round % 2 == 0 { 1216 } else { len }));
        let _ = sign::PublicKey::from_bytes(&rng.bytes(if round % 2 == 0 { 1984 } else { len }));
        // 長さが合う署名（乱数）：ML-DSA の復号で落ちる値を含む
        let _ = sig_public.verify(
            sign::Purpose::Connect,
            b"m",
            &rng.bytes(sign::SIGNATURE_LEN),
        );
        let _ = kem_secret.decapsulate(&rng.bytes(exchange::CIPHERTEXT_LEN));
    }
    drop(kem_public);
}

#[test]
fn recovery_code_parse_rejects_odd_text() {
    for text in [
        "",
        " ",
        "\0",
        "あ",
        "あいうえお かきくけこ",
        "🙂🙂🙂",
        &"abandon ".repeat(1000),
        &"a".repeat(100_000),
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon",
    ] {
        assert!(RecoveryCode::parse(text).is_err(), "{text:.20}");
    }
}
