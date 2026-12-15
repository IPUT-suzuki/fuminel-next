//! 暗号の操作の時間を、この機械（ネイティブ）で測る。サーバー側の費用の目安になる。
//! ブラウザ（wasm）の時間は `spikes/crypto-bench` で測る。
//!
//! 使い方：`cargo run --release -p crypto --example crypto_time`

use std::hint::black_box;
use std::time::Instant;

use crypto::seal::{Kind, Opener, Sealer};
use crypto::sign::{Purpose, SecretKey};
use crypto::{DeviceId, WorkId, WorkKey, exchange};
use rand_core::UnwrapErr;

/// 1バッチが 50 ミリ秒以上になる回数でバッチを繰り返し、中央値（1回あたり、マイクロ秒）を返す。
fn measure(mut body: impl FnMut()) -> f64 {
    let mut iters = 1u32;
    loop {
        let start = Instant::now();
        for _ in 0..iters {
            body();
        }
        if start.elapsed().as_millis() >= 50 {
            break;
        }
        iters *= 2;
    }
    let mut samples: Vec<f64> = (0..9)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..iters {
                body();
            }
            start.elapsed().as_secs_f64() * 1e6 / f64::from(iters)
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    samples[4]
}

fn main() {
    let mut rng = UnwrapErr(getrandom::SysRng);
    let text: Vec<u8> = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。"
        .as_bytes()
        .iter()
        .copied()
        .cycle()
        .take(65_536)
        .collect();
    let work = WorkId::from_bytes([1; 16]);
    let device = DeviceId::from_bytes([2; 16]);
    let key = WorkKey::generate(&mut rng);
    let mut rows: Vec<(&str, f64)> = Vec::new();

    let mut sealer = Sealer::new(&key, work, device, 0);
    rows.push((
        "記録を封じる（日本語 80B → 512B）",
        measure(|| {
            black_box(
                sealer
                    .seal_next(Kind::Record, black_box(&text[..80]))
                    .unwrap(),
            );
        }),
    ));
    let (seq, record) = Sealer::new(&key, work, device, 0)
        .seal_next(Kind::Record, &text[..80])
        .unwrap();
    let mut opener = Opener::new(WorkKey::from_bytes(*key.expose_secret()), work);
    rows.push((
        "記録を開ける（日本語 80B → 512B）",
        measure(|| {
            black_box(
                opener
                    .open(device, seq, Kind::Record, black_box(&record))
                    .unwrap(),
            );
        }),
    ));
    rows.push((
        "まとめを封じる（日本語 64KB）",
        measure(|| {
            black_box(sealer.seal_next(Kind::Snapshot, black_box(&text)).unwrap());
        }),
    ));
    let (seq, snapshot) = Sealer::new(&key, work, device, 0)
        .seal_next(Kind::Snapshot, &text)
        .unwrap();
    rows.push((
        "まとめを開ける（日本語 64KB）",
        measure(|| {
            black_box(
                opener
                    .open(device, seq, Kind::Snapshot, black_box(&snapshot))
                    .unwrap(),
            );
        }),
    ));

    let (sign_secret, sign_public) = SecretKey::generate(&mut rng);
    let challenge = [9u8; 32];
    let signature = sign_secret
        .sign(Purpose::Connect, &challenge, &mut rng)
        .unwrap();
    rows.push((
        "署名する（32B、ML-DSA-65 + Ed25519）",
        measure(|| {
            black_box(
                sign_secret
                    .sign(
                        Purpose::Connect,
                        black_box(&challenge),
                        &mut UnwrapErr(getrandom::SysRng),
                    )
                    .unwrap(),
            );
        }),
    ));
    rows.push((
        "署名を確認する（32B、両方）",
        measure(|| {
            sign_public
                .verify(
                    Purpose::Connect,
                    black_box(&challenge),
                    black_box(&signature),
                )
                .unwrap();
        }),
    ));
    let public_bytes = sign_public.to_bytes();
    rows.push((
        "署名の公開鍵を読む",
        measure(|| {
            black_box(crypto::sign::PublicKey::from_bytes(black_box(&public_bytes)).unwrap());
        }),
    ));

    let (kem_secret, kem_public) = exchange::SecretKey::generate(&mut rng);
    let (ct, _) = exchange::encapsulate(&kem_public, &mut rng);
    rows.push((
        "カプセル化する（X-Wing）",
        measure(|| {
            black_box(exchange::encapsulate(
                black_box(&kem_public),
                &mut UnwrapErr(getrandom::SysRng),
            ));
        }),
    ));
    rows.push((
        "カプセル解除する（X-Wing）",
        measure(|| {
            black_box(kem_secret.decapsulate(black_box(&ct)).unwrap());
        }),
    ));

    for (label, micros) in rows {
        if micros >= 1000.0 {
            println!("| {label} | {:.2} ms |", micros / 1000.0);
        } else {
            println!("| {label} | {micros:.1} µs |");
        }
    }
}
