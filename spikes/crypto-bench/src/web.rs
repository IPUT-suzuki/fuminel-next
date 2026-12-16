//! ブラウザ（wasm）から呼ぶ入口。暗号の部品を1つずつ測る `run` と、20万字の作品を測る `Bench`。

use std::convert::Infallible;
use std::hint::black_box;

use crypto::rand_core::{TryCryptoRng, TryRng};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = performance)]
    fn now() -> f64;

    #[wasm_bindgen(js_namespace = crypto, js_name = getRandomValues)]
    fn get_random_values(buffer: &mut [u8]);
}

/// ブラウザの `crypto.getRandomValues` を使う乱数。
struct BrowserRng;

impl TryRng for BrowserRng {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        let mut bytes = [0u8; 4];
        get_random_values(&mut bytes);
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        let mut bytes = [0u8; 8];
        get_random_values(&mut bytes);
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Infallible> {
        // getRandomValues は 1回 65,536 バイトまで
        for chunk in dest.chunks_mut(65_536) {
            get_random_values(chunk);
        }
        Ok(())
    }
}

impl TryCryptoRng for BrowserRng {}

/// 日本語の文章（圧縮できる、本物の原稿に近い中身）。
#[allow(dead_code)]
fn japanese(len: usize) -> Vec<u8> {
    const TEXT: &str = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。吾輩はここで始めて人間というものを見た。しかもあとで聞くとそれは書生という人間中で一番獰悪な種族であったそうだ。";
    TEXT.as_bytes().iter().copied().cycle().take(len).collect()
}

/// 圧縮できない中身（最悪の場合）。
#[allow(dead_code)]
fn random_bytes(len: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; len];
    BrowserRng.try_fill_bytes(&mut bytes).ok();
    bytes
}

fn time(iters: u32, mut body: impl FnMut()) -> f64 {
    let start = now();
    for _ in 0..iters {
        body();
    }
    now() - start
}

/// `op` を `iters` 回まわし、かかった時間（ミリ秒）の合計を返す。準備の時間は含めない。
/// `size` は封じる中身の長さ（バイト）。
///
/// # Errors
/// 知らない `op`、または処理の失敗。
#[wasm_bindgen]
#[allow(clippy::too_many_lines)]
pub fn run(op: &str, size: usize, iters: u32) -> Result<f64, JsValue> {
    let fail = |e: crypto::Error| JsValue::from_str(&format!("{op}: {e}"));
    let mut rng = BrowserRng;
    let work = crypto::WorkId::from_bytes([1; 16]);
    let device = crypto::DeviceId::from_bytes([2; 16]);
    let elapsed = match op {
        #[cfg(feature = "seal")]
        "seal_record" | "seal_record_random" | "seal_snapshot" | "seal_snapshot_random" => {
            use crypto::seal::{Kind, Sealer};
            let kind = if op.starts_with("seal_record") {
                Kind::Record
            } else {
                Kind::Snapshot
            };
            let data = if op.ends_with("random") {
                random_bytes(size)
            } else {
                japanese(size)
            };
            let key = crypto::WorkKey::generate(&mut rng);
            let mut sealer = Sealer::new(&key, work, device, 0);
            time(iters, || {
                black_box(sealer.seal_next(kind, black_box(&data)).unwrap());
            })
        }
        #[cfg(feature = "seal")]
        "open_record" | "open_record_random" | "open_snapshot" | "open_snapshot_random" => {
            use crypto::seal::{Kind, Opener, Sealer};
            let kind = if op.starts_with("open_record") {
                Kind::Record
            } else {
                Kind::Snapshot
            };
            let data = if op.ends_with("random") {
                random_bytes(size)
            } else {
                japanese(size)
            };
            let key = crypto::WorkKey::generate(&mut rng);
            let (seq, sealed) = Sealer::new(&key, work, device, 0)
                .seal_next(kind, &data)
                .map_err(fail)?;
            let mut opener = Opener::new(key, work);
            // 最初の1回（端末ごとの鍵を作る）は準備に入れる
            opener.open(device, seq, kind, &sealed).map_err(fail)?;
            time(iters, || {
                black_box(opener.open(device, seq, kind, black_box(&sealed)).unwrap());
            })
        }
        #[cfg(feature = "seal")]
        "sealer_new" => {
            let key = crypto::WorkKey::generate(&mut rng);
            time(iters, || {
                black_box(crypto::seal::Sealer::new(black_box(&key), work, device, 0));
            })
        }
        #[cfg(feature = "seal")]
        "wrap_work_key" | "unwrap_work_key" => {
            let master = crypto::MasterKey::generate(&mut rng);
            let work_key = crypto::WorkKey::generate(&mut rng);
            let wrapped =
                crypto::wrap::wrap_work_key(&master, work, &work_key, &mut rng).map_err(fail)?;
            if op == "wrap_work_key" {
                time(iters, || {
                    black_box(
                        crypto::wrap::wrap_work_key(&master, work, &work_key, &mut BrowserRng)
                            .unwrap(),
                    );
                })
            } else {
                time(iters, || {
                    black_box(
                        crypto::wrap::unwrap_work_key(&master, work, black_box(&wrapped)).unwrap(),
                    );
                })
            }
        }
        #[cfg(feature = "kem")]
        "kem_keygen" => time(iters, || {
            black_box(crypto::exchange::SecretKey::generate(&mut BrowserRng));
        }),
        #[cfg(feature = "kem")]
        "kem_encapsulate"
        | "kem_decapsulate"
        | "kem_seal_to"
        | "kem_open_from"
        | "kem_public_key_check" => {
            use crypto::exchange;
            let (secret, public) = exchange::SecretKey::generate(&mut rng);
            let (ct, _) = exchange::encapsulate(&public, &mut rng);
            let sealed =
                exchange::seal_to(&public, b"context", &[7u8; 64], &mut rng).map_err(fail)?;
            let public_bytes = public.to_bytes();
            match op {
                "kem_encapsulate" => time(iters, || {
                    black_box(exchange::encapsulate(black_box(&public), &mut BrowserRng));
                }),
                "kem_decapsulate" => time(iters, || {
                    black_box(secret.decapsulate(black_box(&ct)).unwrap());
                }),
                "kem_seal_to" => time(iters, || {
                    black_box(
                        exchange::seal_to(&public, b"context", &[7u8; 64], &mut BrowserRng)
                            .unwrap(),
                    );
                }),
                "kem_open_from" => time(iters, || {
                    black_box(
                        exchange::open_from(&secret, b"context", black_box(&sealed)).unwrap(),
                    );
                }),
                _ => time(iters, || {
                    black_box(exchange::PublicKey::from_bytes(black_box(&public_bytes)).unwrap());
                }),
            }
        }
        #[cfg(feature = "dsa")]
        "sign_keygen" => time(iters, || {
            black_box(crypto::sign::SecretKey::generate(&mut BrowserRng));
        }),
        #[cfg(feature = "dsa")]
        "sign" | "verify" | "public_key_decode" => {
            use crypto::sign::{Purpose, SecretKey};
            let (secret, public) = SecretKey::generate(&mut rng);
            let challenge = [9u8; 32];
            let signature = secret
                .sign(Purpose::Connect, &challenge, &mut rng)
                .map_err(fail)?;
            let public_bytes = public.to_bytes();
            match op {
                "sign" => time(iters, || {
                    black_box(
                        secret
                            .sign(Purpose::Connect, black_box(&challenge), &mut BrowserRng)
                            .unwrap(),
                    );
                }),
                "verify" => time(iters, || {
                    public
                        .verify(
                            Purpose::Connect,
                            black_box(&challenge),
                            black_box(&signature),
                        )
                        .unwrap();
                }),
                _ => time(iters, || {
                    black_box(
                        crypto::sign::PublicKey::from_bytes(black_box(&public_bytes)).unwrap(),
                    );
                }),
            }
        }
        #[cfg(feature = "recovery")]
        "recovery_generate" | "recovery_parse" | "recovery_master_key" => {
            use crypto::recovery::RecoveryCode;
            let code = RecoveryCode::generate(&mut rng);
            let words = code.to_words();
            match op {
                "recovery_generate" => time(iters, || {
                    black_box(RecoveryCode::generate(&mut BrowserRng).to_words());
                }),
                "recovery_parse" => time(iters, || {
                    black_box(RecoveryCode::parse(black_box(&words)).unwrap());
                }),
                _ => time(iters, || {
                    black_box(code.master_key());
                }),
            }
        }
        _ => return Err(JsValue::from_str(&format!("知らない操作 {op}"))),
    };
    Ok(elapsed)
}

/// 正しさの確認：ブラウザの wasm の中で、封じる→開ける、鍵の受け渡し、署名の往復をして、
/// 全部合えば `true`（試験の `cargo test` と同じ結果が wasm でも出ることの確認）。
#[wasm_bindgen]
#[must_use]
pub fn self_check() -> bool {
    let mut rng = BrowserRng;

    #[cfg(feature = "seal")]
    let sealed_ok = {
        use crypto::seal::{Kind, Opener, Sealer};
        let work = crypto::WorkId::from_bytes([1; 16]);
        let device = crypto::DeviceId::from_bytes([2; 16]);
        let key = crypto::WorkKey::generate(&mut rng);
        let text = japanese(5000);
        Sealer::new(&key, work, device, 0)
            .seal_next(Kind::Record, &text)
            .and_then(|(seq, sealed)| {
                Opener::new(key, work).open(device, seq, Kind::Record, &sealed)
            })
            .is_ok_and(|opened| opened == text)
    };
    #[cfg(not(feature = "seal"))]
    let sealed_ok = true;

    #[cfg(feature = "kem")]
    let kem_ok = {
        use crypto::exchange;
        let (secret, public) = exchange::SecretKey::generate(&mut rng);
        exchange::seal_to(&public, b"c", b"hello", &mut rng)
            .and_then(|sealed| exchange::open_from(&secret, b"c", &sealed))
            .is_ok_and(|opened| opened == b"hello")
    };
    #[cfg(not(feature = "kem"))]
    let kem_ok = true;

    #[cfg(feature = "dsa")]
    let dsa_ok = {
        use crypto::sign::{Purpose, SecretKey};
        let (secret, public) = SecretKey::generate(&mut rng);
        secret
            .sign(Purpose::Connect, b"m", &mut rng)
            .is_ok_and(|sig| {
                public.verify(Purpose::Connect, b"m", &sig).is_ok()
                    && public.verify(Purpose::ApproveDevice, b"m", &sig).is_err()
            })
    };
    #[cfg(not(feature = "dsa"))]
    let dsa_ok = true;

    #[cfg(feature = "recovery")]
    let recovery_ok = {
        use crypto::recovery::RecoveryCode;
        let code = RecoveryCode::generate(&mut rng);
        RecoveryCode::parse(&code.to_words()).is_ok_and(|parsed| {
            parsed.master_key().expose_secret() == code.master_key().expose_secret()
        })
    };
    #[cfg(not(feature = "recovery"))]
    let recovery_ok = true;

    sealed_ok && kem_ok && dsa_ok && recovery_ok
}

/// 20万字の作品。`new` で作り（測らない）、`run` で測る。
#[wasm_bindgen]
pub struct Bench {
    work: crate::Work,
}

#[wasm_bindgen]
impl Bench {
    /// 作品を作り、暗号から開いた結果が書いた作品と同じか確かめる。
    ///
    /// # Errors
    /// 開いた結果が違うとき。
    #[wasm_bindgen(constructor)]
    pub fn new(letters: usize, scenes: usize) -> Result<Bench, JsValue> {
        let work = crate::Work::build(crate::Spec {
            letters,
            scenes,
            tail: crate::TAIL,
        });
        work.check().map_err(|e| JsValue::from_str(&e))?;
        Ok(Bench { work })
    }

    /// 作った作品の、時間ではない数（JSON）。
    #[must_use]
    pub fn facts(&self) -> String {
        let f = self.work.facts();
        let spread = |s: crate::Spread| {
            format!(
                r#"{{"median":{},"p95":{},"max":{}}}"#,
                s.median, s.p95, s.max
            )
        };
        format!(
            r#"{{"letters":{},"paragraphs":{},"scenes":{},"rubies":{},"records":{},"tail":{},"recordBody":{},"recordSealed":{},"snapshotParts":{},"snapshotPacked":{},"snapshotSealed":{},"rebuiltParts":{},"rebuiltSealed":{},"deviceFile":{}}}"#,
            f.letters,
            f.paragraphs,
            f.scenes,
            f.rubies,
            f.records,
            f.tail,
            spread(f.record_body),
            spread(f.record_sealed),
            f.snapshot_parts,
            f.snapshot_packed,
            f.snapshot_sealed,
            f.rebuilt_parts,
            f.rebuilt_sealed,
            f.device_file,
        )
    }

    /// `op` を `iters` 回まわし、かかった時間（ミリ秒）の合計を返す。
    ///
    /// # Errors
    /// 知らない `op`。
    pub fn run(&self, op: &str, iters: u32) -> Result<f64, JsValue> {
        self.work
            .run(op, iters, &now)
            .map_err(|e| JsValue::from_str(&e))
    }
}
