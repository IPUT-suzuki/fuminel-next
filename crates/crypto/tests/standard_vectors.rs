//! 標準の試験データとの一致。出典は `tests/vectors/README.md`。
//!
//! 部品ごとに、公開されている試験データを、(1) 使っている crate そのもの、
//! (2) この crate の関数（組み立てた部分）の2通りで通す。
//!
//! | 部品 | 試験データ | 通す先 |
//! |---|---|---|
//! | ML-KEM-768 | NIST ACVP（FIPS 203）、Wycheproof | `ml-kem` |
//! | X-Wing | draft-connolly-cfrg-xwing-kem の試験データ（draft 06） | `crypto::exchange` |
//! | ML-DSA-65 | NIST ACVP（FIPS 204）、Wycheproof | `ml-dsa` |
//! | Ed25519 | RFC 8032、Wycheproof | `ed25519-dalek` |
//! | X25519 | RFC 7748、Wycheproof | `x25519-dalek` |
//! | AES-256-GCM | Wycheproof | `aes-gcm` |
//! | BIP-0039 | trezor/python-mnemonic の公式データ | `crypto::recovery`（`tests/recovery.rs`） |

mod common;

use common::{SeedRng, read_vectors, unhex};
use serde::Deserialize;

// ---------------------------------------------------------------- ML-KEM-768

mod ml_kem_768 {
    use super::*;
    use ml_kem::kem::{Decapsulate, KeyExport, TryKeyInit};
    use ml_kem::ml_kem_768::{Ciphertext, DecapsulationKey, EncapsulationKey};
    use ml_kem::{FromSeed, MlKem768};

    #[derive(Deserialize)]
    struct Acvp {
        #[serde(rename = "keyGen")]
        key_gen: Vec<KeyGen>,
        encapsulation: Vec<Encap>,
        decapsulation: Vec<Decap>,
        #[serde(rename = "encapsulationKeyCheck")]
        ek_check: Vec<EkCheck>,
    }
    #[derive(Deserialize)]
    struct KeyGen {
        d: String,
        z: String,
        ek: String,
    }
    #[derive(Deserialize)]
    struct Encap {
        ek: String,
        m: String,
        c: String,
        k: String,
    }
    #[derive(Deserialize)]
    struct Decap {
        dk: String,
        c: String,
        k: String,
    }
    #[derive(Deserialize)]
    struct EkCheck {
        ek: String,
        pass: bool,
    }

    fn acvp() -> Acvp {
        serde_json::from_str(&read_vectors("acvp-ml-kem-768.json")).unwrap()
    }

    /// FIPS 203 の ML-KEM.KeyGen_internal：種（d ‖ z）から公開鍵ができる。
    #[test]
    fn acvp_key_gen() {
        let vectors = acvp().key_gen;
        assert_eq!(vectors.len(), 25);
        for v in vectors {
            let seed = [unhex(&v.d), unhex(&v.z)].concat();
            let (_, ek) = MlKem768::from_seed(&seed.as_slice().try_into().unwrap());
            assert_eq!(ek.to_bytes().as_slice(), unhex(&v.ek));
        }
    }

    /// FIPS 203 の ML-KEM.Encaps_internal：乱数 m から暗号文と共有の秘密ができる。
    #[test]
    fn acvp_encapsulation() {
        let vectors = acvp().encapsulation;
        assert_eq!(vectors.len(), 25);
        for v in vectors {
            let ek = EncapsulationKey::new_from_slice(&unhex(&v.ek)).unwrap();
            let (c, k) = ek.encapsulate_deterministic(&unhex(&v.m).as_slice().try_into().unwrap());
            assert_eq!(c.as_slice(), unhex(&v.c));
            assert_eq!(k.as_slice(), unhex(&v.k));
        }
    }

    /// FIPS 203 の ML-KEM.Decaps：展開した秘密の鍵と暗号文から、共有の秘密ができる。
    /// 暗号文が書き換えられたものでは、拒否の値（暗黙の拒否）になる。
    #[test]
    #[allow(deprecated)]
    fn acvp_decapsulation() {
        let vectors = acvp().decapsulation;
        assert_eq!(vectors.len(), 10);
        for v in vectors {
            let dk = DecapsulationKey::from_expanded(&unhex(&v.dk).as_slice().try_into().unwrap())
                .expect("ACVP の鍵は正しい");
            let c: Ciphertext = unhex(&v.c).as_slice().try_into().unwrap();
            assert_eq!(dk.decapsulate(&c).as_slice(), unhex(&v.k));
        }
    }

    /// FIPS 203 の公開鍵の検査：通るはずの鍵だけが通る。
    #[test]
    fn acvp_encapsulation_key_check() {
        let vectors = acvp().ek_check;
        assert_eq!(vectors.len(), 10);
        assert!(vectors.iter().any(|v| v.pass) && vectors.iter().any(|v| !v.pass));
        for v in vectors {
            let result = EncapsulationKey::new_from_slice(&unhex(&v.ek));
            assert_eq!(result.is_ok(), v.pass);
        }
    }

    #[derive(Deserialize)]
    struct WpKem {
        flags: Vec<String>,
        seed: Option<String>,
        ek: Option<String>,
        c: Option<String>,
        #[serde(rename = "K")]
        k: Option<String>,
        m: Option<String>,
        result: String,
    }

    /// Wycheproof：鍵の生成と暗号文の解除。正しくない入力は、エラーか、別の値になる。
    #[test]
    fn wycheproof_decapsulation() {
        let tests: Vec<WpKem> =
            serde_json::from_str(&read_vectors("wycheproof-ml-kem-768.json")).unwrap();
        assert!(!tests.is_empty());
        for t in tests {
            let seed = t.seed.as_deref().map(unhex).unwrap_or_default();
            let Ok(seed) = <[u8; 64]>::try_from(seed.as_slice()) else {
                assert_eq!(t.result, "invalid", "{:?}", t.flags);
                continue;
            };
            let (dk, ek) = MlKem768::from_seed(&seed.into());
            assert_eq!(ek.to_bytes().as_slice(), unhex(t.ek.as_deref().unwrap()));
            let c = unhex(t.c.as_deref().unwrap_or(""));
            let Ok(c) = Ciphertext::try_from(c.as_slice()) else {
                assert_eq!(t.result, "invalid", "{:?}", t.flags);
                continue;
            };
            let k = dk.decapsulate(&c);
            if t.result == "valid" {
                assert_eq!(
                    k.as_slice(),
                    unhex(t.k.as_deref().unwrap()),
                    "{:?}",
                    t.flags
                );
            }
        }
    }

    /// Wycheproof：公開鍵の検査と、カプセル化。
    #[test]
    fn wycheproof_encapsulation() {
        let tests: Vec<WpKem> =
            serde_json::from_str(&read_vectors("wycheproof-ml-kem-768-encaps.json")).unwrap();
        assert!(tests.iter().any(|t| t.result == "invalid"));
        for t in tests {
            let ek = EncapsulationKey::new_from_slice(&unhex(t.ek.as_deref().unwrap()));
            match t.result.as_str() {
                "invalid" => assert!(ek.is_err(), "{:?}", t.flags),
                "valid" => {
                    let ek = ek.expect("正しい公開鍵");
                    let m = unhex(t.m.as_deref().unwrap());
                    let (c, k) = ek.encapsulate_deterministic(&m.as_slice().try_into().unwrap());
                    assert_eq!(c.as_slice(), unhex(t.c.as_deref().unwrap()));
                    assert_eq!(k.as_slice(), unhex(t.k.as_deref().unwrap()));
                }
                other => panic!("想定外の結果 {other}"),
            }
        }
    }
}

// ---------------------------------------------------------------- X-Wing

mod x_wing {
    use super::*;
    use crypto::exchange::{self, SecretKey};

    #[derive(Deserialize)]
    struct Vector {
        seed: String,
        eseed: String,
        ss: String,
        sk: String,
        pk: String,
        ct: String,
    }

    /// draft の3件を、この crate の関数だけで通す：
    /// 鍵の生成（乱数 = seed）、カプセル化（乱数 = eseed）、カプセル解除。
    #[test]
    fn draft_06_through_crypto_exchange() {
        let vectors: Vec<Vector> =
            serde_json::from_str(&read_vectors("xwing-draft-06.json")).unwrap();
        assert_eq!(vectors.len(), 3);
        for v in vectors {
            let mut rng = SeedRng::new(unhex(&v.seed));
            let (secret, public) = SecretKey::generate(&mut rng);
            assert_eq!(rng.left(), 0, "鍵の生成が読む乱数は32バイトだけ");
            assert_eq!(secret.expose_seed().as_slice(), unhex(&v.sk));
            assert_eq!(public.to_bytes().as_slice(), unhex(&v.pk));

            let mut rng = SeedRng::new(unhex(&v.eseed));
            let (ct, shared) = exchange::encapsulate(&public, &mut rng);
            assert_eq!(rng.left(), 0, "カプセル化が読む乱数は64バイトだけ");
            assert_eq!(ct.as_slice(), unhex(&v.ct));
            assert_eq!(shared.expose_secret().as_slice(), unhex(&v.ss));

            let decapsulated = secret.decapsulate(&ct).unwrap();
            assert_eq!(decapsulated.expose_secret().as_slice(), unhex(&v.ss));
        }
    }
}

// ---------------------------------------------------------------- ML-DSA-65

mod ml_dsa_65 {
    use super::*;
    use ml_dsa::{
        ExpandedSigningKey, KeyExport, Keypair, MlDsa65, Signature, SignatureEncoding, SigningKey,
        VerifyingKey,
    };

    #[derive(Deserialize)]
    struct Acvp {
        #[serde(rename = "keyGen")]
        key_gen: Vec<KeyGen>,
        #[serde(rename = "sigGen")]
        sig_gen: Vec<SigGen>,
        #[serde(rename = "sigVer")]
        sig_ver: Vec<SigVer>,
    }
    #[derive(Deserialize)]
    struct KeyGen {
        seed: String,
        pk: String,
    }
    #[derive(Deserialize)]
    struct SigGen {
        sk: String,
        msg: String,
        ctx: String,
        sig: String,
    }
    #[derive(Deserialize)]
    struct SigVer {
        pk: String,
        msg: String,
        ctx: String,
        sig: String,
        pass: bool,
        reason: String,
    }

    fn acvp() -> Acvp {
        serde_json::from_str(&read_vectors("acvp-ml-dsa-65.json")).unwrap()
    }

    fn verify(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
        let Ok(pk) = <&[u8; 1952]>::try_from(pk) else {
            return false;
        };
        let vk = VerifyingKey::<MlDsa65>::decode(&(*pk).into());
        let Some(sig) = <[u8; 3309]>::try_from(sig)
            .ok()
            .and_then(|sig| Signature::<MlDsa65>::decode(&sig.into()))
        else {
            return false;
        };
        vk.verify_with_context(msg, ctx, &sig)
    }

    /// FIPS 204 の ML-DSA.KeyGen_internal：種から公開鍵ができる。
    #[test]
    fn acvp_key_gen() {
        let vectors = acvp().key_gen;
        assert_eq!(vectors.len(), 25);
        for v in vectors {
            let sk =
                SigningKey::<MlDsa65>::from_seed(&unhex(&v.seed).as_slice().try_into().unwrap());
            assert_eq!(sk.verifying_key().to_bytes().as_slice(), unhex(&v.pk));
        }
    }

    /// FIPS 204 の ML-DSA.Sign（外部・純粋・決定的）：同じ署名ができる。
    #[test]
    #[allow(deprecated)]
    fn acvp_sig_gen() {
        let vectors = acvp().sig_gen;
        assert_eq!(vectors.len(), 5);
        for v in vectors {
            let sk = ExpandedSigningKey::<MlDsa65>::from_expanded(
                &unhex(&v.sk).as_slice().try_into().unwrap(),
            );
            let sig = sk
                .sign_deterministic(&unhex(&v.msg), &unhex(&v.ctx))
                .unwrap();
            assert_eq!(sig.to_bytes().as_ref() as &[u8], unhex(&v.sig));
        }
    }

    /// FIPS 204 の ML-DSA.Verify（外部・純粋）：通るものだけが通り、
    /// 通らないものは理由に合う形で落ちる。
    #[test]
    fn acvp_sig_ver() {
        let vectors = acvp().sig_ver;
        assert_eq!(vectors.len(), 15);
        assert!(vectors.iter().any(|v| v.pass) && vectors.iter().any(|v| !v.pass));
        for v in vectors {
            let ok = verify(
                &unhex(&v.pk),
                &unhex(&v.msg),
                &unhex(&v.ctx),
                &unhex(&v.sig),
            );
            assert_eq!(ok, v.pass, "{}", v.reason);
        }
    }

    #[derive(Deserialize)]
    struct WpSig {
        flags: Vec<String>,
        pk: String,
        msg: String,
        ctx: String,
        sig: String,
        result: String,
    }

    /// Wycheproof：署名の確認。長さの違う署名、係数の範囲外、文脈の違いなどを含む。
    #[test]
    fn wycheproof_verify() {
        let tests: Vec<WpSig> =
            serde_json::from_str(&read_vectors("wycheproof-ml-dsa-65-verify.json")).unwrap();
        assert!(tests.iter().any(|t| t.result == "valid"));
        assert!(tests.iter().any(|t| t.result == "invalid"));
        for t in tests {
            let ok = verify(
                &unhex(&t.pk),
                &unhex(&t.msg),
                &unhex(&t.ctx),
                &unhex(&t.sig),
            );
            match t.result.as_str() {
                "valid" => assert!(ok, "{:?}", t.flags),
                "invalid" => assert!(!ok, "{:?}", t.flags),
                other => panic!("想定外の結果 {other}"),
            }
        }
    }
}

// ---------------------------------------------------------------- Ed25519

mod ed25519 {
    use super::*;
    use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

    #[derive(Deserialize)]
    struct Rfc {
        name: String,
        sk: String,
        pk: String,
        msg: String,
        sig: String,
    }

    /// RFC 8032 §7.1。
    #[test]
    fn rfc_8032() {
        let vectors: Vec<Rfc> =
            serde_json::from_str(&read_vectors("rfc8032-ed25519.json")).unwrap();
        assert_eq!(vectors.len(), 4);
        for v in vectors {
            let sk = SigningKey::from_bytes(&unhex(&v.sk).as_slice().try_into().unwrap());
            assert_eq!(
                sk.verifying_key().as_bytes().as_slice(),
                unhex(&v.pk),
                "{}",
                v.name
            );
            let sig = sk.sign(&unhex(&v.msg));
            assert_eq!(sig.to_bytes().as_slice(), unhex(&v.sig), "{}", v.name);
            sk.verifying_key()
                .verify_strict(&unhex(&v.msg), &sig)
                .unwrap();
        }
    }

    #[derive(Deserialize)]
    struct Wp {
        #[serde(rename = "tcId")]
        id: u32,
        flags: Vec<String>,
        pk: String,
        msg: String,
        sig: String,
        result: String,
    }

    /// Wycheproof：署名の確認。`verify_strict`（このcrateが使う確認）で、
    /// valid は通り、invalid は通らない。acceptable（実装によって分かれる）は問わない。
    #[test]
    fn wycheproof_verify_strict() {
        let tests: Vec<Wp> =
            serde_json::from_str(&read_vectors("wycheproof-ed25519.json")).unwrap();
        assert_eq!(tests.len(), 210);
        let (mut valid, mut invalid) = (0, 0);
        for t in tests {
            let pk = <[u8; 32]>::try_from(unhex(&t.pk).as_slice())
                .ok()
                .and_then(|pk| VerifyingKey::from_bytes(&pk).ok());
            let ok = match (pk, <[u8; 64]>::try_from(unhex(&t.sig).as_slice())) {
                (Some(pk), Ok(sig)) => pk
                    .verify_strict(&unhex(&t.msg), &Signature::from_bytes(&sig))
                    .is_ok(),
                _ => false,
            };
            match t.result.as_str() {
                "valid" => {
                    valid += 1;
                    assert!(ok, "#{} {:?}", t.id, t.flags);
                }
                "invalid" => {
                    invalid += 1;
                    assert!(!ok, "#{} {:?}", t.id, t.flags);
                }
                _ => {}
            }
        }
        assert!(valid > 100 && invalid > 50);
    }
}

// ---------------------------------------------------------------- X25519

mod x25519 {
    use super::*;
    use x25519_dalek::{PublicKey, StaticSecret, x25519};

    #[derive(Deserialize)]
    struct Rfc {
        vectors: Vec<RfcOne>,
        iterations: std::collections::HashMap<String, String>,
        dh: std::collections::HashMap<String, String>,
    }
    #[derive(Deserialize)]
    struct RfcOne {
        scalar: String,
        u: String,
        out: String,
    }

    fn array32(hex: &str) -> [u8; 32] {
        unhex(hex).try_into().unwrap()
    }

    /// RFC 7748 §5.2（入力と出力）、繰り返し、§6.1（鍵交換）。
    #[test]
    fn rfc_7748() {
        let rfc: Rfc = serde_json::from_str(&read_vectors("rfc7748-x25519.json")).unwrap();
        assert_eq!(rfc.vectors.len(), 2);
        for v in &rfc.vectors {
            assert_eq!(x25519(array32(&v.scalar), array32(&v.u)), array32(&v.out));
        }
        let mut k = [0u8; 32];
        k[0] = 9;
        let mut u = k;
        for round in 1..=1000 {
            let next = x25519(k, u);
            u = k;
            k = next;
            if round == 1 {
                assert_eq!(k, array32(&rfc.iterations["1"]));
            }
        }
        assert_eq!(k, array32(&rfc.iterations["1000"]));

        let (a, b) = (array32(&rfc.dh["a"]), array32(&rfc.dh["b"]));
        let (pa, pb) = (
            PublicKey::from(&StaticSecret::from(a)),
            PublicKey::from(&StaticSecret::from(b)),
        );
        assert_eq!(pa.as_bytes(), &array32(&rfc.dh["A"]));
        assert_eq!(pb.as_bytes(), &array32(&rfc.dh["B"]));
        let shared = StaticSecret::from(a).diffie_hellman(&pb);
        assert_eq!(shared.as_bytes(), &array32(&rfc.dh["K"]));
        assert_eq!(
            StaticSecret::from(b).diffie_hellman(&pa).as_bytes(),
            shared.as_bytes()
        );
    }

    #[derive(Deserialize)]
    struct Wp {
        #[serde(rename = "tcId")]
        id: u32,
        public: String,
        private: String,
        shared: String,
        result: String,
    }

    /// Wycheproof：鍵交換。正しい入力は一致する。低い位数の点などの「acceptable」も、
    /// 計算の結果が一致する（ここでは 0 の結果を拒否するかは `crypto::exchange` の試験で見る）。
    #[test]
    fn wycheproof() {
        let tests: Vec<Wp> = serde_json::from_str(&read_vectors("wycheproof-x25519.json")).unwrap();
        assert!(tests.len() > 50);
        for t in tests {
            let (Ok(public), Ok(private)) = (
                <[u8; 32]>::try_from(unhex(&t.public).as_slice()),
                <[u8; 32]>::try_from(unhex(&t.private).as_slice()),
            ) else {
                continue;
            };
            assert!(t.result == "valid" || t.result == "acceptable");
            assert_eq!(
                x25519(private, public).as_slice(),
                unhex(&t.shared),
                "#{}",
                t.id
            );
        }
    }
}

// ---------------------------------------------------------------- AES-256-GCM

mod aes_256_gcm {
    use super::*;
    use aes_gcm::aead::{AeadInOut, Nonce};
    use aes_gcm::{Aes256Gcm, KeyInit};

    #[derive(Deserialize)]
    struct Wp {
        #[serde(rename = "tcId")]
        id: u32,
        key: String,
        iv: String,
        aad: String,
        msg: String,
        ct: String,
        tag: String,
        result: String,
    }

    /// Wycheproof（鍵256ビット・nonce 96ビット・検査の値128ビット）：
    /// valid は同じ暗号文と検査の値になり、invalid は開けられない。
    #[test]
    fn wycheproof() {
        let tests: Vec<Wp> =
            serde_json::from_str(&read_vectors("wycheproof-aes-256-gcm.json")).unwrap();
        assert_eq!(tests.len(), 66);
        let (mut valid, mut invalid) = (0, 0);
        for t in tests {
            let cipher = Aes256Gcm::new(
                &<[u8; 32]>::try_from(unhex(&t.key).as_slice())
                    .unwrap()
                    .into(),
            );
            let nonce = Nonce::<Aes256Gcm>::try_from(unhex(&t.iv).as_slice()).unwrap();
            let aad = unhex(&t.aad);
            let sealed = [unhex(&t.ct), unhex(&t.tag)].concat();
            let mut buffer = sealed.clone();
            let opened = cipher.decrypt_in_place(&nonce, &aad, &mut buffer);
            match t.result.as_str() {
                "valid" => {
                    valid += 1;
                    assert!(opened.is_ok(), "#{}", t.id);
                    assert_eq!(buffer, unhex(&t.msg), "#{}", t.id);
                    let mut again = unhex(&t.msg);
                    cipher.encrypt_in_place(&nonce, &aad, &mut again).unwrap();
                    assert_eq!(again, sealed, "#{}", t.id);
                }
                "invalid" => {
                    invalid += 1;
                    assert!(opened.is_err(), "#{}", t.id);
                }
                other => panic!("想定外の結果 {other}"),
            }
        }
        assert!(valid > 30 && invalid > 5);
    }
}
